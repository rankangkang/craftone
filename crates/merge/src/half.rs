//! IEEE-754 binary16 storage for HDR merge intermediates.
//!
//! Aligned frames and saturation maps are held as half floats so a bracket's peak RAM is about
//! half of the 32-bit path. Conversion is round-to-nearest-even, keeps signed zeros and NaNs, and
//! clamps finite overflow to ±65504 rather than turning scene radiance into Inf.

use lightcraft_raster::Rgb32f;
use lightcraft_raster::resample::{Filter, downsample_rows, fit_size};
use rayon::prelude::*;

/// `f32` as IEEE binary16 bits, rounded to nearest even. Finite overflow saturates at ±65504;
/// NaN stays NaN; signed zeros stay signed zeros.
pub(crate) fn f32_to_f16(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let man = bits & 0x7f_ffff;
    if exp == 0xff {
        if man == 0 {
            return sign | 0x7c00;
        }
        let payload = (man >> 13) as u16;
        return sign | 0x7c00 | if payload == 0 { 0x200 } else { payload };
    }
    if v == 0.0 {
        return sign;
    }
    let half_exp = exp - 127 + 15;
    if half_exp >= 0x1f {
        return sign | 0x7bff;
    }
    if half_exp <= 0 {
        return sign | f32_to_f16_subnormal(man, half_exp);
    }
    let mut half = ((half_exp as u32) << 10) | (man >> 13);
    let rem = man & 0x1fff;
    if rem > 0x1000 || (rem == 0x1000 && half & 1 == 1) {
        half += 1;
    }
    if half >= 0x7c00 {
        return sign | 0x7bff;
    }
    sign | half as u16
}

/// binary16 bits as `f32`. Subnormals, signed zeros, Inf and NaN follow IEEE-754.
pub(crate) fn f16_to_f32(h: u16) -> f32 {
    let sign = (u32::from(h) & 0x8000) << 16;
    let exp = (h >> 10) & 0x1f;
    let man = u32::from(h & 0x3ff);
    let bits = match exp {
        0 if man == 0 => sign,
        0 => f16_subnormal_to_f32_bits(sign, man),
        0x1f if man == 0 => sign | 0x7f80_0000,
        0x1f => sign | 0x7f80_0000 | (man << 13) | 0x40_0000,
        _ => sign | ((u32::from(exp) + 127 - 15) << 23) | (man << 13),
    };
    f32::from_bits(bits)
}

fn f32_to_f16_subnormal(man: u32, half_exp: i32) -> u16 {
    if half_exp < -10 {
        return 0;
    }
    let man = man | 0x80_0000;
    let shift = (14 - half_exp) as u32;
    let half = man >> shift;
    let rem = man & ((1u32 << shift) - 1);
    let midpoint = 1u32 << (shift - 1);
    let rounded = if rem > midpoint || (rem == midpoint && half & 1 == 1) { half + 1 } else { half };
    rounded as u16
}

fn f16_subnormal_to_f32_bits(sign: u32, mut man: u32) -> u32 {
    let mut exp = 127 - 15 + 1;
    while man & 0x400 == 0 {
        man <<= 1;
        exp -= 1;
    }
    man &= 0x3ff;
    sign | ((exp as u32) << 23) | (man << 13)
}

/// Scene-linear RGB held as IEEE binary16.
#[derive(Clone, Debug)]
pub(crate) struct Rgb16f {
    pub width: usize,
    pub height: usize,
    pub data: Vec<[u16; 3]>,
}

impl Rgb16f {
    pub(crate) fn from_rgb32f(img: &Rgb32f) -> Self {
        let data = img.data.par_iter().map(|p| [f32_to_f16(p[0]), f32_to_f16(p[1]), f32_to_f16(p[2])]).collect();
        Rgb16f { width: img.width, height: img.height, data }
    }

    pub(crate) fn to_rgb32f(&self) -> Rgb32f {
        let data = self.data.par_iter().map(|p| [f16_to_f32(p[0]), f16_to_f32(p[1]), f16_to_f32(p[2])]).collect();
        Rgb32f { width: self.width, height: self.height, data }
    }

    #[inline]
    pub(crate) fn pixel(&self, i: usize) -> [f32; 3] {
        match self.data.get(i) {
            Some(p) => [f16_to_f32(p[0]), f16_to_f32(p[1]), f16_to_f32(p[2])],
            None => [0.0; 3],
        }
    }

    /// Box-fit to `max_edge` as 32-bit RGB, converting from half on the way so a large frame never
    /// needs a full `Rgb32f` copy.
    pub(crate) fn fit_rgb32f(&self, max_edge: usize) -> Rgb32f {
        if self.width == 0 || self.height == 0 {
            return Rgb32f::new(0, 0);
        }
        if self.width.max(self.height) <= max_edge {
            return self.to_rgb32f();
        }
        let (tw, th) = fit_size(self.width, self.height, max_edge, max_edge);
        downsample_rows((self.width, self.height), (tw, th), Filter::Box, |y, row| {
            let start = y.saturating_mul(self.width);
            for (x, p) in row.iter_mut().enumerate() {
                *p = self.pixel(start + x);
            }
        })
    }

