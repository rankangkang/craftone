use super::options::{ExportFormat, MetadataPolicy, SharpenAmount, SharpenFor};
use super::watermark::{Watermark, draw_watermark, draw_watermark_alpha, draw_watermark_deep, draw_watermark_deep_alpha};
use super::{
    ChromaSubsampling, DateTime, DeepImage, DeepSamples, EncodeImage, EncodeMeta, ExportOptions, Gps, Metadata, NamedSpace, OutputDepth, OutputSpace,
    PngCompression, Rgba8, Samples, encode, icc,
};
use std::borrow::Cow;

/// Premultiplied colour at or below this alpha is treated as fully transparent when unpremultiplying.
pub(super) const ALPHA_EPSILON: f32 = 1e-4;

pub(super) fn clamp_alpha(a: f32) -> f32 {
    if a.is_finite() { a.clamp(0.0, 1.0) } else { 0.0 }
}

/// Output sharpening of an 8-bit image: an unsharp mask on its luma ([`unsharp`]).
pub fn output_sharpen(img: &mut Rgba8, target: SharpenFor, amount: SharpenAmount) {
    if !sharpens(img.width, img.height, target) {
        return;
    }
    let src: Vec<[f32; 3]> = img.data.iter().map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).collect();
    if let Some(out) = unsharp(img.width, img.height, &src, target, amount) {
        for (p, v) in img.data.iter_mut().zip(out) {
            for c in 0..3 {
                p[c] = v[c].round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// [`output_sharpen`] on a high-bit-depth image (float images are sharpened in linear light).
pub fn output_sharpen_deep(img: &mut DeepImage, target: SharpenFor, amount: SharpenAmount) {
    let (w, h) = (img.width, img.height);
    if !sharpens(w, h, target) {
        return;
    }
    match &mut img.samples {
        DeepSamples::U16(v) => {
            let src: Vec<[f32; 3]> = v.as_chunks::<3>().0.iter().map(|c| [c[0] as f32, c[1] as f32, c[2] as f32]).collect();
            if let Some(out) = unsharp(w, h, &src, target, amount) {
                for (d, s) in v.iter_mut().zip(out.as_flattened()) {
                    *d = s.round().clamp(0.0, 65535.0) as u16;
                }
            }
        }
        DeepSamples::F32(v) => {
            // A NaN or infinite sample would poison its neighbours' blur and local range; treat it as black.
            let src: Vec<[f32; 3]> = v.as_chunks::<3>().0.iter().map(|c| [c[0], c[1], c[2]].map(|x| if x.is_finite() { x } else { 0.0 })).collect();
            if let Some(out) = unsharp(w, h, &src, target, amount) {
                for (d, s) in v.iter_mut().zip(out.as_flattened()) {
                    *d = s.max(0.0);
                }
            }
        }
    }
}

/// Whether output sharpening for `target` changes a `w × h` image ([`unsharp`] returns `None` otherwise).
fn sharpens(w: usize, h: usize, target: SharpenFor) -> bool {
    target != SharpenFor::None && w >= 3 && h >= 3
}

/// How far a sharpened pixel may pass the darkest and lightest of its 3×3 neighbours, as a share
/// of their difference: enough for crisp edges, too little for the light and dark rims (halos)
/// a plain unsharp mask draws along strong edges.
const SHARPEN_OVERSHOOT: f32 = 0.1;

/// The sharpened values of `src` (`w × h`), or `None` when nothing is to be done: an unsharp mask
/// at the output's own pixel scale (a Gaussian of radius `sigma` output pixels), on luma only (no
/// colour fringes), with its overshoot past the local range limited ([`SHARPEN_OVERSHOOT`]). Print
/// media blur more than a screen and get a wider, stronger mask. The values may be on any scale.
fn unsharp(w: usize, h: usize, src: &[[f32; 3]], target: SharpenFor, amount: SharpenAmount) -> Option<Vec<[f32; 3]>> {
    let (sigma, k) = sharpen_kernel(target, amount)?;
    if w < 3 || h < 3 {
        return None;
    }
    let luma: Vec<f32> = src.iter().map(|p| 0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2]).collect();
    let (r, taps) = gaussian_kernel(sigma);
    let gauss = |acc: f32, d: isize, v: f32| acc + v * taps[(d + r) as usize];
    let blur = separable(&separable(&luma, w, h, r, true, 0.0, gauss), w, h, r, false, 0.0, gauss);
    let lo = |acc: f32, _: isize, v: f32| acc.min(v);
    let hi = |acc: f32, _: isize, v: f32| acc.max(v);
    let lo = separable(&separable(&luma, w, h, 1, true, f32::INFINITY, lo), w, h, 1, false, f32::INFINITY, lo);
    let hi = separable(&separable(&luma, w, h, 1, true, f32::NEG_INFINITY, hi), w, h, 1, false, f32::NEG_INFINITY, hi);
    Some(
        src.iter()
            .enumerate()
            .map(|(i, p)| {
                let (y, margin) = (luma[i], (hi[i] - lo[i]) * SHARPEN_OVERSHOOT);
                // max/min rather than clamp: never panics, even on bounds a non-finite input left inverted or NaN.
                let sharp = (y + (y - blur[i]) * k).max(lo[i] - margin).min(hi[i] + margin);
                p.map(|v| v + sharp - y)
            })
            .collect(),
    )
}

fn sharpen_kernel(target: SharpenFor, amount: SharpenAmount) -> Option<(f32, f32)> {
    let (sigma, base) = match target {
        SharpenFor::None => return None,
        SharpenFor::Screen => (0.7f32, 0.65f32),
        SharpenFor::Glossy => (0.8, 0.85),
        SharpenFor::Matte => (1.0, 1.05),
    };
    let k = base
        * match amount {
            SharpenAmount::Low => 0.5,
            SharpenAmount::Standard => 1.0,
            SharpenAmount::High => 1.6,
        };
    Some((sigma, k))
}

fn gaussian_kernel(sigma: f32) -> (isize, Vec<f32>) {
    let r = (3.0 * sigma).ceil() as isize;
    let taps: Vec<f32> = (-r..=r).map(|d| (-((d * d) as f32) / (2.0 * sigma * sigma)).exp()).collect();
    let norm: f32 = taps.iter().sum();
    let taps: Vec<f32> = taps.iter().map(|t| t / norm).collect();
    (r, taps)
}

/// [`unsharp`] with alpha-weighted neighbour blur and ranges, so transparent pixels do not bleed
/// into visible colour while output alpha stays unchanged.
fn unsharp_alpha(w: usize, h: usize, src: &[[f32; 3]], alpha: &[f32], target: SharpenFor, amount: SharpenAmount) -> Option<Vec<[f32; 3]>> {
    let (sigma, k) = sharpen_kernel(target, amount)?;
    let n = w.checked_mul(h)?;
    if w < 3 || h < 3 || src.len() < n || alpha.len() < n {
        return None;
    }
    let luma: Vec<f32> = src.iter().take(n).map(|p| 0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2]).collect();
    let weights: Vec<f32> = alpha.iter().take(n).map(|&a| clamp_alpha(a)).collect();
    let weighted: Vec<f32> = luma.iter().zip(&weights).map(|(y, a)| y * a).collect();
    let (r, taps) = gaussian_kernel(sigma);
    let gauss = |acc: f32, d: isize, v: f32| acc + v * taps[(d + r) as usize];
    let blur_y = separable(&separable(&weighted, w, h, r, true, 0.0, gauss), w, h, r, false, 0.0, gauss);
    let blur_a = separable(&separable(&weights, w, h, r, true, 0.0, gauss), w, h, r, false, 0.0, gauss);
    Some(
        src.iter()
            .take(n)
            .enumerate()
            .map(|(i, p)| {
                if weights[i] <= ALPHA_EPSILON {
                    return [0.0; 3];
                }
                let y = luma[i];
                let blur = if blur_a[i] > ALPHA_EPSILON { blur_y[i] / blur_a[i] } else { y };
                let (x, row) = (i % w, i / w);
                let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
                for dy in -1..=1isize {
                    for dx in -1..=1isize {
                        let xx = (x as isize + dx).clamp(0, w as isize - 1) as usize;
                        let yy = (row as isize + dy).clamp(0, h as isize - 1) as usize;
                        let j = yy * w + xx;
                        if weights[j] > ALPHA_EPSILON {
                            lo = lo.min(luma[j]);
                            hi = hi.max(luma[j]);
                        }
                    }
                }
                let (lo, hi) = if lo <= hi { (lo, hi) } else { (y, y) };
                let margin = (hi - lo) * SHARPEN_OVERSHOOT;
                let sharp = (y + (y - blur) * k).max(lo - margin).min(hi + margin);
                p.map(|v| v + sharp - y)
            })
            .collect(),
    )
}

fn output_sharpen_alpha(img: &mut Rgba8, alpha: &lightcraft_raster::Plane, target: SharpenFor, amount: SharpenAmount) {
    if !sharpens(img.width, img.height, target) || alpha.width != img.width || alpha.height != img.height {
        return;
    }
    let src: Vec<[f32; 3]> = img.data.iter().map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).collect();
    if let Some(out) = unsharp_alpha(img.width, img.height, &src, &alpha.data, target, amount) {
        for (p, v) in img.data.iter_mut().zip(out) {
            for c in 0..3 {
                p[c] = v[c].round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

fn output_sharpen_deep_alpha(img: &mut DeepImage, alpha: &lightcraft_raster::Plane, target: SharpenFor, amount: SharpenAmount) {
    let (w, h) = (img.width, img.height);
    if !sharpens(w, h, target) || alpha.width != w || alpha.height != h {
        return;
    }
    match &mut img.samples {
        DeepSamples::U16(v) => {
            let src: Vec<[f32; 3]> = v.as_chunks::<3>().0.iter().map(|c| [c[0] as f32, c[1] as f32, c[2] as f32]).collect();
            if let Some(out) = unsharp_alpha(w, h, &src, &alpha.data, target, amount) {
                for (d, s) in v.iter_mut().zip(out.as_flattened()) {
                    *d = s.round().clamp(0.0, 65535.0) as u16;
                }
            }
        }
        DeepSamples::F32(v) => {
            let src: Vec<[f32; 3]> = v.as_chunks::<3>().0.iter().map(|c| [c[0], c[1], c[2]].map(|x| if x.is_finite() { x } else { 0.0 })).collect();
            if let Some(out) = unsharp_alpha(w, h, &src, &alpha.data, target, amount) {
                for (d, s) in v.iter_mut().zip(out.as_flattened()) {
                    *d = s.max(0.0);
                }
            }
        }
    }
}

/// One pass of a separable filter over a `w × h` plane: each value folds (`f(acc, offset, value)`,
/// from `init`) its neighbours up to `reach` away along a row (`horizontal`) or a column, edges repeated.
fn separable(inp: &[f32], w: usize, h: usize, reach: isize, horizontal: bool, init: f32, f: impl Fn(f32, isize, f32) -> f32 + Sync) -> Vec<f32> {
    let mut out = vec![0.0; inp.len()];
    lightcraft_raster::par_rows(&mut out, w, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            *o = (-reach..=reach).fold(init, |acc, d| {
                let i = if horizontal {
                    y * w + (x as isize + d).clamp(0, w as isize - 1) as usize
                } else {
                    (y as isize + d).clamp(0, h as isize - 1) as usize * w + x
                };
                f(acc, d, inp[i])
            });
        }
    });
    out
}

/// Encode a rendered display-referred image according to `o` (its pixels must already be in
/// `o.effective_space()`). Resizing to `long_edge` is the
/// caller's job (render at that size); sharpening is applied here.
pub fn encode_image(img: &Rgba8, o: &ExportOptions) -> Result<Vec<u8>, String> {
    encode_with_metadata(img, o, None)
}

/// Like [`encode_image`], embedding `meta` (already filtered by the policy) as EXIF + XMP.
pub fn encode_with_metadata(img: &Rgba8, o: &ExportOptions, meta: Option<&Metadata>) -> Result<Vec<u8>, String> {
    let img = finish_8bit(img, o);
    encode_8bit_finished(&img, o, meta, false)
}

/// Encode an 8-bit render whose sharpening and watermark are already applied. `keep_alpha` keeps an
/// RGBA channel even when every pixel is opaque (an explicit `preserveAlpha` export).
fn encode_8bit_finished(img: &Rgba8, o: &ExportOptions, meta: Option<&Metadata>, keep_alpha: bool) -> Result<Vec<u8>, String> {
    let space = o.effective_space();
    let profile = icc::write_named(named_space(space));
    let exif = meta.map(lightcraft_meta::write_exif);
    let xmp = meta.map(|m| lightcraft_meta::write_xmp(m, None));
    let meta = EncodeMeta { icc: Some(&profile), exif: exif.as_deref(), xmp: xmp.as_deref(), ppi: Some(o.ppi) };
    // Opaque photo exports need no alpha channel (#1670). Keep real transparency for
    // callers of this encoder, and leave unrelated formats on their existing path.
    let rgb: Option<Vec<u8>> = (!keep_alpha
        && matches!(o.format, ExportFormat::Png | ExportFormat::Tiff | ExportFormat::Webp)
        && img.data.iter().all(|p| p.last() == Some(&255)))
    .then(|| img.data.iter().flat_map(|p| p.iter().take(3).copied()).collect());
    let e = match &rgb {
        Some(data) => EncodeImage::new(img.width as u32, img.height as u32, 3, Samples::U8(data)),
        None => EncodeImage::rgba8(img),
    };
    let r = match o.format {
        ExportFormat::Jpeg => {
            // 4:4:4 normally; 4:2:0 when targeting a file size (much smaller at equal visual quality).
            let sub = if o.limit_kb.is_some() { ChromaSubsampling::S420 } else { ChromaSubsampling::S444 };
            return encode_jpeg_with_limit(o, |q| encode::encode_jpeg(&e, q, sub, &meta));
        }
        ExportFormat::Png => encode::encode_png_with(&e, &meta, o.png_compression),
        ExportFormat::Tiff => encode::encode_tiff(&e, o.tiff_compression, &meta),
        ExportFormat::Psd => encode::encode_psd(&e, &meta),
        ExportFormat::Webp => encode::encode_webp_lossless(&e, &meta),
        ExportFormat::Avif => encode::encode_avif(&e, o.quality, 8, &meta),
        ExportFormat::Jxl => lightcraft_codecs::encode_jxl(&e, &o.jxl(space, false), &meta),
        f @ (ExportFormat::Original | ExportFormat::Dng) => return Err(format!("{f:?} export does not encode pixels")),
        ExportFormat::RenderedDng => return Err("Render to DNG needs a float render".into()),
    };
    r.map_err(|e| e.to_string())
}

/// Apply the same file-size policy to ordinary JPEGs and complete HDR gain map JPEGs.
fn encode_jpeg_with_limit(o: &ExportOptions, jpeg: impl Fn(u8) -> lightcraft_codecs::Result<Vec<u8>>) -> Result<Vec<u8>, String> {
    let Some(kb) = o.limit_kb else { return jpeg(o.quality).map_err(|e| e.to_string()) };
    let limit = u64::from(kb) * 1024;
    let (mut lo, mut hi) = (1u8, o.quality.min(100));
    let mut best = None;
    while lo <= hi {
        let mid = lo + (hi - lo) / 2;
        let b = jpeg(mid).map_err(|e| e.to_string())?;
        if b.len() as u64 <= limit {
            best = Some(b);
            lo = mid + 1;
        } else if mid == 1 {
            break;
        } else {
            hi = mid - 1;
        }
    }
    best.ok_or_else(|| format!("cannot fit within {kb} KB"))
}

/// Output sharpening and the watermark on an 8-bit render in `o.effective_space()`: the render itself when
/// there is neither (a copy is ~100 MB at 24 MP).
fn finish_8bit<'a>(img: &'a Rgba8, o: &ExportOptions) -> Cow<'a, Rgba8> {
    if o.watermark.is_none() && !sharpens(img.width, img.height, o.sharpen) {
        return Cow::Borrowed(img);
    }
    let mut img = img.clone();
    output_sharpen(&mut img, o.sharpen, o.sharpen_amount);
    let space = o.effective_space();
    if let Some(wm) = &o.watermark {
        let wm = Watermark { color: srgb8_in(space, wm.color), target: Some(space), ..wm.clone() };
        draw_watermark(&mut img, &wm);
    }
    Cow::Owned(img)
}

