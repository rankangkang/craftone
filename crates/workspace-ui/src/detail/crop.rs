//! Crop, straighten and Guided Upright overlay painting and hit testing.

use egui::{Color32, CursorIcon, Id, LayerId, Order, Painter, Pos2, Rect, Stroke, TextureId, Ui, Vec2, epaint::Vertex, pos2, vec2};
use lightcraft_workspace_api::{
    crop::CropGeometry,
    detail::{
        Point, ScreenPoint,
        crop::{
            CropSnapshot, CropTool, Guide, GuideHit, HandleCursor, Mesh, ScreenGeometry, Segment, display_angle, distance_to_quad, flipped_corners,
            guide_paths, handle_cursor, handle_positions, hit_guides, outside_crop_mesh, rotate_cursor_turn, straighten_grid,
        },
    },
};

use super::{CropProjection, api_rect, api_screen, egui_rect, egui_screen};
use crate::{
    form::{measuring, register},
    icons::{Icon, paint_turned},
    theme::Tokens,
};

pub mod cursor;

pub use lightcraft_workspace_api::detail::crop::ROTATE_BAND;

/// The gesture state the cursor depends on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hold {
    /// A held handle (0..7), or 8 for a held whole box / Lightroom pan.
    pub handle: Option<u8>,
    pub rotating: bool,
    pub new_box: bool,
}

/// How to draw the pointer: an egui cursor or the painted rotation glyph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CursorPresentation {
    Icon(CursorIcon),
    Rotate { at: Pos2, turn: f32 },
}

/// A live Guided Upright preview to draw on top of committed guides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GuidedPreview {
    None,
    /// A new guide being drawn, anchored in transformed normalized coordinates.
    Draw {
        start: Point,
        pointer: Pos2,
    },
    /// One endpoint of an existing guide being dragged.
    Endpoint {
        index: usize,
        end: u8,
        pointer: Pos2,
    },
}

/// Screen-space Guided Upright guides plus the live preview target.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GuidedScreen {
    pub guides: Vec<[Pos2; 2]>,
    pub preview: Option<[Pos2; 2]>,
    pub selected: Option<usize>,
}

pub fn pan_offset(snapshot: &CropSnapshot, projection: &dyn CropProjection) -> Vec2 {
    if !lightroom(snapshot) {
        return Vec2::ZERO;
    }
    let [nx, ny] = snapshot.pan;
    projection.screen(Point::new(0.5 + nx, 0.5 + ny)) - projection.screen(Point::new(0.5, 0.5))
}

pub fn lightroom(snapshot: &CropSnapshot) -> bool {
    snapshot.tool != CropTool::GuidedUpright && snapshot.style == lightcraft_workspace_api::crop::CropStyle::Lightroom
}

fn crop_corner_points(geometry: CropGeometry) -> [Point; 4] {
    let [x0, y0, x1, y1] = geometry.rect;
    [Point::new(x0, y0), Point::new(x1, y0), Point::new(x1, y1), Point::new(x0, y1)]
}

/// Compute the crop outline, handles and centre for this frame.
pub fn screen_geometry(snapshot: &CropSnapshot, projection: &dyn CropProjection) -> ScreenGeometry {
    let lr = lightroom(snapshot);
    let pan = pan_offset(snapshot, projection);
    let pts: Vec<Pos2> = if lr {
        crop_corner_points(snapshot.geometry).iter().map(|p| projection.screen(*p) + pan).collect()
    } else {
        projection.crop_quad(snapshot.geometry).to_vec()
    };
    let api_pts: Vec<ScreenPoint> = pts.iter().copied().map(api_screen).collect();
    let handles = <&[ScreenPoint; 4]>::try_from(api_pts.as_slice()).map(|quad| handle_positions(quad).to_vec()).unwrap_or_default();
    let centre = lightcraft_workspace_api::detail::crop::crop_overlay_centre(&api_pts);
    ScreenGeometry { lightroom: lr, points: api_pts, handles, centre }
}

pub fn points(geo: &ScreenGeometry) -> Vec<Pos2> {
    geo.points.iter().copied().map(egui_screen).collect()
}

pub fn handles(geo: &ScreenGeometry) -> Vec<Pos2> {
    geo.handles.iter().copied().map(egui_screen).collect()
}

/// Pointer → the crop's straightened frame.
pub fn crop_to_space(projection: &dyn CropProjection, q: Pos2, angle: f64, lightroom: bool, pan: Vec2) -> Point {
    if lightroom { projection.norm(q - pan) } else { projection.to_straight(projection.norm(q), angle) }
}

