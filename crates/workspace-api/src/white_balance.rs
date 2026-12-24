//! Immutable White Balance display data and typed requests.
use crate::{PhotoRef, edit::Scalar};

/// How a Kelvin temperature track maps values to positions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TemperatureScale {
    Lightroom,
    Logarithmic,
    Mired,
}

/// White Balance modes shared by the preset menu and the host adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WbMode {
    AsShot,
    Auto,
    Daylight,
    Cloudy,
    Shade,
    Tungsten,
    Fluorescent,
    Flash,
    Custom,
}

impl WbMode {
    pub const ALL: [Self; 9] =
        [Self::AsShot, Self::Auto, Self::Daylight, Self::Cloudy, Self::Shade, Self::Tungsten, Self::Fluorescent, Self::Flash, Self::Custom];
    /// Modes offered by the preset menu; Custom is only a displayed state.
    pub const SELECTABLE: [Self; 8] =
        [Self::AsShot, Self::Auto, Self::Daylight, Self::Cloudy, Self::Shade, Self::Tungsten, Self::Fluorescent, Self::Flash];

    pub const fn key(self) -> &'static str {
        match self {
            Self::AsShot => "asShot",
            Self::Auto => "auto",
            Self::Daylight => "daylight",
            Self::Cloudy => "cloudy",
            Self::Shade => "shade",
            Self::Tungsten => "tungsten",
            Self::Fluorescent => "fluorescent",
            Self::Flash => "flash",
            Self::Custom => "custom",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::AsShot => "As Shot",
            Self::Auto => "Auto",
            Self::Daylight => "Daylight",
            Self::Cloudy => "Cloudy",
            Self::Shade => "Shade",
            Self::Tungsten => "Tungsten",
            Self::Fluorescent => "Fluorescent",
            Self::Flash => "Flash",
            Self::Custom => "Custom",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.key() == key)
    }
}

/// Complete immutable White Balance presentation for one photo.
#[derive(Clone, Debug)]
pub struct WhiteBalance {
    pub photo: PhotoRef,
    pub raw: bool,
    pub scale: TemperatureScale,
    pub mode: WbMode,
    pub picker: bool,
    pub scalars: Vec<Scalar>,
}

/// Typed requests produced by the White Balance view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    SetMode { photo: PhotoRef, mode: WbMode },
    TogglePicker { photo: PhotoRef, active: bool },
}
