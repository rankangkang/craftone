//! Crop-aware image analysis for editable tone, white balance and luminance masks.

use lightcraft_develop::DevelopSettings;
use lightcraft_raster::Rgb32f;

use crate::SourceInfo;

pub use craft_develop::auto::AutoTone;

/// The scene's log-average luminance under the current white balance, in EV relative to middle grey.
pub fn scene_log_mean(src: &Rgb32f, info: &SourceInfo, s: &DevelopSettings) -> Option<f64> {
    craft_develop::auto::scene_log_mean(
        &crate::bridge::to_craft_rgb32f(src),
        &crate::bridge::to_craft_wb_source(info),
        &crate::bridge::to_craft_settings(s),
    )
}

/// Sample the visible crop in scene space, before local edits and display transforms.
/// Use the render planner for upright, orientation, lens correction and crop constraints.
fn crop(src: &Rgb32f, info: &SourceInfo, s: &DevelopSettings) -> Rgb32f {
    let side = src.width.max(src.height).clamp(1, 512);
    let mut frame = crate::plan(src, info, s, &crate::RenderRequest::fit(side, side)).frame;
    // Upsampling a few original pixels cannot supply independent white
    // balance votes or justify a high-confidence histogram.
    let (cw, ch) = frame.native_size();
    let side = side.min(cw.max(ch).round().max(1.) as usize);
    let (w, h) = frame.fit(side, side);
    let mut image = frame.sample(src, w, h);
    frame.masks_on_photo = true;
    let to_norm = frame.out_to_norm(w, h);
    for (i, pixel) in image.data.iter_mut().enumerate() {
        let p = lightcraft_geom::Point::new((i % w) as f64 + 0.5, (i / w) as f64 + 0.5);
        let q = frame.norm_to_mask(to_norm.apply(p));
        if !(0.0..=1.0).contains(&q.x) || !(0.0..=1.0).contains(&q.y) || !pixel.iter().all(|v| v.is_finite()) {
            *pixel = [f32::NAN; 3];
        }
    }
    image
}

struct Distribution(Vec<f32>);

impl Distribution {
    fn measure(image: &Rgb32f, info: &SourceInfo, s: &DevelopSettings) -> Option<Self> {
        let mut img = image.clone();
        crate::local::white_balance(&mut img, info, &s.effective());
        // White balance clamps negative channels to zero, which can also turn
        // NaN into black. Test validity on the unmodified sample instead.
        let mut values: Vec<_> = img
            .data
            .into_iter()
            .zip(&image.data)
            .filter(|(_, raw)| raw[0].is_finite())
            .map(|(c, _)| crate::local::log_lum(c))
            .filter(|x| x.is_finite())
            .collect();
        values.sort_unstable_by(f32::total_cmp);
        (!values.is_empty()).then_some(Self(values))
    }

    fn at(&self, p: f64) -> f64 {
        self.0[((self.0.len() - 1) as f64 * p).round() as usize] as f64
    }
}

/// Estimate six editable light controls from the crop. The centre moves only partway
/// toward grey, so high-key and low-key scenes keep their character. A bright tail
/// limits positive exposure, independently of the shadow correction.
pub fn auto_tone(src: &Rgb32f, info: &SourceInfo, s: &DevelopSettings) -> AutoTone {
    estimate_tone(src, info, s).unwrap_or_else(|| current_tone(s))
}

fn current_tone(s: &DevelopSettings) -> AutoTone {
    AutoTone {
        exposure: s.light.exposure,
        contrast: s.light.contrast,
        highlights: s.light.highlights,
        shadows: s.light.shadows,
        whites: s.light.whites,
        blacks: s.light.blacks,
        vibrance: s.color.vibrance,
        saturation: s.color.saturation,
    }
}

