//! Import settings read model and typed actions.
//!
//! Presets stay referenced by id and are validated by the runtime against the live preset list.
//! Folder pickers, watched-folder errors and per-library draft identity come from the host.

pub use crate::presets::PresetEntry;

/// How XMP sidecars are named beside originals.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum XmpNaming {
    #[default]
    Stem,
    Full,
}

/// How face regions stored in files are mapped onto the photo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RegionFrame {
    #[default]
    Detect,
    Stored,
}

/// XMP sidecar preferences.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct XmpSettings {
    pub auto_write: bool,
    pub naming: XmpNaming,
    pub region_frame: RegionFrame,
}

/// One per-camera raw default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CameraDefault {
    pub camera: String,
    pub preset: Option<String>,
}

/// A watched-folder listing failure carried to the view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoImportError {
    pub folder: String,
    pub reason: String,
}

/// Everything the Import tab displays and edits.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportSettings {
    pub presets: Vec<PresetEntry>,
    /// Opaque cache generation for the preset list (preset generation plus UI language).
    pub preset_cache_key: u64,
    pub raw_preset: Option<String>,
    pub per_camera: bool,
    /// Cameras of raw photos in the library plus stored camera defaults, sorted case-insensitively.
    pub cameras: Vec<String>,
    pub camera_defaults: Vec<CameraDefault>,
    pub other_preset: Option<String>,
    pub copyright: String,
    pub creator: String,
    pub metadata_presets: Vec<String>,
    pub metadata_preset: Option<String>,
    pub xmp: XmpSettings,
    pub import_dropped_directly: bool,
    pub show_on_card: bool,
    pub auto_folder: Option<String>,
    pub auto_copy: bool,
    pub auto_album: Option<String>,
    pub auto_import_error: Option<AutoImportError>,
    pub can_pick_folder: bool,
    pub library_open: bool,
    /// Changes when the open library changes, so an album draft never crosses libraries.
    pub draft_scope: u64,
}

/// A typed Import preference, command or host action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportAction {
    SetRawPreset(Option<String>),
    SetPerCamera(bool),
    SetCamera { camera: String, preset: Option<String>, remove: bool },
    SetOtherPreset(Option<String>),
    SetCopyright(String),
    SetCreator(String),
    SetMetadataPreset(Option<String>),
    SetAutoWriteXmp(bool),
    SetXmpNaming(XmpNaming),
    SetRegionFrame(RegionFrame),
    SetImportDropped(bool),
    SetShowOnCard(bool),
    ChooseAutoImportFolder,
    TurnOffAutoImport,
    SetAutoCopy(bool),
    SetAutoAlbum(String),
}
