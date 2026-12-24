//! Independent exposure zones and working-space mask curves. Indices follow the same
//! visible, nonempty mask list as masks::evaluate and the GPU's alpha planes.
use lightcraft_color::{
    luminance_2020,
    spline::{Lut1, MonotoneCurve},
};
use lightcraft_develop::{DevelopSettings, LocalCurves};
use std::sync::Arc;

pub const TABLE_SIZE: usize = 1024;
pub type Tables = [Option<Lut1>; 4];

#[derive(Default)]
pub struct AdvancedLight {
    pub global: [f32; 5],
    pub zones: Vec<(usize, [f32; 5])>,
    pub curves: Vec<(usize, Arc<Tables>)>,
}

fn gains(v: [f64; 5]) -> [f32; 5] {
    v.map(|x| if x.is_finite() { x.clamp(-2., 2.) as f32 } else { 0. })
}

// Reuse tables across preview frames without retaining masks or their image data.
// Per worker and bounded so edits to many different photos cannot grow it forever.
fn tables(c: &Arc<LocalCurves>) -> Arc<Tables> {
    type Cache = std::cell::RefCell<Vec<(Arc<LocalCurves>, Arc<Tables>)>>;
    thread_local! {static CACHE:Cache=const {std::cell::RefCell::new(Vec::new())};}
    CACHE.with_borrow_mut(|cache| {
        if let Some((_, found)) = cache.iter().rev().find(|(key, _)| key == c) {
            return found.clone();
        }
        let compiled = Arc::new([&c.luma, &c.red, &c.green, &c.blue].map(|points| {
            if points.len() < 2 {
                return None;
            }
            let pairs = points.iter().map(|p| (p[0], p[1])).collect::<Vec<_>>();
            Some(MonotoneCurve::new(&pairs).to_lut(TABLE_SIZE))
        }));
        if cache.len() >= 32 {
            cache.remove(0);
        }
        cache.push((c.clone(), compiled.clone()));
        compiled
    })
}

impl AdvancedLight {
    pub fn new(s: &DevelopSettings) -> Self {
        let mut ops = Self { global: gains(s.light.zones()), ..Self::default() };
        for (i, m) in s.masks.iter().filter(|m| m.visible && !m.components.is_empty()).enumerate() {
            let z = gains(m.adjust.zones());
            if z != [0.; 5] {
                ops.zones.push((i, z));
            }
            if let Some(c) = &m.adjust.curves {
                ops.curves.push((i, tables(c)));
            }
        }
        ops
    }

    pub fn has_zones(&self) -> bool {
        self.global != [0.; 5] || !self.zones.is_empty()
    }

    #[inline]
    pub(crate) fn expose(&self, rgb: [f32; 3], masks: &[crate::masks::Evaluated], i: usize) -> [f32; 3] {
        if !self.has_zones() {
            return rgb;
        }
        let mut z = self.global;
        for &(m, local) in &self.zones {
            let a = masks[m].alpha.data[i];
            for k in 0..5 {
                z[k] += a * local[k];
            }
        }
        let y = luminance_2020(rgb);
        if y <= 0. || z == [0.; 5] {
            return rgb;
        }
        let gain = zone_ev(y, z).exp2();
        rgb.map(|v| v * gain)
    }

    #[inline]
    pub(crate) fn apply_curves(&self, rgb: [f32; 3], masks: &[crate::masks::Evaluated], i: usize) -> [f32; 3] {
        if self.curves.is_empty() {
            return rgb;
        }
        let mut delta = [0.; 3];
        for (m, channels) in &self.curves {
            let a = masks[*m].alpha.data[i];
            if a <= 0. {
                continue;
            }
            let adjusted = apply_one(rgb, channels);
            for k in 0..3 {
                delta[k] += a * (adjusted[k] - rgb[k]);
            }
        }
        // Preserve out-of-gamut components that the mask did not touch.
        std::array::from_fn(|k| (rgb[k] + delta[k]).max(rgb[k].min(0.)))
    }
}

