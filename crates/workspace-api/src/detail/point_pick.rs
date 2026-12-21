//! Point picker metadata, cursor bounds and typed pick intents.

use super::Point;
use crate::{PhotoRef, geometry::Rect};

/// Which single-point sampler is armed on the canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Picker {
    WhiteBalance,
    MixerNeutral,
    PointColor,
    NegativeBase,
    NegativeGray,
}

/// One arrow-key step as a fraction of the displayed photo.
pub const KEY_STEP: f64 = 0.005;
/// One Shift+arrow step.
pub const KEY_BIG_STEP: f64 = 0.05;

/// Which coordinate space a picker samples in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Space {
    /// The photo's own pixels before lens/perspective correction.
    Photo,
    /// The displayed corrected frame.
    Corrected,
    /// The scan itself before orientation/warp correction.
    Mask,
}

/// One picker row: tool id, arming button id and screen-reader name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickerMeta {
    pub picker: Picker,
    pub tool: &'static str,
    pub button: &'static str,
    pub button_id: &'static str,
    pub cursor: &'static str,
    pub space: Space,
}

/// The five point pickers, in panel order.
pub const POINT_PICKERS: [PickerMeta; 5] = [
    PickerMeta {
        picker: Picker::WhiteBalance,
        tool: "wbPicker",
        button: "wbPicker",
        button_id: "icon:wbPicker",
        cursor: "White Balance selector point",
        space: Space::Photo,
    },
    PickerMeta {
        picker: Picker::MixerNeutral,
        tool: "mixerPicker",
        button: "mixerPicker",
        button_id: "icon:mixerPicker",
        cursor: "Channel Mixer neutral pick point",
        space: Space::Photo,
    },
    PickerMeta {
        picker: Picker::PointColor,
        tool: "pointColor",
        button: "pointColorPicker",
        button_id: "icon:pointColorPicker",
        cursor: "Point Color sample point",
        space: Space::Corrected,
    },
    PickerMeta {
        picker: Picker::NegativeBase,
        tool: "negBase",
        button: "negBase",
        button_id: "icon:negBase",
        cursor: "Film Base selector point",
        space: Space::Mask,
    },
    PickerMeta {
        picker: Picker::NegativeGray,
        tool: "negGray",
        button: "negGray",
        button_id: "icon:negGray",
        cursor: "Gray Point selector point",
        space: Space::Mask,
    },
];

impl Picker {
    pub fn from_tool(tool: &str) -> Option<Self> {
        POINT_PICKERS.iter().find(|p| p.tool == tool).map(|p| p.picker)
    }

    pub fn meta(self) -> &'static PickerMeta {
        POINT_PICKERS.iter().find(|p| p.picker == self).unwrap_or(&POINT_PICKERS[0])
    }

    pub const fn tool(self) -> &'static str {
        match self {
            Self::WhiteBalance => "wbPicker",
            Self::MixerNeutral => "mixerPicker",
            Self::PointColor => "pointColor",
            Self::NegativeBase => "negBase",
            Self::NegativeGray => "negGray",
        }
    }

    pub const fn button(self) -> &'static str {
        match self {
            Self::WhiteBalance => "wbPicker",
            Self::MixerNeutral => "mixerPicker",
            Self::PointColor => "pointColorPicker",
            Self::NegativeBase => "negBase",
            Self::NegativeGray => "negGray",
        }
    }

    pub const fn button_id(self) -> &'static str {
        match self {
            Self::WhiteBalance => "icon:wbPicker",
            Self::MixerNeutral => "icon:mixerPicker",
            Self::PointColor => "icon:pointColorPicker",
            Self::NegativeBase => "icon:negBase",
            Self::NegativeGray => "icon:negGray",
        }
    }

    pub const fn cursor(self) -> &'static str {
        match self {
            Self::WhiteBalance => "White Balance selector point",
            Self::MixerNeutral => "Channel Mixer neutral pick point",
            Self::PointColor => "Point Color sample point",
            Self::NegativeBase => "Film Base selector point",
            Self::NegativeGray => "Gray Point selector point",
        }
    }

    pub const fn space(self) -> Space {
        match self {
            Self::WhiteBalance | Self::MixerNeutral => Space::Photo,
            Self::PointColor => Space::Corrected,
            Self::NegativeBase | Self::NegativeGray => Space::Mask,
        }
    }
}

