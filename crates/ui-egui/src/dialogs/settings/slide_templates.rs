//! Settings ▸ Slideshow ▸ Templates: host adapter for the workspace Template Browser.
//!
//! File pickers, command dispatch and toast messages stay here; the list, hover, context menus,
//! rename/delete confirmation and save field live in `lightcraft_workspace_ui::settings::slide_templates`.

use lightcraft_workspace_api::settings::{PREVIOUS_TEMPLATE, TemplateAction, TemplateEntry, TemplateListing};
use lightcraft_workspace_runtime::settings as runtime_settings;
use lightcraft_workspace_ui::settings::slide_templates as view;
use serde_json::Value;

use crate::LightcraftApp;
use crate::theme::Tokens;

/// The template the pointer is over in the browser (its id), which the preview shows.
pub fn hovered(ctx: &egui::Context) -> Option<String> {
    view::hovered(ctx)
}

fn shown_name(listing: &TemplateListing, id: &str) -> Option<String> {
    listing.templates.iter().chain(listing.previous.iter()).find(|entry| entry.id == id).map(|entry: &TemplateEntry| {
        if entry.builtin || entry.id == PREVIOUS_TEMPLATE { crate::i18n::tr(&entry.name).to_owned() } else { entry.name.clone() }
    })
}

fn toast_with_warnings(app: &mut LightcraftApp, ctx: &egui::Context, result: Result<Value, String>, done: impl FnOnce(&Value) -> String) -> bool {
    match result {
        Ok(r) => {
            let mut msg = done(&r);
            let warnings: Vec<&str> = r["warnings"].as_array().map(|w| w.iter().filter_map(|w| w.as_str()).collect()).unwrap_or_default();
            if !warnings.is_empty() {
                msg = format!("{msg} · {}", warnings.join(" · "));
            }
            if !msg.is_empty() {
                app.toast(ctx, msg);
            }
            true
        }
        Err(e) => {
            app.toast(ctx, e);
            false
        }
    }
}

fn act(
    app: &mut LightcraftApp,
    ui: &egui::Ui,
    command: Result<Option<runtime_settings::Command>, String>,
    done: impl FnOnce(&Value) -> String,
) -> bool {
    match command {
        Ok(Some((id, params))) => {
            let ctx = ui.ctx().clone();
            let result = app.run(id, params);
            toast_with_warnings(app, &ctx, result, done)
        }
        Ok(None) => false,
        Err(e) => {
            app.toast(ui.ctx(), e);
            false
        }
    }
}

/// The Templates section.
pub fn section(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let labels = super::labels(ui.ctx());
    let mut listing = runtime_settings::template_listing(app.runtime_mut().session_mut());
    listing.can_import = app.services.pick_slideshow_templates.is_some();
    listing.can_export = app.services.save_slideshow_template.is_some();
    let actions = view::section(ui, t, &labels, super::chrome(ui.ctx()), &listing);
    for action in actions {
        match action {
            TemplateAction::Apply(id) => {
                let name = shown_name(&listing, &id).unwrap_or_else(|| id.clone());
                let command = runtime_settings::template_command(&TemplateAction::Apply(id));
                act(app, ui, command, |_| crate::i18n::tr_format!("Applied {name}", name = name));
            }
            TemplateAction::Update(id) => {
                let name = shown_name(&listing, &id).unwrap_or_else(|| id.clone());
                let command = runtime_settings::template_command(&TemplateAction::Update(id));
                act(app, ui, command, |_| crate::i18n::tr_format!("Updated {name}", name = name));
            }
            TemplateAction::Rename { id, name } => {
                let command = runtime_settings::template_command(&TemplateAction::Rename { id, name });
                act(app, ui, command, |_| String::new());
            }
            TemplateAction::Delete(id) => {
                let command = runtime_settings::template_command(&TemplateAction::Delete(id));
                act(app, ui, command, |_| String::new());
            }
            TemplateAction::Save(name) => {
                let command = runtime_settings::template_command(&TemplateAction::Save(name.clone()));
                if act(app, ui, command, |_| crate::i18n::tr_format!("Saved template {name}", name = name)) {
                    ui.data_mut(|d| d.remove::<String>(egui::Id::unique("settingsSlideshowTemplateNewName")));
                }
            }
            TemplateAction::Export(id) => {
                let Ok(template) = app.runtime_mut().session_mut().slide_template(&id) else { continue };
                let file =
                    format!("{}.json", lightcraft_engine::slide_template::file_stem(&template.name).unwrap_or_else(|| "Slideshow Template".into()));
                if let Some(path) = app.services.save_slideshow_template.as_mut().and_then(|save| save(&file)) {
                    let (cmd, params) = runtime_settings::template_export_command(&id, &path);
                    let ctx = ui.ctx().clone();
                    let result = app.run(cmd, params);
                    toast_with_warnings(app, &ctx, result, |r| {
                        crate::i18n::tr_format!("Exported to {path}", path = r["path"].as_str().unwrap_or_default())
                    });
                }
            }
            TemplateAction::Import => {
                let paths = app.services.pick_slideshow_templates.as_mut().map(|pick| pick()).unwrap_or_default();
                for path in paths {
                    let (cmd, params) = runtime_settings::template_import_command(&path);
                    let ctx = ui.ctx().clone();
                    let result = app.run(cmd, params);
                    toast_with_warnings(app, &ctx, result, |r| {
                        crate::i18n::tr_format!("Imported {name}", name = r["name"].as_str().unwrap_or_default())
                    });
                }
            }
        }
    }
}
