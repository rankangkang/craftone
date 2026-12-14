//! Pixel tests of the local (mask) adjustment sliders.

use lightcraft_develop::{DevelopSettings, LocalAdjustments, Mask, MaskComponent, MaskOp, MaskShape};
use lightcraft_geom::Point;
use lightcraft_raster::{Rgb32f, Rgba8};

use crate::{RenderRequest, SourceInfo, render};

const W: usize = 240;
const H: usize = 120;

/// A deterministic hash in −1..1.
fn noise(x: usize, y: usize, k: u32) -> f32 {
    let mut v = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ k.wrapping_mul(0xcb1a_b31f);
    v ^= v >> 13;
    v = v.wrapping_mul(0x5bd1_e995);
    v ^= v >> 15;
    (v & 0xffff) as f32 / 32768.0 - 1.0
}

/// Settings with one mask covering the left half (x < 0.45), with `adjust`.
fn left_mask(adjust: LocalAdjustments) -> DevelopSettings {
    let shape = MaskShape::Linear { start: Point::new(0.45, 0.5), end: Point::new(0.46, 0.5) };
    let mut s = DevelopSettings::default();
    s.masks.push(Mask { id: 1, components: vec![MaskComponent { name: None, op: MaskOp::Add, invert: false, shape }], adjust, ..Default::default() });
    s
}

fn shot(src: &Rgb32f, s: &DevelopSettings) -> Rgba8 {
    render(src, &SourceInfo::default(), s, &RenderRequest::fit(W, H)).image
}

