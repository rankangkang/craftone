//! Host composition and post-startup operations. Platform services remain in the
//! executable that owns the device, browser storage or the snapshot output directory.
use crate::panels::workspace_text::HostText;
use crate::{LightcraftApp, Services};
use lightcraft_engine::Session;
use lightcraft_workspace_api::{
    PhotoRef, PrecisionRequest,
    host::{Close, Notices},
    library_problem::StartupProblem,
};
use lightcraft_workspace_runtime::{
    host,
    preview::{PrecisionJob, PrecisionKey, Ready},
};

pub use lightcraft_workspace_runtime::{HostProfile, WorkspaceRuntime};

pub enum Host {
    Desktop { native_menu: bool, precision: bool, hdr_disabled: bool },
    Browser { chinese_font: Vec<u8> },
    Snapshot,
}
impl Host {
    pub fn profile(&self) -> HostProfile {
        match self {
            Self::Desktop { .. } => HostProfile::Desktop,
            Self::Browser { .. } => HostProfile::Browser,
            Self::Snapshot => HostProfile::Snapshot,
        }
    }

    pub fn attach(self, session: Session, services: Services) -> LightcraftApp {
        let runtime = WorkspaceRuntime::for_host(session, self.profile());
        self.attach_runtime(runtime, services)
    }

    pub fn attach_runtime(self, runtime: WorkspaceRuntime, services: Services) -> LightcraftApp {
        // Re-wrap at the target profile so a mismatched runtime still gets its host's defaults.
        let runtime = WorkspaceRuntime::for_host(runtime.into_session(), self.profile());
        let mut app = LightcraftApp::new_workspace_runtime(runtime, services);
        match self {
            Self::Desktop { native_menu, precision, hdr_disabled } => {
                app.native_menu = native_menu;
                app.integrated_titlebar = cfg!(target_os = "macos");
                app.precision.available = precision;
                app.precision.hdr_disabled = hdr_disabled;
                app.gpu_notice = true;
                app.disk_space_notice = true;
            }
            Self::Browser { chinese_font } => app = app.with_chinese_font(chinese_font),
            Self::Snapshot => {
                app.ui.settings.gpu = false;
                app.open_on_empty_library();
            }
        }
        app
    }
}

