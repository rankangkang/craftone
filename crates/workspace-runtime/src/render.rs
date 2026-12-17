//! A single scheduler for native jobs, inline rendering and browser workers.
//! The host packs CPU images on the worker and owns all texture handles.
use lightcraft_engine::{
    Session,
    catalog::{self, PhotoId},
    develop,
    display::Display,
    media::{JobPool, QuickJob, RenderJob, RenderResult, next_tick},
    pipeline::{self, StageCache, geometry::Frame},
};
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    Thumb(PhotoId),
    /// A thumbnail's stand-in (embedded preview of an unedited raw).
    ThumbQuick(PhotoId),
    Main,
    /// The loupe zoomed past what `Main` can hold: the window of the frame that is on screen,
    /// rendered at the zoom scale and drawn over `Main` (see `crate::region`).
    Region,
    /// The Before side of a Before/After view zoomed the same way (see [`Slot::Region`]).
    RegionBefore,
    /// The loupe's stand-in until `Main` has the photo.
    Preview,
    Before,
    Compare(u8),
    /// Compare or Reference zoomed past what `Compare(i)` holds: the window of pane `i`'s frame
    /// that is on screen, drawn over it (see `crate::region` and `panels::compare`).
    CompareRegion(u8),
    /// Background preparation of a neighbouring photo (no texture: its decoded source and view
    /// render are cached by the engine). 0 = next, 1 = previous.
    Prefetch(u8),
    /// The loupe's stand-in for a photo the user is likely to step to next (the camera JPEG of an
    /// unedited raw, or a cached render), made ahead in the direction of travel so a step shows it
    /// at once: `Renderer::request_quick` takes the texture over into [`Slot::Preview`].
    QuickAhead(u8),
    /// The loupe zoomed in on an unedited raw: its camera JPEG at full size, drawn under the window
    /// render until that arrives (a focus check at 100 % without waiting for the raw).
    QuickFull,
    /// A variant thumbnail (profile / preset browsers), by its job key ([`Session::variant_job`]).
    /// Kept in a bounded LRU (`VARIANT_TEXTURES`).
    Variant(u64),
    /// The loupe while hovering a preset or profile: the photo with the hovered look (nothing is
    /// committed).
    Hover,
    /// An import candidate's thumbnail in the import review dialog (by index).
    Import(u32),
    /// The second window's view of the active photo.
    Second,
    /// A slideshow slide (the one up, the one fading out, the next ones prepared in advance; see
    /// `crate::panels::slideshow`): a photo's, or a title screen.
    Slide(lightcraft_engine::slideshow::Item),
    /// The small composed slide in Settings ▸ Slideshow (the active photo with the layout being
    /// edited).
    SlidePreview,
    /// A slider drag's live HDR histogram: a small full-quality render of an HDR edit, beside the
    /// drafts (which have no HDR histogram), with no texture (`Renderer::live_hdr_histogram`).
    HdrHistogram,
    /// Input of the selected Tone Curve. Strict request identity, no displayed texture.
    CurveHistogram,
    /// A small render of the loupe's photo that the scopes under the histogram measure
    /// (`Renderer::scope_frame`), in the colour space they measure in
    /// (`crate::state::UiState::scope_space`); no texture. Never converted for the display
    /// profile: the scopes read the photo's values in that space.
    Scopes,
}

impl Slot {
    /// An interactive view of the open photo: slider drags redo only the stages they feed, and a
    /// draft that finishes late still replaces older pixels.
    pub fn is_view(self) -> bool {
        matches!(self, Slot::Main | Slot::Region | Slot::RegionBefore | Slot::Before | Slot::Hover | Slot::HdrHistogram | Slot::Scopes)
    }
}
/// The photo's own pixels as it is shown: its size after the crop and the user's rotation (what
/// 100 % zoom and the render size limit are measured against), at least 1 × 1.
pub fn output_px(frame: &Frame) -> [usize; 2] {
    let (w, h) = frame.native_size();
    let px = |v: f64| if v.is_finite() { v.round().clamp(1.0, 1e9) as usize } else { 1 };
    [px(w), px(h)]
}

