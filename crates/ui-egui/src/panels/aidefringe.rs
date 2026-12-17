//! Thin assembly of the independent AI Defringe views, typed requests and the background pump.
use std::{
    ops::{Deref, DerefMut},
    sync::Arc,
    time::Duration,
};

use lightcraft_catalog::PhotoId;
use lightcraft_workspace_api::aidefringe::{SectionAction, SettingsAction, SettingsRequest};
use lightcraft_workspace_runtime::{aidefringe as runtime, photos};
use lightcraft_workspace_ui::{aidefringe as view, basic, labels::Labels};

use crate::LightcraftApp;

/// Compatibility wrapper around the runtime cache; older tests reset this whole value.
#[derive(Default)]
pub struct Ui {
    cache: runtime::Cache,
}

impl Deref for Ui {
    type Target = runtime::Cache;
    fn deref(&self) -> &Self::Target {
        &self.cache
    }
}

impl DerefMut for Ui {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.cache
    }
}

fn words(ctx: &egui::Context) -> Arc<Labels> {
    crate::panels::edit::words(
        ctx,
        "workspace-aidefringe-words",
        view::KEYS.iter().copied().chain(basic::KEYS.iter().copied()).chain(["AI Defringe", "Amount"]),
    )
}

/// Called every frame: takes in a finished correction and keeps the open photo's coming.
pub fn pump_background(app: &mut LightcraftApp, ctx: &egui::Context, now: f64) {
    let outcome = app.caches.aidefringe.pump(&mut app.session, now);
    if outcome.changed {
        ctx.request_repaint();
    }
    if outcome.running {
        ctx.request_repaint_after(Duration::from_millis(100));
    } else if let Some(due) = outcome.due_in {
        ctx.request_repaint_after(due);
    }
}

fn run_section_action(app: &mut LightcraftApp, ctx: &egui::Context, action: SectionAction) {
    match action {
        SectionAction::OpenSettings => {
            app.ui.dialog = Some(crate::state::Dialog::Settings { tab: "aidefringe".into() });
        }
        SectionAction::SetEnabled { .. } | SectionAction::Retry { .. } => match runtime::section_command(&app.session, &action) {
            Ok(Some((id, params))) => {
                if let Err(e) = app.run(id, params) {
                    app.ui.status = e;
                }
                app.caches.aidefringe.expedite();
                ctx.request_repaint();
            }
            Ok(None) => {}
            Err(e) => app.ui.status = e,
        },
    }
}

/// Optics ▸ Defringe ▸ AI Defringe: the switch, its Amount and how the photo's correction is coming along.
pub fn section(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let photo = photos::key(&app.session, id);
    let Some(settings) = app.session.develop_of(id) else { return };
    let Some(model) = app.caches.aidefringe.section(&mut app.session, photo, &settings) else { return };
    let text = words(ui.ctx());
    let mut actions = view::header(ui, &model, &text);
    if model.has_model {
        let scope = crate::workspace::parameter_scope(ui, egui::Id::unique(photo));
        crate::panels::edit::scalar_row(app, ui, photo, &model.amount, 0, scope, &text);
    }
    if let Some(action) = view::status(ui, &model, &text) {
        actions.push(action);
    }
    for action in actions {
        run_section_action(app, ui.ctx(), action);
    }
}

fn handle_settings(app: &mut LightcraftApp, ctx: &egui::Context, request: SettingsRequest) {
    if !app.caches.aidefringe.owns(&app.session, request.scope) {
        return;
    }
    match &request.action {
        SettingsAction::PickFile => {
            let chosen = app.services.pick_denoise_model.as_mut().and_then(|pick| pick().into_iter().next());
            if let Some(path) = chosen {
                let _ = app.caches.aidefringe.inspect(&mut app.session, &path);
                ctx.request_repaint();
            }
            return;
        }
        SettingsAction::CancelPicked => {
            app.caches.aidefringe.cancel_picked();
            ctx.request_repaint();
            return;
        }
        SettingsAction::RemoveModel | SettingsAction::AcceptPicked => {}
    }
    let command = app.caches.aidefringe.settings_command(&app.session, &request);
    match command {
        Ok(Some((id, params))) => {
            let result = app.run(id, params);
            if matches!(request.action, SettingsAction::RemoveModel) {
                app.caches.aidefringe.finish_remove(result.map(|_| ()));
            } else {
                app.caches.aidefringe.finish_install(result);
            }
            ctx.request_repaint();
        }
        Ok(None) => {}
        Err(e) => app.ui.status = e,
    }
}

/// Settings ▸ AI Defringe: the installed model, and installing or removing one.
pub fn settings_tab(app: &mut LightcraftApp, ui: &mut egui::Ui, _t: &crate::theme::Tokens) {
    let settings = app.caches.aidefringe.settings(&mut app.session);
    let text = words(ui.ctx());
    let options = view::SettingsOptions { can_pick_file: app.services.pick_denoise_model.is_some() };
    if let Some(request) = view::settings_page(ui, &settings, options, &text) {
        handle_settings(app, ui.ctx(), request);
    }
}
