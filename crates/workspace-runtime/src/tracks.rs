//! Track loading and engine projection caches. No UI dependency.
use lightcraft_engine::map::mercator::LatLon;
use lightcraft_engine::{
    Session,
    map::{Bounds, Viewport, fit_bounds, track::Level},
};
use lightcraft_workspace_api::map as v;
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
pub const MAX_TICKS: usize = 5000;
const MAX_LISTED: usize = 40;
const CLIP_MARGIN: f64 = 8.0;
#[derive(Default)]
pub struct Cache {
    library: u64,
    levels: Vec<Level>,
    levels_for: Option<(u64, u8)>,
    lines: Arc<[v::TrackLines]>,
    lines_for: Option<(u64, u8, [u64; 5])>,
    pub fit_pending: bool,
    ticks: Vec<(u64, LatLon)>,
    ticks_for: Option<(u64, u64, u64)>,
    pub drawn_points: usize,
    shown_ticks: Vec<(u64, v::Point)>,
    pub level_ms: f64,
    pub clip_ms: f64,
    pending: Option<(std::sync::mpsc::Receiver<Result<lightcraft_engine::tracklog::LoadedTrack, String>>, String, Arc<AtomicBool>)>,
    menu: Option<((u64, u64, u64, usize, usize), Arc<v::TrackMenu>)>,
    recent_paths: Vec<String>,
    recent_gone: Vec<String>,
    recent_checked: Option<web_time::Instant>,
}
impl Drop for Cache {
    fn drop(&mut self) {
        self.cancel_pending();
    }
}
impl Cache {
    fn scope(&mut self, s: &Session) {
        if self.library != s.library_generation() {
            self.cancel_pending();
            self.clear_drawing();
            self.library = s.library_generation();
            self.fit_pending = false;
            self.menu = None;
        }
    }
    fn clear_drawing(&mut self) {
        self.levels.clear();
        self.levels_for = None;
        self.lines = Arc::default();
        self.lines_for = None;
        self.ticks.clear();
        self.ticks_for = None;
        self.shown_ticks.clear();
        self.drawn_points = 0;
        self.menu = None;
    }
    pub fn cancel_pending(&mut self) {
        if let Some((_, _, old)) = self.pending.take() {
            old.store(true, Ordering::Relaxed);
        }
    }
    pub fn drawn(&mut self, points: usize, ticks: Vec<(u64, v::Point)>) {
        self.drawn_points = points;
        self.shown_ticks = ticks;
    }
    pub fn check(&mut self, s: &Session, key: v::TrackKey) -> Result<(), String> {
        self.scope(s);
        if key.library != s.library_generation() || key.generation != s.map.track_generation {
            Err("The map track changed before the operation".into())
        } else {
            Ok(())
        }
    }
}
pub enum Poll {
    Idle,
    Waiting,
    Installed(String),
    Failed(String),
}
fn now_ms() -> f64 {
    static START: std::sync::OnceLock<web_time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(web_time::Instant::now).elapsed().as_secs_f64() * 1000.0
}
pub fn load(s: &mut lightcraft_engine::Session, cache: &mut Cache, path: String, title: &str) -> Result<Value, String> {
    cache.scope(s);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let (tx, rx) = std::sync::mpsc::channel();
        let guard = s.activity.start("import", title, lightcraft_engine::activity::Cancel::No);
        let file = path.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&cancel);
        std::thread::Builder::new()
            .name("tracklog-load".into())
            .spawn(move || {
                let _row = guard;
                let r = std::panic::catch_unwind(|| lightcraft_engine::tracklog::prepare_file(&file, &stop))
                    .unwrap_or_else(|_| Err("map.trackLog: internal error reading the track log".into()));
                let _ = tx.send(r);
            })
            .map_err(|e| format!("map.loadTrackLog: can't start a thread: {e}"))?;
        // the load this one replaces stops reading and preparing
        if let Some((_, _, old)) = cache.pending.replace((rx, path.clone(), cancel)) {
            old.store(true, Ordering::Relaxed);
        }
        Ok(json!({"loading": path}))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = title;
        let t = lightcraft_engine::tracklog::prepare_file(&path, &AtomicBool::new(false))?;
        let r = lightcraft_engine::tracklog::install(s, t);
        cache.fit_pending = true;
        Ok(r)
    }
}

