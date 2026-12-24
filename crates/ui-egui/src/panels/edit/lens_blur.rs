//! Thin assembly of the independent Lens Blur controls and the host's shared brush preferences.
use std::sync::Arc;

use lightcraft_workspace_api::{
    PhotoRef,
    edit::{Motion, Scalar},
    lens_blur::{Action, BrushField},
};
use lightcraft_workspace_runtime::{
    edit as edit_runtime,
    lens_blur::{self as runtime, BrushState},
    photos,
};
use lightcraft_workspace_ui::{
    basic::{self, Scope},
    form::measuring,
    labels::Labels,
    lens_blur as view,
};

use crate::LightcraftApp;

#[cfg(test)]
use crate::theme::Tokens;
#[cfg(test)]
use egui::{Pos2, Rect, RichText, pos2, vec2};
#[cfg(test)]
use lightcraft_develop::DevelopSettings;
#[cfg(test)]
use serde_json::json;

fn words(ctx: &egui::Context) -> Arc<Labels> {
    let mut keys: Vec<&'static str> = view::KEYS.to_vec();
    keys.extend(runtime::CONTROL_IDS.iter().filter_map(|id| lightcraft_develop::controls::find(id).map(|spec| spec.label)));
    keys.extend(basic::KEYS.iter().copied());
    crate::panels::edit::words(ctx, "workspace-lens-blur-words", keys)
}

fn active(app: &LightcraftApp) -> Option<PhotoRef> {
    app.runtime().active_photo_id().map(|id| photos::key(app.runtime().session(), id))
}

fn brush_state(app: &LightcraftApp) -> BrushState {
    BrushState {
        amount: app.ui.lens_blur_brush_amount,
        size: app.ui.brush_size,
        feather: app.ui.brush_feather,
        flow: app.ui.brush_flow,
        auto_mask: app.ui.brush_auto_mask,
    }
}

fn action_photo(action: &Action) -> PhotoRef {
    match action {
        Action::SetEnabled { photo, .. }
        | Action::SetShape { photo, .. }
        | Action::SelectFocus { photo, .. }
        | Action::FindSubject { photo }
        | Action::ResetBrush { photo }
        | Action::SetTool { photo, .. }
        | Action::SetAutoMask { photo, .. }
        | Action::SetBrush { photo, .. } => *photo,
    }
}

fn set_brush(app: &mut LightcraftApp, field: BrushField, value: f64) {
    match field {
        BrushField::Amount => app.ui.lens_blur_brush_amount = value as f32,
        BrushField::Size => app.ui.brush_size = (value / 400.0) as f32,
        BrushField::Feather => app.ui.brush_feather = value as f32,
        BrushField::Flow => app.ui.brush_flow = value as f32,
    }
}

fn run(app: &mut LightcraftApp, ctx: &egui::Context, action: Action) {
    if Some(action_photo(&action)) != active(app) {
        return;
    }
    match action {
        Action::SetEnabled { .. } | Action::SetShape { .. } | Action::SelectFocus { .. } | Action::ResetBrush { .. } => {
            match runtime::command(app.runtime().session(), &action) {
                Ok(Some((id, params))) => {
                    if let Err(e) = app.run(id, params) {
                        app.ui.status = e;
                    }
                }
                Ok(None) => {}
                Err(e) => app.ui.status = e,
            }
            ctx.request_repaint();
        }
        Action::FindSubject { .. } => {
            match app.run_typed("lensBlur.findSubject", serde_json::json!({})) {
                Ok(value) => {
                    let msg =
                        if value["from"] == "camera" { "Selecting the subject at the camera's focus point…" } else { "Selecting the subject…" };
                    app.toast(ctx, crate::i18n::tr(msg));
                }
                Err(e) => app.ai_error(ctx, e, None),
            }
            ctx.request_repaint();
        }
        Action::SetTool { tool, .. } => app.ui.tool = tool.map(runtime::tool_name).unwrap_or("").to_owned(),
        Action::SetAutoMask { on, .. } => app.ui.brush_auto_mask = on,
        Action::SetBrush { field, value, .. } => set_brush(app, field, value),
    }
}

