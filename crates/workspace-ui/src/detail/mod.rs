//! Engine-independent Detail canvas overlays and controls.
//!
//! The host supplies a [`Projection`] for screen/normalized mapping, including any lens or
//! perspective warp, so this crate never depends on the render pipeline.

use egui::{Pos2, Rect, pos2};
use lightcraft_workspace_api::detail::{Point, ScreenPoint};

pub mod crop;
pub mod info;
pub mod point_pick;

/// Screen ↔ normalized coordinates for the displayed photo and its warped variants.
pub trait Projection {
    /// The displayed photo rectangle on screen.
    fn rect(&self) -> Rect;
    /// Screen point → normalized coordinates of the displayed (corrected) frame.
    fn norm(&self, at: Pos2) -> Point;
    /// Normalized coordinates of the displayed frame → screen.
    fn screen(&self, point: Point) -> Pos2;
    /// Screen point → normalized coordinates on the photo itself (before warp).
    fn photo_point(&self, at: Pos2) -> Point;
    /// Screen point → normalized mask/scan coordinates on the photo.
    fn mask_point(&self, at: Pos2) -> Point;
}

/// The extra mapping needed by the crop canvas: straightened frames and perspective guides.
pub trait CropProjection: Projection {
    /// Normalized oriented point → the straightened crop frame.
    fn to_straight(&self, point: Point, angle: f64) -> Point;
    /// The crop rectangle's four corners in the Photoshop (rotated-box) style.
    fn crop_quad(&self, geometry: lightcraft_workspace_api::crop::CropGeometry) -> [Pos2; 4];
    /// Lens-corrected normalized coordinates → transformed (perspective) coordinates.
    fn corrected_to_transformed(&self, point: Point) -> Point;
    /// Transformed normalized coordinates → lens-corrected coordinates.
    fn transformed_to_corrected(&self, point: Point) -> Point;
}

pub fn api_point(p: Pos2) -> Point {
    Point::new(f64::from(p.x), f64::from(p.y))
}

pub fn egui_point(p: Point) -> Pos2 {
    pos2(p.x as f32, p.y as f32)
}

pub fn api_screen(p: Pos2) -> ScreenPoint {
    ScreenPoint::new(p.x, p.y)
}

pub fn egui_screen(p: ScreenPoint) -> Pos2 {
    pos2(p.x, p.y)
}

pub fn api_rect(rect: Rect) -> lightcraft_workspace_api::geometry::Rect {
    lightcraft_workspace_api::geometry::Rect::new(rect.min.x, rect.min.y, rect.max.x, rect.max.y)
}

pub fn egui_rect(rect: lightcraft_workspace_api::geometry::Rect) -> Rect {
    Rect::from_min_max(pos2(rect.min_x, rect.min_y), pos2(rect.max_x, rect.max_y))
}