/// Output sharpening and the watermark on a high-bit-depth render (the render itself when there is neither).
fn finish_deep<'a>(img: &'a DeepImage, o: &ExportOptions) -> Cow<'a, DeepImage> {
    if o.watermark.is_none() && !sharpens(img.width, img.height, o.sharpen) {
        return Cow::Borrowed(img);
    }
    let mut img = img.clone();
    output_sharpen_deep(&mut img, o.sharpen, o.sharpen_amount);
    if let Some(wm) = &o.watermark {
        let wm = Watermark { color: srgb8_in(img.space, wm.color), target: Some(img.space), ..wm.clone() };
        draw_watermark_deep(&mut img, &wm);
    }
    Cow::Owned(img)
}

/// Encode an ISO 21496-1 gain map JPEG from the SDR rendition `sdr` (8-bit, in the output space)
/// and the HDR rendition `hdr` (float linear, same space and size). The gain map is measured
/// against the base as written, so its 8-bit rounding is handed back by the map.
pub fn encode_gain_map_jpeg(sdr: &Rgba8, hdr: &DeepImage, o: &ExportOptions, meta: Option<&Metadata>) -> Result<Vec<u8>, String> {
    use lightcraft_codecs::gainmap;
    let base = finish_8bit(sdr, o);
    let hdr = finish_deep(hdr, o);
    let DeepSamples::F32(hv) = &hdr.samples else {
        return Err("HDR export needs a float HDR render".into());
    };
    let (w, h) = (base.width, base.height);
    if (hdr.width, hdr.height) != (w, h) || hv.len() < w * h * 3 {
        return Err("HDR and SDR renders differ in size".into());
    }
    let space = o.effective_space();
    let trc = space.trc();
    let sdr_lin: Vec<[f32; 3]> = base.data.iter().map(|p| [0, 1, 2].map(|c| trc.decode(p[c] as f32 / 255.0))).collect();
    let hdr_lin: &[[f32; 3]] = hv.as_chunks::<3>().0;
    let (map, gm) = gainmap::compute(&sdr_lin, hdr_lin, w, h, space.luma(), &gainmap::GainMapOptions::default()).map_err(|e| e.to_string())?;
    let profile = icc::write_named(named_space(space));
    let exif = meta.map(lightcraft_meta::write_exif);
    let xmp = meta.map(|m| lightcraft_meta::write_xmp(m, None));
    let em = EncodeMeta { icc: Some(&profile), exif: exif.as_deref(), xmp: xmp.as_deref(), ppi: Some(o.ppi) };
    let sub = if o.limit_kb.is_some() { ChromaSubsampling::S420 } else { ChromaSubsampling::S444 };
    encode_jpeg_with_limit(o, |q| gainmap::encode_jpeg(&EncodeImage::rgba8(&base), &map, &gm, q, sub, &em))
}

