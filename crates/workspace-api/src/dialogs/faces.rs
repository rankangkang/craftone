//! Face-model data, licence terms, setup decisions and scan pacing.
//!
//! This module is L0: it holds display data and pure policy only. Engine calls, JSON decoding
//! and file-system access belong to the session runtime and host adapters.

use std::collections::HashMap;

/// A suggestion for one unnamed face: the best guess (when it passes the bar) and the closest few people.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hint {
    pub suggestion: Option<(String, f32)>,
    pub candidates: Vec<(String, f32)>,
}

/// Suggestions for the unnamed faces of one photo, by region index.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hints {
    pub by_index: HashMap<usize, Hint>,
}

/// What the inline name box did this frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Editor {
    Open,
    Submit(String),
    Cancel,
    /// The offer to set up recognition was pressed.
    Setup,
}

/// How long a read of the model list is reused by a host cache.
pub const REFRESH_SECS: f64 = 1.5;

/// How hard the background face scan may work for the user's current activity.
pub fn pace_for(focused: bool, minimized: bool, worked: f64, moved: f64, watching: bool) -> &'static str {
    if minimized {
        "light"
    } else if !focused {
        // Still on screen, but the user is working in another app: no input here gets in the way.
        "normal"
    } else if worked < 0.4 {
        "pause"
    } else if moved < 3.0 {
        "light"
    } else if watching {
        "full"
    } else {
        "normal"
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    Detector,
    #[default]
    Embedder,
    Other,
}

