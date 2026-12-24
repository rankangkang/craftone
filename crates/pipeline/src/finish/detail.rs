//! Local detail reads the unmasked, globally denoised scene. Coverage controls the
//! write only. There is no extra RGB frame to allocate per mask (or per radius).

use crate::{Prepared, local::detail_scale};
use lightcraft_color::luminance_2020;
use lightcraft_develop::DevelopSettings;
use lightcraft_raster::{
    Plane,
    blur::{gauss_taps, gaussian_taps},
};

pub(super) struct LocalDetail {
    bands: Vec<Band>,
    limit: f32,
    noise: Vec<(usize, f32, f32)>,
    taps: Vec<(isize, isize, f32)>,
}

impl LocalDetail {
    pub(super) fn new(s: &DevelopSettings, px_per_long: f64, native_long: usize) -> Self {
        let mut bands: Vec<Band> = Vec::new();
        let mut noise = Vec::new();
        let mut taps = Vec::new();
        let scale = detail_scale(px_per_long, native_long);
        let fade = scale.powi(2) / 100.;
        for (i, m) in s.masks.iter().filter(|m| m.visible && !m.components.is_empty()).enumerate() {
            let a = &m.adjust;
            if a.custom_sharpen() {
                let radius = if a.sharpen_radius > 0. { a.sharpen_radius } else { s.detail.sharpen_radius };
                let raw = (radius.clamp(0.1, 3.) * px_per_long / native_long.max(1) as f64) as f32;
                let sigma = crate::local::sharpen_sigma(raw);
                let gain = crate::local::sharpen_gain(raw) * (a.sharpness as f32 / 100.) * 0.6;
                let mask = (i, gain, (a.sharpen_masking / 100.) as f32);
                if let Some(band) = bands.iter_mut().find(|b| b.sigma == sigma) {
                    band.masks.push(mask);
                } else {
                    bands.push(Band { sigma, masks: vec![mask] });
                }
            }
            if a.nr_luminance > 0. || a.nr_color > 0. {
                noise.push((i, a.nr_luminance as f32 * fade, a.nr_color as f32 * fade));
            }
        }
        if !noise.is_empty() {
            // Fixed support for windows and full frames. Fade subpixel smoothing
            // with the variance of the resampled noise, as for global NR.
            for y in -2isize..=2 {
                for x in -2isize..=2 {
                    let r2 = (x * x + y * y) as f32;
                    if r2 > 0. {
                        taps.push((x, y, (-0.5 * r2 / scale.max(0.7).powi(2)).exp()));
                    }
                }
            }
        }
        Self { noise, taps, bands, limit: super::sharpen_limit(s.detail.sharpen_detail) }
    }

    #[inline]
    pub(super) fn filter(&self, p: &Prepared, i: usize, rgb: [f32; 3]) -> [f32; 3] {
        if self.noise.is_empty() {
            return rgb;
        }
        let (mut lum, mut color) = (0., 0.);
        for &(m, l, c) in &self.noise {
            let alpha = p.masks[m].alpha.data[i];
            lum += alpha * l;
            color += alpha * c;
        }
        if lum <= 0. && color <= 0. {
            return rgb;
        }
        let (w, h) = (p.img.width, p.img.height);
        let (x, y) = (i % w, i / w);
        let center = luminance_2020(rgb);
        let mut weight = 1.;
        let mut diff = [0.; 3];
        for &(dx, dy, spatial) in &self.taps {
            let (Some(nx), Some(ny)) = (x.checked_add_signed(dx), y.checked_add_signed(dy)) else { continue };
            if nx >= w || ny >= h {
                continue;
            }
            let j = ny * w + nx;
            // Reject strong edges, including changes of hue at equal luminance.
            let dl = (p.log_l.data[j] - p.log_l.data[i]).abs();
            if dl >= 0.8 {
                continue;
            }
            let other = p.img.data[j];
            let d = [other[0] - rgb[0], other[1] - rgb[1], other[2] - rgb[2]];
            let dy = luminance_2020(d);
            let dc = (d[0] - dy).abs().max((d[2] - dy).abs()) / (center.abs() + 0.01);
            let k = spatial * (1. - super::smooth(0.12, 0.8, dl)) * (1. - super::smooth(0.28, 0.95, dc));
            weight += k;
            for channel in 0..3 {
                diff[channel] += k * d[channel];
            }
        }
        // Colour moves only the zero-luminance residual. Luminance scales the
        // result uniformly to preserve colour ratios. No SDR clipping here.
        let dy = luminance_2020(diff);
        let gain = if center > 1e-6 { 1. + lum.min(1.) * dy / (weight * center) } else { 1. };
        let k = color.min(1.) / weight;
        std::array::from_fn(|c| (rgb[c] + k * (diff[c] - dy)) * gain)
    }
}

// Coalesce equal radii. Only the summed correction is full sized. Each band of
// denoised log luminance includes the neighbours read by its widest Gaussian.
struct Band {
    sigma: f32,
    masks: Vec<(usize, f32, f32)>,
}

impl LocalDetail {
    pub(super) fn sharpen(&self, p: &Prepared) -> Option<Plane> {
        let halo = self.bands.iter().map(|b| (3. * b.sigma).ceil() as usize).max()?;
        let (w, h) = (p.img.width, p.img.height);
        let mut delta = Plane::new(w, h);
        let rows = (1_048_576 / w.max(1)).clamp(64, 512);
        for y in (0..h).step_by(rows) {
            let end = (y + rows).min(h);
            let start = y.saturating_sub(halo);
            let stop = (end + halo).min(h);
            let mut guide = Plane { width: w, height: stop - start, data: p.log_l.data[start * w..stop * w].to_vec() };
            if !self.noise.is_empty() {
                crate::for_rows(&mut guide.data, w, |row, values| {
                    for (x, value) in values.iter_mut().enumerate() {
                        let i = (row + start) * w + x;
                        *value = crate::local::log_lum(self.filter(p, i, p.img.data[i]));
                    }
                });
            }
            for band in &self.bands {
                let blur = gaussian_taps(&guide, &gauss_taps(band.sigma));
                crate::for_rows(&mut delta.data[y * w..end * w], w, |row, values| {
                    for (x, value) in values.iter_mut().enumerate() {
                        let i = (row + y) * w + x;
                        let j = i - start * w;
                        let d = guide.data[j] - blur.data[j];
                        for &(m, gain, edge) in &band.masks {
                            *value += p.masks[m].alpha.data[i] * gain * super::sharpen_term(d, self.limit, edge);
                        }
                    }
                });
            }
        }
        Some(delta)
    }
}
