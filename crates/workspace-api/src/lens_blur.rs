//! Immutable Lens Blur display data and typed requests.
use crate::{PhotoRef, edit::Scalar};

/// What stays in focus when no mask is selected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FocusShape {
    Round,
    Wide,
    Tall,
    #[default]
    Auto,
}

impl FocusShape {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Round, Self::Wide, Self::Tall];

    /// Stable key used by automation and the registered develop command.
    pub fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Round => "round",
            Self::Wide => "wide",
            Self::Tall => "tall",
        }
    }

    /// Half-width and half-height of a fixed shape in photo-long-edge units.
    pub fn radii(self) -> Option<(f64, f64)> {
        match self {
            Self::Auto => None,
            Self::Round => Some((0.22, 0.22)),
            Self::Wide => Some((0.32, 0.17)),
            Self::Tall => Some((0.17, 0.32)),
        }
    }
}

/// One mask offered in the In Focus menu; ids, not display names, identify duplicates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FocusMask {
    pub id: u32,
    pub name: String,
}

/// What the AI subject search is doing for the selected focus mask.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Waiting {
    #[default]
    None,
    Finding,
    NotSelected,
}

/// Tools owned by Lens Blur and stored by the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Shape,
    FocusBrush,
    BlurBrush,
}

/// The four Lens Blur brush rows, in display units.
#[derive(Clone, Debug)]
pub struct Brush {
    pub amount: Scalar,
    pub size: Scalar,
    pub feather: Scalar,
    pub flow: Scalar,
    pub auto_mask: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrushField {
    Amount,
    Size,
    Feather,
    Flow,
}

/// Complete read-only model for the Lens Blur section.
#[derive(Clone, Debug)]
pub struct LensBlur {
    pub photo: PhotoRef,
    pub enabled: bool,
    pub amount: Scalar,
    pub boost: Scalar,
    pub transition: Scalar,
    pub focus_mask: Option<u32>,
    pub masks: Vec<FocusMask>,
    pub has_mask: bool,
    pub shape: FocusShape,
    /// Whether a fixed shape still sits at its default centre and size.
    pub centered: bool,
    pub waiting: Waiting,
    pub painted: bool,
    pub brush: Brush,
    /// The Lens Blur tool the host currently has in hand, if any.
    pub tool: Option<Tool>,
}

/// Actions produced by the Lens Blur controls.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    SetEnabled { photo: PhotoRef, enabled: bool },
    SetShape { photo: PhotoRef, shape: FocusShape },
    SelectFocus { photo: PhotoRef, mask: Option<u32> },
    FindSubject { photo: PhotoRef },
    ResetBrush { photo: PhotoRef },
    SetTool { photo: PhotoRef, tool: Option<Tool> },
    SetAutoMask { photo: PhotoRef, on: bool },
    SetBrush { photo: PhotoRef, field: BrushField, value: f64 },
}
