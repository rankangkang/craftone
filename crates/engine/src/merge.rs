//! Photo Merge (HDR, Panorama, HDR Panorama) in the library.
//!
//! A merge is planned from the session ([`crate::Session::plan_merge`] → [`MergeJob`], which is
//! `Send` and self-contained), run anywhere (a worker thread in the app, inline for the CLI/MCP:
//! [`MergeJob::run`], with progress and cancellation), and finished on the session
//! ([`crate::Session::finish_merge`]): the DNG is written next to the first source photo
//! (`<name>-HDR.dng`, `-Pano.dng`, `-HDR-Pano.dng`), imported, selected, and given Auto Settings /
//! the auto-crop rectangle when asked. A *preview* run works on ≤ 1024 px frames and returns a
//! rendered image (with the deghost overlay when asked) instead of a file.

use std::sync::Arc;
mod inspect;
mod project;
pub use inspect::Comparison;
mod sequence;

use lightcraft_catalog::{PhotoId, Source};
use lightcraft_develop::DevelopSettings;
use lightcraft_merge::pano::MAX_MEGAPIXELS;
pub use lightcraft_merge::stack as stacking;
use lightcraft_merge::{Deghost, Frame, HdrOptions, PanoOptions, Projection};
use lightcraft_pipeline::{Quality, RenderRequest, SourceInfo};
use lightcraft_raster::{Rgb32f, Rgba8};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{EngineError, Result, Session};

/// Why `merge.hdrBatch` found nothing to merge.
pub const NO_BRACKET_SETS: &str =
    "no bracket sets among these photos: select stacks, or photos taken less than a second apart at different exposures";

/// Long edge of the frames of a preview merge.
pub const PREVIEW_EDGE: usize = 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum MergeKind {
    Stack {
        options: lightcraft_merge::stack::Options,
    },
    Hdr {
        hdr: HdrOptions,
    },
    Panorama {
        pano: PanoOptions,
    },
    /// Merge each bracket (`bracket` consecutive photos; 0 = detect from EXIF), then stitch.
    HdrPanorama {
        hdr: HdrOptions,
        pano: PanoOptions,
        bracket: usize,
    },
}

impl MergeKind {
    fn suffix(&self) -> &'static str {
        match self {
            MergeKind::Stack { .. } => "Stack",
            MergeKind::Hdr { .. } => "HDR",
            MergeKind::Panorama { .. } => "Pano",
            MergeKind::HdrPanorama { .. } => "HDR-Pano",
        }
    }
    fn min_photos(&self) -> usize {
        match self {
            MergeKind::Stack { options } if options.mode == stacking::Mode::RobustMean => 3,
            MergeKind::HdrPanorama { .. } => 4,
            _ => 2,
        }
    }
}

/// Automatic retains each merge type's original DNG encoding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Master {
    #[default]
    Auto,
    Dng32,
    Tiff32,
}
impl Master {
    fn extension(self) -> &'static str {
        if self == Self::Tiff32 { "tif" } else { "dng" }
    }
}

/// Options that apply after the merge.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MergeFinish {
    /// Run Auto Settings on the result.
    pub auto_settings: bool,
    /// Stack the result on top of its sources (collapsed); the result's caption also lists them.
    pub stack: bool,
    /// Preview only: tint deghosted areas red.
    pub show_overlay: bool,
    pub sequence: bool,
    pub master: Master,
}

/// Reads a source photo's bytes (by catalog path).
pub type ByteReader = Arc<dyn Fn(&str) -> std::result::Result<Vec<u8>, String> + Send + Sync>;

/// A planned merge, detached from the session.
#[derive(Clone)]
pub struct MergeJob {
    pub kind: MergeKind,
    pub finish: MergeFinish,
    pub sources: Vec<(PhotoId, String)>,
    /// `Some(edge)`: preview at that frame size; `None`: the full-resolution merge.
    pub preview: Option<usize>,
    /// Optional 1-based source number for full-size inspection.
    pub inspect_source: Option<usize>,
    pub read: ByteReader,
    project: lightcraft_catalog::MergeProject,
}

/// What a merge produced.
pub struct MergeOutput {
    /// Encoded DNG or TIFF, also at preview size for ordinary previews.
    pub master_bytes: Vec<u8>,
    /// Rendered preview (previews only).
    pub preview: Option<Rgba8>,
    pub comparison: Option<Box<Comparison>>,
    /// Auto-crop rectangle (normalised x, y, w, h) for panoramas.
    pub crop: Option<[f64; 4]>,
    /// Statistics for the caller (exposures, alignment, projection, …).
    pub info: Value,
}

