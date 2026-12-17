//! One composition path. Platform services remain in the executable that
//! owns the device, browser storage or the snapshot output directory.
use crate::{LightcraftApp, Services};
use lightcraft_engine::Session;

pub enum Host {
    Desktop { native_menu: bool, precision: bool, hdr_disabled: bool },
    Browser { chinese_font: Vec<u8> },
    Snapshot,
}
impl Host {
    pub fn attach(self, mut session: Session, services: Services) -> LightcraftApp {
        if matches!(self, Self::Browser { .. }) {
            session.media.preview_capacity = 3;
        }
        let mut app = LightcraftApp::new_workspace(session, services);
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

use lightcraft_workspace_api::{PhotoRef, PrecisionRequest};
use lightcraft_workspace_runtime::{
    host,
    preview::{self, PrecisionJob, PrecisionKey, Ready},
};

/// Post-startup operations for the window, browser storage and native
/// precision surface. No host needs a mutable catalog or selection.
impl LightcraftApp {
    pub fn storage(&mut self) -> host::Storage<'_> {
        host::Storage::new(&mut self.session)
    }
    pub(crate) fn open_library_id(&self) -> Option<u64> {
        self.session.library.as_ref().map(|_| self.session.library_generation())
    }
    pub(crate) fn current_library_id(&self) -> u64 {
        self.session.library_generation()
    }
    pub(crate) fn upgrade_files(&self, text: &str) -> Option<Vec<&str>> {
        self.session.library.as_ref()?.upgrade_files_for(text)
    }
    pub fn library_dir(&self) -> Option<&std::path::Path> {
        host::library_dir(&self.session)
    }
    pub fn has_unsaved_changes(&self) -> bool {
        self.session.unsaved().is_some()
    }
    pub fn active_original(&self) -> Option<&str> {
        host::active_original(&self.session)
    }
    pub(crate) fn active_photo_ref(&self) -> Option<PhotoRef> {
        self.session.active().map(|id| self.photo_ref(id))
    }
    pub(crate) fn active_photo_id(&self) -> Option<lightcraft_catalog::PhotoId> {
        self.session.active()
    }
    pub(crate) fn photo_ref(&self, id: lightcraft_catalog::PhotoId) -> PhotoRef {
        lightcraft_workspace_runtime::photos::key(&self.session, id)
    }
    pub(crate) fn photo_exists(&self, id: lightcraft_catalog::PhotoId) -> bool {
        self.session.catalog.photo(id).is_some()
    }
    pub(crate) fn photo_file_name(&self, id: lightcraft_catalog::PhotoId) -> Option<&str> {
        self.session.catalog.photo(id).map(|p| p.file_name.as_str())
    }
    pub fn first_visible(&mut self) -> Option<PhotoRef> {
        host::first_visible(&mut self.session)
    }
    pub fn cache_budget(&self) -> u64 {
        self.session.cache_bytes()
    }
    pub fn preview_cache(&self) -> std::sync::Arc<lightcraft_engine::media::PreviewCache> {
        self.session.media.rendered.clone()
    }
    pub fn begin_precision(&mut self, request: PrecisionRequest) -> Result<PrecisionJob, String> {
        preview::precision(&mut self.session, request)
    }
    pub fn accept_precision<T>(&mut self, frame: Ready<T>, key: PrecisionKey) -> Option<T> {
        frame.accept(&mut self.session, key)
    }
}

use lightcraft_workspace_api::host::{Close, Notices};
use lightcraft_workspace_runtime::lifecycle;
impl LightcraftApp {
    pub(crate) fn take_workspace_notices(&mut self) -> Notices {
        lifecycle::notices(&mut self.session, self.disk_space_notice, self.gpu_notice && self.gpu_applied == Some(true))
    }
    pub(crate) fn check_workspace_close(&mut self) -> Close {
        let unlisted = self.import.as_ref().is_some_and(|t| !t.listed()) || !self.waiting_import.files.is_empty();
        lifecycle::check_close(&mut self.session, unlisted)
    }
    pub(crate) fn cancel_workspace_tasks(&mut self) -> Result<(), String> {
        lifecycle::cancel_for_close(&mut self.session)
    }
}