/// Render dimensions at a rounded long edge, preserving the frame's aspect to rounding.
pub fn render_size(edge: usize, aspect: f32) -> (usize, usize) {
    let short = |a: f32| ((edge as f32 / a).round() as usize).max(1);
    if aspect >= 1.0 { (edge, short(aspect)) } else { (short(1.0 / aspect), edge) }
}

pub fn geometry_look(settings: &develop::DevelopSettings) -> u64 {
    let geometry = develop::DevelopSettings {
        crop: settings.crop,
        orientation: settings.orientation,
        geometry: settings.geometry.clone(),
        optics: settings.optics,
        disabled_sections: settings.disabled_sections.iter().filter(|s| matches!(s.as_str(), "geometry" | "optics")).cloned().collect(),
        ..Default::default()
    };
    geometry.hash64()
}
/// Runs render jobs outside this thread's job pool (the browser build: Web Workers, each with its
/// own wasm instance). The `Renderer` keeps the queue (priorities, per-slot de-duplication) and
/// hands jobs over one at a time.
pub trait RenderOffload {
    /// Start `job` if an executor is free; otherwise give it back (`Some`: it stays queued).
    fn try_start(&mut self, slot: Slot, job: RenderJob) -> Option<RenderJob>;
    /// Finished jobs since the last call: (slot, result, run time in ms).
    fn finished(&mut self) -> Vec<(Slot, RenderResult, f64)>;
}

/// A job's result as the pool hands it back: the render and its texture pixels, converted on the
/// worker (`None` for prefetches and failures). A 10 MP zoom window's conversion took a few ms of
/// the UI thread on every slider step.
pub struct Finished<T> {
    pub look: Option<(u64, bool)>,
    pub result: RenderResult,
    pub color: Option<T>,
    full_res: bool,
}

/// Sampling inputs travel with the job, including late drafts and offloaded renders.
pub struct PhotoSampling {
    settings: Arc<develop::DevelopSettings>,
    request: pipeline::RenderRequest,
    info: pipeline::SourceInfo,
    source: Option<(usize, usize, bool)>,
    photo: bool,
}

impl PhotoSampling {
    pub fn new(job: &RenderJob) -> Self {
        let source = match &job.source {
            lightcraft_engine::media::SourceRef::Loaded(s) => Some((s.image.width, s.image.height, s.from_proxy || s.reduced)),
            _ => None,
        };
        let info = match &job.source {
            lightcraft_engine::media::SourceRef::Loaded(s) => s.info_or(job.info.clone()),
            _ => job.info.clone(),
        };
        Self { settings: job.settings.clone(), request: job.request, info, source, photo: job.slide.is_none() && job.preview_cut.is_none() }
    }

    pub fn full_res(&self, r: &RenderResult) -> bool {
        if !self.photo || r.quick.is_some() {
            return false;
        }
        let source = r.loaded.as_ref();
        let Some((w, h, proxy)) = source.map(|s| (s.image.width, s.image.height, s.from_proxy || s.reduced)).or(self.source) else { return false };
        if proxy || w == 0 || h == 0 {
            return false;
        }
        let info = source.map_or_else(|| self.info.clone(), |s| s.info_or(self.info.clone()));
        // A small original can fit in Thumb or Preview without losing any pixels. The cache
        // level alone is not proof of reduction; require its known native size at those levels.
        if info.native_long.is_some_and(|n| n > w.max(h)) || (r.level != lightcraft_engine::SourceLevel::Full && info.native_long != Some(w.max(h))) {
            return false;
        }
        let frame = pipeline::geometry::Frame::with_lens(w, h, &self.settings, self.request.apply_crop, info.lens.as_ref());
        let (fw, fh) = frame.fit(self.request.max_w, self.request.max_h);
        // Match the loupe's rounded long edge and aspect-derived short edge: rounding each
        // fractional crop side independently can differ from the requested render by a pixel.
        let [nw, nh] = output_px(&frame);
        let native = render_size(nw.max(nh), frame.aspect() as f32);
        let expected = self.request.window.map_or((fw, fh), |win| {
            let win = win.clamped(fw, fh);
            (win.w, win.h)
        });
        // a render that stayed on the GPU holds an empty image: its size is the frame's
        let size = r.frame.as_ref().map(|f| (f.width, f.height)).or_else(|| r.rendered.as_ref().ok().map(|x| (x.image.width, x.image.height)));
        (fw, fh) == native && r.rendered.is_ok() && size == Some(expected)
    }
}

