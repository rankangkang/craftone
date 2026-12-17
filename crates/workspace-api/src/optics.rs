//! Immutable Optics display data and typed requests for lens profiles and Defringe controls.
use std::sync::Arc;

use crate::{PhotoRef, edit::Scalar};

/// What the Optics panel says about a photo's lens profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LensReadout {
    FromFile,
    Chosen(String),
    Database(String),
    RenderedImage,
    PreviewOnly,
    Video,
    DownloadingDatabase,
    DatabaseFailed,
    NoLens,
    NotFound(String),
}

/// The searchable lens-profile choices offered for one raw photo.
#[derive(Clone, Debug)]
pub struct LensPicker {
    /// Identity of the photo, camera and lens database generation behind these choices.
    pub key: u64,
    pub current: Option<String>,
    pub names: Arc<[String]>,
}

/// Lens-profile readout and the optional manual picker while corrections are enabled.
#[derive(Clone, Debug)]
pub struct LensInfo {
    pub readout: LensReadout,
    pub picker: Option<LensPicker>,
}

/// Complete read-only model for the Optics section.
#[derive(Clone, Debug)]
pub struct Optics {
    pub photo: PhotoRef,
    pub remove_ca: bool,
    pub lens_profile: bool,
    pub lens: Option<LensInfo>,
    pub profile: Vec<Scalar>,
    pub manual: Vec<Scalar>,
    pub defringe: Vec<Scalar>,
    pub lateral: Vec<Scalar>,
}

/// Tools that belong to the Optics panel and are owned by the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    SampleFringe,
}

/// Actions produced by the Optics controls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    SetRemoveCa { photo: PhotoRef, value: bool },
    SetLensProfile { photo: PhotoRef, value: bool },
    ChooseLens { photo: PhotoRef, name: String },
    SetTool { photo: PhotoRef, tool: Option<Tool> },
}