/// Take a track log a worker finished reading: install it and fit the map to it, or say why it
/// was refused. Called every frame.
pub fn poll(s: &mut lightcraft_engine::Session, cache: &mut Cache) -> Poll {
    cache.scope(s);
    let Some((rx, _, _)) = cache.pending.as_ref() else { return Poll::Idle };
    match rx.try_recv() {
        Ok(Ok(t)) => {
            let Some((_, path, _)) = cache.pending.take() else { return Poll::Idle };
            lightcraft_engine::tracklog::install(s, t);
            cache.fit_pending = true;
            Poll::Installed(path)
        }
        Ok(Err(e)) => {
            cache.pending = None;
            Poll::Failed(e)
        }
        Err(std::sync::mpsc::TryRecvError::Empty) => Poll::Waiting,
        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
            cache.pending = None;
            Poll::Idle
        }
    }
}

/// The recent track log rows, checking once in a while (and whenever the list changes) whether
/// each file is still there.
pub fn recent(cache: &mut Cache, paths: &[String]) -> Vec<v::RecentTrack> {
    let now = web_time::Instant::now();
    let stale = cache.recent_checked.is_none_or(|t| now.duration_since(t) >= std::time::Duration::from_millis(100));
    if cache.recent_paths != paths || stale {
        cache.recent_paths = paths.to_vec();
        cache.recent_gone = paths.iter().filter(|p| !std::path::Path::new(p).is_file()).cloned().collect();
        cache.recent_checked = Some(now);
    }
    paths
        .iter()
        .map(|path| v::RecentTrack {
            path: path.clone(),
            name: std::path::Path::new(path).file_name().map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned()),
            available: !cache.recent_gone.contains(path),
        })
        .collect()
}

/// The zoom whose simplification the view uses: the next whole zoom (finer than needed between).
fn level_zoom(vp: &Viewport) -> u8 {
    let z = vp.zoom.ceil();
    if z.is_finite() { z.clamp(0.0, f64::from(lightcraft_engine::map::MAX_ZOOM)) as u8 } else { 0 }
}

pub fn drawing(s: &lightcraft_engine::Session, cache: &mut Cache, epoch: u64, vp: &Viewport) -> v::Drawing {
    cache.scope(s);
    let generation = s.map.track_generation;
    let Some(track) = s.map.track.as_ref() else {
        if cache.levels_for.is_some() {
            // the drawing caches only: a log still loading keeps its receiver
            cache.clear_drawing();
        }
        return v::Drawing::default();
    };
    let shapes = &track.shapes;
    let active = track.active;
    let z = level_zoom(vp);
    let c = &mut *cache;
    if c.levels_for != Some((generation, z)) {
        let t0 = now_ms();
        c.levels = shapes.iter().map(|sh| sh.level(z)).collect();
        c.levels_for = Some((generation, z));
        c.level_ms = now_ms() - t0;
        c.lines_for = None;
    }
    let key = (generation, z, [vp.center.lat.to_bits(), vp.center.lon.to_bits(), vp.zoom.to_bits(), vp.width.to_bits(), vp.height.to_bits()]);
    if c.lines_for != Some(key) {
        let t0 = now_ms();
        c.lines = c
            .levels
            .iter()
            .map(|l| v::TrackLines {
                lines: l
                    .screen_lines(vp, CLIP_MARGIN)
                    .into_iter()
                    .map(|line| line.into_iter().map(|p| v::Point { x: p.x, y: p.y }).collect())
                    .collect(),
            })
            .collect();
        c.lines_for = Some(key);
        c.clip_ms = now_ms() - t0;
    }
    refresh_ticks(s, cache, epoch);
    v::Drawing {
        lines: cache.lines.clone(),
        active,
        ticks: cache
            .ticks
            .iter()
            .map(|(id, pos)| {
                let p = vp.to_screen(*pos);
                (lightcraft_workspace_api::PhotoRef { library: s.library_generation(), id: *id }, v::Point { x: p.x, y: p.y })
            })
            .collect(),
    }
}

