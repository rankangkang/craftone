//! Display rows for the export review. Paths are labels here, never write permissions.
#[derive(Debug, PartialEq, Eq)]
pub enum Placement {
    Write,
    Renumber,
    Replace,
    Skip,
    Error(String),
}
#[derive(Debug)]
pub struct CheckedFile {
    pub source_name: String,
    pub path: String,
    pub action: Placement,
}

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