    /// Apply `f` to every pixel in place, reading and writing half floats.
    pub(crate) fn map_in_place(&mut self, f: impl Fn([f32; 3]) -> [f32; 3] + Sync + Send) {
        self.data.par_iter_mut().for_each(|p| {
            let q = f([f16_to_f32(p[0]), f16_to_f32(p[1]), f16_to_f32(p[2])]);
            *p = [f32_to_f16(q[0]), f32_to_f16(q[1]), f32_to_f16(q[2])];
        });
    }
}

/// Decode one binary16 plane sample.
#[inline]
pub(crate) fn plane_f16(v: &[u16], i: usize) -> f32 {
    v.get(i).copied().map(f16_to_f32).unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::size_of;

    const F16_MAX: f32 = 65504.0;

    fn roundtrip(v: f32) -> f32 {
        f16_to_f32(f32_to_f16(v))
    }

    #[test]
    fn zeros_and_signed_values_round_trip() {
        assert_eq!(f32_to_f16(0.0), 0x0000);
        assert_eq!(f32_to_f16(-0.0), 0x8000);
        assert_eq!(f16_to_f32(0x0000).to_bits(), 0.0f32.to_bits());
        assert_eq!(f16_to_f32(0x8000).to_bits(), (-0.0f32).to_bits());
        assert_eq!(f32_to_f16(1.0), 0x3c00);
        assert_eq!(f32_to_f16(-2.0), 0xc000);
        assert_eq!(roundtrip(1.0), 1.0);
        assert_eq!(roundtrip(-2.0), -2.0);
        assert!(roundtrip(-0.18) < 0.0);
    }

    #[test]
    fn subnormals_and_scene_linear_values_round_trip() {
        let smallest = 2f32.powi(-24);
        assert_eq!(f32_to_f16(smallest), 0x0001);
        assert_eq!(roundtrip(smallest), smallest);
        let half_smallest = 2f32.powi(-25);
        assert_eq!(f32_to_f16(half_smallest), 0x0000, "ties to even flush the halfway subnormal to zero");
        for v in [0.003f32, 0.18, 0.5, 1.0, 4.0, 16.0] {
            let back = roundtrip(v);
            let rel = ((back - v) / v).abs();
            assert!(rel < 0.001, "{v} -> {back} (rel {rel})");
        }
        assert_eq!(roundtrip(0.5), 0.5);
    }

    #[test]
    fn finite_overflow_clamps_to_half_max_and_nan_stays_nan() {
        assert_eq!(f16_to_f32(f32_to_f16(F16_MAX)), F16_MAX);
        assert_eq!(roundtrip(1.0e6), F16_MAX);
        assert_eq!(roundtrip(1.0e9), F16_MAX);
        assert_eq!(roundtrip(-1.0e9), -F16_MAX);
        assert_eq!(f32_to_f16(1.0e9), 0x7bff);
        assert!(f16_to_f32(f32_to_f16(f32::INFINITY)).is_infinite());
        assert!(f16_to_f32(f32_to_f16(f32::NEG_INFINITY)).is_infinite());
        assert!(f16_to_f32(f32_to_f16(f32::NAN)).is_nan());
        assert!(f16_to_f32(0x7e00).is_nan());
    }

    #[test]
    fn rgb16f_is_half_the_bytes_of_rgb32f() {
        assert_eq!(size_of::<[u16; 3]>() * 2, size_of::<[f32; 3]>());
        let rgb = Rgb32f::from_fn(17, 9, |x, y| [x as f32 / 17.0, y as f32 / 9.0, 0.18]);
        let half = Rgb16f::from_rgb32f(&rgb);
        let half_bytes = half.data.len() * size_of::<[u16; 3]>();
        assert_eq!(half_bytes * 2, rgb.data.len() * size_of::<[f32; 3]>());
        let back = half.to_rgb32f();
        assert_eq!((back.width, back.height), (rgb.width, rgb.height));
        for (a, b) in rgb.data.iter().zip(&back.data) {
            for c in 0..3 {
                assert!((a[c] - b[c]).abs() < 0.001, "{a:?} vs {b:?}");
            }
        }
        let sat: Vec<u16> = [0.0f32, 0.18, 1.0, 4.0].into_iter().map(f32_to_f16).collect();
        assert_eq!(sat.len() * size_of::<u16>() * 2, 4 * size_of::<f32>());
        assert!((plane_f16(&sat, 2) - 1.0).abs() < 1e-6);
    }
}