/// No valid light distribution means no suggestion, not a successful edit.
pub fn estimate_tone(src: &Rgb32f, info: &SourceInfo, s: &DevelopSettings) -> Option<AutoTone> {
    if src.width == 0 || src.height == 0 {
        return None;
    }
    let mut tone = current_tone(s);
    let mut image = crop(src, info, s);
    let dist = Distribution::measure(&image, info, s)?;
    let [black, low, mid, high, white] = [0.005, 0.05, 0.5, 0.95, 0.995].map(|p| dist.at(p).max(-10.0));
    if white <= -10.0 {
        return None;
    }
    let spread = high - low;
    let centre = (mid * 2. + low + high) / 4.;
    let headroom = (2.35 - white).max(0.);
    let ev = (-0.40 * centre - 0.12 * (white - 2.35).max(0.)).clamp(-1.75, 2.25);
    tone.exposure = (ev.min(headroom + 0.25 * ev.max(0.)) * 100.).round() / 100.;
    let round = |v: f64| v.clamp(-75., 75.).round();
    let detail = (spread / 1.5).clamp(0., 1.);
    tone.contrast = round((5.0 - spread) * 8. * detail);
    tone.shadows = round((-2. - low - tone.exposure).max(0.) * 13. * detail);
    tone.highlights = round(-(high + tone.exposure - 1.25).max(0.) * 24. - (white - high) * 5.);
    tone.whites = round((2.25 - white - tone.exposure) * 8. * detail).clamp(-35., 20.);
    tone.blacks = round((-5.5 - black - tone.exposure) * 5. * detail).clamp(-25., 25.);
    // Check added clipping on a small render. Exclude local edits and grain from this
    // check so repeated Auto never depends on the values it is about to replace.
    if tone.exposure > 0. || tone.contrast > 0. || tone.whites > 0. {
        let mut proxy = DevelopSettings { wb: s.wb, profile: s.profile.clone(), process: s.process, ..Default::default() };
        let req = crate::RenderRequest::fit(96, 96);
        for c in &mut image.data {
            if c[0].is_nan() {
                *c = [0.; 3];
            }
        }
        let clipped = |settings: &DevelopSettings| {
            let output = crate::render(&image, info, settings, &req);
            let n = output.image.data.iter().filter(|p| p[..3].contains(&255)).count();
            n as f64 / output.image.data.len().max(1) as f64
        };
        let base = clipped(&proxy);
        proxy.light = lightcraft_develop::Light {
            exposure: tone.exposure,
            contrast: tone.contrast,
            highlights: tone.highlights,
            shadows: tone.shadows,
            whites: tone.whites,
            blacks: tone.blacks,
            ..proxy.light
        };
        // Try smaller positive gains before dropping the whole lift. Keep
        // protective reductions and never use the previous six settings as input.
        for fraction in [0.75, 0.5, 0.25, 0.] {
            if clipped(&proxy) <= base + 0.005 {
                break;
            }
            let attenuate = |v: f64, scale: f64| if v > 0. { (v * fraction * scale).round() / scale } else { v };
            proxy.light.exposure = attenuate(tone.exposure, 100.);
            proxy.light.whites = attenuate(tone.whites, 1.);
            proxy.light.contrast = attenuate(tone.contrast, 1.);
        }
        tone.exposure = proxy.light.exposure;
        tone.whites = proxy.light.whites;
        tone.contrast = proxy.light.contrast;
    }
    Some(tone)
}

/// Commit only the measured light controls. In particular, keep the user's
/// exposure zones and colour settings even when a batch has mixed recipes.
pub fn apply_tone(d: &mut DevelopSettings, tone: AutoTone) {
    d.light.exposure = tone.exposure;
    d.light.contrast = tone.contrast;
    d.light.highlights = tone.highlights;
    d.light.shadows = tone.shadows;
    d.light.whites = tone.whites;
    d.light.blacks = tone.blacks;
}

/// A normal editable luminance range, in precisely the EV scale of masks::evaluate.
pub fn highlights(src: &Rgb32f, info: &SourceInfo, s: &DevelopSettings) -> Option<lightcraft_develop::MaskShape> {
    let sample = highlight_analysis(src, info, s)?;
    Some(sample.shape())
}

/// A bounded grid of pre-local luminance values in the current crop. Only
/// derived coverage, never the image itself, crosses the command interface.
pub struct HighlightAnalysis {
    pub lo: f64,
    pub feather: f64,
    width: usize,
    height: usize,
    levels: Vec<f32>,
}

impl HighlightAnalysis {
    pub fn shape(&self) -> lightcraft_develop::MaskShape {
        lightcraft_develop::MaskShape::LuminanceRange { lo: self.lo, hi: 1., lo_feather: self.feather, hi_feather: 0. }
    }

