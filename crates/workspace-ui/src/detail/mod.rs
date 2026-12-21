//! Engine-independent Detail canvas overlays and controls.
//!
//! The host supplies a [`Projection`] for screen/normalized mapping, including any lens or
//! perspective warp, so this crate never depends on the render pipeline.

use egui::{Color32, EventFilter, Id, Key, Modifiers, Painter, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use lightcraft_workspace_api::detail::{Point, ScreenPoint};

use crate::form::measuring;

pub mod brush;
pub mod crop;
pub mod info;
pub mod lens_blur;
pub mod masks;
pub mod point_pick;
pub mod retouch;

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
    /// Normalized coordinates of the displayed frame → screen, when the warp can place them.
    fn try_screen(&self, point: Point) -> Option<Pos2> {
        Some(self.screen(point))
    }
    /// Whether normalized coordinates of the displayed frame pass through a warp.
    fn warped(&self) -> bool {
        false
    }
    /// Mask coordinates on the photo → screen.
    fn mask_screen(&self, point: Point) -> Pos2 {
        self.screen(point)
    }
    /// Mask coordinates on the photo → screen, when the warp can place them.
    fn try_mask_screen(&self, point: Point) -> Option<Pos2> {
        Some(self.mask_screen(point))
    }
    /// Whether mask coordinates on the photo pass through a warp.
    fn mask_warped(&self) -> bool {
        self.warped()
    }
    /// Long-edge units to normalized x and y for the displayed frame, before any lens or
    /// perspective warp.
    fn long_norm(&self) -> (f64, f64) {
        let origin = self.screen(Point::new(0.0, 0.0));
        let x = self.screen(Point::new(1.0, 0.0));
        let y = self.screen(Point::new(0.0, 1.0));
        lightcraft_workspace_api::detail::masks::frame_long_norm(api_screen(origin), api_screen(x), api_screen(y))
    }
}

/// A [`Projection`] selecting either a mask's on-photo coordinates or the corrected frame.
#[derive(Clone, Copy)]
pub struct MaskProjection<'a> {
    base: &'a dyn Projection,
    on_photo: bool,
}

pub fn mask_projection<'a>(base: &'a dyn Projection, on_photo: bool) -> MaskProjection<'a> {
    MaskProjection { base, on_photo }
}

impl Projection for MaskProjection<'_> {
    fn rect(&self) -> Rect {
        self.base.rect()
    }

    fn norm(&self, at: Pos2) -> Point {
        if self.on_photo { self.base.mask_point(at) } else { self.base.norm(at) }
    }

    fn screen(&self, point: Point) -> Pos2 {
        if self.on_photo { self.base.mask_screen(point) } else { self.base.screen(point) }
    }

    fn photo_point(&self, at: Pos2) -> Point {
        self.base.photo_point(at)
    }

    fn mask_point(&self, at: Pos2) -> Point {
        self.base.mask_point(at)
    }

    fn try_screen(&self, point: Point) -> Option<Pos2> {
        if self.on_photo { self.base.try_mask_screen(point) } else { self.base.try_screen(point) }
    }

    fn warped(&self) -> bool {
        if self.on_photo { self.base.mask_warped() } else { self.base.warped() }
    }

    fn mask_screen(&self, point: Point) -> Pos2 {
        self.base.mask_screen(point)
    }

    fn try_mask_screen(&self, point: Point) -> Option<Pos2> {
        self.base.try_mask_screen(point)
    }

    fn mask_warped(&self) -> bool {
        self.base.mask_warped()
    }

    fn long_norm(&self) -> (f64, f64) {
        self.base.long_norm()
    }
}

/// Draw a mask/spot pin at `c`, selected in the theme accent or unselected in white.
pub fn pin(p: &Painter, c: Pos2, selected: bool) {
    p.circle_filled(c, 7.5, Color32::from_black_alpha(185));
    p.circle_filled(c, 3.0, if selected { crate::theme::Tokens::get(p.ctx()).accent } else { Color32::WHITE });
    p.circle_stroke(c, 6.0, Stroke::new(1.5, Color32::WHITE));
}

/// Long-edge units → normalized units for x and y from the displayed frame.
pub fn frame_long_norm(projection: &dyn Projection) -> (f64, f64) {
    projection.long_norm()
}

/// The pen pressure reported this frame, clamped to 0..1; `None` for a mouse.
pub fn pen_force(i: &egui::InputState) -> Option<f32> {
    i.events.iter().rev().find_map(|e| match e {
        egui::Event::Touch { force: Some(f), .. } if f.is_finite() => Some(f.clamp(0.0, 1.0)),
        _ => None,
    })
}

/// Record pen pressure for the stroke point at `index`.
pub fn record_pressure(pressure: &mut Vec<f32>, index: usize, force: Option<f32>) {
    lightcraft_workspace_api::detail::brush::record_pressure(pressure, index, force);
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

/// Arrow/Return input read by a focused canvas handle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KeyInput {
    pub delta: Option<(f64, f64)>,
    pub activated: bool,
}