/// Recompute the selected photos' positions on the track when the selection, the catalog or the
/// track changed.
fn refresh_ticks(s: &lightcraft_engine::Session, cache: &mut Cache, epoch: u64) {
    let sel = &s.selection.ids;
    let key = (s.map.track_generation, s.catalog.revision, epoch);
    if cache.ticks_for == Some(key) {
        return;
    }
    cache.ticks_for = Some(key);
    cache.ticks.clear();
    if sel.is_empty() || sel.len() > MAX_TICKS || s.map.track.is_none() {
        return;
    }
    let ids = sel.clone();
    cache.ticks =
        lightcraft_engine::tracklog::positions(s, &ids).into_iter().filter_map(|(id, lat, lon)| Some((id, LatLon::new(lat, lon)?))).collect();
}

/// The box of the active track (all tracks when none is picked).
fn track_bounds(s: &lightcraft_engine::Session) -> Option<Bounds> {
    let t = s.map.track.as_ref()?;
    match t.active.and_then(|i| t.shapes.get(i)) {
        Some(sh) => sh.bounds(),
        None => {
            let corners: Vec<(f64, f64)> =
                t.shapes.iter().filter_map(|sh| sh.bounds()).flat_map(|b| [(b.south, b.west), (b.north, b.east)]).collect();
            Bounds::of(corners)
        }
    }
}

pub fn fit(s: &Session, width: f64, height: f64, limit: f64) -> Option<[f64; 3]> {
    let b = track_bounds(s)?;
    let max_zoom = f64::from(s.map.effective_source().max_zoom()).min(limit);
    let v = fit_bounds(&b, width, height, 48.0, max_zoom);
    Some([v.center.lat, v.center.lon, v.zoom.floor().max(1.0)])
}
pub fn menu(s: &Session, cache: &mut Cache, epoch: u64) -> Arc<v::TrackMenu> {
    cache.scope(s);
    refresh_ticks(s, cache, epoch);
    let key = (s.library_generation(), s.map.track_generation, epoch, s.selection.ids.len(), cache.ticks.len());
    if let Some((old, menu)) = &cache.menu
        && *old == key
    {
        return menu.clone();
    }
    let mut out = v::TrackMenu {
        key: v::TrackKey { library: s.library_generation(), generation: s.map.track_generation },
        targets: s.targets(&json!({})).unwrap_or_default().len(),

        ..Default::default()
    };
    out.on_track = (out.targets > 0 && out.targets <= MAX_TICKS).then_some(cache.ticks.len());
    if let Some(t) = &s.map.track {
        out.can_tag = out.targets > 0;
        out.loaded = true;
        out.name = t.name.clone();
        out.active = t.active;
        out.count = t.tracks.len();
        out.offset = t.offset_minutes.map(lightcraft_engine::tracklog::fmt_offset);
        let off = t.offset_minutes.unwrap_or(0);
        if let Some((a, b)) = t.span() {
            out.start = lightcraft_engine::tracklog::iso(a, off).replacen('T', " ", 1);
            out.end = lightcraft_engine::tracklog::iso(b, off).replacen('T', " ", 1);
            out.duration = b - a;
            out.hover = format!("{} · {} – {}", t.name, out.start, out.end);
        } else {
            out.hover = t.name.clone();
        }
        out.tracks =
            t.tracks.iter().take(MAX_LISTED).enumerate().map(|(index, tr)| v::Track { index, name: tr.name.clone(), points: tr.points }).collect();
    }
    out.more = out.count.saturating_sub(out.tracks.len());
    let out = Arc::new(out);
    cache.menu = Some((key, out.clone()));
    out
}
pub fn command(s: &Session, cache: &mut Cache, r: v::TrackRequest) -> Result<(&'static str, Value), String> {
    cache.check(s, r.key)?;
    use v::TrackAction as A;
    Ok(match r.action {
        A::Load => ("map.loadTrackLog", json!({})),
        A::Active(active) => ("map.trackLog", json!({"active":active.map_or(json!("all"),|i|json!(i))})),
        A::Offset => ("map.trackLog.setOffset", json!({})),
        A::AutoTag => ("map.trackLog.autoTag", json!({})),
        A::Fit => ("map.trackLog.fit", json!({})),
        A::Clear => ("map.trackLog", json!({"clear":true})),
        A::LoadRecent(_) | A::ClearRecent => return Err("Recent tracklogs are handled by the app".into()),
    })
}
pub fn state(s: &Session, tr: &Cache) -> Value {
    let mut r = lightcraft_engine::tracklog::report(s.map.track.as_ref(), s.map.track_generation);
    r["loading"] = json!(tr.pending.as_ref().map(|(_, p, _)| p));
    if r["loaded"] == true && tr.library == s.library_generation() && tr.levels_for.is_some_and(|(g, _)| g == s.map.track_generation) {
        r["drawn"] = json!({"lines":tr.lines.iter().map(|l|l.lines.len()).collect::<Vec<_>>(),"points":tr.drawn_points,"levelPoints":tr.levels.iter().map(|l|l.points).collect::<Vec<_>>(),"zoom":tr.levels_for.map(|(_,z)|z),"levelMs":tr.level_ms,"clipMs":tr.clip_ms});
        r["ticks"] = json!(tr.shown_ticks.iter().map(|(id, p)| json!({"id":id,"x":p.x,"y":p.y})).collect::<Vec<_>>());
        r["onTrack"] = json!(tr.ticks.len());
    }
    r
}

