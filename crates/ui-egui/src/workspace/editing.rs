//! Short-lived binding between a displayed parameter and the registered commands.
//! The engine serial, not just the control name, identifies a live preview.
use crate::{LightcraftApp, widgets::SliderOut};
use lightcraft_develop::ControlSpec;
use lightcraft_workspace_api::edit::{Adjustment, Gesture, Object};
use lightcraft_workspace_runtime::edit;
use serde_json::json;

fn finish(app: &mut LightcraftApp, cancel: bool) {
    let Some(g) = app.caches.parameter_drag.take() else { return };
    if app.ui.dragging_control.as_deref() == Some(g.control.as_str()) {
        app.ui.dragging_control = None;
    }
    if edit::owns(app.runtime().session(), &g) {
        let command = if cancel { "develop.cancelInteraction" } else { "develop.endInteraction" };
        if let Err(e) = app.run(command, json!({})) {
            app.ui.status = e;
        }
    }
}

pub(crate) fn begin(app: &mut LightcraftApp, control: &str, label: &str, object: Object) -> bool {
    let Some(target) = edit::target(app.runtime().session(), object) else {
        return false;
    };
    if !edit::current(app.runtime().session(), target, app.ui.eye) {
        return false;
    }
    if let Err(e) = app.run("develop.beginInteraction", json!({"label":label})) {
        app.ui.status = e;
        return false;
    }
    let Some(serial) = app.runtime().interaction_serial() else {
        return false;
    };
    app.caches.parameter_drag = Some(Gesture { target, control: control.to_owned(), serial });
    app.ui.dragging_control = Some(control.to_owned());
    true
}
pub(crate) fn live(app: &LightcraftApp, control: &str) -> bool {
    let session = app.runtime().session();
    app.caches.parameter_drag.as_ref().is_some_and(|g| g.control == control && edit::owns(session, g) && edit::current(session, g.target, app.ui.eye))
}
pub(crate) fn close(app: &mut LightcraftApp, control: &str, cancel: bool) {
    if app.caches.parameter_drag.as_ref().is_some_and(|g| g.control == control) {
        finish(app, cancel || !live(app, control));
    }
}

pub(crate) fn reconcile(app: &mut LightcraftApp, ctx: &egui::Context) {
    if app.drawing_offscreen {
        return;
    }
    if let Some(g) = app.caches.parameter_drag.as_ref() {
        if !edit::owns(app.runtime().session(), g) || !edit::current(app.runtime().session(), g.target, app.ui.eye) {
            finish(app, true);
        } else if ctx.input(|i| i.pointer.any_released()) {
            // The row may have scrolled out or folded before pointer-up.
            finish(app, false);
        }
    }
}

pub(crate) fn apply(app: &mut LightcraftApp, spec: &ControlSpec, out: SliderOut, request: Adjustment<'_>) {
    if !(out.drag_started || out.drag_stopped || out.cancelled || out.value.is_some()) {
        return;
    }
    // A Global adjustment carries the exact displayed control id (for example an indexed Point Color row).
    let control = match request {
        Adjustment::Global(id) => id,
        _ => spec.id,
    };
    if out.drag_started && !out.cancelled && !begin(app, control, spec.label, request.object()) {
        return;
    }
    let Some(g) = app.caches.parameter_drag.as_ref().filter(|g| g.control == control && g.target.object == request.object()).cloned() else { return };
    if out.cancelled || !edit::owns(app.runtime().session(), &g) || !edit::current(app.runtime().session(), g.target, app.ui.eye) {
        finish(app, true);
        return;
    }
    if let Some(value) = out.value {
        let changed = edit::change(app.runtime().session(), &g, request, app.ui.eye, value);
        if let Err(e) = changed.and_then(|(cmd, p)| app.run(cmd, p)) {
            finish(app, true);
            app.ui.status = e;
            return;
        }
    }
    if out.drag_stopped {
        finish(app, false);
    }
}

pub(crate) fn local(
    app: &mut LightcraftApp,
    photo: lightcraft_workspace_api::PhotoRef,
    action: lightcraft_workspace_api::tools::Local<'_>,
) -> Result<serde_json::Value, String> {
    let (cmd, p) =
        lightcraft_workspace_runtime::tools::local(app.runtime().session(), lightcraft_workspace_api::tools::LocalRequest { photo, action })?;
    app.run(cmd, p)
}

pub(crate) fn saved(
    app: &mut LightcraftApp,
    stamp: lightcraft_workspace_api::saved::Stamp,
    action: lightcraft_workspace_api::saved::Action<'_>,
) -> Result<serde_json::Value, String> {
    let (cmd, p) = lightcraft_workspace_runtime::saved::command(app.runtime().session(), stamp, action)?;
    app.run(cmd, p)
}
#[cfg(test)]
pub(crate) fn profile(app: &mut LightcraftApp, action: lightcraft_workspace_api::saved::ProfileAction<'_>) -> Result<serde_json::Value, String> {
    let (cmd, p) = lightcraft_workspace_runtime::saved::profile(action);
    app.run(cmd, p)
}
