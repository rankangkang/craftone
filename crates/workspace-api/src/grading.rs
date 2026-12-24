//! Immutable Color Grading display data and typed wheel actions.
use crate::{PhotoRef, edit::Scalar};

/// The three color-grading wheels, in preview-mask order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Wheel {
    Shadows,
    Midtones,
    Highlights,
}

impl Wheel {
    pub const ALL: [Self; 3] = [Self::Shadows, Self::Midtones, Self::Highlights];

    pub const fn index(self) -> usize {
        match self {
            Self::Shadows => 0,
            Self::Midtones => 1,
            Self::Highlights => 2,
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Shadows => "shadows",
            Self::Midtones => "midtones",
            Self::Highlights => "highlights",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Shadows => "Shadows",
            Self::Midtones => "Midtones",
            Self::Highlights => "Highlights",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|wheel| wheel.key() == key)
    }
}

/// The four Color Grading tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    ThreeWay,
    Shadows,
    Midtones,
    Highlights,
}

impl Mode {
    pub const ALL: [Self; 4] = [Self::ThreeWay, Self::Shadows, Self::Midtones, Self::Highlights];

    pub const fn key(self) -> &'static str {
        match self {
            Self::ThreeWay => "3way",
            Self::Shadows => "shadows",
            Self::Midtones => "midtones",
            Self::Highlights => "highlights",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::ThreeWay => "3-Way",
            Self::Shadows => "Shadows",
            Self::Midtones => "Midtones",
            Self::Highlights => "Highlights",
        }
    }

    pub const fn wheel(self) -> Option<Wheel> {
        match self {
            Self::ThreeWay => None,
            Self::Shadows => Some(Wheel::Shadows),
            Self::Midtones => Some(Wheel::Midtones),
            Self::Highlights => Some(Wheel::Highlights),
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.key() == key)
    }
}

/// One wheel's visual position and temporary preview-hide state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelState {
    pub hue: f32,
    pub sat: f32,
    pub hidden: bool,
}

/// Complete immutable Color Grading presentation for one photo.
#[derive(Clone, Debug)]
pub struct Grading {
    pub photo: PhotoRef,
    pub mode: Mode,
    pub wheels: [WheelState; 3],
    pub scalars: Vec<Scalar>,
}

/// Typed actions produced by the Color Grading view.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    SetMode { photo: PhotoRef, mode: Mode },
    BeginDrag { photo: PhotoRef, wheel: Wheel },
    UpdateDrag { photo: PhotoRef, wheel: Wheel, hue: f32, sat: f32 },
    EndDrag { photo: PhotoRef, wheel: Wheel },
    CancelDrag { photo: PhotoRef, wheel: Wheel },
    Reset { photo: PhotoRef, wheel: Wheel },
    ToggleHidden { photo: PhotoRef, wheel: Wheel },
}
