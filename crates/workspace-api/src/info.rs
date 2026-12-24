//! Info panel models and field draft state, independent of the catalog and egui.
use std::sync::Arc;

use crate::{Label, PhotoRef};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CopyrightStatus {
    Unknown,
    Copyrighted,
    PublicDomain,
}

impl CopyrightStatus {
    pub const ALL: [Self; 3] = [Self::Unknown, Self::Copyrighted, Self::PublicDomain];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Copyrighted => "copyrighted",
            Self::PublicDomain => "publicDomain",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Unknown => "Unknown",
            Self::Copyrighted => "Copyrighted",
            Self::PublicDomain => "Public Domain",
        }
    }
}

/// One text field's edit under way, kept in egui memory between frames. A field saves when its
/// text is not the text the edit started from, so a field left as it was saves nothing, even when
/// what the panel shows changed during the edit. It saves to the photos it edited when the edit
/// started, also when the selection changed since.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldEdit<T = u64> {
    pub text: String,
    pub start: String,
    pub ids: Arc<[T]>,
    pub mixed: bool,
    pub typed: bool,
    pub seen: u64,
}

impl<T> FieldEdit<T> {
    pub fn new(value: &str, mixed: bool, targets: &Arc<[T]>) -> Self {
        Self { text: value.to_string(), start: value.to_string(), ids: targets.clone(), mixed, typed: false, seen: 0 }
    }

    /// A Mixed field that was typed in and left empty: it clears the field on every selected photo.
    pub fn clears(&self) -> bool {
        self.mixed && self.typed
    }
}

/// Whether an edit last under way in pass `seen` is still the field's in pass `pass`: the pass it
/// was under way in, and the one after (egui may run a pass again).
pub fn current(seen: u64, pass: u64) -> bool {
    seen.saturating_add(1) >= pass
}

/// One descriptive metadata row in display order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub value: String,
    pub lines: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyNote {
    pub name: String,
    /// The original copy's file name, when it is still in the library.
    pub of: Option<String>,
}

/// The other original selected or paired with this photo, when there is one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OriginalPair {
    /// A RAW/JPEG pair already joined in the catalog.
    pub linked: bool,
    pub peer_id: u64,
    pub peer_name: String,
    pub peer_deleted: bool,
    pub peer_format: String,
    pub peer_width: u32,
    pub peer_height: u32,
    pub peer_captured: Option<String>,
    pub peer_camera: String,
    /// Capture time or camera details differ.
    pub mismatch: bool,
}

/// One colour-label swatch the Info panel shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabelChoice {
    pub label: Label,
    pub key: &'static str,
    /// A user label name, or `None` for the built-in colour name.
    pub custom: Option<String>,
}

/// Every colour label in display order.
pub const ALL_LABELS: [Label; 5] = [Label::Red, Label::Yellow, Label::Green, Label::Blue, Label::Purple];