// The anchors are -4, -2, 0, +2, +4 stops relative to 18% grey. Limit the steepest
// fall of the combined gains to 1.875 per interval (minimum output slope 1/16).
// A common scale keeps the direction of every slider and leaves zero anchors alone.
fn zone_ev(y: f32, z: [f32; 5]) -> f32 {
    let z = z.map(|v| v.clamp(-8., 8.));
    let fall = z.windows(2).map(|pair| pair[0] - pair[1]).fold(1.875, f32::max);
    let pos = ((y / 0.18).log2() * 0.5 + 2.).clamp(0., 4.);
    let i = (pos as usize).min(3);
    (z[i] + (z[i + 1] - z[i]) * (pos - i as f32)) * (1.875 / fall)
}

fn lookup(table: &Lut1, v: f32) -> f32 {
    table.eval(v.clamp(0., 1.)) + (v - 1.).max(0.)
}

fn apply_one(mut rgb: [f32; 3], tables: &Tables) -> [f32; 3] {
    if let Some(l) = &tables[0] {
        let y = luminance_2020(rgb);
        let mapped = lookup(l, y);
        // A lifted black point is neutral. Bound chroma amplification near black.
        let gain = (mapped / y.max(1e-6)).min(16.);
        rgb = rgb.map(|v| mapped + (v - y) * gain);
    }
    for (v, channel) in rgb.iter_mut().zip(&tables[1..]) {
        if let Some(t) = channel {
            *v = lookup(t, *v);
        }
    }
    rgb
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposure_zones_preserve_order_even_with_two_double_strength_masks() {
        for case in 0..243usize {
            let shape: [f32; 5] = std::array::from_fn(|k| [-2., 0., 2.][case / 3usize.pow(k as u32) % 3]);
            for z in [shape, shape.map(|ev| ev * 5.)] {
                let mut last = 0.;
                for step in -96..=96 {
                    let y = 0.18 * (step as f32 / 16.).exp2();
                    let out = y * zone_ev(y, z).exp2();
                    assert!(out > last, "{z:?} {step} {last} {out}");
                    last = out;
                }
            }
        }
    }

    #[test]
    fn mask_curves_leave_unselected_and_untouched_channels_intact() {
        let curves = Arc::new(LocalCurves { red: vec![[0., 0.], [0.25, 0.4], [1., 1.]], ..Default::default() });
        let light = AdvancedLight { curves: vec![(0, tables(&curves))], ..Default::default() };
        let mut alpha = lightcraft_raster::Plane::new(2, 1);
        alpha.data[1] = 1.;
        let masks = [crate::masks::Evaluated { id: 1, alpha, adjust: Default::default() }];
        let input = [0.25, -0.01, 1.3];
        assert_eq!(light.apply_curves(input, &masks, 0), input);
        let changed = light.apply_curves(input, &masks, 1);
        assert!(changed[0] > input[0]);
        assert_eq!(changed[1..], input[1..]);
    }

    #[test]
    fn mask_curves_luma_preserves_ratios_and_extends_above_white() {
        let curves = Arc::new(LocalCurves { luma: vec![[0., 0.], [0.25, 0.4], [1., 0.95]], ..Default::default() });
        let lut = tables(&curves);
        let c = apply_one([0.4, 0.2, 0.1], &lut);
        assert!(c[0] > 0.4 && (c[0] / c[2] - 4.).abs() < 1e-4);
        let hdr = apply_one([2.; 3], &lut);
        assert!(hdr[0] > 1. && hdr[0] < 2.);
        let raised = tables(&Arc::new(LocalCurves { luma: vec![[0., 0.1], [1., 1.]], ..Default::default() }));
        let black = apply_one([0.; 3], &raised);
        assert!(black[0] > 0. && black.iter().all(|v| v.is_finite() && *v == black[0]));
    }
}