/// The codecs' name of an output space (for its ICC profile).
pub fn named_space(s: OutputSpace) -> NamedSpace {
    match s {
        OutputSpace::Srgb => NamedSpace::Srgb,
        OutputSpace::DisplayP3 => NamedSpace::DisplayP3,
        OutputSpace::AdobeRgb => NamedSpace::AdobeRgb,
        OutputSpace::ProPhoto => NamedSpace::ProPhoto,
        OutputSpace::Rec2020 => NamedSpace::Rec2020,
    }
}

/// An 8-bit sRGB colour expressed in `space` (encoded with its curve).
pub fn srgb8_in(space: OutputSpace, c: [u8; 3]) -> [u8; 3] {
    if space == OutputSpace::Srgb {
        return c;
    }
    let lin = c.map(lightcraft_color::transfer::decode_srgb8);
    let m = lightcraft_color::SRGB.to_space(&space.rgb_space()).to_f32();
    let t = space.trc();
    std::array::from_fn(|i| {
        let v = m[i][0] * lin[0] + m[i][1] * lin[1] + m[i][2] * lin[2];
        (t.encode(v) * 255.0 + 0.5) as u8
    })
}

/// Encode a render according to `o`: its high-bit-depth samples when it has them (16-bit PNG/TIFF,
/// 10-bit AVIF, 32-bit float linear TIFF), else its 8-bit image.
pub fn encode_rendered(r: &lightcraft_pipeline::Rendered, o: &ExportOptions, meta: Option<&Metadata>) -> Result<Vec<u8>, String> {
    encode_rendered_alpha(r, o, meta, None)
}

