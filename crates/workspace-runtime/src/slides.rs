//! Playback keeps the immutable visible order and the engine timeline.
//! The host only resolves texture readiness and applies the selected frame.
use lightcraft_engine::{
    Session,
    catalog::PhotoId,
    slideshow::{Item, Playback, Title},
};
use serde_json::{Value, json};
pub const AHEAD: usize = 2;

pub fn start(session: &mut Session, p: &Value, now: f64) -> Result<(Playback, Option<PhotoId>, Value), String> {
    let mut overrides = p.as_object().cloned().unwrap_or_default();
    if let Some(i) = overrides.remove("interval") {
        overrides.insert("slideDuration".into(), i);
    }
    let seed = match overrides.remove("seed") {
        None | Some(Value::Null) => (now.abs() * 1000.0) as u64 ^ 0x5eed_5eed,
        Some(v) => v.as_u64().ok_or_else(|| format!("view.slideshow: `seed` must be a whole number, not {v}"))?,
    };
    let settings = session.slideshow.merged(&Value::Object(overrides)).map_err(|e| format!("view.slideshow: {e}"))?;
    let photos = session.visible_shared().1;
    let (intro, ending) = session.slide_titles.durations(settings.slide_duration);
    let Some(play) = Playback::from_shared(photos, session.active(), settings, seed, now) else {
        return Err("no photos to show".into());
    };
    let play = play.with_titles(intro, ending);
    let first = play.current_photo().or_else(|| play.upcoming(1).first().and_then(|i| i.photo()));
    let select = first.filter(|id| session.active() != Some(*id));
    let (_, slides) = play.position();
    let out = json!({"slides": slides, "seed": seed, "settings": play.settings().to_json()});
    Ok((play, select, out))
}
/// What the slideshow is doing (for `slideshow.*` replies and tests).
pub fn state(play: &Playback, now: f64) -> Value {
    let (n, of) = play.position();
    let f = play.frame(now);
    json!({
        "current": play.current_photo().map(|p| p.0),
        "title": play.title().map(Title::id),
        "slide": n,
        "of": of,
        "paused": play.is_paused(),
        "fading": f.from.is_some(),
        "progress": f.progress,
        "waitingFor": play.waiting_for().map(|i| i.photo().map_or_else(|| json!(i.title().map(Title::id)), |p| json!(p.0))),
        // (null in a manual slideshow: no slide is ever due)
        "remaining": play.remaining(now),
        "manual": play.settings().manual,
        "panAndZoom": play.settings().pan_and_zoom,
        // (the current photo's window, 0–1 across and down; null when it shows whole)
        "view": play.pan_zoom(now).current.map(|v| {
            let (x0, y0, x1, y1) = v.window();
            json!([x0, y0, x1, y1])
        }),
    })
}

/// The slides to keep rendered now, most wanted first, with their render priority.
pub fn wanted(play: &Playback, now: f64) -> Vec<(Item, u32)> {
    let f = play.frame(now);
    let mut v = vec![(f.current, 100)];
    if let Some(from) = f.from {
        v.push((from, 99));
    }
    if let Some(next) = play.waiting_for() {
        v.push((next, 98));
    }
    if play.settings().prepare_previews {
        for (k, id) in play.upcoming(AHEAD).into_iter().enumerate() {
            v.push((id, 97u32.saturating_sub(k as u32)));
        }
    }
    let mut seen = Vec::new();
    v.retain(|(id, _)| {
        let fresh = !seen.contains(id);
        seen.push(*id);
        fresh
    });
    v
}

pub fn picture(s: &Session, id: PhotoId) -> Option<(usize, f32, bool)> {
    let photo = s.catalog.photo(id)?;
    let frame = lightcraft_engine::pipeline::geometry::Frame::with_lens(
        photo.width.max(1) as usize,
        photo.height.max(1) as usize,
        &photo.develop,
        true,
        photo.embedded_lens.as_deref(),
    );
    let native = crate::render::output_px(&frame);
    let aspect = frame.aspect() as f32;
    Some((native[0].max(native[1]), if aspect.is_finite() && aspect > 0. { aspect } else { 1.5 }, s.slides_plain()))
}

pub fn second(s: &mut Session, photo: lightcraft_workspace_api::PhotoRef, size: [usize; 2]) -> Option<lightcraft_engine::RenderJob> {
    let id = crate::photos::resolve(s, photo).ok()?;
    if s.active() != Some(id) {
        return None;
    }
    s.loupe_job(id, size[0], size[1], true)
}
