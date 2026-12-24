//! One read per press, one undo step per drag. The worker never owns the edit.
use super::{CanvasMap, Gesture, LightcraftApp};
use lightcraft_engine::cmd::color::TargetJob;
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Debug)]
pub struct Drag {
    tool: String,
    params: Value,
    token: Arc<AtomicBool>,
    ready: bool,
    released: bool,
    last_y: f32,
    acc: f32,
    pick: bool,
}

pub(crate) fn end(app: &mut LightcraftApp, cancel: bool) -> Result<(), String> {
    if let Some(Gesture::Targeted(d)) = &app.gesture {
        // Pending reads have not written a preview. Never restore their starting
        // settings over an unrelated edit that invalidated the read.
        let cancel = cancel && d.ready;
        d.token.store(true, Ordering::Relaxed);
        app.gesture = None;
        let command = if cancel { "develop.cancelInteraction" } else { "develop.endInteraction" };
        app.run(command, json!({}))?;
    }
    Ok(())
}

fn finish(app: &mut LightcraftApp, ctx: &egui::Context, cancel: bool) {
    if let Err(e) = end(app, cancel) {
        app.toast_error(ctx, e);
    }
}

/// A targeted drag for menu-finish tests, without touching the read queue.
#[cfg(test)]
pub(crate) fn test_drag(at: lightcraft_geom::Point, acc: f32) -> super::Gesture {
    super::Gesture::Targeted(Drag {
        tool: "tat:hue".into(),
        params: json!({"target": "hue", "x": at.x, "y": at.y}),
        token: Arc::new(AtomicBool::new(false)),
        ready: false,
        released: false,
        last_y: 0.0,
        acc,
        pick: false,
    })
}

fn flush(app: &mut LightcraftApp, ctx: &egui::Context) {
    let Some(Gesture::Targeted(d)) = &mut app.gesture else { return };
    if !d.ready {
        return;
    }
    let delta = d.acc.trunc();
    let released = d.released;
    if d.pick || delta != 0.0 {
        d.pick = false;
        d.acc -= delta;
        d.params["delta"] = json!(delta);
        let params = d.params.clone();
        if let Err(e) = app.run("develop.targeted", params) {
            finish(app, ctx, true);
            app.toast_error(ctx, e);
            return;
        }
    }
    if released {
        finish(app, ctx, false);
    }
}

fn begin(app: &mut LightcraftApp, at: lightcraft_geom::Point, y: f32, target: &str) -> Result<(), String> {
    end(app, false)?;
    app.run("develop.beginInteraction", json!({"label":"Targeted Adjustment"}))?;
    let mut params = json!({"target":target,"x":at.x,"y":at.y});
    if target == "curve" {
        params["channel"] = json!(app.ui.curve_channel);
    }
    let token = Arc::new(AtomicBool::new(false));
    app.gesture = Some(Gesture::Targeted(Drag {
        tool: app.ui.tool.clone(),
        params: params.clone(),
        token: token.clone(),
        ready: false,
        released: false,
        last_y: y,
        acc: 0.0,
        pick: target == "defringe",
    }));
    let job = TargetJob::prepare(app.runtime_mut().session_mut(), &params).map_err(|e| e.to_string())?;
    crate::tasks::submit(app, "Sample Original", crate::tasks::Work::Target(Box::new(job), token), Default::default())
}

pub(crate) fn sampled(
    app: &mut LightcraftApp,
    ctx: &egui::Context,
    token: Arc<AtomicBool>,
    result: Result<lightcraft_engine::cmd::color::TargetRead, String>,
) {
    let Some(Gesture::Targeted(d)) = &mut app.gesture else { return };
    if !Arc::ptr_eq(&token, &d.token) {
        return;
    }
    if token.load(Ordering::Relaxed) || d.tool != app.ui.tool {
        finish(app, ctx, true);
        return;
    }
    let result = result.and_then(|read| read.lock(app.runtime_mut().session_mut()).map_err(|e| e.to_string()));
    match result {
        Ok(()) => {
            if let Some(Gesture::Targeted(d)) = &mut app.gesture
                && Arc::ptr_eq(&token, &d.token)
            {
                d.ready = true;
            }
            flush(app, ctx);
        }
        Err(e) => {
            finish(app, ctx, true);
            app.toast_error(ctx, crate::i18n::tr(&e).to_owned());
        }
    }
}

pub(super) fn drag(app: &mut LightcraftApp, resp: &egui::Response, map: &CanvasMap, target: &str) {
    let ctx = &resp.ctx;
    let (pressed, down, origin, pos) =
        ctx.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.press_origin(), i.pointer.interact_pos()));
    if pressed
        && (resp.is_pointer_button_down_on() || resp.clicked())
        && let Some(q) = origin.or(pos)
        && map.rect.contains(q)
        && let Err(e) = begin(app, map.norm(q), q.y, target)
    {
        finish(app, ctx, true);
        app.toast_error(ctx, e);
        return;
    }
    let Some(Gesture::Targeted(d)) = &mut app.gesture else { return };
    if d.released {
        return;
    }
    if let Some(q) = pos {
        let gain = if target == "defringe" { 0.1 } else { 0.5 };
        d.acc += (d.last_y - q.y) * gain;
        d.last_y = q.y;
    }
    d.released = !down;
    flush(app, ctx);
}

pub(crate) fn frame_end(app: &mut LightcraftApp, ctx: &egui::Context) {
    let Some(Gesture::Targeted(d)) = &mut app.gesture else { return };
    if d.tool != app.ui.tool || d.token.load(Ordering::Relaxed) || !ctx.input(|i| i.focused) {
        finish(app, ctx, true);
    } else if !ctx.input(|i| i.pointer.primary_down()) {
        d.released = true;
        flush(app, ctx);
    }
}