/// [`encode_rendered`] with a straight alpha plane already transformed to the output size. When
/// `alpha` is present the render's RGB is premultiplied by it: alpha-capable formats unpremultiply
/// and write straight RGBA when [`ExportOptions::preserve_alpha`] is on, otherwise the render is
/// composited over [`ExportOptions::jpeg_matte`].
pub fn encode_rendered_alpha(
    r: &lightcraft_pipeline::Rendered,
    o: &ExportOptions,
    meta: Option<&Metadata>,
    alpha: Option<&lightcraft_raster::Plane>,
) -> Result<Vec<u8>, String> {
    let Some(alpha) = alpha.filter(|a| a.width == r.image.width && a.height == r.image.height) else {
        return match &r.deep {
            Some(d) if o.effective_depth() != OutputDepth::U8 => encode_deep(d, o, meta),
            _ => encode_with_metadata(&r.image, o, meta),
        };
    };
    if o.preserve_alpha && o.format.holds_alpha() {
        return encode_with_alpha(r, o, meta, alpha);
    }
    let matted = composite_render(r, o, alpha);
    match &matted.deep {
        Some(d) if o.effective_depth() != OutputDepth::U8 => encode_deep(d, o, meta),
        _ => encode_with_metadata(&matted.image, o, meta),
    }
}