pub type ProgressFn<'a> = dyn Fn(f32, &str) -> bool + Sync + 'a;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl MergeJob {
    fn participants(&self) -> std::result::Result<Vec<usize>, String> {
        match &self.kind {
            MergeKind::Stack { options } => options.light_indices(self.sources.len()).map_err(err),
            _ => Ok((0..self.sources.len()).collect()),
        }
    }

    fn load(&self, orient: bool, progress: &ProgressFn, span: (f32, f32)) -> std::result::Result<Vec<Frame>, String> {
        use rayon::prelude::*;
        let done = std::sync::atomic::AtomicUsize::new(0);
        let n = self.sources.len();
        let one = |(_, path): &(PhotoId, String)| {
            let bytes = (self.read)(path)?;
            // a raw without colour matrices of its own starts from the colour it has when opened alone (#965)
            let f = lightcraft_merge::load_frame_with(&bytes, self.preview, orient, &crate::camera_preview::starting_colour_tags)
                .map_err(|e| format!("{path}: {e}"));
            let k = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            progress(span.0 + (span.1 - span.0) * k as f32 / n as f32, "Reading photos");
            f
        };
        // Full-size photos are decoded one at a time (the demosaic is parallel inside): decoding several 60 MP raws at
        // once multiplied the decoders' scratch memory, and a 7-frame bracket ran out of memory.
        if self.preview.is_some() { self.sources.par_iter().map(one).collect() } else { self.sources.iter().map(one).collect() }
    }

    /// Run the merge. `progress(fraction, stage)` returns false to cancel.
    pub fn run(&self, progress: &ProgressFn) -> std::result::Result<MergeOutput, String> {
        if let Some(n) = self.inspect_source {
            if self.preview.is_none() || n == 0 || n > self.sources.len() {
                return Err("Choose an available preview source".into());
            }
            let mut full = self.clone();
            full.preview = None;
            full.finish.sequence = false;
            return full.run_inner(progress, Some(n - 1));
        }
        self.run_inner(progress, None)
    }

    fn run_inner(&self, progress: &ProgressFn, inspect: Option<usize>) -> std::result::Result<MergeOutput, String> {
        let mut registration = inspect::Registration::default();
        if self.sources.len() < self.kind.min_photos() {
            return Err(format!("select at least {} photos", self.kind.min_photos()));
        }
        if !progress(0.0, "Reading photos") {
            return Err("cancelled".into());
        }
        let sub = |a: f32, b: f32| move |f: f32, s: &str| progress(a + (b - a) * f, s);
        // the reference frame's lens corrections (HDR); panoramas carry none
        let mut lens = Vec::new();
        let (image, color, orientation, metadata, baseline, samples, crop, mut info, ghost) = match &self.kind {
            MergeKind::Stack { options } => {
                let active = options.light_indices(self.sources.len()).map_err(err)?;
                let memory_budget = merge_memory(crate::memory::total_ram()) as usize;
                let load = |i: usize| {
                    let path = &self.sources[i].1;
                    let bytes = (self.read)(path).map_err(lightcraft_merge::MergeError::Decode)?;
                    let f = lightcraft_merge::load_frame_with(&bytes, self.preview, false, &crate::camera_preview::starting_colour_tags)?;
                    options.mode.check_memory(active.len(), f.image.data.len(), memory_budget)?;
                    Ok(f)
                };
                let mut sequence = None;
                let export_sequence = self.finish.sequence && self.preview.is_none();
                let observe = |frame: &Frame| {
                    if export_sequence {
                        if sequence.is_none() {
                            let first = active[0];
                            sequence = Some(sequence::Sequence::create(&self.sources[first].1).map_err(lightcraft_merge::MergeError::Output)?);
                        }
                        if let Some(seq) = &mut sequence {
                            seq.push(frame).map_err(lightcraft_merge::MergeError::Output)?;
                        }
                    }
                    Ok(())
                };
                let r = stacking::combine_with(self.sources.len(), options, load, &sub(0.0, 0.9), observe).map_err(|e| {
                    if let Some(seq) = &sequence { format!("{e}. {} PNG files written to {}", seq.written, seq.path().display()) } else { err(e) }
                })?;
                if let Some(index) = inspect {
                    let k = r.used.iter().position(|i| *i == index).ok_or("Select an enabled light frame for inspection")?;
                    registration.h = r.alignments[k].h;
                }
                let f = r.frame;
                lens = f.lens;
                let unaligned = if options.align { r.alignments.iter().skip(1).filter(|a| a.model == "identity").count() } else { 0 };
                let info = json!({"disabled":options.disabled,"strokes":options.strokes.len(),"sequencePath":sequence.as_ref().map(|s|s.path()),"sequenceFrames":sequence.as_ref().map(|s|s.written),"mode":options.mode,"trailDecay":options.trail_decay,"gapPixels":options.gap_pixels,"darkFrame":options.dark_frame,"cameraIdentityVerified":options.dark_frame.is_some() && f.metadata.serial_number.is_some(),
                    "used":r.used.iter().map(|&i|self.sources[i].0.0).collect::<Vec<_>>(),"reference":self.sources[r.used[0]].0.0, "frames":r.alignments.len(), "unaligned":unaligned,
                    "alignment":r.alignments.iter().map(|a|json!({"model":a.model,"inliers":a.inliers,"rmsPx":a.rms})).collect::<Vec<_>>()});
                (f.image, f.color, f.orientation, f.metadata, f.baseline_exposure, lightcraft_merge::DngSamples::Half, None, info, None)
            }
            MergeKind::Hdr { hdr } => {
                let frames = self.load(false, progress, (0.0, 0.3))?;
                let p = sub(0.3, 0.9);
                let mut r = lightcraft_merge::merge_hdr(frames, hdr, &p).map_err(err)?;
                if let Some(i) = inspect {
                    registration.h = r.alignments[i].h;
                }
                lens = std::mem::take(&mut r.lens);
                let info = json!({
                    "reference": self.sources[r.reference].0.0,
                    "ev": r.ev, "evExif": r.ev_exif,
                    "alignment": r.alignments.iter().map(|a| json!({"model": a.model, "inliers": a.inliers, "rmsPx": a.rms})).collect::<Vec<_>>(),
                });
                let ghost = (!r.ghost.data.is_empty()).then(|| r.ghost.oriented(r.orientation));
                (r.radiance, r.color, r.orientation, r.metadata, r.baseline_exposure, lightcraft_merge::DngSamples::Half, None, info, ghost)
            }
            MergeKind::Panorama { pano } => {
                let frames = self.load(true, progress, (0.0, 0.25))?;
                let p = sub(0.25, 0.9);
                let fit = fit_in_memory(pano, pixels(&frames), crate::memory::total_ram());
                let r = lightcraft_merge::stitch(frames, &fit, &p).map_err(err)?;
                if let Some(i) = inspect {
                    registration.panorama(&r, i)?;
                }
                let info = pano_info(&r, &self.sources, pano, &fit);
                (
                    r.image,
                    r.color,
                    lightcraft_geom::Orientation::Normal,
                    r.metadata,
                    r.baseline_exposure,
                    lightcraft_merge::DngSamples::U16,
                    r.crop,
                    info,
                    None,
                )
            }
            MergeKind::HdrPanorama { hdr, pano, bracket } => {
                let frames = self.load(false, progress, (0.0, 0.2))?;
                let b =
                    if *bracket >= 2 { *bracket } else { detect_bracket(&frames).ok_or("could not detect the bracket size from EXIF; set it")? };
                if !frames.len().is_multiple_of(b) || frames.len() / b < 2 {
                    return Err(format!("{} photos don't form brackets of {b} for at least two positions", frames.len()));
                }
                let groups = frames.len() / b;
                let mut merged = Vec::new();
                let mut it = frames.into_iter();
                for g in 0..groups {
                    let set: Vec<Frame> = it.by_ref().take(b).collect();
                    let p = sub(0.2 + 0.4 * g as f32 / groups as f32, 0.2 + 0.4 * (g + 1) as f32 / groups as f32);
                    let r = lightcraft_merge::merge_hdr(set, hdr, &p).map_err(err)?;
                    if let Some(i) = inspect
                        && i / b == g
                    {
                        registration.h = r.alignments[i % b].h;
                    }
                    let mut f = Frame {
                        image: r.radiance,
                        clip: f32::INFINITY,
                        exposure: None,
                        raw: r.raw,
                        color: r.color,
                        orientation: r.orientation,
                        metadata: r.metadata,
                        baseline_exposure: r.baseline_exposure,
                        lens: Vec::new(),
                        wb_multipliers: r.wb_multipliers,
                    };
                    f.orient();
                    merged.push(f);
                }
                let p = sub(0.6, 0.9);
                let fit = fit_in_memory(pano, pixels(&merged), crate::memory::total_ram());
                let r = lightcraft_merge::stitch(merged, &fit, &p).map_err(err)?;
                if let Some(i) = inspect {
                    registration.panorama(&r, i / b)?;
                }
                let mut info = pano_info(&r, &self.sources, pano, &fit);
                info["bracket"] = json!(b);
                (
                    r.image,
                    r.color,
                    lightcraft_geom::Orientation::Normal,
                    r.metadata,
                    r.baseline_exposure,
                    lightcraft_merge::DngSamples::Half,
                    r.crop,
                    info,
                    None,
                )
            }
        };
        if !progress(0.9, "Encoding master") {
            return Err("cancelled".into());
        }
        let mut metadata = metadata;
        if self.finish.stack {
            let names: Vec<&str> = self
                .participants()?
                .into_iter()
                .map(|i| &self.sources[i].1)
                .map(|p| std::path::Path::new(p).file_name().and_then(|n| n.to_str()).unwrap_or(p))
                .collect();
            metadata.caption = Some(format!("Merged from {}", names.join(", ")));
        }
        // Distinct recipes can produce identical pixels. Keep those masters
        // distinct under content deduplication. Post-import edits, grouping
        // and preview-only options must not bypass stale-master checks.
        let signature = lightcraft_preview::hash_bytes(&serde_json::to_vec(&(&self.kind, &self.project.sources)).map_err(err)?);
        metadata.software = Some(format!("LightCraft Photo Merge {signature}"));
        let samples = if self.finish.master == Master::Dng32 { lightcraft_merge::DngSamples::Float } else { samples };
        info["master"] = json!(self.finish.master);
        info["encoding"] = json!(if self.finish.master == Master::Tiff32 {
            "linearRec2020Tiff32"
        } else {
            match samples {
                lightcraft_merge::DngSamples::Half => "floatDng16",
                lightcraft_merge::DngSamples::Float => "floatDng32",
                lightcraft_merge::DngSamples::U16 => "integerDng16",
            }
        });
        info["width"] = json!(image.width);
        info["height"] = json!(image.height);
        let edge = image.width.max(image.height);
        if inspect.is_some() && image.data.len().saturating_mul(88) > merge_memory(crate::memory::total_ram()) as usize {
            return Err("Not enough memory for full-size inspection".into());
        }
        let master_bytes = if self.finish.master == Master::Tiff32 {
            lightcraft_merge::output::write_float_tiff(image, &color, orientation, &metadata, baseline).map_err(err)?
        } else {
            let bytes = lightcraft_merge::write_linear_dng(&image, &color, orientation, &metadata, baseline, samples, &lens).map_err(err)?;
            drop(image);
            bytes
        };
        let comparison = if let Some(i) = inspect {
            if !progress(0.93, "Rendering full-size comparison") {
                return Err("cancelled".into());
            }
            let master = render_preview(&master_bytes, edge, self.finish.auto_settings, None, None)?;
            if !progress(0.96, "Rendering source") {
                return Err("cancelled".into());
            }
            let cmp = Comparison::load(self, i, master, registration)?;
            info["inspectSource"] = json!(i + 1);
            info["sourceSize"] = json!([cmp.source.width, cmp.source.height]);
            info["masterSize"] = json!([cmp.master.width, cmp.master.height]);
            Some(Box::new(cmp))
        } else {
            None
        };
        let preview = if let Some(cmp) = &comparison {
            Some(cmp.view([0.5, 0.5], [260, 360]))
        } else {
            match self.preview {
                Some(edge) => {
                    Some(render_preview(&master_bytes, edge, self.finish.auto_settings, crop, ghost.as_ref().filter(|_| self.finish.show_overlay))?)
                }
                None => None,
            }
        };
        if !progress(1.0, "Done") {
            return Err("cancelled".into());
        }
        Ok(MergeOutput { master_bytes, preview, crop, info, comparison })
    }
}

