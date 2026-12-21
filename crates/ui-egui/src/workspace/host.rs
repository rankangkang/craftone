//! Host composition and post-startup operations. Platform services remain in the
//! executable that owns the device, browser storage or the snapshot output directory.
use crate::{LightcraftApp, Services};
use lightcraft_engine::Session;
use lightcraft_workspace_api::{
    PhotoRef, PrecisionRequest,
    host::{Close, Notices},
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
                crate::panels::empty_library::open_on_empty_library(&mut app);
            }
        }
        app
    }
}

/// Post-startup operations for the window, browser storage and native
/// precision surface. No host needs a mutable catalog or selection.
impl LightcraftApp {
    pub fn storage(&mut self) -> host::Storage<'_> {
        self.session.storage()
    }
    pub(crate) fn open_library_id(&self) -> Option<u64> {
        self.session.open_library_id()
    }
    pub(crate) fn workspace_runtime(&self) -> &lightcraft_workspace_runtime::WorkspaceRuntime {
        &self.session
    }
    pub(crate) fn current_library_id(&self) -> u64 {
        self.session.library_generation()
    }
    pub(crate) fn upgrade_files(&self, text: &str) -> Option<Vec<&str>> {
        self.session.upgrade_files(text)
    }
    pub fn library_dir(&self) -> Option<&std::path::Path> {
        self.session.library_dir()
    }
    pub fn has_unsaved_changes(&self) -> bool {
        self.session.has_unsaved_changes()
    }
    pub fn active_original(&self) -> Option<&str> {
        self.session.active_original()
    }
    pub(crate) fn active_photo_ref(&self) -> Option<PhotoRef> {
        self.session.active_photo_ref()
    }
    pub(crate) fn active_photo_id(&self) -> Option<lightcraft_catalog::PhotoId> {
        self.session.active_photo_id()
    }
    pub(crate) fn photo_ref(&self, id: lightcraft_catalog::PhotoId) -> PhotoRef {
        self.session.photo_ref(id)
    }
    pub(crate) fn photo_exists(&self, id: lightcraft_catalog::PhotoId) -> bool {
        self.session.photo_exists(id)
    }
    pub(crate) fn photo_file_name(&self, id: lightcraft_catalog::PhotoId) -> Option<&str> {
        self.session.photo_file_name(id)
    }
    pub fn first_visible(&mut self) -> Option<PhotoRef> {
        self.session.first_visible()
    }
    pub fn cache_budget(&self) -> u64 {
        self.session.cache_budget()
    }
    pub fn preview_cache(&self) -> std::sync::Arc<lightcraft_engine::media::PreviewCache> {
        self.session.preview_cache()
    }
    pub fn begin_precision(&mut self, request: PrecisionRequest) -> Result<PrecisionJob, String> {
        self.session.begin_precision(request)
    }
    pub fn accept_precision<T>(&mut self, frame: Ready<T>, key: PrecisionKey) -> Option<T> {
        self.session.accept_precision(frame, key)
    }
    pub(crate) fn take_workspace_notices(&mut self) -> Notices {
        lightcraft_workspace_runtime::notices::take(&mut self.session, self.disk_space_notice, self.gpu_notice && self.gpu_applied == Some(true))
    }
    pub(crate) fn check_workspace_close(&mut self) -> Close {
        let unlisted = self.import.as_ref().is_some_and(|t| !t.listed()) || !self.waiting_import.files.is_empty();
        lightcraft_workspace_runtime::notices::check_close(&mut self.session, unlisted)
    }
    pub(crate) fn cancel_workspace_tasks(&mut self) -> Result<(), String> {
        lightcraft_workspace_runtime::notices::cancel_for_close(&mut self.session)
    }
}
