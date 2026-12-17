//! Native pixel inputs for targeted adjustments. Positions are in the corrected, oriented
//! image before the crop, as for Frame::norm_to_out. Never snap a miss to the nearest pixel.
use crate::{PixelWindow, RenderRequest, SourceInfo, finish, lens_blur, local, local_tone, optics};
use lightcraft_color::perceptual::{lab_to_lch, oklab_from_2020};
use lightcraft_develop::DevelopSettings;
use lightcraft_geom::Point;
use lightcraft_raster::Rgb32f;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    Mixer,
    Bw,
    Parametric,
    Master,
    Channel,
    Defringe,
}

#[derive(Clone, Copy, Debug)]
pub enum Sample {
    Bands([f32; 8]),
    Curve([f32; 3]),
    Fringe { purple: bool, low: f64, high: f64, amount: f64 },
}

fn inside(p: Point) -> bool {
    (0.0..=1.0).contains(&p.x) && (0.0..=1.0).contains(&p.y)
}

pub fn sample(src: &Rgb32f, info: &SourceInfo, edit: &DevelopSettings, pos: Point, stage: Stage) -> Result<Sample, &'static str> {
    const MISS: &str = "Choose a point inside the visible photo";
    let effective = edit.effective();
    let s = effective.sdr_rendition();
    let profiled = crate::profiles::effective(&s);
    let resolved = crate::upright::resolve(src, info, &profiled);
    let frame = crate::frame_for(src, info, &resolved, true);
    let (nw, nh) = frame.native_size();
    let mut req = RenderRequest::exact((nw.round() as usize).max(1), (nh.round() as usize).max(1));
    let (w, h) = req.size(&frame);
    let q = frame.norm_to_out(w, h).apply(pos);
    let photo = frame.for_mask(true);
    if !inside(pos) || !inside(photo.norm_to_mask(pos)) || !inside(Point::new(q.x / w as f64, q.y / h as f64)) {
        return Err(MISS);
    }
    let (cx, cy) = ((q.x.floor() as usize).min(w - 1), (q.y.floor() as usize).min(h - 1));
    let to_norm = frame.out_to_norm(w, h);
    let out = frame.out_to_oriented(w, h);
    let valid = |x: usize, y: usize| {
        let n = to_norm.apply(Point::new(x as f64 + 0.5, y as f64 + 0.5));
        frame.warp.as_ref().map_or_else(|| inside(n), |warp| warp.covers(&out, x, y))
    };
    if !valid(cx, cy) {
        return Err(MISS);
    }
    // Spatial operators need context even though the colour measurement is a single pixel.
    let scale = frame.px_per_long(w) / optics::DEFRINGE_REF_LONG;
    let radius =
        if stage == Stage::Defringe { (7.0 * scale).round().clamp(1.0, 64.0) as usize } else { (96.0 * scale).round().clamp(32.0, 384.0) as usize };
    let (x, y) = (cx.saturating_sub(radius), cy.saturating_sub(radius));
    req.window = Some(PixelWindow { x, y, w: (cx + radius + 1).min(w) - x, h: (cy + radius + 1).min(h) - y });
    let plan = crate::plan(src, info, &s, &req);
    let at = plan.keep.map_or((cx - x, cy - y), |k| (cx - x + k.x, cy - y + k.y));
    let mut img = plan.frame.sample(src, plan.w, plan.h);
    let settings = &plan.settings;
    if stage == Stage::Defringe {
        local_tone::apply(&mut img, info, &plan);
        local::white_balance(&mut img, info, settings);
        return fringe(&img, at, radius, scale, |i, j| {
            let u = cx as isize + i as isize - at.0 as isize;
            let v = cy as isize + j as isize - at.1 as isize;
            u >= 0 && v >= 0 && u < w as isize && v < h as isize && valid(u as usize, v as usize)
        });
    }
    crate::lin_cpu(&mut img, info, &plan, crate::black_noise(src, info, &plan));
    let noise = crate::colour_noise(src, info, &plan);
    local::denoise(&mut img, settings, plan.detail_scale, noise.as_ref());
    if plan.signed_nr {
        local::clamp_after_nr(&mut img);
    }
    lens_blur::apply_with(&mut img, settings, &plan.frame, plan.px_per_long, plan.mattes.as_deref(), plan.lens_subject.as_deref());
    let mut prep = local::prepare(Arc::new(img), &plan, req.quality, &mut local::Planes::default());
    if let Some(a) = plan.fixed_air {
        prep.air = a;
    }
    let rgb = finish::sample_input(&prep, &plan, info, at, stage).filter(|c| c.iter().all(|v| v.is_finite())).ok_or(MISS)?;
    if matches!(stage, Stage::Mixer | Stage::Bw) {
        let [_, c, h] = lab_to_lch(oklab_from_2020(rgb));
        if c < 0.002 || !h.is_finite() {
            return Err("Choose a more colourful part of the photo");
        }
        // V18's measured mixer stage has bands of its own shape; the B&W mix keeps the earlier bands.
        let weights = if stage == Stage::Mixer && settings.process.process() >= lightcraft_develop::Process::V18 {
            crate::mixer_stage::band_weights(h)
        } else {
            crate::colorops::band_weights(h)
        };
        Ok(Sample::Bands(weights))
    } else {
        Ok(Sample::Curve(rgb))
    }
}

