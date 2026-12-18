//! Immutable Edit header, top strips and Quick Develop presentation data.
use crate::{PhotoRef, edit::Scalar};

/// The grid layout that hosts Quick Develop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum QuickView {
    PhotoGrid,
    SquareGrid,
}

/// One relative Quick Develop row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuickRow {
    pub label: &'static str,
    pub control: &'static str,
    pub small: f64,
    pub big: f64,
}

pub const QUICK_ROWS: [QuickRow; 9] = [
    QuickRow { label: "Exposure", control: "light.exposure", small: 1.0 / 3.0, big: 1.0 },
    QuickRow { label: "Contrast", control: "light.contrast", small: 5.0, big: 20.0 },
    QuickRow { label: "Highlights", control: "light.highlights", small: 5.0, big: 20.0 },
    QuickRow { label: "Shadows", control: "light.shadows", small: 5.0, big: 20.0 },
    QuickRow { label: "Whites", control: "light.whites", small: 5.0, big: 20.0 },
    QuickRow { label: "Blacks", control: "light.blacks", small: 5.0, big: 20.0 },
    QuickRow { label: "Clarity", control: "effects.clarity", small: 5.0, big: 20.0 },
    QuickRow { label: "Vibrance", control: "color.vibrance", small: 5.0, big: 20.0 },
    QuickRow { label: "Temp", control: "wb.temp", small: 100.0, big: 500.0 },
];

/// Quick Develop relative steps for the current multi-photo grid context.
#[derive(Clone, Debug, PartialEq)]
pub struct QuickDevelop {
    pub photo: PhotoRef,
    pub owner: u64,
    pub view: QuickView,
    pub selected: usize,
    pub rows: [QuickRow; 9],
}

/// Complete immutable Edit header and top-strip facts for one photo.
#[derive(Clone, Debug)]
pub struct Header {
    pub photo: PhotoRef,
    pub workspace_controls: bool,
    pub bw: bool,
    pub hdr: bool,
    pub camera: Option<String>,
    pub preview_only: Option<String>,
    pub auto_sync: Option<usize>,
    pub quick: Option<QuickDevelop>,
    pub profile_amount: Option<Scalar>,
    pub camera_local_tone: Option<bool>,
}

/// Typed header and top-strip requests. Every request names the photo it was shown for.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    SetTreatment { photo: PhotoRef, bw: bool },
    Auto { photo: PhotoRef, preserve: bool },
    Hdr { photo: PhotoRef, enabled: bool },
    Reset { photo: PhotoRef },
    AutoSync { photo: PhotoRef, on: bool },
    QuickAdjust { photo: PhotoRef, owner: u64, view: QuickView, control: &'static str, delta: f64 },
    CameraLocalTone { photo: PhotoRef, on: bool },
    Reload { photo: PhotoRef },
}
