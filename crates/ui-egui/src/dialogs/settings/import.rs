//! Settings › Import: host adapter for the workspace view.
//!
//! The preset picker, metadata fields, XMP preferences and auto-import controls live in
//! `lightcraft_workspace_ui::settings::import`; folder pickers and command dispatch stay here.

use lightcraft_workspace_api::settings::ImportAction;
use lightcraft_workspace_runtime::settings as runtime_settings;
use lightcraft_workspace_ui::settings::import as view;

use crate::LightcraftApp;
use crate::theme::Tokens;

pub(super) fn import_tab(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let labels = super::labels(ui.ctx());
    let mut state = {
        let auto_import_error = app.ui.auto_import_error.as_ref().map(|(folder, error)| (folder.as_str(), error.as_str()));
        let preset_cache_key = runtime_settings::preset_cache_key(app.runtime().session().presets.generation(), crate::i18n::language().code());
        let host = runtime_settings::ImportHost {
            import_dropped_directly: app.ui.settings.import_dropped_directly,
            can_pick_folder: app.services.pick_folder.is_some(),
            auto_import_error,
            draft_scope: app.runtime().library_generation(),
            preset_cache_key,
        };
        runtime_settings::import_settings(app.runtime().session(), host)
    };
    let actions = view::show(ui, t, &labels, super::chrome(ui.ctx()), &mut state);
    for action in actions {
        if let Err(error) = runtime_settings::validate_import_action(&state, &action) {
            log::warn!("settings: {error}");
            continue;
        }
        match action {
            ImportAction::SetImportDropped(on) => app.ui.settings.import_dropped_directly = on,
            ImportAction::ChooseAutoImportFolder => {
                if let Some(folder) = app.services.pick_folder.as_mut().and_then(|pick| pick()) {
                    let (id, params) = runtime_settings::auto_import_folder_command(&folder);
                    if let Err(error) = app.run(id, params) {
                        app.toast(ui.ctx(), error);
                    }
                }
            }
            ImportAction::TurnOffAutoImport => {
                if let Ok(Some((id, params))) = runtime_settings::import_command(&state, &action) {
                    let _ = app.run(id, params);
                }
                app.ui.auto_import_error = None;
            }
            _ => match runtime_settings::import_command(&state, &action) {
                Ok(Some((id, params))) => {
                    if let Err(error) = app.run(id, params) {
                        log::warn!("settings: {error}");
                    }
                }
                Ok(None) => {}
                Err(error) => log::warn!("settings: {error}"),
            },
        }
    }
}

#[cfg(test)]
#[cfg(not(target_arch = "wasm32"))]
#[path = "auto_import_controls_port_tests.rs"]
mod auto_import_controls_port_tests;
