//! Pixel tests of the workspace local-adjustment extensions.

use lightcraft_develop::{DevelopSettings, LocalAdjustments, Mask, MaskComponent, MaskOp, MaskShape};
use lightcraft_geom::Point;
use lightcraft_raster::{Rgb32f, Rgba8};

use crate::{RenderRequest, SourceInfo, render};

const W: usize = 240;
const H: usize = 120;

fn noise(x: usize, y: usize, k: u32) -> f32 {
    let mut v = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ k.wrapping_mul(0xcb1a_b31f);
    v ^= v >> 13;
    v = v.wrapping_mul(0x5bd1_e995);
    v ^= v >> 15;
    (v & 0xffff) as f32 / 32768.0 - 1.0
}

fn left_mask(adjust: LocalAdjustments) -> DevelopSettings {
    let shape = MaskShape::Linear { start: Point::new(0.45, 0.5), end: Point::new(0.46, 0.5) };
    let mut s = DevelopSettings::default();
    s.masks.push(Mask { id: 1, components: vec![MaskComponent { name: None, op: MaskOp::Add, invert: false, shape }], adjust, ..Default::default() });
    s
}

fn shot(src: &Rgb32f, s: &DevelopSettings) -> Rgba8 {
    render(src, &SourceInfo::default(), s, &RenderRequest::fit(W, H)).image
}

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
