//! Detail canvas models shared by the session adapter and the standalone workspace UI.
//!
//! Geometry, picker coordinates and presentation state live here without depending on the
//! engine, the catalog or egui.

use crate::PhotoRef;

pub mod brush;
pub mod crop;
pub mod info;
pub mod lens_blur;
pub mod masks;
pub mod point_pick;
pub mod retouch;

/// A normalized point or vector (fractions of the photo frame).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

/// A point in screen coordinates, independent of egui.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScreenPoint {
    pub x: f32,
    pub y: f32,
}

impl ScreenPoint {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    pub fn distance(self, other: Self) -> f32 {
        (self.x - other.x).hypot(self.y - other.y)
    }

    pub fn scale(self, by: f32) -> Self {
        Self::new(self.x * by, self.y * by)
    }

    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }
}

impl std::ops::Add for ScreenPoint {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
}

impl std::ops::Sub for ScreenPoint {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }
}

/// A normalized rectangle in image coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bounds {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Bounds {
    pub const UNIT: Self = Self { x0: 0.0, y0: 0.0, x1: 1.0, y1: 1.0 };

    pub const fn new(x0: f64, y0: f64, x1: f64, y1: f64) -> Self {
        Self { x0, y0, x1, y1 }
    }

    pub fn width(self) -> f64 {
        self.x1 - self.x0
    }

    pub fn height(self) -> f64 {
        self.y1 - self.y0
    }

    pub fn center(self) -> Point {
        Point::new((self.x0 + self.x1) / 2.0, (self.y0 + self.y1) / 2.0)
    }

    pub fn contains(self, p: Point) -> bool {
        p.x >= self.x0 && p.x <= self.x1 && p.y >= self.y0 && p.y <= self.y1
    }

    pub fn finite(self) -> bool {
        [self.x0, self.y0, self.x1, self.y1].iter().all(|v| v.is_finite())
    }

    pub fn clamped_unit(self) -> Self {
        let (x0, x1) = (self.x0.min(self.x1).clamp(0.0, 1.0), self.x0.max(self.x1).clamp(0.0, 1.0));
        let (y0, y1) = (self.y0.min(self.y1).clamp(0.0, 1.0), self.y0.max(self.y1).clamp(0.0, 1.0));
        Self { x0, y0, x1, y1 }
    }
}

/// Identity of the engine interaction a drag began, including the library generation and photo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct InteractionOwner {
    pub photo: PhotoRef,
    pub serial: u64,
}