/// Immutable identity captured when a request is submitted, not when its result is collected.
pub struct Requested {
    pub photo: Option<PhotoId>,
    pub look: Option<(u64, bool)>,
    pub id: u64,
    pub source: Option<catalog::Source>,
}

struct Queued {
    pub slot: Slot,
    pub priority: u32,
    seq: u64,
    job: RenderJob,
}
/// How far over the budget the open photo's window and before caches may run before they are cut.
const HARD_FACTOR: usize = 4;

/// Which stage caches to clear, in order, so that the rest fit `budget` bytes.
///
/// What nothing is looking at goes first, the cheapest to rebuild and least reused first (hover,
/// compare, second window, background work). The open photo's own views are what a slider drag
/// reuses on every tick, and a cache cleared every frame is rebuilt every frame (a drag on a
/// 2800 px canvas got 3.6x slower), so they stay — counted and reported — up to
/// [`HARD_FACTOR`] times the budget; past that (a runaway: 8:1 on a huge canvas, both sides of
/// Before/After) the before side's and the zoom window's go, the before side first. The
/// whole-frame view's cache is never named. Empty caches are never named.
pub fn stage_trim_order(sizes: &[(Slot, usize)], budget: usize) -> Vec<Slot> {
    let idle_rank = |s: Slot| match s {
        Slot::Hover => 0,
        Slot::Compare(_) | Slot::CompareRegion(_) => 2,
        Slot::Second => 3,
        _ => 5,
    };
    let view_rank = |s: Slot| match s {
        Slot::RegionBefore => Some(0),
        Slot::Before => Some(1),
        Slot::Region => Some(2),
        _ => None,
    };
    let is_view = |s: Slot| matches!(s, Slot::Main) || view_rank(s).is_some();
    let mut held: usize = sizes.iter().map(|(_, b)| *b).fold(0, usize::saturating_add);
    let mut out = Vec::new();
    let mut idle: Vec<(Slot, usize)> = sizes.iter().copied().filter(|(s, b)| *b > 0 && !is_view(*s)).collect();
    idle.sort_by_key(|(s, _)| idle_rank(*s));
    for (slot, bytes) in idle {
        if held <= budget {
            break;
        }
        held = held.saturating_sub(bytes);
        out.push(slot);
    }
    let hard = budget.saturating_mul(HARD_FACTOR);
    let mut views: Vec<(Slot, usize, u8)> = sizes.iter().filter_map(|(s, b)| view_rank(*s).filter(|_| *b > 0).map(|r| (*s, *b, r))).collect();
    views.sort_by_key(|(_, _, r)| *r);
    for (slot, bytes, _) in views {
        if held <= hard {
            break;
        }
        held = held.saturating_sub(bytes);
        out.push(slot);
    }
    out
}

/// The share of the memory budget the per-view stage caches (the loupe's, the zoom window's, the
/// before / hover renders') may hold together before the idle ones are cleared (see
/// [`stage_trim_order`] for the open photo's own): they are the decoded-image sized buffers that the
/// engine's own caches do not count.
pub const STAGE_BUDGET_SHARE: usize = 4;

