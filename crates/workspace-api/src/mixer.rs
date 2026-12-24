//! Immutable Color Mixer / Point Color display data and typed workspace actions.
use crate::{PhotoRef, edit::Scalar};

/// The eight Color Mixer bands, in display order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Band {
    Red,
    Orange,
    Yellow,
    Green,
    Aqua,
    Blue,
    Purple,
    Magenta,
}

impl Band {
    pub const ALL: [Self; 8] = [Self::Red, Self::Orange, Self::Yellow, Self::Green, Self::Aqua, Self::Blue, Self::Purple, Self::Magenta];

    pub const fn index(self) -> usize {
        match self {
            Self::Red => 0,
            Self::Orange => 1,
            Self::Yellow => 2,
            Self::Green => 3,
            Self::Aqua => 4,
            Self::Blue => 5,
            Self::Purple => 6,
            Self::Magenta => 7,
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Red => "red",
            Self::Orange => "orange",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Aqua => "aqua",
            Self::Blue => "blue",
            Self::Purple => "purple",
            Self::Magenta => "magenta",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Red => "Red",
            Self::Orange => "Orange",
            Self::Yellow => "Yellow",
            Self::Green => "Green",
            Self::Aqua => "Aqua",
            Self::Blue => "Blue",
            Self::Purple => "Purple",
            Self::Magenta => "Magenta",
        }
    }

    pub const fn rgb(self) -> [u8; 3] {
        BAND_COLORS[self.index()]
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|band| band.key() == key)
    }
}

pub const BAND_COLORS: [[u8; 3]; 8] = [
    [0xaa, 0x00, 0x00],
    [0xbb, 0x66, 0x00],
    [0xaa, 0xaa, 0x00],
    [0x00, 0x99, 0x00],
    [0x00, 0xaa, 0xaa],
    [0x00, 0x44, 0xcc],
    [0x77, 0x22, 0xaa],
    [0xaa, 0x00, 0x77],
];

/// The three attributes a Color Mixer slider adjusts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Targeted {
    Hue,
    Sat,
    Lum,
}

impl Targeted {
    pub const ALL: [Self; 3] = [Self::Hue, Self::Sat, Self::Lum];

    pub const fn index(self) -> usize {
        match self {
            Self::Hue => 0,
            Self::Sat => 1,
            Self::Lum => 2,
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Hue => "hue",
            Self::Sat => "sat",
            Self::Lum => "lum",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Hue => "Hue",
            Self::Sat => "Saturation",
            Self::Lum => "Luminance",
        }
    }

    pub const fn group(self) -> Group {
        match self {
            Self::Hue => Group::Hue,
            Self::Sat => Group::Sat,
            Self::Lum => Group::Lum,
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|target| target.key() == key)
    }
}

/// The Color Mixer's top-level tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Mixer,
    Point,
}

impl Tab {
    pub const ALL: [Self; 2] = [Self::Mixer, Self::Point];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Mixer => "mixer",
            Self::Point => "point",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Mixer => "Mixer",
            Self::Point => "Point Color",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.key() == key)
    }
}

/// How the Mixer arranges its adjustments.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Adjust {
    Hsl,
    Color,
}

impl Adjust {
    pub const ALL: [Self; 2] = [Self::Hsl, Self::Color];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Hsl => "hsl",
            Self::Color => "color",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Hsl => "HSL",
            Self::Color => "Color",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|adjust| adjust.key() == key)
    }
}

/// The HSL groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    Hue,
    Sat,
    Lum,
    All,
}

impl Group {
    pub const ALL: [Self; 4] = [Self::Hue, Self::Sat, Self::Lum, Self::All];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Hue => "hue",
            Self::Sat => "sat",
            Self::Lum => "lum",
            Self::All => "all",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Hue => "Hue",
            Self::Sat => "Saturation",
            Self::Lum => "Luminance",
            Self::All => "All",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|group| group.key() == key)
    }
}

/// An active targeted-adjustment tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Targeted(Targeted),
    PointColor,
}

impl Tool {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Targeted(target) => match target {
                Targeted::Hue => "tat:hue",
                Targeted::Sat => "tat:sat",
                Targeted::Lum => "tat:lum",
            },
            Self::PointColor => "pointColor",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "pointColor" => Self::PointColor,
            "tat:hue" => Self::Targeted(Targeted::Hue),
            "tat:sat" => Self::Targeted(Targeted::Sat),
            "tat:lum" => Self::Targeted(Targeted::Lum),
            _ => return None,
        })
    }
}

/// Full screen-reader names for HSL rows: band plus attribute.
pub const SPOKEN: [[&str; 3]; 8] = [
    ["Red (Hue)", "Red (Saturation)", "Red (Luminance)"],
    ["Orange (Hue)", "Orange (Saturation)", "Orange (Luminance)"],
    ["Yellow (Hue)", "Yellow (Saturation)", "Yellow (Luminance)"],
    ["Green (Hue)", "Green (Saturation)", "Green (Luminance)"],
    ["Aqua (Hue)", "Aqua (Saturation)", "Aqua (Luminance)"],
    ["Blue (Hue)", "Blue (Saturation)", "Blue (Luminance)"],
    ["Purple (Hue)", "Purple (Saturation)", "Purple (Luminance)"],
    ["Magenta (Hue)", "Magenta (Saturation)", "Magenta (Luminance)"],
];

/// Maximum number of Point Color samples a photo may hold.
pub const MAX_POINT_COLORS: usize = 8;

/// Complete immutable Color Mixer / Point Color presentation for one photo.
#[derive(Clone, Debug)]
pub struct Mixer {
    pub photo: PhotoRef,
    pub bw: bool,
    pub tab: Tab,
    pub adjust: Adjust,
    pub group: Group,
    pub band: Band,
    pub point_color_index: usize,
    pub tool: Option<Tool>,
    pub band_colors: [[u8; 3]; 8],
    pub point_colors: Vec<[u8; 3]>,
    pub max_point_colors: usize,
    pub visualize_range: bool,
    pub scalars: Vec<Scalar>,
}

/// Typed actions produced by the Color Mixer / Point Color view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    SetTab { photo: PhotoRef, tab: Tab },
    SetAdjust { photo: PhotoRef, adjust: Adjust },
    SetGroup { photo: PhotoRef, group: Group },
    SetBand { photo: PhotoRef, band: Band },
    SelectPointColor { photo: PhotoRef, index: usize },
    ToggleTargeted { photo: PhotoRef, targeted: Targeted },
    TogglePointColorPicker { photo: PhotoRef },
    AutoBwMix { photo: PhotoRef },
    SetVisualizeRange { photo: PhotoRef, on: bool },
    DeletePointColor { photo: PhotoRef, index: usize },
}
