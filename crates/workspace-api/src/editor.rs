//! Editor entry rows for Curve, Color Mixer and Color Grading.
use crate::PhotoRef;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Editor {
    Curve,
    Mixer,
    Grading,
}

impl Editor {
    pub const ALL: [Self; 3] = [Self::Curve, Self::Mixer, Self::Grading];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Curve => "curve",
            Self::Mixer => "mixer",
            Self::Grading => "grading",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Curve => "Curve",
            Self::Mixer => "Color Mixer",
            Self::Grading => "Color Grading",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub photo: PhotoRef,
    pub editor: Editor,
    pub bw: bool,
    pub open: bool,
    pub side: bool,
    pub dockable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Toggle { photo: PhotoRef, editor: Editor },
    ToggleDock { photo: PhotoRef, editor: Editor },
}