/// `asked` is what the command asked for, `fit` what ran (held to memory): when the panorama came
/// out smaller than the photos' own resolution, `limit` says why (`memory`, `size`: Lightroom's
/// 512 MP / 65,000 px, or `asked`).
fn pano_info(r: &lightcraft_merge::PanoResult, sources: &[(PhotoId, String)], asked: &PanoOptions, fit: &PanoOptions) -> Value {
    let megapixels = (r.image.width * r.image.height) as f64 / 1e6;
    let native = r.native_megapixels;
    let why = if fit.max_megapixels < asked.max_megapixels && fit.max_megapixels < native {
        "memory"
    } else if asked.max_megapixels < MAX_MEGAPIXELS && asked.max_megapixels < native {
        "asked"
    } else {
        "size"
    };
    let limit = (megapixels < native * 0.98).then_some(why);
    json!({
        "projection": r.projection,
        "used": r.used.iter().filter_map(|&i| sources.get(i).map(|s| s.0.0)).collect::<Vec<_>>(),
        "fov": [r.fov.0, r.fov.1],
        "rmsPx": r.rms,
        "gains": r.gains,
        "crop": r.crop,
        "megapixels": megapixels,
        "nativeMegapixels": native,
        "limit": limit,
    })
}

/// Peak memory of a panorama per pixel of its output (bytes), measured as the peak resident size
/// of synthetic stitches of 20–81 MP from 38–154 MP of photos, rounded up from the smaller ones
/// (the larger need less): while the photos are projected they are still held, beside the tiles
/// ([`PANO_TILE_BYTES`] on top of the photos' own 12 bytes a pixel); the blend that follows, the
/// photos freed, peaks at [`PANO_BLEND_BYTES`]. Writing the DNG takes less than either.
const PANO_TILE_BYTES: f64 = 36.0;
const PANO_BLEND_BYTES: f64 = 68.0;

