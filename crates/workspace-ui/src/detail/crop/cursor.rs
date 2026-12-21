//! Request the crop rotation pointer from the runtime that owns the window cursor.

use craft::behavior::{Cursor, CursorPriority, PaintedCursor};
use craft::ui::runtime::{cursor, env::Env};

pub fn request(ctx: &egui::Context, turn: f32) -> Option<egui::CursorIcon> {
    let scale = ctx.native_pixels_per_point().unwrap_or_else(|| ctx.pixels_per_point() / ctx.zoom_factor());
    if ctx.viewport_id() != egui::ViewportId::ROOT || !Env::of_root(ctx).view().shell().cursor_images(scale) {
        return None;
    }
    const DIRECTIONS: f32 = 64.0;
    const STEP: f32 = std::f32::consts::TAU / DIRECTIONS;
    let index = (turn / STEP).round().rem_euclid(DIRECTIONS);
    let (sin, cos) = (index * STEP).sin_cos();
    let arrow = PaintedCursor::turn(egui::vec2(-sin, cos));
    cursor::request(ctx, Cursor::Painted(arrow), CursorPriority::Tool);
    Some(egui::CursorIcon::Crosshair)
}