impl Role {
    pub fn is_detector(self) -> bool {
        self == Role::Detector
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Commercial {
    Yes,
    No,
    #[default]
    Unknown,
}

impl Commercial {
    pub fn label_key(self) -> &'static str {
        match self {
            Commercial::Yes => "commercial use allowed",
            Commercial::No => "non-commercial use only",
            Commercial::Unknown => "terms unclear",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Licence {
    pub name: String,
    pub commercial: Commercial,
    pub notice: String,
    pub url: Option<String>,
}

impl Licence {
    /// Name and terms phrase, both translation keys except for an engine/catalog-provided name.
    pub fn line_parts(&self) -> (&str, &'static str) {
        let name = if self.name.trim().is_empty() { "Unknown licence" } else { self.name.as_str() };
        (name, self.commercial.label_key())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SelfTest {
    pub ok: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub role: Role,
    pub installed: bool,
    pub selected: bool,
    pub size_bytes: Option<u64>,
    pub download_host: String,
    pub source: Option<String>,
    pub provenance: Option<String>,
    pub licence: Licence,
    pub speed_text: Option<String>,
    pub self_test: Option<SelfTest>,
    pub known: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DownloadState {
    Running,
    Done,
    Installed,
    Failed,
    Cancelled,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Download {
    pub id: String,
    pub state: DownloadState,
    pub bytes: u64,
    pub total: u64,
    pub error: Option<String>,
}

/// Sort the watched downloads into installed ones (to announce) and those still to follow.
/// Failed, cancelled and vanished downloads are dropped: the model's row says what happened.
pub fn due(rows: &[Download], watched: Vec<String>) -> (Vec<String>, Vec<String>) {
    let (mut installed, mut keep) = (Vec::new(), Vec::new());
    for id in watched {
        match rows.iter().find(|row| row.id == id).map(|row| row.state) {
            Some(DownloadState::Running | DownloadState::Done) => keep.push(id),
            Some(DownloadState::Installed) => installed.push(id),
            _ => {}
        }
    }
    (installed, keep)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum GpuDevice {
    #[default]
    NotLoaded,
    Checking,
    Device(String),
    Cpu(Option<String>),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GpuSnapshot {
    pub cpu_only: bool,
    pub detection: GpuDevice,
    pub recognition: GpuDevice,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelsSnapshot {
    pub dir_available: bool,
    pub enabled: bool,
    pub embedder: Option<String>,
    pub runtime: bool,
    pub gpu: GpuSnapshot,
    pub models: Vec<Model>,
    pub downloads: Vec<Download>,
    pub catalog_errors: Vec<String>,
}

impl ModelsSnapshot {
    pub fn model(&self, id: &str) -> Option<&Model> {
        self.models.iter().find(|model| model.id == id)
    }

    /// A chosen recognition model that is installed. Without one the enable switch has nothing to run.
    pub fn usable_embedder(&self) -> bool {
        self.embedder.as_deref().and_then(|id| self.model(id)).is_some_and(|model| model.installed && model.role == Role::Embedder)
    }

    /// The enable switch can be switched off while on, or on when the runtime and a model are ready.
    pub fn can_toggle(&self) -> bool {
        self.enabled || (self.runtime && self.usable_embedder())
    }

    pub fn setup(&self, active: bool) -> Setup {
        if active {
            return Setup::Running;
        }
        if !self.dir_available || !self.runtime {
            return Setup::Unavailable;
        }
        match (self.usable_embedder(), self.enabled) {
            (true, true) => Setup::Running,
            (true, false) => Setup::TurnOn,
            (false, _) => Setup::GetModel,
        }
    }

    pub fn download(&self, id: &str) -> Option<&Download> {
        self.downloads.iter().find(|download| download.id == id)
    }

    pub fn detector(&self) -> Option<&Model> {
        self.models.iter().find(|model| model.role == Role::Detector)
    }

    pub fn has_installed_detector(&self) -> bool {
        self.models.iter().any(|model| model.role == Role::Detector && model.installed)
    }

    pub fn detectors(&self) -> impl Iterator<Item = &Model> {
        self.models.iter().filter(|model| model.role == Role::Detector)
    }

    pub fn embedders(&self) -> impl Iterator<Item = &Model> {
        self.models.iter().filter(|model| model.role == Role::Embedder)
    }
}

/// What stands between the user and name suggestions, for the prompts where faces are shown or named.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setup {
    /// Recognition is on (or about to start): nothing to offer.
    Running,
    /// A model is installed and chosen; only the switch is off.
    TurnOn,
    /// No model to use yet: Settings ▸ Faces has the download.
    GetModel,
    /// This build cannot keep or run models: nothing to offer.
    Unavailable,
}

impl Setup {
    pub fn prompt(self) -> Option<(&'static str, &'static str)> {
        match self {
            Setup::TurnOn => Some(("Face recognition is off. Turn it on to get name suggestions and see look-alike faces together.", "Turn on")),
            Setup::GetModel => {
                Some(("Face recognition needs a model to suggest names: a one-time download, in Settings.", "Set up face recognition"))
            }
            Setup::Running | Setup::Unavailable => None,
        }
    }

    pub fn short(self) -> Option<&'static str> {
        match self {
            Setup::TurnOn => Some("Turn on name suggestions"),
            Setup::GetModel => Some("Set up name suggestions…"),
            Setup::Running | Setup::Unavailable => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InspectKind {
    Known,
    Draft,
    #[default]
    Unsupported,
}

/// The engine's `faces.models.inspect` answer, typed for the terms dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelTerms {
    pub kind: InspectKind,
    pub file_name: String,
    pub size_bytes: Option<u64>,
    pub model: Option<Model>,
    pub already_installed: bool,
    pub download: Option<String>,
    pub host: Option<String>,
    pub assumptions: Vec<String>,
    pub reason: Option<String>,
}

impl ModelTerms {
    pub fn is_download(&self) -> bool {
        self.download.is_some()
    }

    pub fn can_accept(&self) -> bool {
        self.kind != InspectKind::Unsupported
    }

    pub fn source_url(&self) -> Option<&str> {
        let model = self.model.as_ref()?;
        model.source.as_deref().or(model.licence.url.as_deref())
    }

    pub fn provenance(&self) -> Option<&str> {
        self.model.as_ref().and_then(|model| model.provenance.as_deref())
    }
}

/// The engine's `faces.pump` answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PumpSnapshot {
    pub active: bool,
    pub indexed_faces: u64,
    pub pending_photos: u64,
    pub save_error: Option<String>,
    pub peak: u64,
    pub in_flight: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PumpSchedule {
    pub busy: bool,
    pub wait_secs: Option<f64>,
    pub next_pump_secs: f64,
}

impl PumpSnapshot {
    /// Frames are drawn only when asked. While work is in flight ask again in 50 ms; with
    /// recognition on and nothing to do look again every few seconds; while off ask for nothing.
    pub fn schedule(&self, active: bool) -> PumpSchedule {
        let busy = active && (self.pending_photos > 0 || self.in_flight > 0);
        let (wait_secs, next_pump_secs) = if busy {
            (Some(0.05), 0.05)
        } else if active {
            (Some(5.0), 1.0)
        } else {
            (None, 0.0)
        };
        PumpSchedule { busy, wait_secs, next_pump_secs }
    }
}

/// The background face scan's current progress, from the host cache.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScanProgress {
    pub active: bool,
    pub pending: u64,
    pub peak: u64,
    pub indexed: u64,
}

/// Settings ▸ Faces actions returned by the view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsAction {
    Enable(bool),
    SetCpuOnly(bool),
    Remove(String),
    Use(String),
    CancelDownload(String),
    OpenPage(String),
    Download(String),
    AddModel,
}

/// A single model row's action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowAction {
    Remove(String),
    Use(String),
    CancelDownload(String),
    OpenPage(String),
    Download(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TermsAction {
    pub accepted: Option<bool>,
    pub open_page: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstallOutcome<'a> {
    pub name: &'a str,
    pub detector: bool,
}

impl InstallOutcome<'_> {
    pub fn status_sentence(&self) -> String {
        if self.detector { format!("{} is installed", self.name) } else { format!("{} is installed and in use: face recognition is on", self.name) }
    }
}

/// A download-style size: decimal megabytes, as file managers and model pages show them.
pub fn mb(bytes: Option<u64>) -> String {
    match bytes {
        Some(b) if b >= 10_000_000 => format!("{} MB", (b as f64 / 1e6).round() as u64),
        Some(b) if b >= 1_000_000 => format!("{:.1} MB", b as f64 / 1e6),
        Some(b) => format!("{} KB", (b as f64 / 1e3).round().max(1.0) as u64),
        None => String::new(),
    }
}

fn capitalizes(c: char) -> bool {
    !matches!(c, '\u{10A0}'..='\u{10FF}' | '\u{1C90}'..='\u{1CBF}' | '\u{2D00}'..='\u{2D2F}')
}

/// "its input is not an image" → "Its input is not an image."
pub fn sentence(s: &str) -> String {
    let s = s.trim();
    let mut chars = s.chars();
    let mut out = match chars.next() {
        Some(first) if capitalizes(first) => first.to_uppercase().chain(chars).collect(),
        _ => s.to_string(),
    };
    if !out.is_empty() && !out.ends_with(['.', '!', '?', '。', '！', '？']) {
        out.push('.');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scan_works_hard_only_when_nobody_is_in_the_way() {
        // (focused, minimized, seconds since a drag/key/scroll, seconds since the pointer moved, watching the progress)
        assert_eq!(pace_for(true, false, 0.1, 0.1, true), "pause", "dragging a slider: nothing new, even if watching");
        assert_eq!(pace_for(true, false, 2.0, 0.2, false), "light", "the pointer is moving: one photo at a time");
        assert_eq!(pace_for(true, false, 5.0, 2.9, true), "light");
        assert_eq!(pace_for(true, false, 5.0, 4.0, false), "normal", "idle for a few seconds: half the machine");
        assert_eq!(pace_for(true, false, 60.0, 60.0, true), "full", "idle and looking at the progress: most of it");
        // minimized: gentle, whatever the user did last
        assert_eq!([pace_for(true, true, 0.0, 0.0, true), pace_for(false, true, 99.0, 99.0, true)], ["light", "light"]);
        // on screen behind another app: the user is elsewhere, so the scan gets on with it, however recent the last input
        assert_eq!([pace_for(false, false, 0.0, 0.0, true), pace_for(false, false, 99.0, 99.0, false)], ["normal", "normal"]);
    }

    fn row(id: &str, state: DownloadState) -> Download {
        Download { id: id.to_owned(), state, ..Default::default() }
    }

    #[test]
    fn an_installed_download_is_announced_once_and_the_rest_are_followed() {
        let rows = vec![
            row("a", DownloadState::Running),
            row("b", DownloadState::Done),
            row("c", DownloadState::Installed),
            row("d", DownloadState::Failed),
            row("e", DownloadState::Cancelled),
        ];
        let watched = ["a", "b", "c", "d", "e", "gone"].map(String::from).to_vec();
        let (installed, keep) = due(&rows, watched);
        assert_eq!(installed, ["c"]);
        // running and just-arrived ones are watched; failed, cancelled and vanished ones are dropped
        assert_eq!(keep, ["a", "b"]);
        assert_eq!(due(&[], vec!["x".into()]), (vec![], vec![]));
    }
}
