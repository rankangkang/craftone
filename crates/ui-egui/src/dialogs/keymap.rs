//! Help ▸ Keyboard Shortcuts: host capture and keymap persistence around the engine-free view.

use lightcraft_workspace_api::dialogs::keymap::{Bindable, Capture, Intent, Recording};
use lightcraft_workspace_runtime::dialogs::keymap as runtime;

use super::text::HostText;
use crate::LightcraftApp;
use crate::shortcuts;

fn measuring(ui: &egui::Ui) -> bool {
    ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx())
}

/// Draw the Keyboard Shortcuts editor: search and "show all", Reset All, one row per bindable
/// command, and the fixed non-command keys. Pending shortcut capture is processed once per frame.
pub fn body(app: &mut LightcraftApp, ui: &mut egui::Ui, _t: &crate::theme::Tokens) {
    let is_measuring = measuring(ui);
    if !is_measuring && let Some(intent) = capture(app, ui.ctx()) {
        dispatch(app, ui.ctx(), intent);
    }
    let mac = ui.ctx().os() == egui::os::OperatingSystem::Mac;
    let bindables: Vec<Bindable> =
        shortcuts::bindable().iter().map(|command| Bindable { id: command.id, label: command.label, default: command.default }).collect();
    let rows = runtime::rows(&bindables, &app.ui.settings.keymap, app.recording_shortcut.as_deref(), |id, default| {
        shortcuts::binding(&app.ui.settings.keymap, id, default).map(str::to_owned)
    });
    let aliases: Vec<(&'static str, &'static str)> =
        shortcuts::ALIASES.iter().map(|(shortcut, id, _)| (*shortcut, shortcuts::find_bindable(id).map_or(*id, |command| command.label))).collect();
    let taken: Vec<_> = shortcuts::saved_keys(&app.ui.settings.keymap).map(|(_, key)| key).collect();
    let fixed = runtime::fixed_rows(&aliases, |shortcut| shortcuts::parse(shortcut).is_some_and(|key| taken.contains(&key)));
    // The host's adaptive list height writes per-pass dialog state; skip it in measurement passes.
    let list_height = if is_measuring { 400.0 } else { crate::panels::dialogs::list_height(ui, 400.0) };
    let view = lightcraft_workspace_ui::dialogs::keymap::View {
        rows: &rows,
        fixed: &fixed,
        can_reset_all: !app.ui.settings.keymap.is_empty(),
        mac,
        list_height,
    };
    if let Some(intent) = lightcraft_workspace_ui::dialogs::keymap::body(ui, &HostText, view) {
        dispatch(app, ui.ctx(), intent);
    }
}

fn dispatch(app: &mut LightcraftApp, ctx: &egui::Context, intent: Intent) {
    match intent {
        Intent::StartRecording(id) => app.recording_shortcut = Some(id),
        Intent::StopRecording => app.recording_shortcut = None,
        Intent::Assign { id, shortcut } => apply(app, ctx, runtime::set_shortcut_params(&id, Some(&shortcut))),
        Intent::Clear(id) => apply(app, ctx, runtime::set_shortcut_params(&id, None)),
        Intent::Reset(id) => apply(app, ctx, runtime::reset_shortcut_params(&id)),
        Intent::ResetAll => {
            let _ = app.run("app.resetShortcuts", runtime::reset_all_params());
            app.recording_shortcut = None;
        }
    }
}

/// Run `app.setShortcut` and say what changed (a key taken from another command, or why not).
fn apply(app: &mut LightcraftApp, ctx: &egui::Context, params: serde_json::Value) {
    match app.run("app.setShortcut", params) {
        Ok(result) => {
            let response = runtime::parse_set_response(&result);
            let lost: Vec<String> = response
                .removed_from
                .iter()
                .map(|id| shortcuts::find_bindable(id).map_or_else(|| id.clone(), |command| crate::i18n::tr(command.label).to_owned()))
                .collect();
            if !lost.is_empty() {
                app.toast_for(ctx, crate::i18n::tr_format!("Removed from {}", lost.join(", ")), 3.0);
            }
        }
        Err(e) => app.toast_for(ctx, e, 3.0),
    }
}

/// While a row is recording: the first key press becomes its shortcut, Esc cancels.
fn capture(app: &mut LightcraftApp, ctx: &egui::Context) -> Option<Intent> {
    let recording = Recording::from_id(app.recording_shortcut.as_deref());
    recording.id()?;
    let pressed = ctx.input(|i| {
        i.events.iter().find_map(|event| match event {
            // ⌘, ⇧, ⌥ and ⌃ on their own arrive as keys too: keep waiting for the key they modify.
            egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } if !shortcuts::is_modifier(*key) => Some((*key, *modifiers)),
            // the windowing layer turns ⌘C / ⌘X / ⌘V (with or without other modifiers) into these
            egui::Event::Copy => Some((egui::Key::C, i.modifiers)),
            egui::Event::Cut => Some((egui::Key::X, i.modifiers)),
            egui::Event::Paste(_) => Some((egui::Key::V, i.modifiers)),
            _ => None,
        })
    });
    let (key, modifiers) = pressed?;
    // The key press is ours: nothing else (a focused button's Space, Tab navigation) acts on it.
    ctx.input_mut(|i| {
        i.events.retain(|event| {
            !matches!(event, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_))
        });
    });
    let capture = if key == egui::Key::Escape && modifiers.is_none() {
        Capture::Cancel
    } else {
        match shortcuts::format(modifiers, key) {
            Some(shortcut) => Capture::Assign(shortcut),
            None => Capture::Rejected,
        }
    };
    let decision = lightcraft_workspace_api::dialogs::keymap::decide_capture(&recording, capture);
    app.recording_shortcut = decision.recording.id().map(str::to_owned);
    if decision.rejected {
        app.toast_for(ctx, crate::i18n::tr("That key can't be used as a shortcut"), 3.0);
    }
    decision.intent
}

#[cfg(test)]
#[path = "keymap_external155_tests.rs"]
mod keymap_external155_tests;