/// The host bridge for focusable canvas handles.
pub trait CanvasKeys {
    fn id(&self, key: &str) -> Id;
    fn has_focus(&self, ctx: &egui::Context) -> bool;
    fn position_text(&self, x: f64, y: f64) -> String;
    fn handle(&mut self, ui: &mut Ui, key: &str, name: &str, value: String, at: Pos2) -> KeyInput;
}

/// Standalone implementation used by the workspace UI and its tests.
#[derive(Default)]
pub struct DefaultCanvasKeys;

const KEY_STEP: f64 = 0.005;
const KEY_BIG_STEP: f64 = 0.05;

fn handle_id(key: &str) -> Id {
    Id::unique("lc-canvas-handle").with(key)
}

fn focused_handle_id() -> Id {
    Id::unique("lc-canvas-handle-focused")
}

impl CanvasKeys for DefaultCanvasKeys {
    fn id(&self, key: &str) -> Id {
        handle_id(key)
    }

    fn has_focus(&self, ctx: &egui::Context) -> bool {
        let focused = ctx.memory(|m| m.focused());
        focused.is_some() && focused == ctx.data(|d| d.get_temp::<Id>(focused_handle_id()))
    }

    fn position_text(&self, x: f64, y: f64) -> String {
        let pct = |v: f64| if v.is_finite() { (v * 100.0).round() as i64 } else { 0 };
        format!("x {}%, y {}%", pct(x), pct(y))
    }

    fn handle(&mut self, ui: &mut Ui, key: &str, name: &str, value: String, at: Pos2) -> KeyInput {
        let mut out = KeyInput::default();
        if measuring(ui) {
            return out;
        }
        let id = handle_id(key);
        let rect = Rect::from_center_size(at, vec2(14.0, 14.0));
        let resp = ui.interact(rect, id, Sense::focusable_noninteractive());
        let label = name.to_owned();
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label.clone()));
        ui.ctx().accesskit_node_builder(id, |node| {
            node.set_value(value);
        });
        crate::registry::register(ui, format!("canvasHandle:{key}"), rect);
        if resp.has_focus() {
            ui.ctx().data_mut(|d| d.insert_temp(focused_handle_id(), id));
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(id, EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: false });
            });
            ui.painter().circle_stroke(at, 9.0, Stroke::new(2.0, ui.visuals().selection.stroke.color));
            ui.painter().circle_stroke(at, 11.0, Stroke::new(1.0, Color32::BLACK));
            ui.input_mut(|i| {
                let shift = i.modifiers.shift;
                let m = if shift { Modifiers::SHIFT } else { Modifiers::NONE };
                let step = if shift { KEY_BIG_STEP } else { KEY_STEP };
                let (mut dx, mut dy) = (0.0, 0.0);
                if i.consume_key(m, Key::ArrowLeft) {
                    dx -= step;
                }
                if i.consume_key(m, Key::ArrowRight) {
                    dx += step;
                }
                if i.consume_key(m, Key::ArrowUp) {
                    dy -= step;
                }
                if i.consume_key(m, Key::ArrowDown) {
                    dy += step;
                }
                if dx != 0.0 || dy != 0.0 {
                    out.delta = Some((dx, dy));
                }
                out.activated = i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::NONE, Key::Space);
            });
        }
        out
    }
}

/// One live brush preview handed to the host's pipeline-aware renderer.
pub struct BrushPreview<'a> {
    pub clip: Rect,
    pub radius: f32,
    pub hard: f32,
    pub flow: f32,
    pub density: f32,
    pub color: [u8; 3],
    pub opacity: f32,
    pub points: &'a [Pos2],
    pub pressure: &'a [f32],
}

/// Host bridge for painting a live brush stroke over the photo.
pub trait BrushPainter {
    fn paint(&mut self, ui: &Ui, painter: &Painter, preview: BrushPreview<'_>);
    fn clear(&mut self);
}

/// A standalone preview painter used by tests and engine-free hosts.
#[derive(Default)]
pub struct SimpleBrushPainter;

impl BrushPainter for SimpleBrushPainter {
    fn paint(&mut self, _ui: &Ui, painter: &Painter, preview: BrushPreview<'_>) {
        if preview.points.is_empty() || !preview.radius.is_finite() || preview.radius <= 0.0 {
            return;
        }
        let alpha = (preview.opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
        let color = Color32::from_rgba_unmultiplied(preview.color[0], preview.color[1], preview.color[2], alpha);
        let p = painter.with_clip_rect(preview.clip);
        for (i, &at) in preview.points.iter().enumerate() {
            let pressure = preview.pressure.get(i).or(preview.pressure.last()).copied().unwrap_or(1.0).clamp(0.1, 1.0);
            p.circle_filled(at, preview.radius * pressure, color);
        }
    }

    fn clear(&mut self) {}
}