/// The English key of a built-in colour label.
pub const fn label_key(label: Label) -> &'static str {
    match label {
        Label::Red => "Red",
        Label::Yellow => "Yellow",
        Label::Green => "Green",
        Label::Blue => "Blue",
        Label::Purple => "Purple",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    OfflineSmart,
    OfflineNoSmart,
    Smart,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Analysis {
    pub sharpness: f32,
    pub clipped: f32,
    pub group: Option<u32>,
    pub best: bool,
}

/// The camera card's display rows.
#[derive(Clone, Debug, PartialEq)]
pub struct Camera {
    pub camera: String,
    pub lens: String,
    pub width: u32,
    pub height: u32,
    pub file_size: u64,
    pub format: String,
    pub focal_mm: Option<f32>,
    pub shutter: String,
    pub aperture: Option<f32>,
    pub iso: Option<u32>,
}

/// The display model for one Info panel pass.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub photo: PhotoRef,
    pub file_name: String,
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub file_size: u64,
    pub source_path: Option<String>,
    pub captured: Option<String>,
    pub camera: String,
    pub lens: String,
    pub focal_mm: Option<f32>,
    pub shutter: String,
    pub aperture: Option<f32>,
    pub iso: Option<u32>,
    pub focus_words: Option<Vec<String>>,
    pub copy: Option<CopyNote>,
    pub can_rename_copy: bool,
    pub preview_only: Option<String>,
    pub deleted: bool,
    /// Whether this is an original that can pair with another original.
    pub pair_eligible: bool,
    /// The matching or already-paired other original.
    pub pair: Option<OriginalPair>,
    pub targets: Arc<[u64]>,
    pub several: bool,
    pub batch: bool,
    /// In original IPTC/EXIF display order.
    pub fields: Vec<Field>,
    pub mixed: Vec<&'static str>,
    pub copyright: CopyrightStatus,
    /// The shown metadata's GPS (Selected Photos aware).
    pub gps: Option<[f64; 2]>,
    /// The active photo's GPS, which the mini-map follows.
    pub map_gps: Option<[f64; 2]>,
    /// Whether the active photo's GPS is a valid map position.
    pub map_available: bool,
    pub rating: u8,
    pub label: Option<Label>,
    /// The shown label's catalog name (custom name or built-in colour).
    pub label_name: Option<String>,
    pub labels: Vec<LabelChoice>,
    pub analysis: Option<Analysis>,
    pub availability: Option<Availability>,
}

impl Info {
    pub fn is_mixed(&self, key: &str) -> bool {
        self.mixed.contains(&key)
    }

    pub fn field(&self, key: &str) -> Option<&Field> {
        self.fields.iter().find(|field| field.key == key)
    }

    pub fn gps_text(&self) -> String {
        match self.gps.filter(|_| !self.is_mixed("gps")) {
            Some([lat, lon]) => format!("{lat:.6}, {lon:.6}"),
            None => String::new(),
        }
    }

    /// The pretty coordinates of the shown metadata, when it has one shared place.
    pub fn gps_pretty(&self) -> Option<String> {
        let [lat, lon] = self.gps.filter(|_| !self.is_mixed("gps"))?;
        Some(format!("{:.5}° {}, {:.5}° {}", lat.abs(), if lat >= 0.0 { "N" } else { "S" }, lon.abs(), if lon >= 0.0 { "E" } else { "W" }))
    }

    pub fn camera(&self) -> Camera {
        Camera {
            camera: self.camera.clone(),
            lens: self.lens.clone(),
            width: self.width,
            height: self.height,
            file_size: self.file_size,
            format: self.format.clone(),
            focal_mm: self.focal_mm,
            shutter: self.shutter.clone(),
            aperture: self.aperture,
            iso: self.iso,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    SetMeta { key: &'static str, ids: Arc<[u64]>, value: String },
    SetCopyright { ids: Arc<[u64]>, status: CopyrightStatus },
    SetScope(bool),
    Rename,
    Reveal(u64),
    EditCaptureTime,
    AllMetadata,
    ShowPrivateMap,
    OpenUrl(String),
    FillLocation,
    RenameCopy { id: u64 },
    ReloadPreviewOnly { id: u64 },
    Rate { rating: u8 },
    SetLabel { label: Option<Label> },
    AutoPair { id: u64 },
    CompareOriginals { active: u64, peer: u64 },
    PairOriginals { ids: [u64; 2], linked: bool, mismatch: bool },
}

pub fn human_size(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 20 => format!("{:.1} MB", b as f64 / (1u64 << 20) as f64),
        b if b >= 1 << 10 => format!("{} KB", b >> 10),
        b => format!("{b} B"),
    }
}

/// The camera's focus words joined for display; `empty` is the fallback when none are named.
pub fn focus_text(words: &[&str], empty: &str) -> String {
    if words.is_empty() { empty.to_string() } else { words.join(" · ") }
}
