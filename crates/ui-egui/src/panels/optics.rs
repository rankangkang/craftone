//! Thin assembly of the independent Optics, lens-profile and Defringe views.
use std::sync::Arc;

use lightcraft_catalog::PhotoId;
use lightcraft_workspace_api::optics::{Action, Tool};
use lightcraft_workspace_runtime::{optics as runtime, photos};
use lightcraft_workspace_ui::{aidefringe as ai_view, basic, labels::Labels, optics as view};

use crate::LightcraftApp;

fn keys() -> impl Iterator<Item = &'static str> {
    view::KEYS
        .iter()
        .copied()
        .chain(ai_view::KEYS.iter().copied())
        .chain(basic::KEYS.iter().copied())
        .chain(runtime::CONTROL_IDS.iter().filter_map(|id| lightcraft_develop::controls::find(id).map(|spec| spec.label)))
}

/// Translated labels for callers outside a frame (the legacy readout entry point).
pub(crate) fn labels() -> Labels {
    Labels::new(keys().map(|key| (key, translate(key))))
}

fn words(ctx: &egui::Context) -> Arc<Labels> {
    crate::panels::edit::words(ctx, "workspace-optics-words", keys())
}

fn translate(key: &'static str) -> String {
    match key {
        "Profile: {} (chosen)" => crate::i18n::tr_format!("Profile: {} (chosen)", "{0}"),
        "Profile: {} (lens database)" => crate::i18n::tr_format!("Profile: {} (lens database)", "{0}"),
        "No lens profile found for {}." => crate::i18n::tr_format!("No lens profile found for {}.", "{0}"),
        "Removing fringes… {pct}%" => crate::i18n::tr_format!("Removing fringes… {pct}%", pct = "{pct}"),
        "AI Defringe failed: {why}" => crate::i18n::tr_format!("AI Defringe failed: {why}", why = "{why}"),
        "Licence: {licence}" => crate::i18n::tr_format!("Licence: {licence}", licence = "{licence}"),
        _ => crate::i18n::tr(key).to_owned(),
    }
}

fn action_photo(action: &Action) -> Option<lightcraft_workspace_api::PhotoRef> {
    match action {
        Action::SetRemoveCa { photo, .. }
        | Action::SetLensProfile { photo, .. }
        | Action::ChooseLens { photo, .. }
        | Action::SetTool { photo, .. } => Some(*photo),
    }
}

fn run_action(app: &mut LightcraftApp, ctx: &egui::Context, action: Action) {
    let Some(photo) = action_photo(&action) else { return };
    if Some(photo) != app.runtime().active_photo_id().map(|id| photos::key(app.runtime().session(), id)) {
        return;
    }
    match action {
        Action::SetRemoveCa { .. } | Action::SetLensProfile { .. } => {
            let lookup = matches!(&action, Action::SetLensProfile { value: true, .. });
            match runtime::command(app.runtime().session(), &action) {
                Ok(Some((id, params))) => {
                    let ok = app.run(id, params).is_ok();
                    if ok
                        && lookup
                        && let Ok(photo_id) = photos::resolve(app.runtime().session(), photo)
                    {
                        let ids = runtime::look_up_ids(app.runtime().session(), photo_id);
                        app.ui.lens_lookup_ids.extend(ids);
                    }
                }
                Ok(None) => {}
                Err(e) => app.ui.status = e,
            }
            ctx.request_repaint();
        }
        Action::ChooseLens { photo, name } => {
            match runtime::command(app.runtime().session(), &Action::ChooseLens { photo, name: name.clone() }) {
                Ok(Some((id, params))) => match app.run(id, params) {
                    Ok(value) => {
                        if let Some(why) = value["skipped"].as_array().and_then(|skipped| skipped.first()).and_then(|s| s["why"].as_str()) {
                            app.ui.status = crate::i18n::tr_format!("{name} wasn't applied: {why}", name = name, why = why);
                        }
                    }
                    Err(e) => app.ui.status = e,
                },
                Ok(None) => {}
                Err(e) => app.ui.status = e,
            }
            ctx.request_repaint();
        }
        Action::SetTool { tool, .. } => {
            let next = tool.map(runtime::tool_name);
            if app.ui.tool != next.unwrap_or("") {
                match tool {
                    Some(tool) => {
                        app.ui.tool = runtime::tool_name(tool).to_owned();
                        if tool == Tool::SampleFringe {
                            let tip =
                                crate::i18n::tr("Click a purple or green fringe on the photo. Drag up or down to change the amount. Esc to stop.");
                            app.toast(ctx, tip.to_owned());
                        }
                    }
                    None => app.ui.tool.clear(),
                }
            }
        }
    }
}

/// Complete Optics section in the panel's original order and margins.
pub(crate) fn section(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.optics.read(runtime.session(), id)
    };
    let Some(model) = model else { return };
    let text = words(ui.ctx());
    let scope = crate::workspace::parameter_scope(ui, egui::Id::unique(model.photo));
    let mut lens_profile = model.lens_profile;
    for action in view::header(ui, &model, &text) {
        if let Action::SetLensProfile { value, .. } = &action {
            lens_profile = *value;
        }
        run_action(app, ui.ctx(), action);
    }
    if lens_profile {
        for (index, s) in model.profile.iter().enumerate() {
            crate::panels::edit::scalar_row(app, ui, model.photo, s, index, scope, &text);
        }
    }
    basic::subtitle(ui, text.text("Manual"));
    for (index, s) in model.manual.iter().enumerate() {
        crate::panels::edit::scalar_row(app, ui, model.photo, s, index, scope, &text);
    }
    ui.add_space(6.0);
    let open = app.ui.flyout_open("defringe");
    if view::defringe_row(ui, model.photo, open, crate::workspace::in_workspace(ui.ctx()), &text) {
        app.ui.toggle_flyout("defringe");
        if open && app.ui.tool == runtime::tool_name(Tool::SampleFringe) {
            app.ui.tool.clear();
        }
    }
    if open {
        crate::panels::aidefringe::section(app, ui, id);
        basic::subtitle(ui, text.text("Manual"));
        let active = app.ui.tool == runtime::tool_name(Tool::SampleFringe);
        if let Some(action) = view::sample_fringe(ui, model.photo, active, &text) {
            run_action(app, ui.ctx(), action);
        }
        for (index, s) in model.defringe.iter().enumerate() {
            crate::panels::edit::scalar_row(app, ui, model.photo, s, index, scope, &text);
        }
        basic::subtitle(ui, text.text("Lateral Chromatic Aberration"));
        for (index, s) in model.lateral.iter().enumerate() {
            crate::panels::edit::scalar_row(app, ui, model.photo, s, index, scope, &text);
        }
    }
    ui.add_space(8.0);
}
