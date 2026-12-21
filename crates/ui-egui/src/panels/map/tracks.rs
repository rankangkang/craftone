//! Platform/command assembly for the independent track UI and runtime.
use crate::{LightcraftApp, theme::Tokens};
use egui::Rect;
use lightcraft_engine::map::Viewport;
use lightcraft_workspace_runtime::tracks as runtime;
pub use runtime::{Cache as TrackState, MAX_TICKS};
use serde_json::{Value, json};
pub fn load(app: &mut LightcraftApp, path: String) -> Result<Value, String> {
    let name = std::path::Path::new(&path).file_name().map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
    let title = crate::i18n::tr_format!("Loading tracklog {name}", name = name);
    let (runtime, tracks) = app.split_runtime_map_tracks();
    runtime::load(runtime.session_mut(), tracks, path, &title)
}
pub fn poll(app: &mut LightcraftApp, ctx: &egui::Context) {
    let polled = {
        let (runtime, tracks) = app.split_runtime_map_tracks();
        runtime::poll(runtime.session_mut(), tracks)
    };
    match polled {
        runtime::Poll::Installed(path) => {
            remember(app, path);
            fit(app);
            ctx.request_repaint();
        }
        runtime::Poll::Waiting => ctx.request_repaint_after(std::time::Duration::from_millis(50)),
        runtime::Poll::Failed(e) => app.toast_error(ctx, e),
        runtime::Poll::Idle => {}
    }
}

