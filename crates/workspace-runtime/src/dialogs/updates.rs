//! Software-update view-model assembly and channel policy.

use lightcraft_workspace_api::dialogs::updates::{UpdateInfo, UpdateModel, UpdateStatus};

pub const NIGHTLY_ERROR: &str = "Craftone Nightly uses a separate update channel";
pub const WEB_CHECK_MESSAGE: &str = "Update check is not supported in the web browser.";

/// Build the shared native/web view model for `status`.
pub fn model(info: UpdateInfo, status: UpdateStatus) -> UpdateModel {
    UpdateModel::new(info, status)
}

/// A manual check is refused on Nightly, which follows the launcher's channel.
pub fn check_request(nightly: bool) -> Result<(), &'static str> {
    if nightly { Err(NIGHTLY_ERROR) } else { Ok(()) }
}

/// The web build has no updater; its dialog reports this message.
pub fn web_check() -> UpdateModel {
    model(UpdateInfo { app: "Craftone".into(), version: String::new(), ..Default::default() }, UpdateStatus::Idle)
}