/// What a merge may use of the computer's memory: three quarters of it (the rest is the system's
/// and the other apps'), less the app's own memory budget (its caches).
fn merge_memory(ram: Option<usize>) -> f64 {
    // a computer whose memory we can't read (Windows) is taken to have 8 GB
    let ram = ram.unwrap_or(8 << 30) as f64;
    (ram * 0.75 - crate::memory::budget() as f64).max(0.0)
}

/// `pano` with its size held to what fits in memory beside its photos (`frame_px` pixels, 12
/// bytes each, loaded already): a panorama of five 51 MP photos may have up to 166 MP on a 16 GB
/// computer, 355 MP on 32 GB. Never below 40 megapixels, the size every panorama had before it
/// followed the photos' resolution, and never above what was asked.
pub(crate) fn fit_in_memory(pano: &PanoOptions, frame_px: f64, ram: Option<usize>) -> PanoOptions {
    let room = merge_memory(ram);
    let fits = ((room - frame_px * 12.0) / PANO_TILE_BYTES).min(room / PANO_BLEND_BYTES) / 1e6;
    PanoOptions { max_megapixels: pano.max_megapixels.min(fits.max(MIN_FITTED_MEGAPIXELS)), ..pano.clone() }
}

/// The pixels of `frames`.
fn pixels(frames: &[Frame]) -> f64 {
    frames.iter().map(|f| (f.width() * f.height()) as f64).sum()
}