/// Standard deviation of `f(pixel)` over columns `x0..x1` (rows 4..H-4).
fn spread(img: &Rgba8, x0: usize, x1: usize, f: impl Fn([u8; 4]) -> f32) -> f32 {
    let v: Vec<f32> = (4..H - 4).flat_map(|y| (x0..x1).map(move |x| (x, y))).map(|(x, y)| f(img.data[y * W + x])).collect();
    let m = v.iter().sum::<f32>() / v.len() as f32;
    (v.iter().map(|a| (a - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt()
}

fn luma(p: [u8; 4]) -> f32 {
    0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32
}

fn chroma(p: [u8; 4]) -> f32 {
    p[0] as f32 - p[2] as f32
}

#[test]
fn local_clarity_changes_only_the_visible_mask() {
    // Two identical midtone edges, well inside and well outside the mask.
    let src = Rgb32f::from_fn(W, H, |x, _| [if x % (W / 2) < W / 4 { 0.10 } else { 0.28 }; 3]);
    let mut s = left_mask(LocalAdjustments::default());
    let neutral = shot(&src, &s);
    let clarity_plane = |s: &DevelopSettings| crate::local::plane_sigmas(s, W as f64, W as f64, crate::Quality::Full, false).clarity;
    assert!(clarity_plane(&s).is_none());

    s.masks[0].adjust.clarity = 100.0;
    assert!(clarity_plane(&s).is_some());
    let visible = shot(&src, &s);
    let peak = |center| (center - 4..=center + 4).map(|x| visible.get(x, H / 2)[1].abs_diff(neutral.get(x, H / 2)[1])).max().unwrap_or(0);
    assert!(peak(W / 4) >= 3, "visible Clarity must move the inside edge by at least 3/255");
    assert!(peak(3 * W / 4) <= 1, "the far outside edge must stay within 1/255");

    s.masks[0].visible = false;
    assert!(clarity_plane(&s).is_none());
    assert!(shot(&src, &s).data == neutral.data, "hidden Clarity must not affect the render");
}

#[test]
fn local_noise_smooths_luminance_noise_inside_the_mask() {
    let src = Rgb32f::from_fn(W, H, |x, y| [0.18 * (1.0 + 0.12 * noise(x, y, 1)); 3]);
    let plain = shot(&src, &DevelopSettings::default());
    let base = spread(&plain, 10, 90, luma);
    let on = shot(&src, &left_mask(LocalAdjustments { noise: 100.0, ..Default::default() }));
    let off = shot(&src, &left_mask(LocalAdjustments { noise: -100.0, ..Default::default() }));
    let (smoothed, boosted) = (spread(&on, 10, 90, luma), spread(&off, 10, 90, luma));
    assert!(smoothed < 0.6 * base, "noise +100: {smoothed} vs {base}");
    assert!(boosted > 1.2 * base, "noise −100: {boosted} vs {base}");
    // outside the mask nothing changes
    assert_eq!(spread(&on, 150, 230, luma), spread(&plain, 150, 230, luma));
    // the mean brightness is kept
    let mean = |img: &Rgba8| (4..H - 4).flat_map(|y| (10..90).map(move |x| luma(img.data[y * W + x]))).sum::<f32>() / (80 * (H - 8)) as f32;
    assert!((mean(&on) - mean(&plain)).abs() < 2.0);
}

#[test]
fn local_moire_removes_colour_speckle_inside_the_mask() {
    let src = Rgb32f::from_fn(W, H, |x, y| {
        let n = 0.25 * noise(x, y, 2);
        [0.18 * (1.0 + n), 0.18, 0.18 * (1.0 - n)]
    });
    let plain = shot(&src, &DevelopSettings::default());
    let base = spread(&plain, 10, 90, chroma);
    let on = shot(&src, &left_mask(LocalAdjustments { moire: 100.0, ..Default::default() }));
    let reduced = spread(&on, 10, 90, chroma);
    assert!(reduced < 0.4 * base, "moiré +100: {reduced} vs {base}");
    assert_eq!(spread(&on, 150, 230, chroma), spread(&plain, 150, 230, chroma));
    // luminance is kept
    assert!((spread(&on, 10, 90, luma) - spread(&plain, 10, 90, luma)).abs() < 1.0);
    // positive Noise also calms colour noise (less than Moiré)
    let n = spread(&shot(&src, &left_mask(LocalAdjustments { noise: 100.0, ..Default::default() })), 10, 90, chroma);
    assert!(n < 0.8 * base && n > reduced, "{n}");
}

#[test]
fn local_defringe_desaturates_purple_edges_only() {
    // dark | bright edge at x = 40 (inside the mask) and x = 200 (outside), each with a purple
    // fringe column; a flat purple patch (no edge) at x 60..80
    let src = Rgb32f::from_fn(W, H, |x, _| {
        let fringe = x == 39 || x == 40 || x == 199 || x == 200;
        if fringe {
            [0.25, 0.04, 0.3]
        } else if (60..80).contains(&x) {
            [0.2, 0.08, 0.22]
        } else if (40..120).contains(&x) || x >= 200 {
            [0.7; 3]
        } else {
            [0.02; 3]
        }
    });
    let s = left_mask(LocalAdjustments { defringe: 100.0, ..Default::default() });
    let (plain, on) = (shot(&src, &DevelopSettings::default()), shot(&src, &s));
    let sat = |p: [u8; 4]| p[0].max(p[2]) as f32 - p[1] as f32;
    let at = |img: &Rgba8, x: usize| img.data[60 * W + x];
    assert!(sat(at(&plain, 40)) > 40.0, "a purple fringe to start with: {:?}", at(&plain, 40));
    assert!(sat(at(&on, 40)) < 0.5 * sat(at(&plain, 40)), "fringe in the mask: {:?} vs {:?}", at(&on, 40), at(&plain, 40));
    assert_eq!(at(&on, 200), at(&plain, 200), "outside the mask");
    let flat = |img: &Rgba8| sat(at(img, 70));
    assert!((flat(&on) - flat(&plain)).abs() <= 2.0, "flat purple kept: {} vs {}", flat(&on), flat(&plain));
}

#[test]
fn mask_curves_and_exposure_zones_keep_coverage_and_use_amount_once() {
    use lightcraft_develop::LocalCurves;
    let src = Rgb32f::from_fn(W, H, |_, _| [0.18; 3]);
    let before = shot(&src, &DevelopSettings::default());
    let curves = LocalCurves { red: vec![[0., 0.], [0.2, 0.28], [1., 1.]], ..Default::default() };
    let mut s = left_mask(LocalAdjustments { curves: Some(curves.into()), ..Default::default() });
    let single = shot(&src, &s);
    assert!(single.data[20][0] > before.data[20][0]);
    let mut second = s.masks[0].clone();
    second.id = 2;
    second.adjust.curves = Some(LocalCurves { luma: vec![[0., 0.], [0.3, 0.43], [1., 1.]], ..Default::default() }.into());
    s.masks.push(second);
    let together = shot(&src, &s);
    assert!(together.data[20][1] > single.data[20][1]);
    s.masks.reverse();
    assert_eq!(shot(&src, &s).data, together.data);
    s.masks[0].visible = false;
    assert_eq!(shot(&src, &s).data, single.data);
    s.masks[1].adjust.amount = 0.;
    assert_eq!(shot(&src, &s).data, before.data);
    s.masks[1].adjust = LocalAdjustments { zone_midtones: 0.5, amount: 200., ..Default::default() };
    let local = shot(&src, &s);
    assert!(local.data[20][1] > before.data[20][1]);
    let mut global = DevelopSettings::default();
    global.light.zone_midtones = 1.;
    let all = shot(&src, &global);
    assert_eq!(local.data[20], all.data[20]);
    for y in 0..H {
        let right = y * W + W / 2..(y + 1) * W;
        assert_eq!(local.data[right.clone()], before.data[right.clone()]);
        assert_eq!(together.data[right.clone()], before.data[right]);
    }
}

#[test]
fn local_noise_channels_are_independent_and_preserve_edges_and_unselected_pixels() {
    let src = Rgb32f::from_fn(W, H, |x, y| {
        let v = 0.18 * (1. + 0.1 * noise(x, y, 3));
        let c = 0.018 * noise(x, y, 4);
        if (75..100).contains(&x) { [1.2; 3] } else { [v + c, v - c * 0.3, v - c] }
    });
    let run = |nr_luminance, nr_color, amount| shot(&src, &left_mask(LocalAdjustments { nr_luminance, nr_color, amount, ..Default::default() }));
    let base = run(0., 0., 100.);
    let light = run(100., 0., 100.);
    let color = run(0., 100., 100.);
    assert!(spread(&light, 5, 70, luma) < spread(&color, 5, 70, luma) * 0.7);
    assert!(spread(&color, 5, 70, chroma) < spread(&light, 5, 70, chroma) * 0.7);
    assert!(spread(&color, 5, 70, luma) > spread(&base, 5, 70, luma) * 0.85);
    assert!(spread(&light, 5, 70, chroma) > spread(&base, 5, 70, chroma) * 0.85);
    let both = run(45., 30., 200.);
    assert_eq!(both.data, run(90., 60., 100.).data);
    assert_eq!(base.data, run(100., 100., 0.).data);
    for y in 0..H {
        assert_eq!(both.get(75, y), base.get(75, y));
        assert_eq!(both.data[y * W + 120..(y + 1) * W], base.data[y * W + 120..(y + 1) * W]);
    }
}

#[test]
fn local_sharpen_radius_and_masking_separate_edges_from_noise() {
    let src = Rgb32f::from_fn(W, H, |x, y| {
        let step = if x % (W / 2) < 60 { 0.12 } else { 0.28 };
        [step * (1. + 0.014 * noise(x, y, 8)); 3]
    });
    let run = |sharpness, sharpen_radius, sharpen_masking| {
        shot(&src, &left_mask(LocalAdjustments { sharpness, sharpen_radius, sharpen_masking, ..Default::default() }))
    };
    let base = run(0., 0., 0.);
    assert_eq!(base.data, run(0., 2.5, 60.).data);
    let narrow = run(75., 0.5, 0.);
    let wide = run(75., 2.5, 0.);
    let edges = run(75., 2.5, 75.);
    let edge = |img: &Rgba8, x| luma(img.get(x, H / 2)) - luma(base.get(x, H / 2));
    assert!(edge(&wide, 62) > edge(&narrow, 62));
    assert!(edge(&edges, 60) > 0.);
    assert!(spread(&edges, 8, 48, luma) < spread(&wide, 8, 48, luma));
    for y in 0..H {
        assert_eq!(edges.data[y * W + 120..(y + 1) * W], base.data[y * W + 120..(y + 1) * W]);
    }
}