/// Whether the pointer lies on the displayed photo in the Lightroom style.
pub fn on_photo(projection: &dyn CropProjection, snapshot: &CropSnapshot, q: Pos2, pan: Vec2) -> bool {
    let rect = projection.rect();
    if !lightroom(snapshot) {
        return rect.contains(q);
    }
    let c = rect.center();
    let v = q - pan - c;
    let a = -display_angle(snapshot.geometry.angle, snapshot.flip_h, snapshot.flip_v).to_radians();
    let (s, co) = (a.sin(), a.cos());
    let u = pos2(c.x + v.x * co as f32 - v.y * s as f32, c.y + v.x * s as f32 + v.y * co as f32);
    rect.contains(u)
}

pub fn inside(projection: &dyn CropProjection, snapshot: &CropSnapshot, q: Pos2, pan: Vec2) -> bool {
    let s = crop_to_space(projection, q, snapshot.geometry.angle, lightroom(snapshot), pan);
    lightcraft_workspace_api::detail::crop::inside_crop(snapshot.geometry, s)
}

fn cursor_icon(handle: usize) -> CursorIcon {
    match handle_cursor(handle) {
        HandleCursor::ResizeNwSe => CursorIcon::ResizeNwSe,
        HandleCursor::ResizeNeSw => CursorIcon::ResizeNeSw,
        HandleCursor::ResizeVertical => CursorIcon::ResizeVertical,
        HandleCursor::ResizeHorizontal => CursorIcon::ResizeHorizontal,
        HandleCursor::Move => CursorIcon::Move,
    }
}

/// The pointer presentation for a crop hover or drag.
pub fn cursor_for(snapshot: &CropSnapshot, projection: &dyn CropProjection, geo: &ScreenGeometry, q: Pos2, hold: Hold) -> CursorPresentation {
    let lr = lightroom(snapshot);
    let pan = pan_offset(snapshot, projection);
    let rotating = hold.rotating;
    let held = hold.handle;
    let near =
        held.or_else(|| geo.handles.iter().position(|h| egui_screen(*h).distance(q) < 12.0).and_then(|i| u8::try_from(i).ok())).filter(|_| !rotating);
    let is_inside = inside(projection, snapshot, q, pan);
    if hold.new_box {
        return CursorPresentation::Icon(CursorIcon::Crosshair);
    }
    if let Some(handle) = near {
        return CursorPresentation::Icon(cursor_icon(usize::from(handle)));
    }
    if is_inside && !rotating {
        return CursorPresentation::Icon(CursorIcon::Move);
    }
    if lr && !rotating && on_photo(projection, snapshot, q, pan) && distance_to_quad(&geo.points, api_screen(q)) >= ROTATE_BAND {
        return CursorPresentation::Icon(CursorIcon::Crosshair);
    }
    let turn = rotate_cursor_turn(&geo.points, api_screen(q), is_inside);
    CursorPresentation::Rotate { at: q, turn }
}

fn top_painter(ui: &Ui, name: &'static str) -> Painter {
    ui.ctx().layer_painter(LayerId::new(Order::Tooltip, Id::unique(name)))
}

/// Apply the cursor presentation and paint the rotate glyph where the window cannot take a bitmap.
pub fn apply_cursor(ui: &Ui, presentation: CursorPresentation, headless: bool) {
    if measuring(ui) {
        return;
    }
    match presentation {
        CursorPresentation::Icon(icon) => ui.ctx().set_cursor_icon(icon),
        CursorPresentation::Rotate { at, turn } => {
            let r = Rect::from_center_size(at, vec2(22.0, 22.0));
            register(ui, "cropRotateCursor", r);
            if !headless && let Some(icon) = cursor::request(ui.ctx(), turn) {
                ui.ctx().set_cursor_icon(icon);
                return;
            }
            let p = top_painter(ui, "crop-rotate-cursor");
            p.circle_filled(at, 12.0, Color32::from_black_alpha(150));
            paint_turned(&p, r.shrink(2.0), Icon::RotateDrag, Color32::WHITE, turn);
            ui.ctx().set_cursor_icon(CursorIcon::None);
        }
    }
}

pub fn colored_mesh(mesh: &Mesh, color: Color32) -> egui::epaint::Mesh {
    let mut out = egui::epaint::Mesh::default();
    out.vertices.extend(mesh.vertices.iter().map(|pos| Vertex { pos: egui_screen(*pos), uv: Pos2::ZERO, color }));
    for [a, b, c] in &mesh.triangles {
        out.indices.extend([*a, *b, *c]);
    }
    out
}

/// Draw the 4×4 straighten grid inside the crop outline.
pub fn draw_straighten_grid(ui: &mut Ui, geo: &ScreenGeometry, clip: Rect) {
    let Ok(quad) = <&[ScreenPoint; 4]>::try_from(geo.points.as_slice()) else { return };
    let p = ui.painter().with_clip_rect(clip);
    let stroke = Stroke::new(1.0, Color32::from_white_alpha(200));
    for Segment { a, b } in straighten_grid(quad) {
        p.add(egui::Shape::line(vec![egui_screen(a), egui_screen(b)], stroke));
    }
    if !measuring(ui) {
        let pts = points(geo);
        if pts.len() == 4 {
            register(ui, "cropStraightenGrid", Rect::from_two_pos(pts[0], pts[2]));
        }
    }
}