/// The smallest size [`fit_in_memory`] holds a panorama to (megapixels).
pub(crate) const MIN_FITTED_MEGAPIXELS: f64 = 40.0;

/// Bracket size from EXIF: the smallest period of the exposure sequence (≥ 2).
pub fn detect_bracket(frames: &[Frame]) -> Option<usize> {
    let ev: Vec<f64> = frames.iter().map(|f| f.exposure).collect::<Option<_>>()?;
    let n = ev.len();
    (2..=n / 2).find(|&b| n.is_multiple_of(b) && (0..n).all(|k| (ev[k] - ev[k % b]).abs() < 0.2) && (1..b).any(|k| (ev[k] - ev[0]).abs() > 0.5))
}

/// Render a merged DNG like the library will show it (default raw settings, optionally Auto
/// Settings and the auto crop), with the deghost overlay tinted red.
fn render_preview(
    dng: &[u8],
    edge: usize,
    auto: bool,
    crop: Option<[f64; 4]>,
    ghost: Option<&lightcraft_raster::Plane>,
) -> std::result::Result<Rgba8, String> {
    let (src, info) = crate::files::load_bytes(dng, edge)?;
    let mut s = if info.raw { DevelopSettings::for_raw(info.as_shot_temp, info.as_shot_tint) } else { DevelopSettings::default() };
    if auto {
        apply_auto(&mut s, &src, &info);
    }
    if let Some(c) = crop {
        s.crop.geometry.rect = lightcraft_geom::Rect::from_xywh(c[0], c[1], c[2], c[3]);
    }
    let req = RenderRequest { quality: Quality::Full, apply_crop: false, ..RenderRequest::fit(edge, edge) };
    let mut img = lightcraft_pipeline::render(&src, &info, &s, &req).image;
    if let Some(g) = ghost {
        let (w, h) = (img.width, img.height);
        for y in 0..h {
            for x in 0..w {
                let gx = ((x as f32 + 0.5) / w as f32 * g.width as f32) as usize;
                let gy = ((y as f32 + 0.5) / h as f32 * g.height as f32) as usize;
                let a = g.get(gx.min(g.width - 1), gy.min(g.height - 1)).clamp(0.0, 1.0) * 0.6;
                if a > 0.01 {
                    let p = &mut img.data[y * w + x];
                    p[0] = (p[0] as f32 * (1.0 - a) + 255.0 * a) as u8;
                    p[1] = (p[1] as f32 * (1.0 - a)) as u8;
                    p[2] = (p[2] as f32 * (1.0 - a)) as u8;
                }
            }
        }
    }
    if let Some(c) = crop {
        // draw the auto-crop frame
        let (w, h) = (img.width as f64, img.height as f64);
        let (x0, y0, x1, y1) = ((c[0] * w) as usize, (c[1] * h) as usize, ((c[0] + c[2]) * w) as usize, ((c[1] + c[3]) * h) as usize);
        for y in y0..y1.min(img.height) {
            for x in x0..x1.min(img.width) {
                if y == y0 || y + 1 == y1 || x == x0 || x + 1 == x1 {
                    img.data[y * img.width + x] = [255, 255, 255, 255];
                }
            }
        }
    }
    Ok(img)
}