    /// Mean weighted coverage over valid samples and an area-averaged preview.
    pub fn preview(&self, lo: f64, feather: f64) -> (f64, lightcraft_raster::Image<u8>) {
        let k = (self.width.max(self.height) as f64 / 128.).max(1.);
        let (w, h) = ((self.width as f64 / k).round().max(1.) as usize, (self.height as f64 / k).round().max(1.) as usize);
        let mut cells = vec![(0f32, 0u32); w * h];
        let mut sum = 0.;
        let mut valid = 0usize;
        for (i, &level) in self.levels.iter().enumerate() {
            if !level.is_finite() {
                continue;
            }
            let v = crate::masks::luminance_alpha(level, lo as f32, 1., feather as f32, 0.);
            let x = (i % self.width) * w / self.width;
            let y = (i / self.width) * h / self.height;
            cells[y * w + x].0 += v;
            cells[y * w + x].1 += 1;
            valid += 1;
            sum += v as f64;
        }
        let data = cells.into_iter().map(|(v, n)| (255. * v / n.max(1) as f32).round() as u8).collect();
        (sum / valid.max(1) as f64, lightcraft_raster::Image { width: w, height: h, data })
    }
}

pub fn highlight_analysis(src: &Rgb32f, info: &SourceInfo, s: &DevelopSettings) -> Option<HighlightAnalysis> {
    let mut image = crop(src, info, s);
    let dist = Distribution::measure(&image, info, s)?;
    let ev = s.effective().light.exposure;
    let mid = dist.at(0.5) + ev;
    let bright = dist.at(0.995) + ev;
    if bright < 0.75 || bright - mid < 0.65 || mid >= 3.9 {
        return None;
    }
    let start = (mid + (bright - mid) * 0.65).clamp(0.5, 4.);
    let width = ((start - mid) * 0.6).clamp(0.1, 1.25);
    let valid: Vec<_> = image.data.iter().map(|c| c[0].is_finite()).collect();
    crate::local::white_balance(&mut image, info, &s.effective());
    let levels = image
        .data
        .into_iter()
        .zip(valid)
        .map(|(rgb, valid)| if valid { ((crate::local::log_lum(rgb) + ev as f32 + 8.) / 12.).clamp(0., 1.) } else { f32::NAN })
        .collect();
    Some(HighlightAnalysis { lo: (start + 8.) / 12., feather: width / 12., width: image.width, height: image.height, levels })
}

/// Give each spatial block a vote. Dark, clipped and strongly coloured samples
/// cannot vote. The picker still uses the exact patch supplied by its caller.
pub fn auto_wb_for(src: &Rgb32f, info: &SourceInfo, s: &DevelopSettings) -> Option<(f64, f64)> {
    let img = crop(src, info, s);
    let mut tiles = [([0f64; 3], 0usize); 64];
    for (i, rgb) in img.data.iter().enumerate() {
        let hi = rgb[0].max(rgb[1]).max(rgb[2]);
        let lo = rgb[0].min(rgb[1]).min(rgb[2]);
        if !rgb.iter().all(|v| v.is_finite()) || hi >= 0.99 || lo < 0.012 || lo < 0.45 * hi {
            continue;
        }
        let x = (i % img.width) * 8 / img.width;
        let y = (i / img.width) * 8 / img.height;
        let (sum, n) = &mut tiles[y * 8 + x];
        for (acc, c) in sum.iter_mut().zip(rgb) {
            *acc += f64::from(*c);
        }
        *n += 1;
    }
    let minimum = (img.data.len() / 4096).max(1);
    let mut votes: Vec<_> = tiles.into_iter().filter(|(_, n)| *n >= minimum).map(|(sum, n)| sum.map(|c| (c / n as f64) as f32)).collect();
    if votes.len() < 4 {
        return None;
    }
    let mut neutral = [0.; 3];
    for k in [0, 1, 2] {
        votes.sort_unstable_by(|a, b| (a[k] / a[1]).total_cmp(&(b[k] / b[1])));
        let ratio = |i: usize| votes[i][k] / votes[i][1];
        if ratio(3 * votes.len() / 4) / ratio(votes.len() / 4) > 1.45 {
            return None;
        }
        neutral[k] = ratio(votes.len() / 2) * 0.18;
    }
    Some(auto_wb(&Rgb32f::filled(4, 4, neutral), info))
}