pub fn controls(s: &Session, cache: &mut Cache, epoch: u64, min_zoom: f64, can_load: bool) -> v::Controls {
    let current = s.map.effective_source();
    v::Controls {
        library: s.library_generation(),
        current: current.id().to_string(),
        sources: s.map.offered().iter().map(|p| v::Source { id: p.id().to_string(), label: p.label().to_string() }).collect(),
        max_zoom: f64::from(current.max_zoom()),
        min_zoom: min_zoom.min(f64::from(current.max_zoom())),
        credit: s.map.attribution(),
        track: menu(s, cache, epoch),
        can_load,
    }
}
pub fn source(s: &Session, library: u64, id: &str) -> Result<Value, String> {
    if library != s.library_generation() {
        return Err("The library changed before the map operation".into());
    }
    if !s.map.offered().iter().any(|p| p.id() == id) {
        return Err("The map source is unavailable".into());
    }
    Ok(json!({"id":id}))
}
pub fn remove_gps(s: &Session, r: v::RemoveGps) -> Result<Value, String> {
    if r.library != s.library_generation()
        || r.ids.iter().any(|p| p.library != r.library || s.catalog.photo(lightcraft_engine::catalog::PhotoId(p.id)).is_none())
    {
        return Err("The library changed before the map operation".into());
    }
    Ok(json!({"ids":r.ids.iter().map(|p|p.id).collect::<Vec<_>>()}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_completed_load_from_an_old_library_is_discarded_before_installing() {
        let mut old = Session::new();
        old.execute(
            "map.trackLog",
            &json!({"gpx":r#"<gpx><trk><trkseg><trkpt lat="46" lon="7"><time>2026-05-01T10:00:00Z</time></trkpt></trkseg></trk></gpx>"#}),
        )
        .unwrap();
        let loaded = old.map.track.take().unwrap();
        let mut cache = Cache::default();
        cache.scope(&old);
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Ok(loaded)).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        cache.pending = Some((rx, "synthetic.gpx".into(), cancel.clone()));
        let mut other = Session::new();
        let generation = other.map.track_generation;
        assert!(matches!(poll(&mut other, &mut cache), Poll::Idle));
        assert!(cancel.load(Ordering::Relaxed));
        assert!(other.map.track.is_none());
        assert_eq!(other.map.track_generation, generation);
    }
}
