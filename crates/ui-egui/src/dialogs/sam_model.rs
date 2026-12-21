//! SAM 3 model dialog: host browser/folder/menu services around the engine-free workspace view.

use super::text::HostText;
use crate::LightcraftApp;
use lightcraft_workspace_api::dialogs::sam_model::{self as api, SamAction};

const SAM_HELP: &str = api::SAM_HELP;

/// No SAM 3 model, no download running and nowhere to download it from: installing it by hand is
/// all the dialog can offer.
pub(super) fn sam_by_hand(sam: &lightcraft_engine::segment::Segmenter) -> bool {
    lightcraft_workspace_runtime::dialogs::sam_model::sam_by_hand_segmenter(sam)
}

/// Open the configured SAM 3 folder itself; revealing a file opens its parent instead.
pub(crate) fn show_model_folder(app: &mut LightcraftApp) -> Result<serde_json::Value, String> {
    let dir = app.runtime().session().segmenter.dir.clone().ok_or("no folder is set for the SAM 3 model")?;
    let path = dir.to_str().ok_or("the model folder path is not valid UTF-8")?;
    let open = app.services.open_with.as_mut().ok_or("opening model folders is not available here")?;
    // Create only after the host action is available. Existing model files are left alone.
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    #[cfg(target_os = "linux")]
    if let Some(open_folder) = app.services.open_model_folder.clone() {
        let path = path.to_string();
        crate::tasks::system(app, "Show in File Manager", crate::tasks::System::Open(open_folder, path.clone()))?;
        return Ok(serde_json::json!({"path": path, "background": true}));
    }
    open(path, "")?;
    Ok(serde_json::json!({"path": path}))
}

#[cfg(test)]
fn sam_download(ui: &mut egui::Ui, d: &lightcraft_engine::segment::DownloadStatus) -> bool {
    let snapshot = lightcraft_workspace_runtime::dialogs::sam_model::download_snapshot(d);
    lightcraft_workspace_ui::dialogs::sam_model::download(ui, &snapshot, &HostText) == Some(SamAction::CancelDownload)
}

/// The SAM 3 dialog: what the model is, its size and licence, and the download's progress.
pub(super) fn sam_model_body(app: &mut LightcraftApp, ui: &mut egui::Ui, error: Option<&str>) {
    let can_open_folder = crate::menus::ui_enabled(app, "app.openSamModelFolder");
    let snapshot = lightcraft_workspace_runtime::dialogs::sam_model::snapshot(app.runtime().session(), can_open_folder);
    let folder_label = crate::menus::reveal_label();
    let action = lightcraft_workspace_ui::dialogs::sam_model::body(ui, &snapshot, error, folder_label, &HostText);
    match action {
        Some(SamAction::CancelDownload) => {
            app.runtime_mut().session_mut().segmenter.cancel_download();
        }
        Some(SamAction::OpenLicense) => {
            let _ = crate::links::open(app, &snapshot.license_url);
        }
        Some(SamAction::OpenHelp) => {
            if let Err(e) = crate::links::open(app, SAM_HELP) {
                app.toast(ui.ctx(), e);
            }
        }
        Some(SamAction::OpenFolder) => {
            if let Err(e) = app.run("app.openSamModelFolder", serde_json::json!({})) {
                app.toast_error(ui.ctx(), e);
            }
        }
        Some(SamAction::Download) | None => {}
    }
}

#[cfg(test)]
#[path = "sam_model_port155_tests.rs"]
mod sam_model_port155_tests;