fn apply_auto(s: &mut DevelopSettings, src: &Rgb32f, info: &SourceInfo) {
    let a = lightcraft_pipeline::auto::auto_tone(src, info, s);
    s.light.exposure = a.exposure;
    s.light.contrast = a.contrast;
    s.light.highlights = a.highlights;
    s.light.shadows = a.shadows;
    s.light.whites = a.whites;
    s.light.blacks = a.blacks;
    s.color.vibrance = a.vibrance;
    s.color.saturation = a.saturation;
}

/// `dir/<stem>-<suffix>.<ext>`, then `-2`, `-3`… (the candidates for a merge's output).
fn output_names(first: &str, suffix: &str, ext: &'static str) -> impl Iterator<Item = std::path::PathBuf> {
    let p = std::path::Path::new(first);
    let dir = p.parent().map(|d| d.to_path_buf()).unwrap_or_default();
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Merge".into());
    let suffix = suffix.to_string();
    (1u64..).map(move |k| dir.join(if k == 1 { format!("{stem}-{suffix}.{ext}") } else { format!("{stem}-{suffix}-{k}.{ext}") }))
}

/// Parse `merge.*` command parameters into a kind and finishing options.
pub fn parse(id: &str, p: &Value) -> Result<(MergeKind, MergeFinish)> {
    let bad = |m: String| EngineError::BadParams { cmd: id.into(), msg: m };
    let deghost: Deghost = serde_json::from_value(p.get("deghost").cloned().unwrap_or(json!("none"))).map_err(|e| bad(format!("deghost: {e}")))?;
    let hdr = HdrOptions { align: p.get("align").and_then(Value::as_bool).unwrap_or(true), deghost };
    let projection: Projection =
        serde_json::from_value(p.get("projection").cloned().unwrap_or(json!("auto"))).map_err(|e| bad(format!("projection: {e}")))?;
    let pano = PanoOptions {
        projection,
        boundary_warp: p.get("boundaryWarp").and_then(Value::as_f64).unwrap_or(0.0).clamp(0.0, 100.0),
        auto_crop: p.get("autoCrop").and_then(Value::as_bool).unwrap_or(false),
        fill_edges: p.get("fillEdges").and_then(Value::as_bool).unwrap_or(false),
        // the photos' own resolution unless asked (held to what fits in memory when it runs)
        max_megapixels: p.get("maxMegapixels").and_then(Value::as_f64).filter(|v| *v > 0.0).unwrap_or(MAX_MEGAPIXELS).min(MAX_MEGAPIXELS),
    };
    let kind = match id {
        "merge.stack" => {
            let mode = serde_json::from_value(p.get("mode").cloned().unwrap_or(json!("focus"))).map_err(|e| bad(format!("mode: {e}")))?;
            let align = p
                .get("align")
                .map(|a| a.as_bool().ok_or_else(|| bad("Expected a boolean for align".into())))
                .transpose()?
                .unwrap_or(mode != stacking::Mode::StarTrails);
            let dark_frame =
                serde_json::from_value(p.get("darkFrame").cloned().unwrap_or(Value::Null)).map_err(|e| bad(format!("darkFrame: {e}")))?;
            let gap_pixels = serde_json::from_value(p.get("gapPixels").cloned().unwrap_or(json!(0))).map_err(|e| bad(format!("gapPixels: {e}")))?;
            let trail_decay =
                serde_json::from_value(p.get("trailDecay").cloned().unwrap_or(json!(0))).map_err(|e| bad(format!("trailDecay: {e}")))?;
            let strokes = serde_json::from_value(p.get("strokes").cloned().unwrap_or(json!([]))).map_err(|e| bad(format!("strokes: {e}")))?;
            let disabled = serde_json::from_value(p.get("disabled").cloned().unwrap_or(json!([]))).map_err(|e| bad(format!("disabled: {e}")))?;
            MergeKind::Stack { options: stacking::Options { mode, align, dark_frame, gap_pixels, trail_decay, strokes, disabled } }
        }
        "merge.hdr" => MergeKind::Hdr { hdr },
        "merge.panorama" => MergeKind::Panorama { pano },
        _ => MergeKind::HdrPanorama { hdr, pano, bracket: p.get("bracket").and_then(Value::as_u64).unwrap_or(0) as usize },
    };
    let finish = MergeFinish {
        master: serde_json::from_value(p.get("master").cloned().unwrap_or(json!("auto"))).map_err(|e| bad(format!("master: {e}")))?,

        auto_settings: p.get("autoSettings").and_then(Value::as_bool).unwrap_or(true),
        stack: p.get("stack").and_then(Value::as_bool).unwrap_or(false),
        sequence: p.get("sequence").map(|v| v.as_bool().ok_or_else(|| bad("Expected a boolean for sequence".into()))).transpose()?.unwrap_or(false),
        show_overlay: p.get("showOverlay").and_then(Value::as_bool).unwrap_or(false),
    };
    Ok((kind, finish))
}