/// Normalized cursor bounds, clipped to the visible part of the displayed photo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CursorBounds {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

impl CursorBounds {
    pub const UNIT: Self = Self { min_x: 0.0, min_y: 0.0, max_x: 1.0, max_y: 1.0 };

    pub fn clamp(self, point: Point) -> Point {
        let x = if point.x.is_finite() { point.x } else { (self.min_x + self.max_x) / 2.0 };
        let y = if point.y.is_finite() { point.y } else { (self.min_y + self.max_y) / 2.0 };
        Point::new(x.clamp(self.min_x, self.max_x), y.clamp(self.min_y, self.max_y))
    }
}

/// The visible fraction of `shown`, in normalized photo coordinates.
pub fn visible_bounds(shown: Rect, visible: Rect) -> Option<CursorBounds> {
    let positive =
        |r: Rect| r.min_x.is_finite() && r.min_y.is_finite() && r.max_x.is_finite() && r.max_y.is_finite() && r.width() > 0.0 && r.height() > 0.0;
    if !positive(shown) || !positive(visible) {
        return None;
    }
    let fx = |x: f32| f64::from((x - shown.left()) / shown.width()).clamp(0.0, 1.0);
    let fy = |y: f32| f64::from((y - shown.top()) / shown.height()).clamp(0.0, 1.0);
    let (x0, x1) = (fx(visible.left()), fx(visible.right()));
    let (y0, y1) = (fy(visible.top()), fy(visible.bottom()));
    let (min_x, max_x) = (x0.min(x1), x0.max(x1));
    let (min_y, max_y) = (y0.min(y1), y0.max(y1));
    Some(CursorBounds { min_x, min_y, max_x, max_y })
}

/// The picker's starting point: photo centre if visible, else the visible area's centre.
pub fn initial_cursor(shown: Rect, visible: Rect) -> Option<Point> {
    let bounds = visible_bounds(shown, visible)?;
    let center = Point::new(0.5, 0.5);
    if visible.contains(shown.center_x(), shown.center_y()) {
        return Some(bounds.clamp(center));
    }
    let x = f64::from((visible.center_x() - shown.center_x()) / shown.width()) + 0.5;
    let y = f64::from((visible.center_y() - shown.center_y()) / shown.height()) + 0.5;
    Some(bounds.clamp(Point::new(x, y)))
}

/// Move a keyboard cursor by `delta` and keep it inside the visible bounds.
pub fn step_cursor(position: Point, delta: (f64, f64), bounds: CursorBounds) -> Point {
    let (dx, dy) = (if delta.0.is_finite() { delta.0 } else { 0.0 }, if delta.1.is_finite() { delta.1 } else { 0.0 });
    bounds.clamp(Point::new(position.x + dx, position.y + dy))
}

/// A point picker interaction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Intent {
    Move { photo: PhotoRef, picker: Picker, point: Point },
    Confirm { photo: PhotoRef, picker: Picker, point: Point },
    Cancel { photo: PhotoRef, picker: Picker },
}

impl Intent {
    pub fn photo(self) -> PhotoRef {
        match self {
            Self::Move { photo, .. } | Self::Confirm { photo, .. } | Self::Cancel { photo, .. } => photo,
        }
    }

    pub fn picker(self) -> Picker {
        match self {
            Self::Move { picker, .. } | Self::Confirm { picker, .. } | Self::Cancel { picker, .. } => picker,
        }
    }

    pub fn point(self) -> Option<Point> {
        match self {
            Self::Move { point, .. } | Self::Confirm { point, .. } => Some(point),
            Self::Cancel { .. } => None,
        }
    }
}
