//! Immutable Channel Mixer display data and typed requests.
use crate::{PhotoRef, edit::Scalar};

/// The three Channel Mixer output rows and input columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Output {
    Red,
    Green,
    Blue,
}

impl Output {
    pub const ALL: [Self; 3] = [Self::Red, Self::Green, Self::Blue];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Red => "red",
            Self::Green => "green",
            Self::Blue => "blue",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Red => "Red",
            Self::Green => "Green",
            Self::Blue => "Blue",
        }
    }

    pub const fn heading(self) -> &'static str {
        match self {
            Self::Red => "Red Output",
            Self::Green => "Green Output",
            Self::Blue => "Blue Output",
        }
    }
}

/// Complete immutable Channel Mixer presentation for one photo.
#[derive(Clone, Debug)]
pub struct ChannelMixer {
    pub photo: PhotoRef,
    pub picker: bool,
    /// Outputs in Red, Green, Blue order; each has Red, Green and Blue inputs.
    pub scalars: Vec<Scalar>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    TogglePicker { photo: PhotoRef, active: bool },
    SwapRedBlue { photo: PhotoRef },
}