/// Post-startup operations for the window, browser storage and native
/// precision surface. No host needs a mutable catalog or selection.
impl LightcraftApp {
    pub fn storage(&mut self) -> host::Storage<'_> {
        self.runtime_mut().storage()
    }
    pub(crate) fn open_library_id(&self) -> Option<u64> {
        self.runtime().open_library_id()
    }
    pub(crate) fn workspace_runtime(&self) -> &lightcraft_workspace_runtime::WorkspaceRuntime {
        self.runtime()
    }
    pub(crate) fn current_library_id(&self) -> u64 {
        self.runtime().library_generation()
    }
    pub(crate) fn upgrade_files(&self, text: &str) -> Option<Vec<&str>> {
        self.runtime().upgrade_files(text)
    }
    pub fn library_dir(&self) -> Option<&std::path::Path> {
        self.runtime().library_dir()
    }
    pub fn has_unsaved_changes(&self) -> bool {
        self.runtime().has_unsaved_changes()
    }
    pub fn active_original(&self) -> Option<&str> {
        self.runtime().active_original()
    }
    pub(crate) fn active_photo_ref(&self) -> Option<PhotoRef> {
        self.runtime().active_photo_ref()
    }
    pub(crate) fn active_photo_id(&self) -> Option<lightcraft_catalog::PhotoId> {
        self.runtime().active_photo_id()
    }
    pub(crate) fn photo_ref(&self, id: lightcraft_catalog::PhotoId) -> PhotoRef {
        self.runtime().photo_ref(id)
    }
    pub(crate) fn photo_exists(&self, id: lightcraft_catalog::PhotoId) -> bool {
        self.runtime().photo_exists(id)
    }
    pub(crate) fn photo_file_name(&self, id: lightcraft_catalog::PhotoId) -> Option<&str> {
        self.runtime().photo_file_name(id)
    }
    pub fn first_visible(&mut self) -> Option<PhotoRef> {
        self.runtime_mut().first_visible()
    }
    pub fn cache_budget(&self) -> u64 {
        self.runtime().cache_budget()
    }
    pub fn preview_cache(&self) -> std::sync::Arc<lightcraft_engine::media::PreviewCache> {
        self.runtime().preview_cache()
    }
    pub fn begin_precision(&mut self, request: PrecisionRequest) -> Result<PrecisionJob, String> {
        self.runtime_mut().begin_precision(request)
    }
    pub fn accept_precision<T>(&mut self, frame: Ready<T>, key: PrecisionKey) -> Option<T> {
        self.runtime_mut().accept_precision(frame, key)
    }
    /// Open an empty library on a grid with the sidebar, where the import paths are offered.
    pub fn open_on_empty_library(&mut self) {
        if lightcraft_workspace_runtime::empty_library::is_empty(self.runtime().session()) {
            if self.ui.view != crate::state::ViewMode::SquareGrid {
                self.ui.view = crate::state::ViewMode::PhotoGrid;
            }
            self.ui.left_panel = true;
        }
    }
    /// Show the recent-library chooser for a launch that asks which library to open.
    pub fn show_library_chooser(&mut self, pending_import: Vec<String>) {
        let mut problem = crate::panels::library_problem::LibraryProblem::choose_later(&self.ui.settings);
        problem.pending_import = pending_import;
        self.library_problem = Some(problem);
    }
    /// Show a library that failed to open at launch, holding any files passed on the command line.
    pub fn show_library_problem(&mut self, problem: StartupProblem, pending_import: Vec<String>) {
        let mut problem = crate::panels::library_problem::LibraryProblem::from(problem);
        problem.pending_import = pending_import;
        self.library_problem = Some(problem);
    }
    /// Whether the window may close now, or a quit prompt has been queued instead.
    pub fn may_close(&mut self) -> bool {
        if self.quit_confirmed {
            return true;
        }
        self.quit_prompt = Some(match self.check_workspace_close() {
            Close::Ready => return true,
            Close::Tasks(names) => {
                let labels = names.iter().map(|name| crate::i18n::tr(name)).collect::<Vec<_>>().join(", ");
                crate::QuitPrompt::Tasks(lightcraft_workspace_ui::notices::tasks_message(names.len(), &labels, &HostText))
            }
            Close::Unsaved { count, error } => {
                crate::QuitPrompt::Unsaved(lightcraft_workspace_ui::notices::unsaved_message(count, &error, &HostText))
            }
        });
        false
    }
    /// Whether a quit prompt or queued notice owns pointer and keyboard input.
    pub fn blocks_input(&self) -> bool {
        lightcraft_workspace_api::notices::blocks_input(self.quit_prompt.is_some(), !self.notices.is_empty())
    }
    /// Whether dropped photos wait for an open library while the launch problem is active.
    pub fn holds_drops(&self) -> bool {
        lightcraft_workspace_api::library_problem::holds_drops(
            self.open_library_id().is_some(),
            self.library_problem.as_ref().is_some_and(|problem| !problem.dismissed),
        )
    }
    /// Whether the active library window or its own picker keeps file drops behind it.
    pub fn blocks_file_drops(&self) -> bool {
        let choosing = self.pending_picks.iter().any(|pick| pick.command == "app.newLibrary" || pick.command == "app.openLibrary");
        lightcraft_workspace_api::library_problem::blocks_file_drops(
            self.open_library_id().is_some(),
            self.library_problem.as_ref().is_some_and(|problem| !problem.dismissed),
            self.ui.dialog.is_some(),
            choosing,
        )
    }
    pub(crate) fn take_workspace_notices(&mut self) -> Notices {
        let disk_space = self.disk_space_notice;
        let gpu = self.gpu_notice && self.gpu_applied == Some(true);
        self.runtime_mut().take_notices(disk_space, gpu)
    }
    pub(crate) fn check_workspace_close(&mut self) -> Close {
        let unlisted = self.import.as_ref().is_some_and(|t| !t.listed()) || !self.waiting_import.files.is_empty();
        self.runtime_mut().check_close(unlisted)
    }
    pub(crate) fn cancel_workspace_tasks(&mut self) -> Result<(), String> {
        self.runtime_mut().cancel_for_close()
    }
}
