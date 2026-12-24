//! Host adapter for the Convert Negative panel (Photo ▸ Convert Negative).
//!
//! The display model and registered-command mapping live in `lightcraft-workspace-api` and
//! `lightcraft-workspace-runtime`; the engine-free surface lives in `lightcraft-workspace-ui`.
//! This module keeps host state: the session cache, armed tool, interaction lease and toasts.
use std::sync::Arc;

use lightcraft_catalog::PhotoId;
use lightcraft_engine::Session;
use lightcraft_workspace_api::{
    edit::{EditPhase, Gesture, Object, Target},
    negative::{Action, Change, Edit, Picker},
};
use lightcraft_workspace_runtime::{edit as edit_runtime, negative as negative_runtime, photos};
use lightcraft_workspace_ui::{labels::Labels, negative as negative_view, slider as slider_view};
use serde_json::Value;

use crate::LightcraftApp;

type Command = (&'static str, Value);

fn slider_context(ui: &egui::Ui) -> slider_view::Context {
    let workspace = crate::workspace::in_workspace(ui.ctx());
    let epoch = crate::workspace::parameter_scope(ui, egui::Id::NULL).epoch;
    slider_view::Context { workspace, epoch }
}

fn words(ctx: &egui::Context) -> Arc<Labels> {
    type Cached = (crate::i18n::Locale, Arc<Labels>);
    let language = crate::i18n::language();
    let id = egui::Id::unique("workspace-negative-words");
    if let Some((_, text)) = ctx.data(|data| data.get_temp::<Cached>(id)).filter(|(old, _)| *old == language) {
        return text;
    }
    let text = Arc::new(Labels::new(negative_view::KEYS.iter().map(|key| {
        let value = match *key {
            "The film base and levels are measured inside the crop, {} % in from each edge. Crop to the frame and measure again if the holder or the border shows." => {
                crate::i18n::tr_format!(
                    "The film base and levels are measured inside the crop, {} % in from each edge. Crop to the frame and measure again if the holder or the border shows.",
                    "{}"
                )
            }
            other => crate::i18n::tr(other).to_owned(),
        };
        (*key, value)
    })));
    ctx.data_mut(|data| data.insert_temp(id, (language, text.clone())));
    text
}

fn run(app: &mut LightcraftApp, commands: Vec<Command>) {
    for (id, params) in commands {
        let _ = app.run(id, params);
    }
}

fn clear_lease(app: &mut LightcraftApp, lease: &Gesture) {
    if app.caches.parameter_drag.as_ref().is_some_and(|g| g.serial == lease.serial && g.control == lease.control) {
        app.caches.parameter_drag = None;
    }
    if app.ui.dragging_control.as_deref() == Some(lease.control.as_str()) {
        app.ui.dragging_control = None;
    }
}

fn lease_for(app: &LightcraftApp, control: &str, target: Target) -> Option<Gesture> {
    app.caches.parameter_drag.as_ref().filter(|g| g.control == control && g.target == target).cloned()
}

fn begin_lease(app: &mut LightcraftApp, control: &str, target: Target, map: impl FnOnce(&Session) -> Result<Vec<Command>, String>) -> bool {
    if !edit_runtime::current(app.runtime().session(), target, app.ui.eye) {
        return false;
    }
    let Ok(commands) = map(app.runtime().session()) else { return false };
    for (id, params) in commands {
        if app.run(id, params).is_err() {
            return false;
        }
    }
    let Some(serial) = app.runtime().interaction_serial() else { return false };
    app.caches.parameter_drag = Some(Gesture { target, control: control.to_owned(), serial });
    app.ui.dragging_control = Some(control.to_owned());
    true
}

fn step_lease(
    app: &mut LightcraftApp,
    control: &str,
    target: Target,
    phase: EditPhase,
    map: impl FnOnce(&Session, u64) -> Result<Vec<Command>, String>,
) {
    let Some(lease) = lease_for(app, control, target) else { return };
    let live = edit_runtime::owns(app.runtime().session(), &lease) && edit_runtime::current(app.runtime().session(), lease.target, app.ui.eye);
    if !live {
        crate::workspace::editing::close(app, control, true);
        return;
    }
    match phase {
        EditPhase::Cancel => crate::workspace::editing::close(app, control, true),
        EditPhase::End => {
            if let Ok(commands) = map(app.runtime().session(), lease.serial) {
                run(app, commands);
            }
            clear_lease(app, &lease);
        }
        EditPhase::Live | EditPhase::Commit => {
            match map(app.runtime().session(), lease.serial) {
                Ok(commands) => run(app, commands),
                Err(e) => {
                    crate::workspace::editing::close(app, control, true);
                    app.ui.status = e;
                    return;
                }
            }
            if phase == EditPhase::Commit {
                clear_lease(app, &lease);
            }
        }
        EditPhase::Begin | EditPhase::Set | EditPhase::Direct => {}
    }
}

fn apply_edit(app: &mut LightcraftApp, edit: Edit) {
    let control = edit.control;
    let target = Target { photo: edit.photo, object: Object::Global };
    match edit.phase {
        EditPhase::Begin => {
            let _ = begin_lease(app, control, target, |s| {
                let mut first = edit.clone();
                first.interaction = None;
                negative_runtime::commands(s, &Action::Edit(first))
            });
        }
        EditPhase::Set | EditPhase::Direct => {
            if !edit_runtime::current(app.runtime().session(), target, app.ui.eye) {
                return;
            }
            if let Ok(commands) = negative_runtime::commands(app.runtime().session(), &Action::Edit(edit.clone())) {
                run(app, commands);
            }
            if edit.phase == EditPhase::Set
                && let Some(lease) = lease_for(app, control, target)
            {
                clear_lease(app, &lease);
            }
        }
        _ => step_lease(app, control, target, edit.phase, |s, serial| {
            let mut next = edit.clone();
            next.interaction = Some(serial);
            negative_runtime::commands(s, &Action::Edit(next))
        }),
    }
}

fn apply_action(app: &mut LightcraftApp, ctx: &egui::Context, action: Action) {
    match action {
        Action::Set { photo, change } => {
            let roll = matches!(change, Change::MeasureRoll);
            if matches!(change, Change::Enabled(false) | Change::Advanced(false)) {
                put_selector_away(app);
            }
            if roll {
                app.end_drag();
            }
            match negative_runtime::commands(app.runtime().session(), &Action::Set { photo, change }) {
                Ok(commands) => {
                    for (id, params) in commands {
                        if let Err(error) = app.run(id, params) {
                            if roll {
                                app.toast_error(ctx, error);
                            } else {
                                app.toast(ctx, error);
                            }
                        }
                    }
                }
                Err(error) => {
                    if roll {
                        app.toast_error(ctx, error);
                    } else {
                        app.toast(ctx, error);
                    }
                }
            }
        }
        Action::ArmSelector { photo, picker } => {
            if app.ui.tool == picker.tool() {
                app.ui.tool.clear();
            } else {
                match negative_runtime::commands(app.runtime().session(), &Action::ArmSelector { photo, picker }) {
                    Ok(commands) => run(app, commands),
                    Err(error) => app.toast(ctx, error),
                }
            }
        }
        Action::ClearTool => app.ui.tool.clear(),
        Action::Done => match negative_runtime::commands(app.runtime().session(), &Action::Done) {
            Ok(commands) => run(app, commands),
            Err(error) => app.toast_error(ctx, error),
        },
        Action::Edit(edit) => apply_edit(app, edit),
    }
}

/// Whether the active photo converts and shows its Film Base and Gray Point rows: the conversion is
/// on in Advanced and its section is shown (the eye is on). The selector tools need all of it, so a
/// click can't switch another photo's conversion on.
pub fn selectors_available(app: &LightcraftApp) -> bool {
    negative_runtime::selectors_available(app.runtime().session())
}

/// Puts away an armed Film Base or Gray Point selector (its row is gone, or the conversion is off).
pub fn put_selector_away(app: &mut LightcraftApp) {
    if matches!(app.ui.tool.as_str(), "negBase" | "negGray") {
        app.ui.tool.clear();
    }
}

pub fn show(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    // an armed selector belongs to the photo it was armed on: another photo's panel may have no row for it
    // (the renderer converts only while the section's eye is on too, so the panel shows that as on)
    if !selectors_available(app) {
        put_selector_away(app);
    }
    let photo = photos::key(app.runtime().session(), id);
    let model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.negative.read(runtime.session(), photo)
    };
    let Some(model) = model else { return };
    let armed = match app.ui.tool.as_str() {
        "negBase" => Some(Picker::Base),
        "negGray" => Some(Picker::Gray),
        _ => None,
    };
    let text = words(ui.ctx());
    let context = slider_context(ui);
    let output = negative_view::panel_view(ui, &model, negative_view::Host { armed }, context, &text);
    let ctx = ui.ctx().clone();
    for action in output.actions {
        apply_action(app, &ctx, action);
    }
    for root in output.focus {
        crate::widgets::note_slider_focus(ui.ctx(), root);
    }
}

#[cfg(test)]
use lightcraft_workspace_api::negative::{LOOKS, TONES, WBS};

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_pipeline::negative::film::{Look, Tone, WbPreset};

    use std::collections::BTreeSet;

    /// The film model's names are what `develop.negative` takes: each menu lists every one of them,
    /// once.
    #[test]
    fn menus_name_every_choice_of_the_film_model() {
        let keys = |m: &[(&'static str, &'static str)]| m.iter().map(|(k, _)| *k).collect::<Vec<_>>();
        let set = |v: Vec<&'static str>| v.into_iter().collect::<BTreeSet<_>>();
        for (menu, model) in [
            (keys(&TONES), Tone::ALL.iter().map(|(_, n)| *n).collect::<Vec<_>>()),
            (keys(&LOOKS), Look::ALL.iter().map(|(_, n)| *n).collect()),
            (keys(&WBS), WbPreset::ALL.iter().map(|(_, n)| *n).collect()),
        ] {
            assert_eq!(set(menu.clone()).len(), menu.len(), "no entry twice: {menu:?}");
            assert_eq!(set(menu), set(model));
        }
    }
}
