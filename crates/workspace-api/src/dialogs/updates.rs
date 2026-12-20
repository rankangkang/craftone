//! Pure software-update status, dialog model, choices and update policy shared by native and web.

/// The updater's outcome, mirrored without depending on `craft-update`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Failed(String),
    Installing,
    Ready,
    Managed,
    Updated(String),
    InstallFailed(String),
}

impl UpdateStatus {
    pub fn is_idle(&self) -> bool {
        matches!(self, UpdateStatus::Idle)
    }

    pub fn is_updated(&self) -> bool {
        matches!(self, UpdateStatus::Updated(_))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Close,
    CheckAgain,
    RestartToUpdate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub label_key: &'static str,
    pub id: &'static str,
    pub action: Action,
}

/// The buttons a requested-check result shows for `status`, in order.
pub fn choices(status: &UpdateStatus) -> Vec<Choice> {
    if matches!(status, UpdateStatus::Checking | UpdateStatus::Idle) {
        return Vec::new();
    }
    let mut choices = vec![Choice { label_key: "OK", id: "button:updatesOk", action: Action::Close }];
    match status {
        UpdateStatus::Failed(_) | UpdateStatus::InstallFailed(_) => {
            choices.push(Choice { label_key: "Check Again", id: "button:updatesCheckAgain", action: Action::CheckAgain });
        }
        UpdateStatus::Ready => {
            choices.push(Choice { label_key: "Restart to Update", id: "button:updatesRestart", action: Action::RestartToUpdate });
        }
        _ => {}
    }
    choices
}

/// The requested-check result dialog shows for every status but idle and never over the startup prompt.
pub fn result_window_shows(status: &UpdateStatus, prompt_open: bool) -> bool {
    !prompt_open && !status.is_idle()
}

/// Modal update prompts and results own the keyboard; the installed-version notice stays modeless.
pub fn blocks_input(status: &UpdateStatus, prompt_open: bool, nightly: bool) -> bool {
    !nightly && (prompt_open || !matches!(status, UpdateStatus::Idle | UpdateStatus::Updated(_)))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateInfo {
    pub app: String,
    pub developer: String,
    pub version: String,
    pub releases_url: String,
    pub ready_text: String,
}

/// View model for the native result dialog and (with `UpdateStatus::Idle`) the web message dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateModel {
    pub title: &'static str,
    pub info: UpdateInfo,
    pub status: UpdateStatus,
    pub choices: Vec<Choice>,
    pub modeless: bool,
}

impl UpdateModel {
    pub fn new(info: UpdateInfo, status: UpdateStatus) -> Self {
        let choices = choices(&status);
        let modeless = status.is_updated();
        Self { title: "Craftone Updates", info, status, choices, modeless }
    }

    pub fn app_version(&self) -> String {
        format!("{} v{}", self.info.app, self.info.version)
    }

    pub fn developer_line(&self) -> String {
        format!("by {}", self.info.developer)
    }

    pub fn is_spinner(&self) -> bool {
        matches!(self.status, UpdateStatus::Checking | UpdateStatus::Installing)
    }

    pub fn error(&self) -> Option<&str> {
        match &self.status {
            UpdateStatus::Failed(error) | UpdateStatus::InstallFailed(error) => Some(error),
            _ => None,
        }
    }

    pub fn error_heading(&self) -> Option<&'static str> {
        match self.status {
            UpdateStatus::Failed(_) => Some("Could not check for updates."),
            UpdateStatus::InstallFailed(_) => Some("The update could not be installed:"),
            _ => None,
        }
    }
}

/// The browser's one OK button for a requested update check.
pub const WEB_OK: Choice = Choice { label_key: "OK", id: "button:updatesWebOk", action: Action::Close };
