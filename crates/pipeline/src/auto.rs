//! Crop-aware image analysis for editable tone, white balance and luminance masks.

use lightcraft_develop::DevelopSettings;
use lightcraft_raster::Rgb32f;

use crate::SourceInfo;

pub use craft_develop::auto::AutoTone;

/// Auto samples the source before WB, just as a small render does. Matrix products
/// clamp negative channels, so transforming first changes the average in a box.
fn proxy(src: &Rgb32f) -> Rgb32f {
    use lightcraft_raster::resample::{Filter, fit};

    // fit clamps each axis to at least one, inventing a black pixel for an empty source.
    if src.data.is_empty() {
        return src.clone();
    }
    let img = fit(src, 512, 512, Filter::Box);
    if img.data.iter().flatten().all(|v| v.is_finite()) {
        return img;
    }
    // Damaged input only: resample validity with RGB so a bad channel removes
    // exactly one source pixel, not the entire box or just that channel.
    let weighted = src.map(|[r, g, b]| if r.is_finite() && g.is_finite() && b.is_finite() { [r, g, b, 1.0] } else { [0.0; 4] });
    fit(&weighted, 512, 512, Filter::Box).map(|[r, g, b, weight]| if weight > 1e-6 { [r / weight, g / weight, b / weight] } else { [f32::NAN; 3] })
}

