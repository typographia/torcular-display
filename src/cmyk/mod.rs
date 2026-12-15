// CMYK to sRGB conversion table.
//
// Derived from the standard 9x9x9x9 Adobe CMYK-to-sRGB lookup used by
// PDFium (`core/fxge/dib/cfx_cmyk_to_srgb.cpp`), originally copyright
// 2014 Foxit Software Inc. and distributed under the PDFium BSD-3-Clause
// license.  Keeping the same sample grid and interpolation makes DeviceCMYK
// shadings and images match the pdfium raster oracle.


mod table;

use table::sample_at;

#[inline]
pub(crate) fn index(c: usize, m: usize, y: usize, k: usize) -> usize {
    729 * c + 81 * m + 9 * y + k
}

/// Convert 8-bit CMYK samples to 8-bit RGB with pdfium's tetrahedral
/// interpolation over the standard sample grid.
pub fn to_rgb(c: u8, m: u8, y: u8, k: u8) -> [u8; 3] {
    let fix_c = i32::from(c) << 8;
    let fix_m = i32::from(m) << 8;
    let fix_y = i32::from(y) << 8;
    let fix_k = i32::from(k) << 8;
    let c_index = ((fix_c + 4096) >> 13) as usize;
    let m_index = ((fix_m + 4096) >> 13) as usize;
    let y_index = ((fix_y + 4096) >> 13) as usize;
    let k_index = ((fix_k + 4096) >> 13) as usize;
    let start = sample_at(index(c_index, m_index, y_index, k_index));
    let mut fix_r = i32::from(start[0]) << 8;
    let mut fix_g = i32::from(start[1]) << 8;
    let mut fix_b = i32::from(start[2]) << 8;
    let next = |component: i32, current: usize| -> usize {
        let mut next = (component >> 13) as usize;
        if next == current {
            next = if next == 8 { next - 1 } else { next + 1 };
        }
        next
    };
    let c1 = next(fix_c, c_index);
    let m1 = next(fix_m, m_index);
    let y1 = next(fix_y, y_index);
    let k1 = next(fix_k, k_index);
    let neighbours = [
        (
            sample_at(index(c1, m_index, y_index, k_index)),
            fix_c - ((c_index as i32) << 13),
            c_index as i32 - c1 as i32,
        ),
        (
            sample_at(index(c_index, m1, y_index, k_index)),
            fix_m - ((m_index as i32) << 13),
            m_index as i32 - m1 as i32,
        ),
        (
            sample_at(index(c_index, m_index, y1, k_index)),
            fix_y - ((y_index as i32) << 13),
            y_index as i32 - y1 as i32,
        ),
        (
            sample_at(index(c_index, m_index, y_index, k1)),
            fix_k - ((k_index as i32) << 13),
            k_index as i32 - k1 as i32,
        ),
    ];
    for (rgb, offset, delta) in neighbours {
        let rate = offset * delta;
        fix_r += (i32::from(start[0]) - i32::from(rgb[0])) * rate / 32;
        fix_g += (i32::from(start[1]) - i32::from(rgb[1])) * rate / 32;
        fix_b += (i32::from(start[2]) - i32::from(rgb[2])) * rate / 32;
    }
    [
        (fix_r.max(0) >> 8) as u8,
        (fix_g.max(0) >> 8) as u8,
        (fix_b.max(0) >> 8) as u8,
    ]
}

/// Quantize float CMYK channels the same way pdfium does before indexing
/// the table.
pub fn to_rgb_f32(c: f32, m: f32, y: f32, k: f32) -> [u8; 3] {
    let sample = |value: f32| -> u8 { (value.clamp(0.0, 1.0) * 255.0 + 0.499_999_97) as u8 };
    to_rgb(sample(c), sample(m), sample(y), sample(k))
}

#[cfg(test)]
mod tests;