fn brush_row(ui: &mut egui::Ui, photo: PhotoRef, s: &Scalar, field: BrushField, index: usize, scope: Scope, text: &Labels) -> Option<Action> {
    let ctx = ui.ctx().clone();
    let placed = basic::scalar(ui, s, index, scope, text, crate::widgets::text_field::options(&ctx));
    if placed.entry.focused {
        crate::widgets::note_slider_focus(ui.ctx(), placed.row.id);
    }
    let control_id = s.id.as_deref().unwrap_or(s.parameter.id);
    let mut input = placed.entry.input;
    crate::widgets::take_workspace_nudge(ui, control_id, placed.row.track.enabled(), &mut input);
    let mut value = s.parameter.value;
    let mut changed = false;
    if let Some(motion) = input.motion {
        let next = edit_runtime::resolve_display(s.parameter, motion);
        if (next - value).abs() > 1e-12 || matches!(motion, Motion::Reset) {
            value = next;
            changed = true;
        }
    }
    let shown = format!("{value:.0}");
    basic::paint(ui, &placed, s, edit_runtime::shown_parameter(s.parameter, value), &shown, text);
    (changed && !measuring(ui)).then_some(Action::SetBrush { photo, field, value })
}

/// Complete Lens Blur section in the panel's original order and margins.
pub(super) fn panel(app: &mut LightcraftApp, ui: &mut egui::Ui, photo: PhotoRef) {
    let text = words(ui.ctx());
    let brush = brush_state(app);
    let tool = runtime::parse_tool(&app.ui.tool);
    let model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.lens_blur.read(runtime.session(), photo, brush, tool)
    };
    let Some(model) = model else { return };
    let scope = crate::workspace::parameter_scope(ui, egui::Id::unique(photo));
    let mut actions = Vec::new();
    egui::Frame::NONE.inner_margin(egui::Margin { left: 24, right: 22, top: 4, bottom: 4 }).show(ui, |ui| {
        if let Some(enabled) = view::apply(ui, model.photo, model.enabled, &text) {
            actions.push(Action::SetEnabled { photo: model.photo, enabled });
        }
    });
    for (index, scalar) in [&model.amount, &model.boost, &model.transition].into_iter().enumerate() {
        crate::panels::edit::scalar_row(app, ui, model.photo, scalar, index, scope, &text);
    }
    actions.extend(view::focus_controls(ui, &model, &text));
    actions.extend(view::brush(ui, &model, &text));
    for (index, (scalar, field)) in [
        (&model.brush.amount, BrushField::Amount),
        (&model.brush.size, BrushField::Size),
        (&model.brush.feather, BrushField::Feather),
        (&model.brush.flow, BrushField::Flow),
    ]
    .into_iter()
    .enumerate()
    {
        if let Some(action) = brush_row(ui, model.photo, scalar, field, index, scope, &text) {
            actions.push(action);
        }
    }
    for action in actions {
        run(app, ui.ctx(), action);
    }
}

/// Legacy entry point used by existing panel tests: draws the complete Lens Blur section.
#[cfg(test)]
pub(super) fn lens_blur(app: &mut LightcraftApp, ui: &mut egui::Ui, _d: &DevelopSettings) {
    let Some(photo) = active(app) else { return };
    panel(app, ui, photo);
}

/// Legacy entry point used by existing control tests: the Apply checkbox only.
#[cfg(test)]
pub(super) fn lens_blur_apply(app: &mut LightcraftApp, ui: &mut egui::Ui, b: &lightcraft_develop::LensBlur) {
    let Some(photo) = active(app) else { return };
    let text = words(ui.ctx());
    if let Some(enabled) = view::apply(ui, photo, b.enabled, &text) {
        run(app, ui.ctx(), Action::SetEnabled { photo, enabled });
    }
}

/// Legacy entry point used by existing control tests: the In Focus menu only.
#[cfg(test)]
pub(super) fn lens_blur_focus(app: &mut LightcraftApp, ui: &mut egui::Ui, _d: &DevelopSettings) {
    let Some(photo) = active(app) else { return };
    let brush = brush_state(app);
    let tool = runtime::parse_tool(&app.ui.tool);
    let Some(model) = runtime::read(&app.session, photo, brush, tool) else { return };
    let text = words(ui.ctx());
    for action in view::focus_menu(ui, &model, &text) {
        run(app, ui.ctx(), action);
    }
}

/// Legacy glyph entry point for the existing shape-flow tests.
#[cfg(test)]
pub(super) fn paint_focus_shape(p: &egui::Painter, r: egui::Rect, shape: lightcraft_develop::FocusShape, colour: egui::Color32) {
    view::paint_focus_shape(p, r, runtime::shape_of(shape), colour);
}

#[cfg(test)]
#[path = "lens_blur_controls_external155_tests.rs"]
mod lens_blur_controls_external155_tests;

#[cfg(test)]
#[path = "lens_blur_shape_flow_tests.rs"]
mod lens_blur_shape_flow_tests;