impl Session {
    /// Plan a merge of `ids` (catalog order of the given ids is kept). A photo named more than once is merged once
    /// (issue #1947): it adds nothing to the merge, and each copy would be decoded and held in memory.
    pub fn plan_merge(&self, kind: MergeKind, finish: MergeFinish, ids: &[PhotoId], preview: bool) -> Result<MergeJob> {
        let mut sources = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for id in ids.iter().filter(|id| seen.insert(**id)) {
            let p = self.catalog.photo(*id).ok_or(lightcraft_catalog::CatalogError::NoPhoto(*id))?;
            match &p.source {
                Source::File { path } => sources.push((*id, path.clone())),
                Source::Demo { .. } => return Err(EngineError::Other(format!("{} is a demo photo; Photo Merge needs photo files", p.file_name))),
            }
        }
        if sources.len() < kind.min_photos() {
            return Err(EngineError::Other(format!("select at least {} photos to merge", kind.min_photos())));
        }
        if finish.sequence && !matches!(&kind,MergeKind::Stack{options} if options.mode==stacking::Mode::StarTrails) {
            return Err(EngineError::Other("PNG sequence export requires star trails".into()));
        }
        if let MergeKind::Stack { options } = &kind {
            if sources.len() != ids.len() {
                return Err(EngineError::Other("Remove duplicate source IDs before stacking".into()));
            }
            options.light_indices(sources.len()).map_err(|e| EngineError::Other(e.to_string()))?;
        }
        let read: ByteReader = match &self.media.file_bytes {
            Some(r) => r.clone(),
            None => Arc::new(|path: &str| std::fs::read(path).map_err(|e| format!("{path}: {e}"))),
        };
        let (project, read) = project::capture(self, &kind, &finish, &sources, read);
        Ok(MergeJob { kind, finish, sources, preview: preview.then_some(PREVIEW_EDGE), inspect_source: None, read, project })
    }

