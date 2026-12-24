//! Shared Tool Overlay preference used by Remove and Masking.
use crate::PhotoRef;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    #[default]
    Auto,
    Always,
    Selected,
    Never,
}

impl Mode {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Always, Self::Selected, Self::Never];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Always => "always",
            Self::Selected => "selected",
            Self::Never => "never",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Always => "Always",
            Self::Selected => "Selected",
            Self::Never => "Never",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.name().eq_ignore_ascii_case(name.trim()))
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Auto => Self::Always,
            Self::Always => Self::Selected,
            Self::Selected => Self::Never,
            Self::Never => Self::Auto,
        }
    }

    /// Whether a pin shows: `selected` is its spot or mask, `live` is the pointer over the
    /// photo (or a pin being dragged), which is what Auto waits for.
    pub const fn shows(self, selected: bool, live: bool) -> bool {
        match self {
            Self::Auto => live,
            Self::Always => true,
            Self::Selected => selected,
            Self::Never => false,
        }
    }
}

/// The overlay preference and whether its parent currently permits a change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub owner: Option<PhotoRef>,
    pub masking: bool,
    pub mask_pins: bool,
    pub mode: Mode,
}

impl Options {
    pub fn eligible(self) -> bool {
        self.owner.is_some() && (!self.masking || self.mask_pins)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Action {
    pub photo: PhotoRef,
    pub masking: bool,
    pub mask_pins: bool,
    pub mode: Mode,
}
