//! The generated 9x9x9x9 CMYK to sRGB sample grid, one plane per C value.
//!
//! Derived from the standard 9x9x9x9 Adobe CMYK-to-sRGB lookup used by
//! PDFium (core/fxge/dib/cfx_cmyk_to_srgb.cpp), originally copyright
//! 2014 Foxit Software Inc. and distributed under the PDFium BSD-3-Clause
//! license.

mod c0;
mod c1;
mod c2;
mod c3;
mod c4;
mod c5;
mod c6;
mod c7;
mod c8;

/// One plane per 8-bit C sample, indexed by 81*m + 9*y + k.
pub(crate) const PLANES: [&[[u8; 3]; 729]; 9] = [
    &c0::C0,
    &c1::C1,
    &c2::C2,
    &c3::C3,
    &c4::C4,
    &c5::C5,
    &c6::C6,
    &c7::C7,
    &c8::C8,
];

/// A sample from the flat 6561-entry key (729*c + 81*m + 9*y + k).
#[inline]
pub(crate) fn sample_at(key: usize) -> [u8; 3] {
    PLANES[key / 729][key % 729]
}