fn encode_with_alpha(
    r: &lightcraft_pipeline::Rendered,
    o: &ExportOptions,
    meta: Option<&Metadata>,
    alpha: &lightcraft_raster::Plane,
) -> Result<Vec<u8>, String> {
    match &r.deep {
        Some(d) if o.effective_depth() != OutputDepth::U8 => encode_deep_alpha(d, o, meta, alpha),
        _ => {
            let space = o.effective_space();
            let mut alpha = alpha.clone();
            clamp_alpha_plane(&mut alpha);
            let mut img = r.image.clone();
            unpremultiply_alpha8(&mut img, &alpha, space);
            output_sharpen_alpha(&mut img, &alpha, o.sharpen, o.sharpen_amount);
            if let Some(wm) = &o.watermark {
                let wm = Watermark { color: srgb8_in(space, wm.color), target: Some(space), ..wm.clone() };
                draw_watermark_alpha(&mut img, &mut alpha, &wm);
            }
            encode_8bit_finished(&img, o, meta, true)
        }
    }
}

fn clamp_alpha_plane(alpha: &mut lightcraft_raster::Plane) {
    for a in &mut alpha.data {
        *a = clamp_alpha(*a);
    }
}

/// Decode the output curve, divide the premultiplied light by alpha, and encode the straight colour
/// again; transparent pixels become black so no hidden colour can leak.
fn unpremultiply_alpha8(img: &mut Rgba8, alpha: &lightcraft_raster::Plane, space: OutputSpace) {
    let trc = space.trc();
    for (p, &av) in img.data.iter_mut().zip(&alpha.data) {
        let a = clamp_alpha(av);
        let qa = (a * 255.0 + 0.5) as u8;
        p[3] = qa;
        if a <= ALPHA_EPSILON || qa == 0 {
            p[..3].fill(0);
            continue;
        }
        for c in 0..3 {
            let lin = trc.decode(p[c] as f32 / 255.0);
            p[c] = (trc.encode(lin / a) * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        }
    }
}

fn unpremultiply_deep_alpha(img: &mut DeepImage, alpha: &lightcraft_raster::Plane) {
    let trc = img.space.trc();
    match &mut img.samples {
        DeepSamples::U16(v) => {
            for (rgb, &av) in v.as_chunks_mut::<3>().0.iter_mut().zip(&alpha.data) {
                let a = clamp_alpha(av);
                if a <= ALPHA_EPSILON {
                    rgb.fill(0);
                    continue;
                }
                for c in 0..3 {
                    let lin = trc.decode(rgb[c] as f32 / 65535.0);
                    rgb[c] = (trc.encode(lin / a) * 65535.0 + 0.5).clamp(0.0, 65535.0) as u16;
                }
            }
        }
        DeepSamples::F32(v) => {
            for (rgb, &av) in v.as_chunks_mut::<3>().0.iter_mut().zip(&alpha.data) {
                let a = clamp_alpha(av);
                if a <= ALPHA_EPSILON {
                    rgb.fill(0.0);
                    continue;
                }
                for c in 0..3 {
                    let v = rgb[c] / a;
                    rgb[c] = if v.is_finite() { v.max(0.0) } else { 0.0 };
                }
            }
        }
    }
}

fn encode_deep_alpha(img: &DeepImage, o: &ExportOptions, meta: Option<&Metadata>, alpha: &lightcraft_raster::Plane) -> Result<Vec<u8>, String> {
    if alpha.width != img.width || alpha.height != img.height {
        return Err("alpha size does not match the render".into());
    }
    let mut alpha = alpha.clone();
    clamp_alpha_plane(&mut alpha);
    let mut img = img.clone();
    unpremultiply_deep_alpha(&mut img, &alpha);
    output_sharpen_deep_alpha(&mut img, &alpha, o.sharpen, o.sharpen_amount);
    if let Some(wm) = &o.watermark {
        let wm = Watermark { color: srgb8_in(img.space, wm.color), target: Some(img.space), ..wm.clone() };
        draw_watermark_deep_alpha(&mut img, &mut alpha, &wm);
    }
    let profile = match img.samples {
        DeepSamples::F32(_) => icc::write_matrix_trc(&img.space.rgb_space(), &lightcraft_codecs::Trc::Linear),
        DeepSamples::U16(_) => icc::write_named(named_space(img.space)),
    };
    let exif = meta.map(lightcraft_meta::write_exif);
    let xmp = meta.map(|m| lightcraft_meta::write_xmp(m, None));
    let meta = EncodeMeta { icc: Some(&profile), exif: exif.as_deref(), xmp: xmp.as_deref(), ppi: Some(o.ppi) };
    let (w, h) = (img.width as u32, img.height as u32);
    match &img.samples {
        DeepSamples::U16(v) => encode_u16_alpha(w, h, v, &alpha, o, &meta),
        DeepSamples::F32(v) => encode_f32_alpha(w, h, v, &alpha, img.space, o, &meta),
    }
}

fn encode_u16_alpha(w: u32, h: u32, v: &[u16], alpha: &lightcraft_raster::Plane, o: &ExportOptions, meta: &EncodeMeta) -> Result<Vec<u8>, String> {
    let mut rgba = Vec::with_capacity((w as usize).saturating_mul(h as usize).saturating_mul(4));
    for (rgb, &a) in v.as_chunks::<3>().0.iter().zip(&alpha.data) {
        rgba.extend_from_slice(rgb);
        rgba.push((clamp_alpha(a) * 65535.0 + 0.5) as u16);
    }
    let e = EncodeImage::new(w, h, 4, Samples::U16(&rgba));
    match o.format {
        ExportFormat::Png => encode::encode_png_with(&e, meta, o.png_compression).map_err(|e| e.to_string()),
        ExportFormat::Tiff => encode::encode_tiff(&e, o.tiff_compression, meta).map_err(|e| e.to_string()),
        f => Err(format!("{f:?} export cannot write high-bit-depth alpha")),
    }
}

fn encode_f32_alpha(
    w: u32,
    h: u32,
    v: &[f32],
    alpha: &lightcraft_raster::Plane,
    space: OutputSpace,
    o: &ExportOptions,
    meta: &EncodeMeta,
) -> Result<Vec<u8>, String> {
    match o.format {
        ExportFormat::Png if space == OutputSpace::Rec2020 => encode_png_pq_alpha(w, h, v, alpha, meta, o.png_compression),
        ExportFormat::Tiff => {
            let mut rgba = Vec::with_capacity((w as usize).saturating_mul(h as usize).saturating_mul(4));
            for (rgb, &a) in v.as_chunks::<3>().0.iter().zip(&alpha.data) {
                rgba.extend_from_slice(rgb);
                rgba.push(clamp_alpha(a));
            }
            let e = EncodeImage::new(w, h, 4, Samples::F32(&rgba));
            encode::encode_tiff(&e, o.tiff_compression, meta).map_err(|e| e.to_string())
        }
        f => Err(format!("{f:?} export cannot write float alpha")),
    }
}

/// Encode linear Rec. 2020 float RGB + straight alpha as 16-bit RGBA PQ PNG with `cICP` and `cLLI`
/// (mirroring [`lightcraft_codecs::encode_png_pq`] for RGB).
fn encode_png_pq_alpha(
    width: u32,
    height: u32,
    rgb: &[f32],
    alpha: &lightcraft_raster::Plane,
    meta: &EncodeMeta,
    compression: PngCompression,
) -> Result<Vec<u8>, String> {
    const PQ_PEAK_NITS: f32 = 10_000.0;
    let (w, h) = (usize::try_from(width).map_err(|_| "HDR PNG: image too large")?, usize::try_from(height).map_err(|_| "HDR PNG: image too large")?);
    let n = w.checked_mul(h).ok_or("HDR PNG: image too large")?;
    let samples = n.checked_mul(3).ok_or("HDR PNG: image too large")?;
    let need = n.checked_mul(4).ok_or("HDR PNG: image too large")?;
    if n == 0 || rgb.len() < samples || alpha.width != w || alpha.height != h || alpha.data.len() < n {
        return Err("HDR PNG: sample buffer does not match the image".into());
    }
    let mut rgba = Vec::new();
    rgba.try_reserve_exact(need).map_err(|_| "HDR PNG: not enough memory")?;
    let (mut max_nits, mut sum_luma) = (0.0f32, 0.0f64);
    for (px, &av) in rgb[..samples].as_chunks::<3>().0.iter().zip(&alpha.data[..n]) {
        let nits = px.map(|v| if v.is_finite() { (v.max(0.0) * lightcraft_codecs::HDR_REFERENCE_WHITE_NITS).min(PQ_PEAK_NITS) } else { 0.0 });
        max_nits = max_nits.max(nits[0]).max(nits[1]).max(nits[2]);
        sum_luma += f64::from(nits[0].max(nits[1]).max(nits[2]));
        for value in nits {
            let encoded = lightcraft_codecs::encode::pq_encode(value);
            rgba.push((encoded * 65535.0).round().clamp(0.0, 65535.0) as u16);
        }
        rgba.push((clamp_alpha(av) * 65535.0 + 0.5).clamp(0.0, 65535.0) as u16);
    }
    let max_cll = (max_nits.ceil().clamp(1.0, PQ_PEAK_NITS) as u32).saturating_mul(10_000);
    let max_fall = ((sum_luma / n as f64).ceil().clamp(1.0, f64::from(PQ_PEAK_NITS)) as u32).saturating_mul(10_000);
    let e = EncodeImage::new(width, height, 4, Samples::U16(&rgba));
    let pq_meta = EncodeMeta { icc: None, ..*meta };
    let mut out = encode::encode_png_with(&e, &pq_meta, compression).map_err(|e| e.to_string())?;
    if out.len() < 33 || &out[12..16] != b"IHDR" {
        return Err("HDR PNG: encoder did not write IHDR first".into());
    }
    let mut chunks = Vec::with_capacity(36);
    chunks.extend_from_slice(&png_chunk(*b"cICP", &[9, 16, 0, 1]));
    let mut light = [0u8; 8];
    light[..4].copy_from_slice(&max_cll.to_be_bytes());
    light[4..].copy_from_slice(&max_fall.to_be_bytes());
    chunks.extend_from_slice(&png_chunk(*b"cLLI", &light));
    out.splice(33..33, chunks);
    Ok(out)
}

fn png_chunk(kind: [u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(12 + data.len());
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(&kind);
    out.extend_from_slice(data);
    let mut crc = 0xFFFF_FFFFu32;
    for &b in &out[4..] {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    out.extend_from_slice(&(!crc).to_be_bytes());
    out
}

fn composite_render(r: &lightcraft_pipeline::Rendered, o: &ExportOptions, alpha: &lightcraft_raster::Plane) -> lightcraft_pipeline::Rendered {
    let bg = o.jpeg_matte.linear_rgb();
    let mut image = r.image.clone();
    composite_rgba8(&mut image, alpha, o.effective_space(), bg);
    let deep = r.deep.as_ref().map(|d| composite_deep(d, alpha, bg));
    lightcraft_pipeline::Rendered { image, histogram: r.histogram.clone(), deep }
}

fn composite_rgba8(img: &mut Rgba8, alpha: &lightcraft_raster::Plane, space: OutputSpace, bg: [f32; 3]) {
    let trc = space.trc();
    for (p, &a) in img.data.iter_mut().zip(&alpha.data) {
        let a = clamp_alpha(a);
        for c in 0..3 {
            let lin = trc.decode(p[c] as f32 / 255.0);
            p[c] = (trc.encode(lin + bg[c] * (1.0 - a)) * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        }
        p[3] = 255;
    }
}

fn composite_deep(img: &DeepImage, alpha: &lightcraft_raster::Plane, bg: [f32; 3]) -> DeepImage {
    let mut out = img.clone();
    match &mut out.samples {
        DeepSamples::U16(v) => {
            let trc = img.space.trc();
            for (rgb, &a) in v.as_chunks_mut::<3>().0.iter_mut().zip(&alpha.data) {
                let a = clamp_alpha(a);
                for c in 0..3 {
                    let lin = trc.decode(rgb[c] as f32 / 65535.0);
                    rgb[c] = (trc.encode(lin + bg[c] * (1.0 - a)) * 65535.0 + 0.5).clamp(0.0, 65535.0) as u16;
                }
            }
        }
        DeepSamples::F32(v) => {
            for (rgb, &a) in v.as_chunks_mut::<3>().0.iter_mut().zip(&alpha.data) {
                let a = clamp_alpha(a);
                for c in 0..3 {
                    rgb[c] += bg[c] * (1.0 - a);
                }
            }
        }
    }
    out
}

/// Encode a high-bit-depth image (see [`encode_rendered`]).
pub fn encode_deep(img: &DeepImage, o: &ExportOptions, meta: Option<&Metadata>) -> Result<Vec<u8>, String> {
    let meta_src = meta;
    let img = finish_deep(img, o);
    let profile = match img.samples {
        DeepSamples::F32(_) => icc::write_matrix_trc(&img.space.rgb_space(), &lightcraft_codecs::Trc::Linear),
        DeepSamples::U16(_) => icc::write_named(named_space(img.space)),
    };
    let exif = meta.map(lightcraft_meta::write_exif);
    let xmp = meta.map(|m| lightcraft_meta::write_xmp(m, None));
    let meta = EncodeMeta { icc: Some(&profile), exif: exif.as_deref(), xmp: xmp.as_deref(), ppi: Some(o.ppi) };
    let (w, h) = (img.width as u32, img.height as u32);
    let e = match &img.samples {
        DeepSamples::U16(v) => EncodeImage::new(w, h, 3, Samples::U16(v)),
        DeepSamples::F32(v) => EncodeImage::new(w, h, 3, Samples::F32(v)),
    };
    let r = match (o.format, &img.samples) {
        (ExportFormat::Png, DeepSamples::F32(v)) if img.space == OutputSpace::Rec2020 => {
            lightcraft_codecs::encode_png_pq(w, h, v, &meta, o.png_compression)
        }
        (ExportFormat::Png, _) => encode::encode_png_with(&e, &meta, o.png_compression),
        (ExportFormat::Tiff, _) => encode::encode_tiff(&e, o.tiff_compression, &meta),
        (ExportFormat::Psd, _) => encode::encode_psd(&e, &meta),
        (ExportFormat::RenderedDng, DeepSamples::F32(v)) => {
            let m = meta_src.cloned().unwrap_or_default();
            return lightcraft_raw::write_rendered_dng(img.width, img.height, v, &img.space.rgb_space(), &m, xmp.clone()).map_err(|e| e.to_string());
        }
        (ExportFormat::Avif, DeepSamples::F32(v)) if img.space == OutputSpace::Rec2020 => {
            lightcraft_codecs::encode_avif_hdr(w, h, v, o.quality, 8, &meta, o.hdr_transfer.codec())
        }
        (ExportFormat::Avif, _) => encode::encode_avif(&e, o.quality, 8, &meta),
        (ExportFormat::Jxl, DeepSamples::F32(_)) if img.space == OutputSpace::Rec2020 => {
            lightcraft_codecs::encode_jxl(&e, &o.jxl(img.space, true), &meta)
        }
        (ExportFormat::Jxl, DeepSamples::U16(_)) => lightcraft_codecs::encode_jxl(&e, &o.jxl(img.space, false), &meta),
        (f, _) => return Err(format!("{f:?} export is 8-bit only")),
    };
    r.map_err(|e| e.to_string())
}

/// Whether the export of `photo` under `o` leaves out its location (GPS and place names).
/// (`photo` and `catalog` let library-level privacy rules add to the export option.)
pub fn removes_location(_photo: &lightcraft_catalog::Photo, _catalog: &lightcraft_catalog::Catalog, o: &ExportOptions) -> bool {
    o.remove_location
}

/// The metadata to embed for `photo` under `o.metadata` / `o.remove_location`. `None` = embed nothing.
/// `o.rights` replaces the rights fields (creator, notice, status, terms, URL) under every policy that embeds them.
/// Keywords follow the catalog's keyword list (`Catalog::export_keywords`).
pub fn export_metadata(photo: &lightcraft_catalog::Photo, catalog: &lightcraft_catalog::Catalog, o: &ExportOptions) -> Option<Metadata> {
    let m = &photo.meta;
    let text = |s: &str| (!s.trim().is_empty()).then(|| s.to_string());
    // copyright info (also under "copyright only"): notice, creator, status, usage terms, info URL
    let mut out = Metadata {
        copyright: text(&m.copyright),
        copyright_marked: m.copyright_status.marked(),
        usage_terms: text(&m.usage_terms),
        copyright_url: text(&m.copyright_url),
        artist: text(&m.creator),
        software: Some("Craftone".into()),
        ..Default::default()
    };
    if let Some(r) = &o.rights {
        r.apply(&mut out);
    }
    match o.metadata {
        MetadataPolicy::None => return None,
        MetadataPolicy::Copyright => return Some(out),
        MetadataPolicy::All | MetadataPolicy::AllExceptCamera => {}
    }
    out.title = text(&m.title);
    out.caption = text(&m.caption);
    out.alt_text = text(&m.alt_text);
    out.extended_description = text(&m.extended_description);
    if !o.remove_location {
        out.sublocation = text(&m.location);
        out.city = text(&m.city);
        out.state = text(&m.state);
        out.country = text(&m.country);
    }
    let keywords = catalog.export_keywords(&m.keywords);
    out.keywords = keywords.flat;
    out.hierarchical_keywords = keywords.hierarchical;
    out.capture_time = photo.captured.as_deref().and_then(DateTime::parse_iso);
    out.rating = (photo.rating > 0).then_some(photo.rating as i8);
    // Pixels are exported upright: orientation is baked in.
    out.orientation = Some(lightcraft_meta::Orientation::Normal);
    if !o.remove_location {
        out.gps = m.gps.map(|(latitude, longitude)| Gps { latitude, longitude, altitude: None });
    }
    if o.metadata == MetadataPolicy::All {
        // `camera` is maker and model together: Exif keeps them apart, and a photo from before
        // the maker was read keeps the whole string as its Model
        out.make = text(&m.make);
        out.model = text(m.camera.strip_prefix(m.make.as_str()).and_then(|rest| rest.strip_prefix(' ')).unwrap_or(&m.camera));
        out.lens_make = text(&m.lens_make);
        out.lens_model = text(&m.lens);
        out.focal_length = m.focal_mm.map(f64::from);
        out.f_number = m.aperture.map(f64::from);
        out.exposure_time = m.shutter_seconds();
        out.iso = m.iso;
    }
    Some(out)
}