/// The shared B&W estimator counts every cell toward mean lightness. Give empty
/// cells that same mean and zero chroma so they contribute to no hue band.
fn exclude_empty_cells(img: &mut Rgb32f) {
    let valid = |p: &[f32; 3]| p.iter().all(|v| v.is_finite());
    let count = img.data.iter().filter(|p| valid(p)).count();
    if count == img.len() {
        return;
    }
    let lab = craft_color_transform::oklab::OkLab::for_space(&craft_color_transform::REC2020);
    let sum: f64 = img.data.iter().filter(|p| valid(p)).map(|p| f64::from(lab.from_rgb(*p)[0])).sum();
    let neutral = lab.to_rgb([(sum / count.max(1) as f64) as f32, 0.0, 0.0]);
    for p in &mut img.data {
        if !valid(p) {
            *p = neutral;
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Measurement {
    Tone,
    Bw,
}

/// The shared estimator has no camera-space WB callback or Channel Mixer.
/// Supply the render's scene colours, then ask it to measure them unchanged.
/// Tone estimates exposure from scratch. B&W uses the current exposure once.
fn measure<T>(
    src: &Rgb32f,
    info: &SourceInfo,
    s: &DevelopSettings,
    kind: Measurement,
    run: fn(&craft_develop::raster::Rgb32f, &craft_develop::local::WbSource, &craft_develop_model::DevelopSettings) -> T,
) -> T {
    let s = s.effective();
    let mut settings = crate::bridge::to_craft_settings(&s);
    let source = crate::bridge::to_craft_wb_source(info);
    let matrix = crate::colorops::scene_colour_matrix(&s);
    let wb = crate::local::wb_matrix_for(info, &s);
    if matrix.is_none() && wb.is_none() {
        return run(&crate::bridge::to_craft_rgb32f(src), &source, &settings);
    }

    let gain = if kind == Measurement::Bw { 2f32.powf(s.light.exposure as f32) } else { 1.0 };
    let mut img = proxy(src);
    img.map_in_place(|p| {
        if !p.iter().all(|v| v.is_finite()) {
            return p;
        }
        let balanced = match &wb {
            Some(m) => crate::colorops::calibrate(p, Some(m), 0.0),
            None => p.map(|v| v.max(0.0)),
        };
        crate::colorops::calibrate(balanced.map(|v| v * gain), matrix.as_ref(), 0.0)
    });
    if kind == Measurement::Bw {
        exclude_empty_cells(&mut img);
    }
    settings.wb.mode = craft_develop_model::WbMode::AsShot;
    settings.light.exposure = 0.0;
    run(&crate::bridge::take_craft_rgb32f(&mut img), &source, &settings)
}

/// Log-average luminance after white balance and the scene colour matrix, in EV relative to middle grey.
pub fn scene_log_mean(src: &Rgb32f, info: &SourceInfo, s: &DevelopSettings) -> Option<f64> {
    measure(src, info, s, Measurement::Tone, craft_develop::auto::scene_log_mean)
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
    if s.crop.geometry != Default::default() {
        return estimate_tone(src, info, s).unwrap_or_else(|| current_tone(s));
    }
    measure(src, info, s, Measurement::Tone, craft_develop::auto::auto_tone)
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
    if s.crop.geometry == Default::default() {
        return Some(measure(src, info, s, Measurement::Tone, craft_develop::auto::auto_tone));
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
    measure(src, info, s, Measurement::Bw, craft_develop::auto::auto_bw_mix)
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
mod workspace_tests {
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

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_develop::{MixRow, WbMode};

    fn raw() -> SourceInfo {
        SourceInfo { raw: true, as_shot_temp: 5200.0, ..Default::default() }
    }

    #[test]
    fn empty_input_stays_empty_with_scene_transforms() {
        let info = raw();
        let plain = DevelopSettings::default();
        let mut s = plain.clone();
        s.channel_mixer.green = MixRow { red: 100.0, ..Default::default() };
        for (w, h) in [(0, 0), (0, 5), (5, 0)] {
            let src = Rgb32f::new(w, h);
            assert_eq!(scene_log_mean(&src, &info, &s), None);
            assert_eq!(auto_tone(&src, &info, &s).exposure, 0.0);
            assert_eq!(auto_bw_mix(&src, &info, &s), auto_bw_mix(&src, &info, &plain));
        }
    }

    #[test]
    fn auto_tone_measures_the_mixed_scene() {
        let info = raw();
        let src = Rgb32f::from_fn(32, 16, |_, _| [0.4, 0.01, 0.02]);
        let mixed = Rgb32f::from_fn(32, 16, |_, _| [0.4, 0.4, 0.02]);
        let plain = DevelopSettings::default();
        let mut s = plain.clone();
        s.channel_mixer.green = MixRow { red: 100.0, ..Default::default() };
        s.light.exposure = 2.0;
        let expected = auto_tone(&mixed, &info, &plain);
        assert!(expected.exposure < auto_tone(&src, &info, &plain).exposure);
        assert_eq!(auto_tone(&src, &info, &s), expected);
        assert_eq!(scene_log_mean(&src, &info, &s), scene_log_mean(&mixed, &info, &plain));
        s.set_section_enabled("channelMixer", false);
        assert_eq!(auto_tone(&src, &info, &s), auto_tone(&src, &info, &plain));
    }

    #[test]
    fn auto_bw_bins_the_swapped_hues() {
        let info = raw();
        let src = Rgb32f::from_fn(32, 16, |x, _| if x < 16 { [0.8, 0.02, 0.01] } else { [0.01, 0.01, 0.04] });
        let swapped = Rgb32f::from_fn(32, 16, |x, y| {
            let [r, g, b] = src.data[y * 32 + x];
            [b, g, r]
        });
        let plain = DevelopSettings::default();
        let mut s = plain.clone();
        std::mem::swap(&mut s.channel_mixer.red, &mut s.channel_mixer.blue);
        let expected = auto_bw_mix(&swapped, &info, &plain);
        assert_ne!(expected, auto_bw_mix(&src, &info, &plain));
        assert_eq!(auto_bw_mix(&src, &info, &s), expected);
    }

    #[test]
    fn auto_applies_primaries_after_white_balance_once() {
        let info = raw();
        let src = Rgb32f::from_fn(32, 16, |x, _| if x < 16 { [0.7, 0.1, 0.02] } else { [0.02, 0.05, 0.3] });
        let mut s = DevelopSettings::default();
        s.wb.mode = WbMode::Custom;
        s.wb.temp = 7300.0;
        s.calibration.red_hue = 80.0;
        let mut reference = src.clone();
        crate::local::white_balance(&mut reference, &info, &s);
        let m = crate::colorops::calibration_matrix(&s.calibration).unwrap();
        for p in &mut reference.data {
            *p = crate::colorops::calibrate(*p, Some(&m), 0.0);
        }
        let plain = DevelopSettings::default();
        assert_eq!(scene_log_mean(&src, &info, &s), scene_log_mean(&reference, &info, &plain));
        assert_eq!(auto_bw_mix(&src, &info, &s), auto_bw_mix(&reference, &info, &plain));
    }

    #[test]
    fn mixed_scene_excludes_invalid_pixels_before_downsampling() {
        let info = raw();
        let mut s = DevelopSettings::default();
        s.channel_mixer.green.red = -100.0;
        let clean = Rgb32f::from_fn(1024, 4, |_, _| [0.4, 0.1, 0.02]);
        let mut damaged = clean.clone();
        for p in damaged.data.iter_mut().step_by(2) {
            p[0] = f32::NAN;
        }
        assert_eq!(scene_log_mean(&damaged, &info, &s), scene_log_mean(&clean, &info, &s));
        damaged.data.fill([f32::NAN; 3]);
        assert_eq!(scene_log_mean(&damaged, &info, &s), None);
    }

    #[test]
    fn auto_uses_camera_white_balance_without_a_colour_mix() {
        let info = SourceInfo { camera_color: Some(crate::tests::camera_color(5200.0, 0.0)), ..raw() };
        let src = Rgb32f::from_fn(32, 16, |x, _| if x < 16 { [0.45, 0.12, 0.02] } else { [0.08, 0.13, 0.37] });
        let mut s = DevelopSettings::default();
        s.wb.mode = WbMode::Custom;
        s.wb.temp = 3200.0;
        let mut reference = src.clone();
        crate::local::white_balance(&mut reference, &info, &s);
        let plain = DevelopSettings::default();
        assert_eq!(scene_log_mean(&src, &info, &s), scene_log_mean(&reference, &info, &plain));
        assert_eq!(auto_tone(&src, &info, &s), auto_tone(&reference, &info, &plain));
        assert_eq!(auto_bw_mix(&src, &info, &s), auto_bw_mix(&reference, &info, &plain));
    }

    #[test]
    fn bw_applies_enabled_exposure_once_before_the_composed_matrix() {
        let info = raw();
        let src = Rgb32f::from_fn(32, 16, |x, _| if x < 16 { [0.15, 0.05, 0.02] } else { [0.02, 0.04, 0.14] });
        let mut s = DevelopSettings::default();
        s.wb.mode = WbMode::Custom;
        s.wb.temp = 7100.0;
        s.light.exposure = 1.5;
        s.calibration.red_hue = 60.0;
        std::mem::swap(&mut s.channel_mixer.red, &mut s.channel_mixer.blue);
        for enabled in [true, false] {
            s.set_section_enabled("light", enabled);
            s.set_section_enabled("color", enabled);
            let effective = s.effective();
            let mut reference = src.clone();
            crate::local::white_balance(&mut reference, &info, &effective);
            let gain = 2f32.powf(effective.light.exposure as f32);
            let m = crate::colorops::scene_colour_matrix(&effective);
            for p in &mut reference.data {
                *p = crate::colorops::calibrate(p.map(|v| v * gain), m.as_ref(), 0.0);
            }
            assert_eq!(auto_bw_mix(&src, &info, &s), auto_bw_mix(&reference, &info, &DevelopSettings::default()));
        }
    }

    #[test]
    fn auto_samples_before_clamping_mixed_channels() {
        let mut s = DevelopSettings::default();
        s.channel_mixer.green.red = -100.0;
        let src = Rgb32f::from_fn(1024, 4, |x, _| if x % 2 == 0 { [0.5, 0.1, 0.0] } else { [0.0, 0.4, 0.0] });
        let reference = Rgb32f::filled(512, 2, [0.25, 0.0, 0.0]);
        assert_eq!(scene_log_mean(&src, &raw(), &s), scene_log_mean(&reference, &raw(), &DevelopSettings::default()));
    }

    #[test]
    fn bw_excludes_invalid_samples_and_empty_cells() {
        let mut s = DevelopSettings::default();
        std::mem::swap(&mut s.channel_mixer.red, &mut s.channel_mixer.blue);
        let clean = Rgb32f::from_fn(400, 2, |x, _| if x < 200 { [0.15, 0.05, 0.02] } else { [0.02, 0.04, 0.14] });
        let damaged = Rgb32f::from_fn(1024, 4, |x, _| if x >= 800 || x % 2 == 1 { [f32::NAN, 0.4, f32::INFINITY] } else { clean.data[x / 2] });
        let expected = auto_bw_mix(&clean, &raw(), &s);
        assert_ne!(expected, [0.0; 8]);
        assert_eq!(auto_bw_mix(&damaged, &raw(), &s), expected);
        assert_eq!(auto_bw_mix(&Rgb32f::filled(5, 5, [f32::NAN; 3]), &raw(), &s), [0.0; 8]);
    }

    #[test]
    fn neutral_and_disabled_matrices_keep_the_shared_results_bit_for_bit() {
        let src = Rgb32f::from_fn(803, 31, |x, y| [x as f32 / 800.0, 0.01 * y as f32, 0.17]);
        let info = raw();
        let img = crate::bridge::to_craft_rgb32f(&src);
        let source = crate::bridge::to_craft_wb_source(&info);
        let mut s = DevelopSettings::default();
        s.light.exposure = 0.75;
        let settings = crate::bridge::to_craft_settings(&s);
        let expected_mean = craft_develop::auto::scene_log_mean(&img, &source, &settings);
        let expected_tone = craft_develop::auto::auto_tone(&img, &source, &settings);
        let expected_bw = craft_develop::auto::auto_bw_mix(&img, &source, &settings);
        let check = |s: &DevelopSettings| {
            assert_eq!(scene_log_mean(&src, &info, s).map(f64::to_bits), expected_mean.map(f64::to_bits));
            assert_eq!(serde_json::to_vec(&auto_tone(&src, &info, s)).unwrap(), serde_json::to_vec(&expected_tone).unwrap());
            assert_eq!(auto_bw_mix(&src, &info, s).map(f64::to_bits), expected_bw.map(f64::to_bits));
        };
        check(&s);
        s.channel_mixer.green.red = 50.0;
        s.calibration.green_hue = 40.0;
        s.set_section_enabled("channelMixer", false);
        s.set_section_enabled("calibration", false);
        check(&s);
    }
}