pub trait Pack: 'static {
    type Image: Send + 'static;
    fn pack(result: &RenderResult) -> Option<Self::Image>;
}
type Completed<T> = (Slot, RenderResult, Option<T>, Option<(u64, bool)>, bool, f64);
pub struct Accepted {
    pub source: Option<catalog::Source>,
    pub look: Option<(u64, bool)>,
}

pub struct Schedule<P: Pack> {
    binding: Option<(u64, std::sync::Weak<lightcraft_engine::media::PreviewCache>, u64)>,
    pub requests: HashMap<Slot, Requested>,
    offload_looks: HashMap<u64, ((u64, bool), PhotoSampling)>,
    shown_ids: HashMap<Slot, u64>,
    pub epoch: u64,
    pool: JobPool<Slot, Finished<P::Image>>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
    offload: Option<Box<dyn RenderOffload>>,
    queue: Vec<Queued>,
    seq: u64,
    pub pending: HashMap<Slot, (u64, u32)>,
    pub stages: HashMap<Slot, Arc<StageCache>>,
    pub stages_trimmed: u64,
}
impl<P: Pack> Schedule<P> {
    pub fn default_workers() -> usize {
        if cfg!(target_arch = "wasm32") { 0 } else { JobPool::<Slot, Finished<P::Image>>::default_threads().min(6) }
    }
    pub fn new(threads: usize) -> Self {
        Self {
            binding: None,
            pool: JobPool::new(threads),
            wake: None,
            offload: None,
            seq: 0,
            epoch: 0,
            requests: HashMap::new(),
            offload_looks: HashMap::new(),
            shown_ids: HashMap::new(),
            queue: Vec::new(),
            pending: HashMap::new(),
            stages: HashMap::new(),
            stages_trimmed: 0,
        }
    }
    pub fn current(&self, session: &Session) -> bool {
        let cache = &session.media.rendered;
        self.binding.as_ref().is_none_or(|(library, old, generation)| {
            *library == session.library_generation() && old.as_ptr() == Arc::as_ptr(cache) && *generation == cache.generation()
        })
    }

    pub fn bind(&mut self, session: &Session) {
        if !self.current(session) {
            self.reset()
        }
        if self.binding.is_none() {
            let cache = &session.media.rendered;
            self.binding = Some((session.library_generation(), Arc::downgrade(cache), cache.generation()));
        }
    }
    pub fn reset(&mut self) {
        self.binding = None;
        self.requests.clear();
        self.offload_looks.clear();
        self.shown_ids.clear();
        self.epoch = next_tick();
        self.pool.reprioritize(|_, _| None);
        self.stages.clear();
        self.pending.clear();
        self.queue.clear();
    }
    pub fn trim_stages(&mut self, budget: usize) {
        let sizes: Vec<(Slot, usize)> = self.stages.iter().map(|(slot, c)| (*slot, c.bytes() + lightcraft_engine::gpu::stage_bytes(c))).collect();
        for slot in stage_trim_order(&sizes, budget) {
            if let Some(c) = self.stages.get(&slot) {
                c.clear();
                self.stages_trimmed += 1;
            }
        }
    }
    /// Make the image ready for `display` (on the worker thread).
    pub fn pack(mut r: RenderResult, display: &Option<Arc<lightcraft_engine::display::Display>>) -> Finished<P::Image> {
        if let Some(d) = display {
            lightcraft_engine::display::present(&mut r, d);
        }
        let color = P::pack(&r);
        Finished { look: None, result: r, color, full_res: false }
    }