// Search along four possible edge normals. A fringe must lose chroma on BOTH sides of
// the click while the underlying lightness changes sharply. A coloured surface ending
// at a white sky has only one low-chroma side.
fn fringe(img: &Rgb32f, (x, y): (usize, usize), radius: usize, scale: f64, valid: impl Fn(usize, usize) -> bool) -> Result<Sample, &'static str> {
    const MISS: &str = "Click a narrow purple or green fringe on a high-contrast edge";
    let read = |x: usize, y: usize| {
        if x >= img.width || y >= img.height || !valid(x, y) {
            return None;
        }
        let rgb = img.data[y * img.width + x];
        Some(lab_to_lch(oklab_from_2020(rgb.map(|v| v.max(0.0)))))
    };
    let [_, c, h] = read(x, y).ok_or(MISS)?;
    if c < 0.025 || !c.is_finite() {
        return Err(MISS);
    }
    let hue = h.to_degrees().rem_euclid(360.0);
    let (purple, (lo, hi)) = [(true, optics::PURPLE_HUES), (false, optics::GREEN_HUES)]
        .into_iter()
        .find(|(_, (a, b))| (*a..=*b).contains(&hue))
        .ok_or("Only purple and green fringes can be sampled")?;
    for r in 1..=radius {
        let r = r as isize;
        for (dx, dy) in [(r, 0), (0, r), (r, r), (r, -r)] {
            let side = |u, v| read(x.wrapping_add_signed(u), y.wrapping_add_signed(v));
            let (Some([l1, c1, _]), Some([l2, c2, _])) = (side(dx, dy), side(-dx, -dy)) else { continue };
            if (l1 - l2).abs() < 0.14 || c1.max(c2) > c * 0.65 {
                continue;
            }
            let centre = f64::from((hue - lo) / (hi - lo)) * 100.0;
            // Invert the filter's radius and strength. A one-pixel fringe needs no extra width.
            let width = if r == 1 { 0.0 } else { ((r as f64 / scale - 1.0) / 0.3).ceil() };
            let strength = (8.0 * f64::from((c - c1.max(c2)) / c)).round();
            return Ok(Sample::Fringe {
                purple,
                low: (centre - 10.0).round().max(0.0),
                high: (centre + 10.0).round().min(100.0),
                amount: strength.max(width).clamp(1.0, 20.0),
            });
        }
    }
    Err(MISS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_geom::Rect;

    #[test]
    fn mixer_keeps_a_single_pixel_stripe_after_straightening_crop_and_flip() {
        let src = Rgb32f::from_fn(2049, 257, |x, _| if x == 1024 { [0.55, 0.01, 0.01] } else { [0.01, 0.35, 0.05] });
        let mut d = DevelopSettings::default();
        let bands = |d: &DevelopSettings, p| {
            let Sample::Bands(w) = sample(&src, &SourceInfo::default(), d, p, Stage::Mixer).unwrap() else { panic!() };
            w
        };
        let centre = Point::new(0.5, 0.5);
        let stripe = bands(&d, centre);
        let adjacent = bands(&d, Point::new(0.501, 0.5));
        assert!(stripe[0] > adjacent[0] && stripe[3] < adjacent[3]);
        d.crop.geometry.rect = Rect { x0: 500.0 / 2049.0, y0: 30.0 / 257.0, x1: 1549.0 / 2049.0, y1: 227.0 / 257.0 };
        d.crop.geometry.angle = 2.0;
        d.crop.flip_h = true;
        d.mixer.red.hue = 80.0;
        d.grain.amount = 85.0;
        let picked = bands(&d, centre);
        assert!(picked[0] > picked[3] && picked[0] > adjacent[0]);
        assert!(sample(&src, &SourceInfo::default(), &d, Point::new(0.05, 0.5), Stage::Mixer).is_err());
    }

    #[test]
    fn curve_picker_uses_the_prefix_of_the_curve_stack_and_ignores_grain() {
        let src = Rgb32f::from_fn(91, 81, |_, _| [0.18, 0.15, 0.12]);
        let pick = |d: &DevelopSettings, stage| {
            let Sample::Curve(e) = sample(&src, &SourceInfo::default(), d, Point::new(0.3, 0.6), stage).unwrap() else { panic!() };
            e[0]
        };
        let mut d = DevelopSettings::default();
        let before = pick(&d, Stage::Parametric);
        d.grain.amount = 100.0;
        d.curve.lights = 65.0;
        d.curve.darks = 55.0;
        d.curve.master = vec![Point::new(0., 0.), Point::new(0.5, 0.75), Point::new(1., 1.)];
        assert_eq!(pick(&d, Stage::Parametric), before);
        let master = pick(&d, Stage::Master);
        let channel = pick(&d, Stage::Channel);
        assert!(before < master && master < channel, "{before} {master} {channel}");
        d.curve.red = vec![Point::new(0., 0.), Point::new(1., 0.25)];
        assert_eq!(pick(&d, Stage::Channel), channel);
    }

    #[test]
    fn blank_perspective_corners_are_not_curve_inputs() {
        let src = Rgb32f::from_fn(161, 121, |_, _| [0.22; 3]);
        let mut d = DevelopSettings::default();
        d.geometry.constrain_crop = false;
        d.geometry.vertical = 65.;
        let info = SourceInfo::default();
        let frame = crate::frame_for(&src, &info, &d, true);
        let to = frame.out_to_oriented(src.width, src.height);
        let warp = frame.warp.as_ref().unwrap();
        let (x, y) = [(1, 1), (159, 119), (1, 119), (159, 1)].into_iter().find(|&(x, y)| !warp.covers(&to, x, y)).unwrap();
        let pos = Point::new((x as f64 + 0.5) / 161.0, (y as f64 + 0.5) / 121.0);
        assert!(sample(&src, &info, &d, pos, Stage::Parametric).is_err());
        assert!(sample(&src, &info, &d, Point::new(0.5, 0.5), Stage::Parametric).is_ok());
    }
}
