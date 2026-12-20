//! Display rows for the export review. Paths are labels here, never write permissions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Placement {
    Write,
    Renumber,
    Replace,
    Skip,
    Error(String),
}
#[derive(Debug, Clone)]
pub struct CheckedFile {
    pub source_name: String,
    pub path: String,
    pub action: Placement,
}

#[derive(Clone)]
pub struct NameExample {
    pub index: usize,
    pub source: String,
    pub destination: String,
}

pub enum OutputLine<'a> {
    Failure(Option<&'a str>, &'a str),
    Path(&'a str),
}

/// File operations are exclusive. Conversion is offered only for a copy.
#[derive(Debug, Clone, Copy, Default)]
pub enum Transfer {
    #[default]
    Add,
    Copy {
        dng: bool,
    },
    Move,
}

/// Borrow the dialog draft for the validation call only. The worker retains
/// validated options, never a live reference to UI state.
pub struct ImportReview<'a> {
    pub library: Option<u64>,
    pub transfer: Transfer,
    pub keywords: &'a str,
    pub recipe: &'a std::collections::BTreeMap<String, f64>,
    pub on_deleted: &'a str,
    pub album: Option<u64>,
    pub new_album: &'a str,
    pub preset: &'a str,
    pub metadata_preset: &'a str,
    pub destination: &'a str,
    pub organize: &'a str,
    pub folder_template: &'a str,
    pub rename: &'a str,
    pub backup: &'a str,
}

/// A UI number descriptor. Import drafts do not borrow develop controls.
#[derive(Clone, Copy)]
pub struct Number<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub step: f64,
    pub decimals: u8,
}
impl Number<'_> {
    pub fn clamp(&self, v: f64) -> f64 {
        if v.is_finite() { v.clamp(self.min, self.max) } else { self.default }
    }
}

/// One checked candidate and draft strings. No library entity enters the form.
pub struct NamePreview<'a> {
    pub library: u64,
    pub path: &'a str,
    pub name: &'a str,
    pub format: &'a str,
    pub captured: Option<&'a str>,
    pub destination: &'a str,
    pub organize: &'a str,
    pub folder_template: &'a str,
    pub rename: &'a str,
}
#[derive(Clone)]
pub enum SourceSummary {
    Folder(String),
    File(String),
    Many { files: usize, folders: usize },
}

/// One row of the picker: an album, a smart album or a folder.
#[derive(Clone, Debug, PartialEq)]
pub struct AlbumEntry {
    pub id: u64,
    pub name: String,
    pub parent: Option<u64>,
    /// How deep in folders (0 at the top).
    pub depth: usize,
    pub folder: bool,
    pub smart: bool,
    /// Why it can't be picked, when it can't (shown on hover).
    pub blocked: Option<String>,
}

pub struct TemplateToken {
    pub tag: &'static str,
    pub meaning: &'static str,
    pub aliases: &'static [&'static str],
    pub example: String,
}
pub struct TemplateHelp {
    pub tokens: Vec<TemplateToken>,
    pub directives: &'static [(&'static str, &'static str)],
    pub notes: &'static [&'static str],
}
/// Closed intents emitted only by a live import form pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportAction {
    PickDestination,
    PickBackup,
    SaveRecipe,
}
pub struct SaveImportRecipe<'a> {
    pub library: u64,
    pub name: &'a str,
    pub recipe: &'a std::collections::BTreeMap<String, f64>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportDraft {
    pub copy: bool,
    pub move_files: bool,
    pub dng: bool,
    pub album: Option<u64>,
    pub new_album: String,
    pub preset: String,
    pub metadata_preset: String,
    pub recipe: std::collections::BTreeMap<String, f64>,
    pub recipe_name: String,
    pub keywords: String,
    pub destination: String,
    pub backup: String,
    pub organize: String,
    pub folder_template: String,
    pub rename: String,
    pub on_deleted: String,
}
impl ImportDraft {
    pub fn set_transfer(&mut self, copy: bool, move_files: bool) {
        self.copy = copy;
        self.move_files = copy && move_files;
    }
    pub fn set_on_deleted(&mut self, value: &str) {
        self.on_deleted = value.to_string();
    }
}