    pub fn shutdown(&mut self, timeout: std::time::Duration) -> bool {
        self.queue.clear();
        self.pool.shutdown(timeout)
    }
    pub fn live_workers(&self) -> usize {
        self.pool.live_workers()
    }
    pub fn run_inline(&mut self, limit: usize) -> usize {
        self.pool.run_inline(limit)
    }
    pub fn wait(&mut self, timeout: std::time::Duration) -> bool {
        self.pool.wait(timeout)
    }
    pub fn native_queued(&self) -> usize {
        self.pool.queued()
    }
    pub fn offload_queued(&self) -> usize {
        self.queue.len()
    }
    pub fn clear_offload_queue(&mut self) {
        self.queue.clear()
    }
    pub fn set_offload(&mut self, offload: Option<Box<dyn RenderOffload>>) {
        self.offload = offload
    }
    pub fn offloaded(&self) -> bool {
        self.offload.is_some()
    }
    pub fn active_offloads(&self) -> usize {
        self.offload_looks.len()
    }
    pub fn replace_workers(&mut self, threads: usize) {
        self.pool = JobPool::new(threads);
        if let Some(wake) = self.wake.clone() {
            self.pool.set_wake(wake);
        }
    }
    pub fn set_wake(&mut self, wake: Arc<dyn Fn() + Send + Sync>) {
        self.pool.set_wake(wake.clone());
        self.wake = Some(wake);
    }
    pub fn next_native(&mut self) -> Option<(Slot, Finished<P::Image>, f64)> {
        self.pool.try_recv().map(|done| (done.slot, done.result, done.ms))
    }

    pub fn forget(&mut self, slot: Slot) {
        self.pending.remove(&slot);
        self.requests.remove(&slot);
    }
    fn retain(&mut self, keep: impl Fn(&Slot) -> bool) {
        self.pool.reprioritize(|slot, p| keep(slot).then_some(p));
        self.queue.retain(|q| keep(&q.slot));
        self.pending.retain(|s, _| keep(s));
        self.requests.retain(|s, _| keep(s));
    }
    pub fn retain_imports(&mut self, keep: &std::collections::HashSet<u32>) {
        self.retain(|s| !matches!(s,Slot::Import(i) if !keep.contains(i)));
    }
    pub fn retain_slides(&mut self, keep: &[lightcraft_engine::slideshow::Item]) {
        self.retain(|s| !matches!(s,Slot::Slide(id) if !keep.contains(id)));
    }
    pub fn evict_variants(&mut self, now: u64, used: &HashMap<u64, u64>) {
        let stale = |used: Option<&u64>| used.is_none_or(|f| now.saturating_sub(*f) > 2);

        let dropped = self.pool.reprioritize(|s, p| match s {
            Slot::Variant(k) if stale(used.get(k)) => None,
            _ => Some(p),
        });
        for s in dropped {
            self.pending.remove(&s);
            self.requests.remove(&s);
        }
        let requests = &mut self.requests;
        let pending = &mut self.pending;
        self.queue.retain(|q| match q.slot {
            Slot::Variant(k) if stale(used.get(&k)) => {
                pending.remove(&q.slot);
                requests.remove(&q.slot);
                false
            }
            _ => true,
        });
    }
    pub fn evict_thumbs(&mut self, keep: &std::collections::HashSet<PhotoId>) -> Vec<(Slot, Option<Requested>)> {
        let dropped = self.pool.reprioritize(|s, p| match s {
            Slot::Thumb(id) | Slot::ThumbQuick(id) if !keep.contains(id) && p <= 11 => None,
            _ => Some(p),
        });
        let mut gone = Vec::new();
        for s in dropped {
            self.pending.remove(&s);
            gone.push((s, self.requests.remove(&s)));
        }
        let requests = &mut self.requests;
        let pending = &mut self.pending;
        self.queue.retain(|q| match q.slot {
            Slot::Thumb(id) if !keep.contains(&id) && q.priority <= 10 => {
                pending.remove(&q.slot);
                gone.push((q.slot, requests.remove(&q.slot)));
                false
            }
            _ => true,
        });

        gone
    }
    /// Keep the original closure and identity. A job already running or
    /// completed must never be restarted by a change in scroll position.
    pub fn promote_quick(&mut self, slot: Slot, key: u64, priority: u32) -> bool {
        let Some((k, p)) = self.pending.get_mut(&slot) else { return false };
        if *k != key || *p == priority {
            return false;
        }
        let mut queued = false;
        self.pool.reprioritize(|s, old| {
            if *s == slot {
                queued = true;
                Some(priority)
            } else {
                Some(old)
            }
        });
        if queued {
            *p = priority
        }
        queued
    }
    pub fn is_queued(&self, slot: Slot) -> bool {
        self.queue.iter().any(|q| q.slot == slot) || self.pool.is_queued(slot)
    }