/// Auto B&W mix for `src`.
pub fn auto_bw_mix(src: &Rgb32f, info: &SourceInfo, s: &DevelopSettings) -> [f64; 8] {
    craft_develop::auto::auto_bw_mix(
        &crate::bridge::to_craft_rgb32f(src),
        &crate::bridge::to_craft_wb_source(info),
        &crate::bridge::to_craft_settings(s),
    )
}

/// Auto white balance `(temp, tint)` for `src`.
pub fn auto_wb(src: &Rgb32f, info: &SourceInfo) -> (f64, f64) {
    let craft_src = crate::bridge::to_craft_rgb32f(src);
    let wb_src = crate::bridge::to_craft_wb_source(info);
    let neutral = |rgb: [f64; 3]| {
        let cc = info.camera_color.as_deref()?;
        lightcraft_raw::color::neutral_white(&cc.tags, cc.developed_for, rgb).map(crate::bridge::to_craft_xy)
    };
    let cb: Option<&dyn Fn([f64; 3]) -> Option<craft_color_transform::Xy>> =
        (info.camera_color.is_some() && info.raw && !info.relative_wb).then_some(&neutral);
    craft_develop::auto::auto_wb_with(&craft_src, &wb_src, cb)
}

/// Current white balance `(temp, tint)` for `info` and `s`.
pub fn current_wb(info: &SourceInfo, s: &DevelopSettings) -> (f64, f64) {
    craft_develop::auto::current_wb(&crate::bridge::to_craft_wb_source(info), &crate::bridge::to_craft_settings(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_geom::Rect;

    #[test]
    fn automatic_edits_meter_the_crop_and_preserve_colour_controls() {
        let mut src = Rgb32f::filled(128, 64, [0.06, 0.05, 0.04]);
        for row in src.data.chunks_mut(128) {
            row[64..].fill([0.48, 0.55, 0.63]);
            row[116..].fill([0.95; 3]);
        }
        let info = SourceInfo::default();
        let mut left = DevelopSettings::default();
        left.color.vibrance = -17.;
        left.color.saturation = 13.;
        left.crop.geometry.rect = Rect::new(0., 0., 0.5, 1.);
        let mut right = left.clone();
        right.crop.geometry.rect = Rect::new(0.5, 0., 1., 1.);
        let a = auto_tone(&src, &info, &left);
        let b = auto_tone(&src, &info, &right);
        assert!(a.exposure > b.exposure);
        assert!(a.highlights > b.highlights);
        assert_eq!((a.vibrance, a.saturation), (left.color.vibrance, left.color.saturation));
        assert_ne!(auto_wb_for(&src, &info, &left).unwrap(), auto_wb_for(&src, &info, &right).unwrap());
        assert!(highlights(&src, &info, &left).is_none());
        let shape = highlights(&src, &info, &right).unwrap();
        let mut m = lightcraft_develop::Mask::default();
        m.components.push(lightcraft_develop::MaskComponent { shape, op: lightcraft_develop::MaskOp::Add, invert: false, name: None });
        let img = crop(&src, &info, &right);
        let frame = crate::frame_for(&src, &info, &right, true);
        let alpha = crate::masks::evaluate_one(&m, &frame, img.width, img.height, &img, &img.map(crate::local::log_lum), 0., None);
        assert!(alpha.data[img.width - 4] > alpha.data[4]);
        right.light.exposure = 2.;
        right.light.contrast = 60.;
        let again = auto_tone(&src, &info, &right);
        assert_eq!((again.exposure, again.contrast, again.highlights), (b.exposure, b.contrast, b.highlights));
    }

    #[test]
    fn no_neutral_vote_from_clipped_or_mixed_light() {
        let mut img = Rgb32f::filled(64, 64, [1.; 3]);
        let wb = |i: &Rgb32f| auto_wb_for(i, &SourceInfo::default(), &DevelopSettings::default());
        assert!(wb(&img).is_none());
        img.data[..2048].fill([0.4, 0.3, 0.2]);
        img.data[2048..].fill([0.2, 0.3, 0.4]);
        assert!(wb(&img).is_none());
    }
}
