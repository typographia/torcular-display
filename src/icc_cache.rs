//! Per-transform ICC lookup tables and bounded 8-bit colour memo caches.

use crate::Bpc;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

/// Direct-mapped colour-cache slots per transform.  The table is allocated on
/// the first cache miss, so parsed profiles that never convert colours pay
/// nothing; a used cache is bounded to 32 KiB (one atomic u64 per slot).
pub(crate) const COLOR_CACHE_SLOTS: usize = 4096;

const SLOT_HASH_SHIFT: u32 = 64 - COLOR_CACHE_SLOTS.trailing_zeros();
const PACKED_VALUE_BITS: u32 = 24;
const PACKED_VALUE_MASK: u64 = (1 << PACKED_VALUE_BITS) - 1;

fn slot_index(key: u64) -> usize {
    (key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> SLOT_HASH_SHIFT) as usize
}

struct ColorCache {
    slots: Box<[AtomicU64]>,
}

#[derive(Clone, Default)]
pub(crate) struct IccColorCache {
    inner: Arc<OnceLock<ColorCache>>,
}

impl fmt::Debug for IccColorCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("IccColorCache")
    }
}

impl PartialEq for IccColorCache {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl IccColorCache {
    #[inline]
    pub(crate) fn lookup(&self, key: u64) -> Option<u32> {
        let slots = &self.inner.get()?.slots;
        let tag = key.wrapping_add(1);
        let packed = slots[slot_index(tag)].load(Ordering::Relaxed);
        ((packed >> PACKED_VALUE_BITS) == tag).then_some((packed & PACKED_VALUE_MASK) as u32)
    }

    pub(crate) fn store(&self, key: u64, value: u32) {
        let slots = &self
            .inner
            .get_or_init(|| ColorCache {
                slots: (0..COLOR_CACHE_SLOTS).map(|_| AtomicU64::new(0)).collect(),
            })
            .slots;
        let tag = key.wrapping_add(1);
        debug_assert!(tag < (1 << (64 - PACKED_VALUE_BITS)));
        let packed = (tag << PACKED_VALUE_BITS) | (u64::from(value) & PACKED_VALUE_MASK);
        slots[slot_index(tag)].store(packed, Ordering::Relaxed);
    }

    #[cfg(test)]
    pub(crate) fn allocated_slots(&self) -> usize {
        self.inner.get().map_or(0, |cache| cache.slots.len())
    }
}

/// A lazily built immutable table shared across clones of one transform.
pub(crate) struct CachedTable<T> {
    inner: Arc<OnceLock<Box<T>>>,
}

impl<T> CachedTable<T> {
    pub(crate) fn new() -> Self {
        Self {
            inner: Arc::new(OnceLock::new()),
        }
    }

    #[inline]
    pub(crate) fn get_or_init(&self, init: impl FnOnce() -> T) -> &T {
        let value = self.inner.get_or_init(|| Box::new(init()));
        &**value
    }
}

impl<T> Clone for CachedTable<T> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<T> Default for CachedTable<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> fmt::Debug for CachedTable<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CachedTable(..)")
    }
}

impl<T> PartialEq for CachedTable<T> {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

fn intent_key(intent: u8) -> u64 {
    u64::from(if intent <= 3 { intent } else { 4 })
}

pub(crate) fn rgb_cache_key(rgb: [u8; 3], intent: u8, bpc: Bpc) -> u64 {
    u64::from(rgb[0])
        | (u64::from(rgb[1]) << 8)
        | (u64::from(rgb[2]) << 16)
        | (intent_key(intent) << 24)
        | (u64::from(bpc.key()) << 27)
}

pub(crate) fn cmyk_cache_key(cmyk: [u8; 4], intent: u8, bpc: Bpc) -> u64 {
    u64::from(cmyk[0])
        | (u64::from(cmyk[1]) << 8)
        | (u64::from(cmyk[2]) << 16)
        | (u64::from(cmyk[3]) << 24)
        | (intent_key(intent) << 32)
        | (u64::from(bpc.key()) << 35)
}

pub(crate) fn pack_rgb(rgb: [u8; 3]) -> u32 {
    u32::from(rgb[0]) | (u32::from(rgb[1]) << 8) | (u32::from(rgb[2]) << 16)
}

pub(crate) fn unpack_rgb(value: u32) -> [u8; 3] {
    [value as u8, (value >> 8) as u8, (value >> 16) as u8]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_cache_is_lazy_bounded_and_evicts_a_colliding_key() {
        let cache = IccColorCache::default();
        assert_eq!(cache.allocated_slots(), 0);
        assert_eq!(cache.lookup(7), None);
        cache.store(7, 42);
        assert_eq!(cache.allocated_slots(), COLOR_CACHE_SLOTS);
        assert_eq!(cache.lookup(7), Some(42));

        let mut colliding = None;
        for key in 8..(8 + 100_000u64) {
            if slot_index(key.wrapping_add(1)) == slot_index(7u64.wrapping_add(1)) {
                colliding = Some(key);
                break;
            }
        }
        let colliding = colliding.expect("hash must collide in a 4096-slot table");
        cache.store(colliding, 99);
        assert_eq!(cache.lookup(colliding), Some(99));
        assert_eq!(cache.lookup(7), None);
        cache.store(7, 43);
        assert_eq!(cache.lookup(7), Some(43));
        assert_eq!(cache.lookup(colliding), None);

        for key in 0..(COLOR_CACHE_SLOTS as u64 * 3) {
            cache.store(key, key as u32);
        }
        assert_eq!(cache.allocated_slots(), COLOR_CACHE_SLOTS);
    }

    #[test]
    fn packed_colour_keys_separate_intent_and_policy() {
        let a = rgb_cache_key([1, 2, 3], 0, Bpc::Off);
        let b = rgb_cache_key([1, 2, 3], 1, Bpc::Off);
        let c = rgb_cache_key([1, 2, 3], 0, Bpc::On);
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert_ne!(a, rgb_cache_key([3, 2, 1], 0, Bpc::Off));
        let d = cmyk_cache_key([1, 2, 3, 4], 0, Bpc::Off);
        assert_ne!(d, cmyk_cache_key([1, 2, 3, 4], 1, Bpc::Off));
        assert_ne!(d, cmyk_cache_key([1, 2, 3, 4], 0, Bpc::Default));
        assert_ne!(d, cmyk_cache_key([4, 3, 2, 1], 0, Bpc::Off));
    }

    #[test]
    fn cached_table_initialises_once_and_is_shared_by_clones() {
        let table = CachedTable::new();
        let clone = table.clone();
        let first = table.get_or_init(|| 5u32);
        let second = clone.get_or_init(|| 9u32);
        assert_eq!(*first, 5);
        assert_eq!(*second, 5);
    }
}
