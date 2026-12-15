//! Thumbnail work goes to the shared runtime scheduler. The separate native display
//! worker receives a single job with no UI or window handles.
use lightcraft_engine::{
    RenderJob, Session,
    catalog::PhotoId,
    media::{QuickJob, RenderResult},
    pipeline::{DeepSamples, OutputDepth, OutputSpace, PixelWindow, Quality},
};
use lightcraft_workspace_api::{DisplayMode, DisplayPixels, PrecisionRequest, Thumbnail};

/// Hand the scheduler its ordinary jobs, preserving embedded previews,
/// monitor transforms, cache keys and cancellation. Never run a second queue.
pub struct ThumbnailPlan {
    pub job: RenderJob,
    pub quick: Option<QuickJob>,
    pub embedded_is_final: bool,
}

pub fn thumbnail(session: &mut Session, request: Thumbnail, needs_stand_in: bool) -> Option<ThumbnailPlan> {
    if request.photo.library != session.library_generation() || request.long_edge == 0 {
        return None;
    }
    let id = PhotoId(request.photo.id);
    let job = session.thumb_job(id, request.long_edge)?;
    let quick = if needs_stand_in { session.quick_thumb_job(&job) } else { None };
    let embedded_is_final = quick.is_some() && session.catalog.photo(id).is_some_and(|photo| session.embedded_thumb_is_final(photo));
    Some(ThumbnailPlan { job, quick, embedded_is_final })
}

/// A photo id and a cache generation can both repeat in another library.
/// The render key also incorporates settings, output size and the requested crop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrecisionKey {
    request: PrecisionRequest,
    generation: u64,
    source: Option<u128>,
    edit: u64,
}

pub struct PrecisionJob {
    key: PrecisionKey,
    job: RenderJob,
}

pub fn precision(s: &mut Session, request: PrecisionRequest) -> Result<PrecisionJob, String> {
    let PrecisionRequest { photo, mode, size: [w, h], origin: [x, y], extent: [width, height] } = request;
    if photo.library != s.library_generation()
        || w.max(h) > 65536
        || width.max(height) > 8192
        || width == 0
        || height == 0
        || width > w.saturating_sub(x)
        || height > h.saturating_sub(y)
        || mode == DisplayMode::Standard
    {
        return Err("This image area is unavailable in high precision".into());
    }
    let id = PhotoId(photo.id);
    let mut job = if (w, h) == (width, height) {
        s.render_job(id, w, h, false, true)
    } else {
        s.region_job(id, w, h, PixelWindow { x, y, w: width, h: height }, true)
    }
    .ok_or("This image area is unavailable in high precision")?;
    if mode == DisplayMode::Hdr && !job.settings.hdr.enabled {
        return Err("Enable HDR editing for this photo to use HDR display".into());
    }
    job.request.depth = if mode == DisplayMode::Hdr { OutputDepth::F32Hdr } else { OutputDepth::U16 };
    job.request.quality = Quality::Full;
    job.request.space = OutputSpace::DisplayP3;
    let key = PrecisionKey { request, generation: job.cache_generation, source: job.source_key.map(|k| k.0), edit: job.key };
    Ok(PrecisionJob { key, job })
}

/// Only the packed surface and an optional decoded source survive the worker.
/// Neither of the pipeline's full-sized output buffers crosses back to the host.
pub struct Ready<T> {
    key: PrecisionKey,
    pixels: T,
    source: Option<Box<RenderResult>>,
}

impl PrecisionJob {
    pub fn key(&self) -> PrecisionKey {
        self.key
    }

    pub fn render<T>(self, pack: impl FnOnce(usize, usize, DisplayPixels<'_>) -> Result<T, String>) -> Result<Ready<T>, String> {
        let mut result = self.job.run();
        let image = result.rendered.as_mut().map_err(|e| e.clone())?;
        let deep = image.deep.take().ok_or("No high-depth rendition was returned")?;
        if deep.space != OutputSpace::DisplayP3 {
            return Err("The preview is outside the requested display space".into());
        }
        let samples = match (self.key.request.mode, &deep.samples) {
            (DisplayMode::P3, DeepSamples::U16(rgb)) => DisplayPixels::DisplayP3(rgb),
            (DisplayMode::Hdr, DeepSamples::F32(rgb)) => DisplayPixels::ExtendedLinearP3(rgb),
            _ => return Err("The preview sample format does not match the native surface".into()),
        };
        // Keep only the decode metadata needed by cache_source_read_only. Drop
        // the redundant SDR image before allocating the native upload buffer.
        image.image.data = Vec::new();
        image.image.width = 0;
        image.image.height = 0;
        let pixels = pack(deep.width, deep.height, samples)?;
        let source = result.loaded.is_some().then(|| Box::new(result));
        Ok(Ready { key: self.key, pixels, source })
    }
}

impl<T> Ready<T> {
    /// A late frame must not teach the current catalog about a different file.
    /// Check against the job for the current view, before both cache and upload.
    pub fn accept(self, s: &mut Session, current: PrecisionKey) -> Option<T> {
        if self.key != current || self.key.request.photo.library != s.library_generation() || self.key.generation != s.media.rendered.generation() {
            return None;
        }
        if let Some(result) = self.source {
            s.cache_source_read_only(&result);
        }
        Some(self.pixels)
    }
}
