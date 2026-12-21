//! Thin adapter between the Edit panel session and the independent Color Grading view.
use std::sync::Arc;

use lightcraft_catalog::PhotoId;
use lightcraft_workspace_api::{
    PhotoRef,
    edit::Object,
    grading::{Action, Mode, Wheel},
};
use lightcraft_workspace_runtime::{grading as runtime, photos};
use lightcraft_workspace_ui::{basic, grading as view, labels::Labels};

use crate::{LightcraftApp, workspace::editing};

#[cfg(test)]
use egui::{Pos2, Rect, vec2};
#[cfg(test)]
use lightcraft_develop::DevelopSettings;
#[cfg(test)]
use serde_json::json;

#[cfg(test)]
const GRADING_WHEELS: [(&str, &str); 3] = view::WHEELS;

#[cfg(test)]
pub(crate) use lightcraft_workspace_ui::develop::{WheelGrab, WheelLock, WheelMods, wheel_pick};
pub(crate) use lightcraft_workspace_ui::grading::wheel_pointer_frame_end;

fn keys() -> impl Iterator<Item = &'static str> {
    view::KEYS
        .iter()
        .copied()
        .chain(basic::KEYS.iter().copied())
        .chain(lightcraft_develop::controls::in_section(lightcraft_develop::Section::Grading).map(|spec| spec.label))
}

fn words(ctx: &egui::Context) -> Arc<Labels> {
    crate::panels::edit::words(ctx, "workspace-grading-words", keys())
}

fn state(app: &LightcraftApp, photo: PhotoRef) -> runtime::State {
    runtime::State { mode: Mode::from_key(&app.ui.grading_mode).unwrap_or(Mode::ThreeWay), hidden: app.ui.grading_hidden_for_ref(photo) }
}

fn run_command(app: &mut LightcraftApp, command: Result<Option<runtime::Command>, String>) -> bool {
    match command {
        Ok(Some((id, params))) => match app.run(id, params) {
            Ok(_) => true,
            Err(e) => {
                app.ui.status = e;
                false
            }
        },
        Ok(None) => true,
        Err(e) => {
            app.ui.status = e;
            false
        }
    }
}

fn run_actions(app: &mut LightcraftApp, ctx: &egui::Context, actions: Vec<Action>) {
    let pointer_down = ctx.input(|input| input.pointer.primary_down());
    let ended: Vec<Wheel> = actions
        .iter()
        .filter_map(|action| match action {
            Action::EndDrag { wheel, .. } | Action::CancelDrag { wheel, .. } => Some(*wheel),
            _ => None,
        })
        .collect();
    for action in actions {
        match action {
            Action::SetMode { photo, mode } => {
                if run_command(app, runtime::command(app.runtime().session(), &Action::SetMode { photo, mode })) {
                    app.ui.grading_mode = mode.key().to_owned();
                }
            }
            Action::BeginDrag { photo, wheel } => {
                if runtime::command(app.runtime().session(), &Action::BeginDrag { photo, wheel }).is_ok() {
                    let label = crate::i18n::tr(wheel.label());
                    let label = crate::i18n::tr_format!("{label} Grading", label = label);
                    let _ = editing::begin(app, wheel.key(), &label, Object::Global);
                }
            }
            Action::UpdateDrag { photo, wheel, hue, sat } => {
                match runtime::command(app.runtime().session(), &Action::UpdateDrag { photo, wheel, hue, sat }) {
                    Ok(Some((id, params))) => {
                        let held = editing::live(app, wheel.key());
                        let clicked = !pointer_down && !ended.contains(&wheel);
                        if (held || clicked)
                            && let Err(e) = app.run(id, params)
                        {
                            app.ui.status = e;
                        }
                    }
                    Ok(None) => {}
                    Err(e) => app.ui.status = e,
                }
            }
            Action::EndDrag { photo, wheel } => {
                if runtime::command(app.runtime().session(), &Action::EndDrag { photo, wheel }).is_ok() {
                    editing::close(app, wheel.key(), false);
                }
            }
            Action::CancelDrag { photo, wheel } => {
                if runtime::command(app.runtime().session(), &Action::CancelDrag { photo, wheel }).is_ok() {
                    editing::close(app, wheel.key(), true);
                }
            }
            Action::Reset { photo, wheel } => {
                let _ = run_command(app, runtime::command(app.runtime().session(), &Action::Reset { photo, wheel }));
            }
            Action::ToggleHidden { photo, wheel } => {
                if runtime::command(app.runtime().session(), &Action::ToggleHidden { photo, wheel }).is_ok() {
                    let hidden = app.ui.grading_hidden_for_ref(photo);
                    let on = hidden.get(wheel.index()).copied().unwrap_or(false);
                    app.ui.set_grading_hidden_ref(photo, wheel.index(), !on);
                }
            }
        }
    }
}

/// Complete Color Grading section in the panel's original order and margins.
pub(super) fn grading(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let photo = photos::key(app.runtime().session(), id);
    let state = state(app, photo);
    let model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.grading.read(runtime.session(), photo, state)
    };
    let Some(model) = model else { return };
    let ctx = ui.ctx().clone();
    let text = words(&ctx);
    let scope = crate::workspace::parameter_scope(ui, egui::Id::unique(photo));
    let shown = view::show(ui, &model, scope, &text, crate::widgets::text_field::options(&ctx));
    for placed in shown.rows {
        let Some(s) = model.scalars.get(placed.index) else { continue };
        super::basic::apply_placed(app, ui, model.photo, s, placed, &text);
    }
    if !lightcraft_workspace_ui::form::measuring(ui) {
        run_actions(app, &ctx, shown.actions);
    }
}

#[cfg(test)]
#[path = "grading_wheel_eye_port_tests.rs"]
mod grading_wheel_eye_port_tests;