    /// Write a finished (non-preview) merge next to its first source, import it, select it and
    /// apply Auto Settings / the auto crop. Returns `{id, path, …info}`.
    pub fn finish_merge(&mut self, job: &MergeJob, out: MergeOutput) -> Result<Value> {
        let first_idx = match &job.kind {
            MergeKind::Stack { options } => options.light_indices(job.sources.len()).map_err(|e| EngineError::Other(e.to_string()))?[0],
            _ => 0,
        };
        let first = &job.sources.get(first_idx).ok_or_else(|| EngineError::Other("nothing merged".into()))?.1;
        let output_hash = lightcraft_preview::hash_bytes(&out.master_bytes).to_string();
        // Import deduplicates by content. Reuse an existing merge only while its live source has
        // matching bytes; stale, missing or deleted rows fail before another file is published.
        let candidates: Vec<(PhotoId, String, bool)> = self
            .catalog
            .photos()
            .filter_map(|p| {
                if p.content_hash.as_deref() != Some(output_hash.as_str()) {
                    return None;
                }
                let Source::File { path } = &p.source else { return None };
                Some((p.id, path.clone(), p.deleted))
            })
            .collect();
        let valid_existing = candidates
            .iter()
            .find(|(_, path, deleted)| {
                if *deleted {
                    return false;
                }
                let bytes = match &self.media.file_bytes {
                    Some(read) => read(path).ok(),
                    None => std::fs::read(path).ok(),
                };
                bytes.is_some_and(|bytes| lightcraft_preview::hash_bytes(&bytes).to_string() == output_hash)
            })
            .cloned();
        let (id, path, reused) = if let Some((id, path, _)) = valid_existing {
            (id, path, true)
        } else if let Some((id, path, deleted)) = candidates.first() {
            let state = if *deleted { "deleted" } else { "missing or changed" };
            return Err(EngineError::Other(format!(
                "existing merge result {id:?} has a {state} source at {path}; relink or remove it before repeating the merge"
            )));
        } else {
            // A new file under a free name (never replacing one), complete and synced before it appears.
            let path = lightcraft_catalog::safe_file::write_new_unique(
                &mut output_names(first, job.kind.suffix(), job.finish.master.extension()),
                &out.master_bytes,
            )
            .map_err(|e| EngineError::Other(format!("could not write the merged master next to {first}: {e}")))?
            .to_string_lossy()
            .to_string();
            let report = match project::import(self, &path, &job.project) {
                Ok(report) => report,
                Err(e) => {
                    let _ = std::fs::remove_file(&path);
                    return Err(e);
                }
            };
            if let Some(id) = report.imported.first().copied().map(PhotoId) {
                (id, path, false)
            } else {
                let _ = std::fs::remove_file(&path);
                return Err(EngineError::Other(format!("the merged file {path} could not be imported: {:?}", report.failed)));
            }
        };
        if !reused && job.finish.stack {
            let sources: Vec<PhotoId> = job.participants().map_err(EngineError::Other)?.into_iter().map(|i| job.sources[i].0).collect();
            if let Some(op) = self.catalog.stack_with_ops(id, &sources) {
                self.commit("Stack with Sources", op)?;
            }
        }
        self.selection = crate::Selection::single(id);
        if !reused && job.finish.auto_settings {
            self.execute("develop.auto", &json!({}))?;
        }
        if !reused
            && let Some(c) = out.crop
            && let Some(d) = self.develop_of(id)
        {
            let mut d = (*d).clone();
            d.crop.geometry.rect = lightcraft_geom::Rect::from_xywh(c[0], c[1], c[2], c[3]);
            self.set_develop(id, d, "Auto Crop")?;
        }
        let mut info = out.info;
        info["id"] = json!(id.0);
        info["path"] = json!(path);
        info["bytes"] = json!(out.master_bytes.len());
        info["reused"] = json!(reused);
        Ok(info)
    }

    /// Plan, run and finish a merge synchronously (CLI, MCP, control channel).
    pub fn merge_now(&mut self, kind: MergeKind, finish: MergeFinish, ids: &[PhotoId]) -> Result<Value> {
        let job = self.plan_merge(kind, finish, ids, false)?;
        let out = job.run(&|_, _| true).map_err(EngineError::Other)?;
        self.finish_merge(&job, out)
    }
}
