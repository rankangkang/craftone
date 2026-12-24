//! Settings ▸ Slideshow ▸ Overlays: host adapter for the workspace view.
//!
//! The controls and row identities live in `lightcraft_workspace_ui::settings::slide_overlays`;
//! file pickers, the engine's export watermark and command dispatch stay here.

use lightcraft_workspace_api::settings::{OverlayAction, OverlayEdit, OverlayHost, PlateField};
use lightcraft_workspace_runtime::settings as runtime_settings;
use lightcraft_workspace_ui::settings::slide_overlays as view;

use crate::LightcraftApp;
use crate::theme::Tokens;

fn export_watermark(app: &LightcraftApp) -> Option<serde_json::Value> {
    app.runtime()
        .session()
        .last_export
        .as_ref()
        .and_then(|export| export.get("watermark"))
        .filter(|value| value.is_object() || value.is_string())
        .cloned()
}

fn apply_overlay_actions(app: &mut LightcraftApp, ui: &egui::Ui, generation: u64, actions: Vec<OverlayAction>) {
    if actions.is_empty() {
        return;
    }
    for action in actions {
        match action {
            OverlayAction::Commit(edit) => {
                let live = runtime_settings::overlay_from_engine(&app.runtime().session().slide_overlays);
                match runtime_settings::overlay_command(&live, &OverlayAction::Commit(edit)) {
                    Ok(Some((id, params))) => {
                        let _ = app.run(id, params);
                    }
                    Ok(None) => {}
                    Err(error) => log::warn!("settings: {error}"),
                }
            }
            OverlayAction::Preview(edit) => {
                if let Err(error) = runtime_settings::apply_overlay_preview(app.runtime_mut().session_mut(), &edit) {
                    log::warn!("settings: {error}");
                }
            }
            OverlayAction::ChoosePlateImage => {
                if let Some(file) = app.services.pick_files.as_mut().and_then(|pick| pick().into_iter().next()) {
                    let live = runtime_settings::overlay_from_engine(&app.runtime().session().slide_overlays);
                    let edit = OverlayEdit::Plate(PlateField::Image(file));
                    match runtime_settings::overlay_command(&live, &OverlayAction::Commit(edit)) {
                        Ok(Some((id, params))) => {
                            let _ = app.run(id, params);
                        }
                        Ok(None) => {}
                        Err(error) => log::warn!("settings: {error}"),
                    }
                }
            }
            OverlayAction::UseExportWatermark => {
                if let Some(watermark) = export_watermark(app) {
                    let (id, params) = runtime_settings::export_watermark_command(&watermark);
                    let _ = app.run(id, params);
                }
            }
        }
    }
    if super::controls::live(ui) {
        let after = runtime_settings::overlay_from_engine(&app.runtime().session().slide_overlays);
        view::sync_text_rows(ui.ctx(), generation, &after.texts);
    }
}

fn overlay_host(app: &LightcraftApp) -> OverlayHost {
    OverlayHost { can_pick_image: app.services.pick_files.is_some(), has_export_watermark: export_watermark(app).is_some() }
}

/// The Overlays sections.
pub fn sections(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let labels = super::labels(ui.ctx());
    let generation = app.runtime().library_generation();
    let warnings = runtime_settings::overlay_warnings(app.runtime().session());
    let host = overlay_host(app);
    let mut state = runtime_settings::overlay_from_engine(&app.runtime().session().slide_overlays);
    let (actions, _removed) =
        view::sections(ui, t, &labels, super::chrome(ui.ctx()), &mut state, &view::OverlayContext { host, generation, warnings: &warnings });
    apply_overlay_actions(app, ui, generation, actions);
}

/// The text-overlay row list, shared with the direct flow tests.
#[cfg(test)]
fn text_overlays(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) -> bool {
    let labels = super::labels(ui.ctx());
    let generation = app.session.library_generation();
    let mut state = runtime_settings::overlay_from_engine(&app.session.slide_overlays);
    let (actions, removed) = view::text_overlays(ui, t, &labels, super::chrome(ui.ctx()), &mut state, generation);
    apply_overlay_actions(app, ui, generation, actions);
    removed
}

#[cfg(test)]
#[path = "slide_overlays_sdk_tests.rs"]
mod slide_overlays_sdk_tests;
