//! Immutable AI Defringe display data and typed requests for the Optics and Settings views.
use crate::{PhotoRef, edit::Scalar};

/// A library and model-folder identity that a settings press must still match when it activates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct StoreScope {
    pub library: u64,
    pub models: u64,
}

/// The installed defringe model shown in Settings and its install terms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub version: String,
    pub licence: String,
    pub notice: Option<String>,
}

/// The active photo's cached correction state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PhotoState {
    Off,
    NoModel,
    Ready { changed: usize },
    Waiting { done: u64, total: u64 },
    Running { done: u64, total: u64 },
    Failed(String),
}

/// The AI Defringe controls inside Optics ▸ Defringe.
#[derive(Clone, Debug)]
pub struct Section {
    pub photo: PhotoRef,
    pub runtime: bool,
    pub has_model: bool,
    pub enabled: bool,
    pub amount: Scalar,
    pub state: PhotoState,
}

/// The AI Defringe Settings page.
#[derive(Clone, Debug)]
pub struct Settings {
    pub scope: StoreScope,
    pub dir: Option<String>,
    pub runtime: bool,
    pub model: Option<Model>,
    pub picked: Option<Model>,
    pub rejected: Option<String>,
}

/// Actions owned by the per-photo AI Defringe controls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SectionAction {
    SetEnabled { photo: PhotoRef, enabled: bool },
    Retry { photo: PhotoRef },
    OpenSettings,
}

/// Actions owned by the AI Defringe settings page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsAction {
    PickFile,
    RemoveModel,
    AcceptPicked,
    CancelPicked,
}

/// A scoped Settings request; the runtime refuses stale library or model-folder targets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsRequest {
    pub scope: StoreScope,
    pub action: SettingsAction,
}
