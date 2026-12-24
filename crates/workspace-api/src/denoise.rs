//! Immutable denoise display data and typed requests for the Detail section and Settings page.
use crate::{PhotoRef, edit::Scalar};

/// Cache limits offered by the Settings page (GB).
pub const CACHE_LIMITS: [u32; 6] = [5, 10, 20, 50, 100, 250];

/// How hard background denoise work may run for the current window state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    Pause,
    Light,
    Normal,
    Full,
}

impl Pace {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Light => "light",
            Self::Normal => "normal",
            Self::Full => "full",
        }
    }
}

/// Where an AI Denoise model runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RunOn {
    #[default]
    Auto,
    Gpu,
    Cpu,
}

impl RunOn {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Gpu, Self::Cpu];

    pub fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Gpu => "gpu",
            Self::Cpu => "cpu",
        }
    }

    pub fn parse(key: &str) -> Self {
        match key {
            "gpu" => Self::Gpu,
            "cpu" => Self::Cpu,
            _ => Self::Auto,
        }
    }
}

/// What the engine reports for one photo's denoised picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PhotoState {
    NotApplicable,
    Ready,
    Idle,
    Queued { ahead: usize },
    Running { done: u64, total: u64 },
    Failed { why: String, unsupported: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MethodChoice {
    pub id: String,
    pub name: String,
    pub version: String,
}

/// The per-photo method assigned to a raw, or the default when none is assigned yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Method {
    pub id: String,
    pub name: String,
    pub version: String,
    pub available: bool,
    pub choices: Vec<MethodChoice>,
}

/// Stable controls and method choices for the Detail section.
#[derive(Clone, Debug)]
pub struct Detail {
    pub photo: PhotoRef,
    pub applicable: bool,
    pub enabled: bool,
    pub sharpening: Vec<Scalar>,
    pub denoise_amount: Scalar,
    pub noise: Vec<Scalar>,
    pub hot_pixels: Option<bool>,
    pub method: Option<Method>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetailStatus {
    pub state: PhotoState,
    pub auto: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Licence {
    pub name: String,
    pub commercial: String,
    pub url: Option<String>,
    pub notice: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub version: String,
    pub provenance: Option<String>,
    pub source: Option<String>,
    pub size_bytes: Option<u64>,
    pub download_host: Option<String>,
    pub installed: bool,
    pub selected: bool,
    pub licence: Licence,
    pub self_test: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DownloadState {
    Running { bytes: u64, total: u64 },
    Done,
    Installing,
    Installed,
    Failed { error: Option<String> },
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Download {
    pub id: String,
    pub state: DownloadState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    None,
    Pending,
    Gpu,
    Cpu,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub kind: DeviceKind,
    pub adapter: Option<String>,
    pub reason: Option<String>,
    pub retry: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Running {
    pub photo: PhotoRef,
    pub name: String,
    pub done: u64,
    pub total: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Work {
    pub ready: u64,
    pub queued: u64,
    pub running: Option<Running>,
    pub device: Device,
    pub cache_files: u64,
    pub cache_bytes: u64,
}

/// Settings that belong to the model folder and the open library, kept distinct so a pending
/// press cannot act on a replacement library or model folder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct StoreScope {
    pub library: u64,
    pub models: u64,
}

/// Typed snapshot of the complete AI Denoise settings page.
#[derive(Clone, Debug)]
pub struct Settings {
    pub scope: StoreScope,
    pub dir: Option<String>,
    pub runtime: bool,
    pub default_model: Option<String>,
    pub auto: bool,
    pub cache_gb: u32,
    pub run_on: RunOn,
    pub models: Vec<Model>,
    pub downloads: Vec<Download>,
    pub work: Option<Work>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TermsKind {
    Model,
    Draft,
    Unsupported,
}

/// Model licence terms shown by the install/download dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelTerms {
    pub kind: TermsKind,
    pub denoise: bool,
    pub path: Option<String>,
    pub download: Option<String>,
    pub file_name: String,
    pub size_bytes: Option<u64>,
    pub model: Option<Model>,
    pub already_installed: bool,
    pub host: Option<String>,
    pub assumptions: Vec<String>,
    pub reason: Option<String>,
}

/// Actions owned by the per-photo AI Denoise control in Detail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DetailAction {
    Toggle { photo: PhotoRef, enabled: bool },
    SelectModel { photo: PhotoRef, model: String },
    Make { photo: PhotoRef },
    Retry { photo: PhotoRef },
}

/// Actions owned by the Settings page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsAction {
    PickModelFile,
    OpenPage(String),
    Download(String),
    SetRunOn(RunOn),
    RetryGpu(RunOn),
    SetAuto(bool),
    SetCacheGb(u32),
    ClearCache,
    QueueAll,
    CancelAll,
    SelectDefault(Option<String>),
    RemoveModel(String),
    CancelDownload(String),
}

/// A scoped Settings request; the runtime refuses stale library or model-folder targets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsRequest {
    pub scope: StoreScope,
    pub action: SettingsAction,
}
