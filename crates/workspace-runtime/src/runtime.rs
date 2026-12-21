//! Unified ownership of the workspace's engine session and host profile.
use std::ops::{Deref, DerefMut};
use std::path::Path;
use std::sync::Arc;

use lightcraft_engine::{Session, catalog::PhotoId, media::PreviewCache};
use lightcraft_workspace_api::{
    FilterKey, PhotoRef, PrecisionRequest, Status,
    activity::{Cancel, Task},
    host::{BackupRequest, Close, Notices},
};
use serde_json::Value;

use crate::{
    host, lifecycle, photos,
    preview::{self, PrecisionJob, PrecisionKey, Ready},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostProfile {
    Desktop,
    Browser,
    Snapshot,
}

/// Owns the single engine session shared by the workspace, the host and its workers.
pub struct WorkspaceRuntime {
    session: Session,
    profile: HostProfile,
}

impl WorkspaceRuntime {
    /// Wrap a session with the desktop host defaults.
    pub fn new(session: Session) -> Self {
        Self::for_host(session, HostProfile::Desktop)
    }

    /// Wrap a session with the host profile's storage and preview defaults.
    pub fn for_host(mut session: Session, profile: HostProfile) -> Self {
        session.segmenter.background = true;
        if profile == HostProfile::Browser {
            session.media.preview_capacity = 3;
        }
        Self { session, profile }
    }

    pub fn profile(&self) -> HostProfile {
        self.profile
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    pub fn session_mut(&mut self) -> &mut Session {
        &mut self.session
    }

    pub fn into_session(self) -> Session {
        self.session
    }

    pub fn execute(&mut self, command: &str, params: &Value) -> Result<Value, String> {
        self.session.execute(command, params).map_err(|e| e.to_string())
    }

    pub fn status(&mut self) -> (Status, Vec<Task>) {
        crate::status(&mut self.session)
    }

    pub fn quick_filters(&self) -> [FilterKey; 3] {
        crate::quick_filters(&self.session)
    }

    pub fn cancel_task(&mut self, request: Cancel) -> Result<(), String> {
        crate::cancel(&mut self.session, request)
    }

    pub fn storage(&mut self) -> host::Storage<'_> {
        host::Storage::new(&mut self.session)
    }

    pub fn backup_request(&self) -> BackupRequest<'_> {
        host::backup_request(&self.session)
    }

    pub fn library_generation(&self) -> u64 {
        self.session.library_generation()
    }

    pub fn open_library_id(&self) -> Option<u64> {
        self.session.library.as_ref().map(|_| self.session.library_generation())
    }

    pub fn upgrade_files(&self, text: &str) -> Option<Vec<&str>> {
        self.session.library.as_ref()?.upgrade_files_for(text)
    }

    pub fn library_dir(&self) -> Option<&Path> {
        host::library_dir(&self.session)
    }

    pub fn has_unsaved_changes(&self) -> bool {
        self.session.unsaved().is_some()
    }

    pub fn active_original(&self) -> Option<&str> {
        host::active_original(&self.session)
    }

    pub fn active_photo_id(&self) -> Option<PhotoId> {
        self.session.active()
    }

    pub fn active_photo_ref(&self) -> Option<PhotoRef> {
        self.session.active().map(|id| self.photo_ref(id))
    }

    pub fn photo_ref(&self, id: PhotoId) -> PhotoRef {
        photos::key(&self.session, id)
    }

    pub fn photo_exists(&self, id: PhotoId) -> bool {
        self.session.catalog.photo(id).is_some()
    }

    pub fn photo_file_name(&self, id: PhotoId) -> Option<&str> {
        self.session.catalog.photo(id).map(|photo| photo.file_name.as_str())
    }

    pub fn first_visible(&mut self) -> Option<PhotoRef> {
        host::first_visible(&mut self.session)
    }

    pub fn cache_budget(&self) -> u64 {
        self.session.cache_bytes()
    }

    pub fn preview_cache(&self) -> Arc<PreviewCache> {
        self.session.media.rendered.clone()
    }

    pub fn begin_precision(&mut self, request: PrecisionRequest) -> Result<PrecisionJob, String> {
        preview::precision(&mut self.session, request)
    }

    pub fn accept_precision<T>(&mut self, frame: Ready<T>, key: PrecisionKey) -> Option<T> {
        frame.accept(&mut self.session, key)
    }

    pub fn take_notices(&mut self, disk_space: bool, gpu: bool) -> Notices {
        lifecycle::notices(&mut self.session, disk_space, gpu)
    }

    pub fn check_close(&mut self, unlisted_import: bool) -> Close {
        lifecycle::check_close(&mut self.session, unlisted_import)
    }

    pub fn cancel_for_close(&mut self) -> Result<(), String> {
        lifecycle::cancel_for_close(&mut self.session)
    }
}

/// Transitional compatibility bridge for the upstream `ui-egui` frontend and tests.
///
/// New hosts should call [`WorkspaceRuntime`]'s explicit methods instead of dereferencing into
/// `Session` fields or engine-only helpers.
impl Deref for WorkspaceRuntime {
    type Target = Session;

    fn deref(&self) -> &Self::Target {
        &self.session
    }
}

/// Transitional compatibility bridge for the upstream `ui-egui` frontend and tests.
///
/// New hosts should call [`WorkspaceRuntime`]'s explicit methods instead of mutably
/// dereferencing into `Session` fields or engine-only helpers.
impl DerefMut for WorkspaceRuntime {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.session
    }
}