/// Draw the dimming, crop outline, composition guides and eight handles.
pub fn draw_box(ui: &mut Ui, snapshot: &CropSnapshot, projection: &dyn CropProjection, geo: &ScreenGeometry, clip: Rect) {
    let p = ui.painter().with_clip_rect(clip);
    let pts = points(geo);
    if pts.len() == 4 {
        let quad = flipped_corners(&geo.points, snapshot.flip_h, snapshot.flip_v);
        let dim = Color32::from_black_alpha(150);
        let mesh = if lightroom(snapshot) {
            let c = projection.rect().center();
            let pan = pan_offset(snapshot, projection);
            let angle = display_angle(snapshot.geometry.angle, snapshot.flip_h, snapshot.flip_v).to_radians();
            let (sin, cos) = (angle.sin() as f32, angle.cos() as f32);
            let photo =
                [projection.rect().left_top(), projection.rect().right_top(), projection.rect().right_bottom(), projection.rect().left_bottom()].map(
                    |q| {
                        let d = q - c;
                        pos2(c.x + d.x * cos - d.y * sin, c.y + d.x * sin + d.y * cos) + pan
                    },
                );
            let bx = Rect::from_points(&pts);
            lightcraft_workspace_api::detail::crop::dim_outside_box(photo.map(api_screen), api_rect(bx))
        } else {
            outside_crop_mesh(api_rect(projection.rect()), &quad)
        };
        if !mesh.is_empty() {
            p.add(egui::Shape::mesh(colored_mesh(&mesh, dim)));
        }
    }
    p.add(egui::Shape::closed_line(pts.clone(), Stroke::new(1.0, Color32::WHITE)));
    if pts.len() == 4 {
        let guide = Stroke::new(0.8, Color32::from_white_alpha(150));
        let at = |(u, v): (f32, f32)| pts[0] + (pts[1] - pts[0]) * u + (pts[3] - pts[0]) * v;
        let (cw, ch) = (pts[0].distance(pts[1]), pts[0].distance(pts[3]));
        for line in guide_paths(snapshot.overlay, snapshot.overlay_orientation, cw, ch) {
            p.add(egui::Shape::line(line.into_iter().map(at).collect(), guide));
        }
    }
    for (i, h) in handles(geo).iter().enumerate() {
        register(ui, format!("cropHandle:{i}"), Rect::from_center_size(*h, vec2(14.0, 14.0)));
        let s = if i < 4 { 12.0 } else { 9.0 };
        p.rect_filled(Rect::from_center_size(*h, vec2(s, 3.0)), 0.0, Color32::WHITE);
        p.rect_filled(Rect::from_center_size(*h, vec2(3.0, s)), 0.0, Color32::WHITE);
    }
}

pub fn draw_straighten_line(ui: &Ui, clip: Rect, a: Pos2, b: Pos2) {
    let p = ui.painter().with_clip_rect(clip);
    p.line_segment([a, b], Stroke::new(3.0, Color32::from_black_alpha(140)));
    p.line_segment([a, b], Stroke::new(1.5, Color32::WHITE));
}

/// Where an angle or size readout goes beside pointer `at`, kept inside `bounds`.
pub fn readout_rect(at: Pos2, size: Vec2, bounds: Rect) -> Rect {
    egui_rect(lightcraft_workspace_api::detail::crop::readout_rect(api_screen(at), (size.x, size.y), api_rect(bounds)))
}

fn paint_readout(ui: &Ui, at: Pos2, text: &str, bounds: Rect, layer: &'static str, key: &'static str) {
    let t = Tokens::get(ui.ctx());
    let p = top_painter(ui, layer);
    let galley = p.layout_no_wrap(text.to_owned(), t.font(12.5), Color32::WHITE);
    let rect = readout_rect(at, galley.size() + vec2(12.0, 6.0), bounds);
    p.rect_filled(rect, 4.0, Color32::from_black_alpha(170));
    p.galley(rect.min + vec2(6.0, 3.0), galley, Color32::WHITE);
    register(ui, key, rect);
}

pub fn paint_angle_readout(ui: &Ui, at: Pos2, label: &str, bounds: Rect) {
    paint_readout(ui, at, label, bounds, "crop-angle-readout", "cropAngleReadout");
}

pub fn paint_size_readout(ui: &Ui, at: Pos2, label: &str, bounds: Rect) {
    paint_readout(ui, at, label, bounds, "crop-size-readout", "cropSizeReadout");
}