/// A track log that loaded goes first in Recent Tracklogs (once; the oldest past the limit drops).
pub(super) fn remember(app: &mut LightcraftApp, path: String) {
    let recent = &mut app.ui.map.recent_tracks;
    recent.retain(|p| *p != path);
    recent.insert(0, path);
    recent.truncate(crate::state::RECENT_TRACKS);
}
pub fn draw(app: &mut LightcraftApp, painter: &egui::Painter, t: &Tokens, canvas: Rect, vp: &Viewport) {
    let epoch = app.selection_seen.1;
    let drawing = {
        let (runtime, tracks) = app.split_runtime_map_tracks();
        runtime::drawing(runtime.session(), tracks, epoch, vp)
    };
    let (points, ticks) = lightcraft_workspace_ui::tracks::draw(painter, t, canvas, &drawing);
    app.map_tracks.drawn(points, ticks);
}
pub fn fit(app: &mut LightcraftApp) -> bool {
    let (w, h) = app.ui.map.last_canvas.map_or((1000.0, 700.0), |r| (f64::from(r.width()), f64::from(r.height())));
    let Some([lat, lon, zoom]) = runtime::fit(app.runtime().session(), w, h, super::FIT_MAX_ZOOM) else {
        return false;
    };
    let m = &mut app.ui.map;
    m.center_lat = lat;
    m.center_lon = lon;
    m.zoom = zoom;
    m.fitted = true;
    app.map_tracks.fit_pending = false;
    super::apply_view_area(app);
    true
}
pub(super) fn formats() -> [(&'static str, String); 7] {
    [
        ("All Tracks ({n})", crate::i18n::tr_format!("All Tracks ({n})", n = "{n}")),
        ("Track {n}", crate::i18n::tr_format!("Track {n}", n = "{n}")),
        ("{n} more tracks", crate::i18n::tr_format!("{n} more tracks", n = "{n}")),
        ("camera time, UTC{o}", crate::i18n::tr_format!("camera time, UTC{o}", o = "{o}")),
        ("Set Time Zone Offset… (UTC{o})", crate::i18n::tr_format!("Set Time Zone Offset… (UTC{o})", o = "{o}")),
        ("Auto-Tag {n} Selected Photos", crate::i18n::tr_format!("Auto-Tag {n} Selected Photos", n = "{n}")),
        ("{m} of them fall within the track's time range", crate::i18n::tr_format!("{m} of them fall within the track's time range", m = "{m}")),
    ]
}
pub(super) fn run(
    app: &mut LightcraftApp,
    ctx: &egui::Context,
    key: lightcraft_workspace_api::map::TrackKey,
    action: lightcraft_workspace_api::map::TrackAction,
) {
    use lightcraft_workspace_api::map::TrackAction as A;
    match action {
        A::LoadRecent(i) => {
            if let Some(path) = app.ui.map.recent_tracks.get(i).cloned()
                && let Err(e) = load(app, path)
            {
                app.toast(ctx, e);
            }
            return;
        }
        A::ClearRecent => {
            app.ui.map.recent_tracks.clear();
            return;
        }
        _ => {}
    }
    let result = {
        let (runtime, tracks) = app.split_runtime_map_tracks();
        runtime::command(runtime.session(), tracks, lightcraft_workspace_api::map::TrackRequest { key, action })
    }
    .and_then(|(id, p)| app.run(id, p));
    match result {
        Ok(_) => {
            if matches!(action, A::Active(_) | A::Fit) {
                app.map_tracks.fit_pending = true;
            }
        }
        Err(e) => app.toast(ctx, e),
    }
}
/// The message after tagging (`photo.autoTagTracklog`'s answer).
pub fn tagged_message(v: &Value) -> String {
    let n = v["tagged"].as_u64().unwrap_or(0);
    let sk = &v["skipped"];
    let mut msg = if n == 1 {
        crate::i18n::tr("Tagged 1 photo from the tracklog").to_string()
    } else {
        crate::i18n::tr_format!("Tagged {n} photos from the tracklog", n = n)
    };
    let outside = sk["outside"].as_u64().unwrap_or(0);
    if outside > 0 {
        msg += &crate::i18n::tr_format!("; {outside} outside its time range", outside = outside);
    }
    let kept = sk["hasGps"].as_u64().unwrap_or(0);
    if kept > 0 {
        msg += &crate::i18n::tr_format!("; {kept} already had a location", kept = kept);
    }
    msg
}

/// The map's track log UI commands (`None`: not one of them).
pub fn command(app: &mut LightcraftApp, id: &str, p: &Value) -> Option<Result<Value, String>> {
    let ctx = app.tasks.repaint.clone().unwrap_or_default();
    let r = match id {
        "map.trackLog" => {
            // the session's command, then the map fits a newly loaded (or picked) track
            let r = app.runtime_mut().execute(id, p).map_err(|e| e.to_string());
            // a track log loaded or cleared here replaces any still being read: that one, when it
            // arrives, must not overwrite this (a query or an offset leaves it to come; a null
            // `path` / `gpx` is not given, as the engine reads it)
            let given = |k: &str| p.get(k).is_some_and(|v| !v.is_null());
            let replaced = given("path") || given("gpx") || p.get("clear") == Some(&Value::Bool(true));
            if r.is_ok() && replaced {
                app.map_tracks.cancel_pending();
            }
            // (a null `active` means all tracks: a pick, so it fits too)
            let moved = given("path") || given("gpx") || p.get("active").is_some();
            if r.is_ok() && moved && p.get("fit") != Some(&Value::Bool(false)) {
                fit(app);
            }
            r
        }
        "map.loadTrackLog" => {
            let path = match p.get("path").and_then(Value::as_str) {
                Some(x) => Some(x.to_string()),
                None => {
                    let req = crate::pick::PickRequest::file(crate::i18n::tr("Load Tracklog"), crate::i18n::tr("GPS Track Log"), &["gpx"]);
                    match crate::pick::ask(app, id, p, "path", req, |s| s.pick_tracklog.as_mut().map(|f| f())) {
                        crate::pick::Picked::Now(v) => v.into_iter().next(),
                        crate::pick::Picked::Later | crate::pick::Picked::Unavailable | crate::pick::Picked::Failed(_) => None,
                    }
                }
            };
            let Some(path) = path else { return Some(Ok(Value::Null)) };
            load(app, path)
        }
        "map.trackLog.fit" => {
            if fit(app) {
                Ok(super::state(app))
            } else {
                Err("map.trackLog.fit: no track log is loaded".into())
            }
        }
        "map.trackLog.setOffset" => {
            if app.runtime().session().map.track.is_none() {
                return Some(Err("map.trackLog.setOffset: no track log is loaded".into()));
            }
            match p.get("offset") {
                Some(o) => app.runtime_mut().execute("map.trackLog", &json!({"offset": o})).map_err(|e| e.to_string()),
                None => {
                    let cur = app
                        .runtime()
                        .session()
                        .map
                        .track
                        .as_ref()
                        .and_then(|t| t.offset_minutes)
                        .map(lightcraft_engine::tracklog::fmt_offset)
                        .unwrap_or_default();
                    crate::panels::dialogs::prompt(
                        app,
                        "Set Time Zone Offset",
                        "Camera time zone, e.g. -07:00 (empty: UTC)",
                        &cur,
                        "map.trackLog.setOffset",
                        json!({}),
                        "offset",
                    );
                    Ok(Value::Null)
                }
            }
        }
        "map.trackLog.autoTag" => {
            let Some(track) = app.runtime().session().map.track.as_ref() else {
                return Some(Err("map.trackLog.autoTag: no track log is loaded (Tracklog → Load Tracklog…)".into()));
            };
            let has_offset = track.offset_minutes.is_some();
            let mut params = p.as_object().cloned().unwrap_or_default();
            match params.remove("offset") {
                // the camera's zone, asked once for the track (kept with it, so the marks follow)
                Some(o) => {
                    if let Err(e) = app.runtime_mut().execute("map.trackLog", &json!({"offset": o})) {
                        return Some(Err(e.to_string()));
                    }
                }
                None if !has_offset => {
                    crate::panels::dialogs::prompt(
                        app,
                        "Auto-Tag from Tracklog",
                        "Camera time zone, e.g. -07:00 (empty: UTC)",
                        "",
                        "map.trackLog.autoTag",
                        Value::Object(params),
                        "offset",
                    );
                    return Some(Ok(Value::Null));
                }
                None => {}
            }
            params.insert("loaded".into(), json!(true));
            let r = app.run("photo.autoTagTracklog", Value::Object(params));
            if let Ok(v) = &r {
                app.toast(&ctx, tagged_message(v));
            }
            r
        }
        _ => return None,
    };
    Some(r)
}

pub fn state(app: &LightcraftApp, s: &mut Value) {
    s["trackLog"] = runtime::state(app.runtime().session(), &app.map_tracks);
}