    pub fn request(&mut self, slot: Slot, mut job: RenderJob, priority: u32, display: Option<Arc<Display>>) {
        self.pending.insert(slot, (job.key, priority));
        job.request_id = next_tick();
        self.requests.insert(
            slot,
            Requested {
                photo: Some(job.photo),
                look: Some((geometry_look(&job.settings), job.request.apply_crop)),
                id: job.request_id,
                source: Some(job.origin.clone()),
            },
        );
        // (an offload keeps its own per-view stage caches; the flag tells it to)
        let job = if slot.is_view() || slot == Slot::CurveHistogram { job.with_stages(self.stages.entry(slot).or_default().clone()) } else { job };
        if self.offload.is_some() {
            self.seq += 1;
            self.queue.retain(|q| q.slot != slot);
            self.queue.push(Queued { slot, priority, seq: self.seq, job });
            self.dispatch(); // an idle worker starts now rather than next frame
            return;
        }
        let key = job.key;
        let background = matches!(slot, Slot::Thumb(_) | Slot::ThumbQuick(_) | Slot::Prefetch(_));
        // (the scopes measure their own colour space's values: their render is never converted for the display)
        let display = if slot == Slot::Scopes { None } else { display };
        self.pool.submit(
            slot,
            key,
            priority,
            Box::new(move || {
                let look = Some((geometry_look(&job.settings), job.request.apply_crop));
                let sampling = PhotoSampling::new(&job);
                let run = || if background { lightcraft_engine::memory::in_background(|| job.run()) } else { job.run() };
                let mut done = Self::pack(run(), &display);
                done.full_res = sampling.full_res(&done.result);
                Finished { look, ..done }
            }),
        );
    }

    pub fn quick(&mut self, slot: Slot, mut job: QuickJob, priority: u32, source: Option<catalog::Source>, display: Option<Arc<Display>>) {
        self.pending.insert(slot, (job.key, priority));
        job.request_id = next_tick();
        self.requests.insert(
            slot,
            Requested {
                photo: Some(job.photo),
                look: job.small.as_ref().map(|j| (geometry_look(&j.settings), j.request.apply_crop)),
                id: job.request_id,
                source,
            },
        );
        let key = job.key;
        let background = matches!(slot, Slot::QuickAhead(_));
        self.pool.submit(
            slot,
            key,
            priority,
            Box::new(move || {
                let run = || if background { lightcraft_engine::memory::in_background(|| job.run()) } else { job.run() };
                Self::pack(run(), &display)
            }),
        );
    }

    pub fn title(&mut self, slot: Slot, compose: Arc<lightcraft_engine::slide_title::TitleCompose>, priority: u32, display: Option<Arc<Display>>) {
        let key = compose.key();
        self.pending.insert(slot, (key, priority));
        let request_id = next_tick();
        self.requests.insert(slot, Requested { photo: None, look: None, id: request_id, source: None });
        self.pool.submit(slot, key, priority, Box::new(move || Self::pack(compose.result(request_id), &display)));
    }
    pub fn prefetch(&mut self, slot: Slot, mut job: RenderJob, priority: u32) {
        self.pending.insert(slot, (job.key, priority));
        job.request_id = next_tick();
        self.requests.insert(
            slot,
            Requested {
                photo: Some(job.photo),
                look: Some((geometry_look(&job.settings), job.request.apply_crop)),
                id: job.request_id,
                source: Some(job.origin.clone()),
            },
        );
        let key = job.key;
        self.pool.submit(
            slot,
            key,
            priority,
            Box::new(move || Finished { look: None, result: lightcraft_engine::memory::in_background(|| job.run()), color: None, full_res: false }),
        );
    }
    pub fn queued(&self) -> usize {
        self.pool.queued() + self.queue.len()
    }