fn guide_on_screen(projection: &dyn CropProjection, guide: Guide) -> [Pos2; 2] {
    [projection.screen(projection.corrected_to_transformed(guide.start)), projection.screen(projection.corrected_to_transformed(guide.end))]
}

fn draw_guide_line(p: &Painter, a: Pos2, b: Pos2, selected: bool) {
    let col = Color32::from_rgb(255, 196, 40);
    let (edge, core, at) = if selected { (3.5, 2.5, 5.0) } else { (3.0, 1.5, 4.0) };
    p.line_segment([a, b], Stroke::new(edge, Color32::from_black_alpha(120)));
    p.line_segment([a, b], Stroke::new(core, if selected { Color32::WHITE } else { col }));
    for q in [a, b] {
        p.circle_filled(q, at, if selected { Color32::WHITE } else { col });
        p.circle_stroke(q, at, Stroke::new(1.0, Color32::BLACK));
    }
}

pub fn guides_screen(snapshot: &CropSnapshot, projection: &dyn CropProjection) -> Vec<[Pos2; 2]> {
    snapshot.guides.iter().copied().map(|g| guide_on_screen(projection, g)).collect()
}

/// Draw committed Guided Upright guides and the live preview.
pub fn draw_guided(
    ui: &mut Ui,
    snapshot: &CropSnapshot,
    projection: &dyn CropProjection,
    clip: Rect,
    selected: Option<usize>,
    preview: GuidedPreview,
) -> GuidedScreen {
    let p = ui.painter_at(clip);
    let guides = guides_screen(snapshot, projection);
    for (i, [a, b]) in guides.iter().copied().enumerate() {
        register(ui, format!("uprightGuide:{i}"), Rect::from_two_pos(a, b));
        draw_guide_line(&p, a, b, selected == Some(i));
    }
    if !measuring(ui) {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
    let live = guided_preview_line(snapshot, projection, preview);
    if let Some([a, b]) = live {
        draw_guide_line(&p, a, b, !matches!(preview, GuidedPreview::Draw { .. }));
    }
    GuidedScreen { guides, preview: live, selected }
}

fn guided_preview_line(snapshot: &CropSnapshot, projection: &dyn CropProjection, preview: GuidedPreview) -> Option<[Pos2; 2]> {
    match preview {
        GuidedPreview::None => None,
        GuidedPreview::Draw { start, pointer } => Some([projection.screen(start), pointer]),
        GuidedPreview::Endpoint { index, end, pointer } => snapshot.guides.get(index).map(|guide| {
            let fixed = if end == 0 { guide.end } else { guide.start };
            [projection.screen(projection.corrected_to_transformed(fixed)), pointer]
        }),
    }
}

/// Draw only the live Guided Upright line, after interaction has updated the preview target.
pub fn draw_guided_preview(ui: &Ui, snapshot: &CropSnapshot, projection: &dyn CropProjection, clip: Rect, preview: GuidedPreview) {
    let Some([a, b]) = guided_preview_line(snapshot, projection, preview) else { return };
    let p = ui.painter_at(clip);
    draw_guide_line(&p, a, b, !matches!(preview, GuidedPreview::Draw { .. }));
}

pub fn guide_hit(guides: &[[Pos2; 2]], q: Pos2) -> Option<GuideHit> {
    let api: Vec<[ScreenPoint; 2]> = guides.iter().map(|[a, b]| [api_screen(*a), api_screen(*b)]).collect();
    hit_guides(&api, api_screen(q))
}

/// Draw a texture turned by `angle` about its centre.
pub fn draw_rotated_image(p: &Painter, tex: TextureId, r: Rect, angle: f64) {
    let c = r.center();
    let (sin, cos) = (angle.to_radians().sin() as f32, angle.to_radians().cos() as f32);
    let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()];
    let uvs = [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)];
    let mut mesh = egui::Mesh::with_texture(tex);
    for (q, uv) in corners.into_iter().zip(uvs) {
        let d = q - c;
        mesh.vertices.push(Vertex { pos: pos2(c.x + d.x * cos - d.y * sin, c.y + d.x * sin + d.y * cos), uv, color: Color32::WHITE });
    }
    mesh.indices.extend([0, 1, 2, 0, 2, 3]);
    p.add(egui::Shape::mesh(mesh));
}

/// A normalized crop quad in screen points, for drawing helpers and tests.
pub fn crop_screen_quad(snapshot: &CropSnapshot, projection: &dyn CropProjection) -> [Pos2; 4] {
    projection.crop_quad(snapshot.geometry)
}

pub fn angle_display(snapshot: &CropSnapshot) -> f64 {
    display_angle(snapshot.geometry.angle, snapshot.flip_h, snapshot.flip_v)
}
