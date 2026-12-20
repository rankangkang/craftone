//! SAM 3 model setup snapshots and pure installation policy.

/// The model installation guide.
pub const SAM_HELP: &str = "https://github.com/rankangkang/lightcraft/blob/HEAD/docs/ai-masks.md#getting-the-model";

/// Static facts about the bundled SAM 3 download. The runtime fills a snapshot from the engine so
/// the view never needs to depend on the engine crate.
pub const MODEL_BYTES: u64 = 3_439_938_512;
pub const LICENSE_NAME: &str = "SAM License (Meta)";
pub const LICENSE_URL: &str = "https://github.com/facebookresearch/sam3/blob/main/LICENSE";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DownloadSnapshot {
    pub running: bool,
    pub done: u64,
    pub total: u64,
    pub file: String,
    pub error: Option<String>,
    pub cancelled: bool,
    pub finished: bool,
}

impl DownloadSnapshot {
    pub fn done_gb(&self) -> f64 {
        self.done as f64 / 1e9
    }

    pub fn total_gb(&self) -> f64 {
        self.total as f64 / 1e9
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SamSnapshot {
    pub installed: bool,
    pub download: DownloadSnapshot,
    pub dir: Option<String>,
    pub mirrors: Vec<String>,
    pub can_open_folder: bool,
    pub model_bytes: u64,
    pub license_name: String,
    pub license_url: String,
}

impl SamSnapshot {
    /// No model, no download running and nowhere to download it from: installing by hand is all
    /// the dialog can offer.
    pub fn by_hand(&self) -> bool {
        !self.installed && !self.download.running && self.mirrors.is_empty()
    }

    pub fn dir_text(&self) -> String {
        self.dir.clone().unwrap_or_default()
    }
}

/// The same rule with no snapshot allocation, for host checks against a live segmenter.
pub fn sam_by_hand(installed: bool, running: bool, mirrors_empty: bool) -> bool {
    !installed && !running && mirrors_empty
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SamAction {
    CancelDownload,
    OpenLicense,
    OpenHelp,
    OpenFolder,
    Download,
}