    /// Hand queued jobs to the offload (best first) while it has room.
    pub fn dispatch(&mut self) {
        let Some(off) = self.offload.as_mut() else { return };
        while let Some(i) = self.queue.iter().enumerate().max_by_key(|(_, q)| (q.priority, q.seq)).map(|(i, _)| i) {
            let q = self.queue.swap_remove(i);
            let identity = (q.job.request_id, ((geometry_look(&q.job.settings), q.job.request.apply_crop), PhotoSampling::new(&q.job)));
            if let Some(job) = off.try_start(q.slot, q.job) {
                self.queue.push(Queued { job, ..q });
                break;
            }
            self.offload_looks.insert(identity.0, identity.1);
        }
    }
    /// The jobs the pool and the offload finished: (slot, result, texture pixels, look, native
    /// resolution, ms).
    pub fn take_finished(&mut self, inline_ms: f64) -> Vec<Completed<P::Image>> {
        let mut finished = Vec::new();
        while let Some((slot, result, ms)) = self.next_native() {
            finished.push((slot, result.result, result.color, result.look, result.full_res, if ms > 0.0 { ms } else { inline_ms }));
        }
        if let Some(off) = self.offload.as_mut() {
            finished.extend(off.finished().into_iter().map(|(slot, r, ms)| {
                let identity = self.offload_looks.remove(&r.request_id);
                let full_res = identity.as_ref().is_some_and(|(_, sampling)| sampling.full_res(&r));
                let look = identity.map(|(look, _)| look);
                (slot, r, None, look, full_res, ms)
            }));
        }
        self.dispatch();
        finished
    }
    /// A superseded result an interactive view still takes: a draft newer than what it shows.
    fn is_newer_draft(&self, slot: Slot, r: &RenderResult) -> bool {
        slot.is_view()
            && self.requests.get(&slot).is_some_and(|q| q.photo == Some(r.photo) && r.request_id < q.id)
            && r.request_id >= self.epoch
            && self.shown_ids.get(&slot).is_none_or(|shown| r.request_id > *shown)
            && r.rendered.is_ok()
    }
    /// Drop `slot`'s job if it is still queued (a running one finishes). Returns whether one was.
    pub fn drop_queued(&mut self, slot: Slot) -> bool {
        let dropped = self.pool.reprioritize(|s, p| if *s == slot { None } else { Some(p) });
        let before = self.queue.len();
        self.queue.retain(|q| q.slot != slot);
        let any = !dropped.is_empty() || self.queue.len() != before;
        if any {
            self.pending.remove(&slot);
            self.requests.remove(&slot);
        }
        any
    }

    /// Only the current request may clear the pending slot. A superseded
    /// interactive draft can update pixels for the same photo during a drag.
    pub fn accept(&mut self, session: &mut Session, slot: Slot, r: &RenderResult, completed_look: Option<(u64, bool)>) -> Option<Accepted> {
        if !self.current(session) {
            return None;
        }
        let request = self.requests.get(&slot)?;
        if request.photo.is_some_and(|id| id != r.photo) || r.request_id < self.epoch {
            return None;
        }
        let accepted = if request.id == r.request_id {
            if self.pending.get(&slot).is_some_and(|p| p.0 != r.key) {
                return None;
            }
            let request = self.requests.remove(&slot)?;
            self.pending.remove(&slot);
            Accepted { source: request.source, look: request.look }
        } else if self.is_newer_draft(slot, r) {
            Accepted { source: None, look: completed_look }
        } else {
            return None;
        };
        session.accept(r);
        if slot.is_view() {
            self.shown_ids.insert(slot, r.request_id);
        }
        Some(accepted)
    }
}
