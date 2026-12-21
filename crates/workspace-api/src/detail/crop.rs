//! Pure crop, straighten and Guided Upright geometry, snapshots and typed intents.

use super::{InteractionOwner, Point, ScreenPoint};
use crate::{
    PhotoRef,
    crop::{CropGeometry, CropOverlay, CropStyle},
    geometry::Rect,
};

/// The active crop-canvas mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CropTool {
    #[default]
    Crop,
    Straighten,
    GuidedUpright,
}

impl CropTool {
    pub fn from_name(name: &str) -> Self {
        match name {
            "straighten" => Self::Straighten,
            "guidedUpright" => Self::GuidedUpright,
            _ => Self::Crop,
        }
    }
}

/// A Guided Upright line in lens-corrected (pre-perspective) normalized coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Guide {
    pub start: Point,
    pub end: Point,
}

impl Guide {
    pub const fn new(start: Point, end: Point) -> Self {
        Self { start, end }
    }

    pub fn finite(self) -> bool {
        self.start.finite() && self.end.finite()
    }
}

/// Read-only crop / Guided Upright snapshot for one photo.
#[derive(Clone, Debug, PartialEq)]
pub struct CropSnapshot {
    pub photo: PhotoRef,
    pub library_generation: u64,
    pub revision: u64,
    pub tool: CropTool,
    pub style: CropStyle,
    /// The geometry currently drawn: the remembered-ratio preview on an untouched photo, else the
    /// stored crop.
    pub geometry: CropGeometry,
    pub stored_geometry: CropGeometry,
    pub flip_h: bool,
    pub flip_v: bool,
    pub overlay: CropOverlay,
    pub overlay_orientation: u8,
    /// Normalized Lightroom-style pan of the photo under the fixed frame.
    pub pan: [f64; 2],
    pub guides: Vec<Guide>,
    pub selected_guide: Option<usize>,
    pub size: Option<String>,
    pub angle_label: String,
}

/// UI-owned crop presentation inputs, kept with the photo they describe.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CropState {
    pub tool: CropTool,
    pub style: CropStyle,
    pub overlay: CropOverlay,
    pub overlay_orientation: u8,
    pub pan: [f64; 2],
    pub selected_guide: Option<usize>,
    pub preview: Option<CropGeometry>,
    pub size: Option<String>,
}

impl CropState {
    pub fn lightroom(&self) -> bool {
        self.tool != CropTool::GuidedUpright && self.style == CropStyle::Lightroom
    }
}

/// A crop gesture expressed as an intent the runtime validates and maps to registered commands.
#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    Begin { photo: PhotoRef, label: &'static str },
    Drag { photo: PhotoRef, owner: InteractionOwner, handle: u8, from: Point, to: Point, start: CropGeometry, keep_ratio: bool },
    NewBox { photo: PhotoRef, owner: InteractionOwner, from: Point, to: Point, keep_ratio: bool },
    Straighten { photo: PhotoRef, owner: InteractionOwner, angle: f64, from: CropGeometry },
    StraightenLine { photo: PhotoRef, angle: f64 },
    AutoStraighten { photo: PhotoRef },
    Confirm { photo: PhotoRef },
    End { photo: PhotoRef, owner: InteractionOwner },
    Cancel { photo: PhotoRef, owner: InteractionOwner },
    SelectGuide { photo: PhotoRef, index: Option<usize> },
    SetGuides { photo: PhotoRef, guides: Vec<Guide>, add: bool },
    MoveGuide { photo: PhotoRef, index: usize, end: u8, guide: Guide },
    DeleteGuide { photo: PhotoRef, index: usize },
    CycleRotationPointer { photo: PhotoRef },
}

impl Intent {
    pub fn photo(&self) -> PhotoRef {
        match self {
            Self::Begin { photo, .. }
            | Self::Drag { photo, .. }
            | Self::NewBox { photo, .. }
            | Self::Straighten { photo, .. }
            | Self::StraightenLine { photo, .. }
            | Self::AutoStraighten { photo }
            | Self::Confirm { photo }
            | Self::End { photo, .. }
            | Self::Cancel { photo, .. }
            | Self::SelectGuide { photo, .. }
            | Self::SetGuides { photo, .. }
            | Self::MoveGuide { photo, .. }
            | Self::DeleteGuide { photo, .. }
            | Self::CycleRotationPointer { photo } => *photo,
        }
    }
}

/// A rounded point/triangle mesh in screen coordinates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<ScreenPoint>,
    pub triangles: Vec<[u32; 3]>,
}

impl Mesh {
    pub fn is_empty(&self) -> bool {
        self.triangles.is_empty()
    }
}

/// One segment of the 4×4 straighten grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub a: ScreenPoint,
    pub b: ScreenPoint,
}

/// Whether a pointer hit a crop handle, the box, the straighten strip, or a new-box area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Handle(u8),
    Inside,
    RotateBand,
    NewBox,
    Rotate,
}

/// What a press near Guided Upright geometry means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuideHit {
    Endpoint { index: usize, end: u8 },
    Line { index: usize },
}

/// The rotation pointer requested for the cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandleCursor {
    ResizeNwSe,
    ResizeNeSw,
    ResizeVertical,
    ResizeHorizontal,
    Move,
}

/// Screen-space crop geometry for one painted frame.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenGeometry {
    pub lightroom: bool,
    pub points: Vec<ScreenPoint>,
    pub handles: Vec<ScreenPoint>,
    pub centre: ScreenPoint,
}

impl ScreenGeometry {
    pub fn quad(&self) -> Option<&[ScreenPoint; 4]> {
        self.points.as_slice().try_into().ok()
    }
}

/// Crop handle names, in `crop.drag`'s numbering: corners 0..3, edges 4..7, whole box 8.
pub const HANDLE_NAMES: [&str; 9] = [
    "Crop top-left corner",
    "Crop top-right corner",
    "Crop bottom-right corner",
    "Crop bottom-left corner",
    "Crop top edge",
    "Crop right edge",
    "Crop bottom edge",
    "Crop left edge",
    "Crop box",
];

/// The straighten strip's width outside the crop outline.
pub const ROTATE_BAND: f32 = 40.0;

/// A single reflection reverses the clockwise direction between photo and screen.
pub fn display_angle(angle: f64, flip_h: bool, flip_v: bool) -> f64 {
    if flip_h ^ flip_v { -angle } else { angle }
}

/// The signed shortest arc (radians, in (-pi, pi]) between two directions.
pub fn shortest_arc(d: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let r = d.rem_euclid(tau);
    if r > std::f32::consts::PI { r - tau } else { r }
}

/// The crop angle a level line drawn at `deg` asks for, folded on the unturned photo.
pub fn straighten_angle(base: f64, deg: f64, flip_h: bool, flip_v: bool) -> f64 {
    let mut photo_deg = deg - display_angle(base, flip_h, flip_v);
    if !photo_deg.is_finite() {
        return 0.0;
    }
    if photo_deg.abs() > 1e6 {
        photo_deg = photo_deg.rem_euclid(90.0);
    }
    while photo_deg > 45.0 {
        photo_deg -= 90.0;
    }
    while photo_deg < -45.0 {
        photo_deg += 90.0;
    }
    -display_angle(photo_deg, flip_h, flip_v)
}

/// Normalized oriented coordinates → the straightened frame the crop rect lives in.
pub fn to_straight(n: Point, angle: f64, width: f64, height: f64) -> Point {
    let (w, h) = (width.max(1e-9), height.max(1e-9));
    let (px, py) = (n.x * w - w / 2.0, n.y * h - h / 2.0);
    let (sin, cos) = angle.to_radians().sin_cos();
    Point::new((px * cos - py * sin + w / 2.0) / w, (px * sin + py * cos + h / 2.0) / h)
}

pub fn screen_point(p: ScreenPoint, offset: (f32, f32)) -> ScreenPoint {
    ScreenPoint::new(p.x + offset.0, p.y + offset.1)
}

pub fn point_segment_distance(q: ScreenPoint, a: ScreenPoint, b: ScreenPoint) -> f32 {
    let (abx, aby) = (b.x - a.x, b.y - a.y);
    let len = abx * abx + aby * aby;
    let t = if len > 0.0 { (((q.x - a.x) * abx + (q.y - a.y) * aby) / len).clamp(0.0, 1.0) } else { 0.0 };
    let p = ScreenPoint::new(a.x + abx * t, a.y + aby * t);
    (q.x - p.x).hypot(q.y - p.y)
}

pub fn distance_to_quad(quad: &[ScreenPoint], q: ScreenPoint) -> f32 {
    if quad.len() < 4 {
        return f32::INFINITY;
    }
    (0..4).map(|i| point_segment_distance(q, quad[i], quad[(i + 1) % 4])).fold(f32::INFINITY, f32::min)
}

pub fn inside_crop(geometry: CropGeometry, q: Point) -> bool {
    let r = geometry.rect;
    let x = q.x.clamp(-1.0, 2.0);
    x >= r[0] && x < r[2] && q.y >= r[1] && q.y < r[3]
}

pub fn crop_overlay_centre(points: &[ScreenPoint]) -> ScreenPoint {
    let n = points.len().max(1) as f32;
    ScreenPoint::new(points.iter().map(|p| p.x).sum::<f32>() / n, points.iter().map(|p| p.y).sum::<f32>() / n)
}

/// Where an angle or size readout goes beside pointer `at`, kept inside `bounds`.
pub fn readout_rect(at: ScreenPoint, size: (f32, f32), bounds: Rect) -> Rect {
    let (w, h) = size;
    let finite_rect = bounds.min_x.is_finite()
        && bounds.min_y.is_finite()
        && bounds.max_x.is_finite()
        && bounds.max_y.is_finite()
        && bounds.width() > 0.0
        && bounds.height() > 0.0;
    if !at.finite() || !finite_rect {
        let x = if at.x.is_finite() { at.x } else { bounds.min_x.max(0.0) };
        let y = if at.y.is_finite() { at.y } else { bounds.min_y.max(0.0) };
        let (x, y) = (if x.is_finite() { x } else { 0.0 }, if y.is_finite() { y } else { 0.0 });
        return Rect::from_min_size(x + 18.0, y + 14.0, w, h);
    }
    let x = if at.x + 18.0 + w > bounds.right() { at.x - 18.0 - w } else { at.x + 18.0 };
    let y = if at.y + 14.0 + h > bounds.bottom() { at.y - 14.0 - h } else { at.y + 14.0 };
    let x = x.clamp(bounds.left(), (bounds.right() - w).max(bounds.left()));
    let y = y.clamp(bounds.top(), (bounds.bottom() - h).max(bounds.top()));
    Rect::from_min_size(x, y, w, h)
}

/// How far to turn the rotation pointer so its arc bulges away from the crop outline.
pub fn rotate_cursor_turn(points: &[ScreenPoint], q: ScreenPoint, inside: bool) -> f32 {
    let nearest = (0..points.len())
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % points.len()]);
            let (abx, aby) = (b.x - a.x, b.y - a.y);
            let len = abx * abx + aby * aby;
            let t = if len > 0.0 { (((q.x - a.x) * abx + (q.y - a.y) * aby) / len).clamp(0.0, 1.0) } else { 0.0 };
            let p = ScreenPoint::new(a.x + abx * t, a.y + aby * t);
            (p, (q.x - p.x).powi(2) + (q.y - p.y).powi(2))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(p, _)| p);
    let Some(nearest) = nearest else { return 0.0 };
    let (ax, ay) = if inside { (nearest.x - q.x, nearest.y - q.y) } else { (q.x - nearest.x, q.y - nearest.y) };
    if ax.hypot(ay) < 0.5 {
        return 0.0;
    }
    ay.atan2(ax) + std::f32::consts::FRAC_PI_2
}

pub fn handle_cursor(handle: usize) -> HandleCursor {
    match handle {
        0 | 2 => HandleCursor::ResizeNwSe,
        1 | 3 => HandleCursor::ResizeNeSw,
        4 | 6 => HandleCursor::ResizeVertical,
        5 | 7 => HandleCursor::ResizeHorizontal,
        _ => HandleCursor::Move,
    }
}

pub fn handle_positions(quad: &[ScreenPoint; 4]) -> [ScreenPoint; 8] {
    let lerp = |a: ScreenPoint, b: ScreenPoint| ScreenPoint::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
    [quad[0], quad[1], quad[2], quad[3], lerp(quad[0], quad[1]), lerp(quad[1], quad[2]), lerp(quad[2], quad[3]), lerp(quad[3], quad[0])]
}

pub fn hit_handle(handles: &[ScreenPoint], q: ScreenPoint, radius: f32) -> Option<u8> {
    handles.iter().position(|h| (h.x - q.x).hypot(h.y - q.y) < radius).and_then(|i| u8::try_from(i).ok())
}

pub fn crop_hit(quad: &[ScreenPoint; 4], handles: &[ScreenPoint], q: ScreenPoint, inside: bool, lightroom: bool, on_photo: bool) -> Hit {
    if let Some(handle) = hit_handle(handles, q, 12.0) {
        return Hit::Handle(handle);
    }
    if inside {
        return Hit::Inside;
    }
    if lightroom && distance_to_quad(quad, q) < ROTATE_BAND {
        return Hit::RotateBand;
    }
    if lightroom && on_photo {
        return Hit::NewBox;
    }
    Hit::Rotate
}

/// The 4×4 straighten grid inside `quad`: three lines each way at quarter steps.
pub fn straighten_grid(quad: &[ScreenPoint; 4]) -> [Segment; 6] {
    let at = |u: f32, v: f32| {
        ScreenPoint::new(
            quad[0].x + (quad[1].x - quad[0].x) * u + (quad[3].x - quad[0].x) * v,
            quad[0].y + (quad[1].y - quad[0].y) * u + (quad[3].y - quad[0].y) * v,
        )
    };
    let mut out = [Segment { a: ScreenPoint::ZERO, b: ScreenPoint::ZERO }; 6];
    for (i, t) in [0.25, 0.5, 0.75].into_iter().enumerate() {
        out[i] = Segment { a: at(t, 0.0), b: at(t, 1.0) };
        out[i + 3] = Segment { a: at(0.0, t), b: at(1.0, t) };
    }
    out
}

/// Follow a crop geometry's four corners into the straightened frame.
pub fn crop_corners(geometry: CropGeometry) -> [Point; 4] {
    let [x0, y0, x1, y1] = geometry.rect;
    [Point::new(x0, y0), Point::new(x1, y0), Point::new(x1, y1), Point::new(x0, y1)]
}

/// A crop box's corners in the order they appear on screen when the photo is flipped.
pub fn flipped_corners(pts: &[ScreenPoint], flip_h: bool, flip_v: bool) -> [ScreenPoint; 4] {
    let at = |i: usize| pts.get(i).copied().unwrap_or(ScreenPoint::ZERO);
    let order = match (flip_h, flip_v) {
        (false, false) => [0, 1, 2, 3],
        (true, false) => [1, 0, 3, 2],
        (false, true) => [3, 2, 1, 0],
        (true, true) => [2, 3, 0, 1],
    };
    order.map(at)
}

fn rect_corners(r: Rect) -> [ScreenPoint; 4] {
    [ScreenPoint::new(r.min_x, r.min_y), ScreenPoint::new(r.max_x, r.min_y), ScreenPoint::new(r.max_x, r.max_y), ScreenPoint::new(r.min_x, r.max_y)]
}

fn finite_rect(r: Rect) -> bool {
    r.min_x.is_finite() && r.min_y.is_finite() && r.max_x.is_finite() && r.max_y.is_finite() && r.min_x <= r.max_x && r.min_y <= r.max_y
}

fn push_fan(mesh: &mut Mesh, poly: &[ScreenPoint]) {
    if poly.len() < 3 {
        return;
    }
    let base = mesh.vertices.len() as u32;
    mesh.vertices.extend_from_slice(poly);
    for k in 1..(poly.len() as u32).saturating_sub(1) {
        mesh.triangles.push([base, base + k, base + k + 1]);
    }
}

/// The Lightroom-style dimming: the turned photo minus the axis-aligned box, without overlap.
pub fn dim_outside_box(photo: [ScreenPoint; 4], bx: Rect) -> Mesh {
    let mut mesh = Mesh::default();
    if !photo.iter().all(|q| q.finite()) || !finite_rect(bx) {
        return mesh;
    }
    let clip = |poly: &[ScreenPoint], x: bool, at: f32, above: bool| -> Vec<ScreenPoint> {
        let keep = |q: ScreenPoint| {
            let v = if x { q.x } else { q.y };
            if above { v - at } else { at - v }
        };
        let mut out = Vec::with_capacity(poly.len() + 2);
        for (k, &a) in poly.iter().enumerate() {
            let Some(&b) = poly.get((k + 1) % poly.len().max(1)) else { continue };
            let (da, db) = (keep(a), keep(b));
            if da >= 0.0 {
                out.push(a);
            }
            if (da < 0.0) != (db < 0.0) && (da - db).abs() > f32::EPSILON {
                let t = da / (da - db);
                out.push(ScreenPoint::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t));
            }
        }
        out
    };
    let inf = f32::INFINITY;
    let regions = [
        ((-inf, bx.min_x), (-inf, inf)),
        ((bx.max_x, inf), (-inf, inf)),
        ((bx.min_x, bx.max_x), (-inf, bx.min_y)),
        ((bx.min_x, bx.max_x), (bx.max_y, inf)),
    ];
    for ((x0, x1), (y0, y1)) in regions {
        let mut poly = photo.to_vec();
        for (x, at, above) in [(true, x0, true), (true, x1, false), (false, y0, true), (false, y1, false)] {
            if poly.len() < 3 {
                break;
            }
            if at.is_finite() {
                poly = clip(&poly, x, at, above);
            }
        }
        push_fan(&mut mesh, &poly);
    }
    mesh
}

/// The Photoshop-style dimming: the photo rectangle minus the rotated crop quad.
pub fn outside_crop_mesh(img: Rect, quad: &[ScreenPoint; 4]) -> Mesh {
    let mut mesh = Mesh::default();
    if !quad.iter().all(|q| q.finite()) || !finite_rect(img) {
        return mesh;
    }
    let centre = crop_overlay_centre(quad);
    let side = |i: usize, q: ScreenPoint| -> Option<f32> {
        let (a, b) = (quad[i % 4], quad[(i + 1) % 4]);
        let (nx, ny) = (a.y - b.y, b.x - a.x);
        let orient = nx * (centre.x - a.x) + ny * (centre.y - a.y);
        (orient.abs() > 1e-6 * nx.hypot(ny).max(1.0)).then(|| (nx * (q.x - a.x) + ny * (q.y - a.y)) * orient.signum())
    };
    let clip = |poly: &[ScreenPoint], keep: &dyn Fn(ScreenPoint) -> Option<f32>| -> Option<Vec<ScreenPoint>> {
        let mut out = Vec::with_capacity(poly.len() + 2);
        for (k, &a) in poly.iter().enumerate() {
            let b = *poly.get((k + 1) % poly.len())?;
            let (da, db) = (keep(a)?, keep(b)?);
            if da >= 0.0 {
                out.push(a);
            }
            if (da < 0.0) != (db < 0.0) && (da - db).abs() > f32::EPSILON {
                let t = da / (da - db);
                out.push(ScreenPoint::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t));
            }
        }
        Some(out)
    };
    let photo = rect_corners(img);
    for i in 0..4 {
        let outside = |q: ScreenPoint| side(i, q).map(|d| -d);
        let inside_next = |q: ScreenPoint| side(i + 1, q);
        let Some(strip) = clip(&photo, &outside).and_then(|poly| clip(&poly, &inside_next)) else { return Mesh::default() };
        push_fan(&mut mesh, &strip);
    }
    mesh
}

/// Composition-guide polylines in `(u, v)` crop-relative coordinates.
pub fn guide_paths(kind: CropOverlay, orient: u8, w: f32, h: f32) -> Vec<Vec<(f32, f32)>> {
    let (w, h) = (w.max(1e-3), h.max(1e-3));
    let lines = |fracs: &[f32]| fracs.iter().flat_map(|&f| [vec![(f, 0.0), (f, 1.0)], vec![(0.0, f), (1.0, f)]]).collect();
    let out: Vec<Vec<(f32, f32)>> = match kind {
        CropOverlay::None => vec![],
        CropOverlay::Thirds => lines(&[1.0 / 3.0, 2.0 / 3.0]),
        CropOverlay::Grid => lines(&(1..8).map(|i| i as f32 / 8.0).collect::<Vec<_>>()),
        CropOverlay::Golden => lines(&[0.382, 0.618]),
        CropOverlay::Diagonal => {
            let (du, dv) = (w.min(h) / w, w.min(h) / h);
            vec![
                vec![(0.0, 0.0), (du, dv)],
                vec![(1.0, 0.0), (1.0 - du, dv)],
                vec![(0.0, 1.0), (du, 1.0 - dv)],
                vec![(1.0, 1.0), (1.0 - du, 1.0 - dv)],
            ]
        }
        CropOverlay::Triangle => {
            let foot = |px: f32, py: f32| {
                let n = (w * w + h * h).sqrt();
                let (dx, dy) = (w / n, h / n);
                let t = px * dx + py * dy;
                (t * dx / w, t * dy / h)
            };
            vec![vec![(0.0, 0.0), (1.0, 1.0)], vec![(1.0, 0.0), foot(w, 0.0)], vec![(0.0, 1.0), foot(0.0, h)]]
        }
        CropOverlay::Spiral => golden_spiral(w, h),
    };
    let (fu, fv) = (orient & 1 == 1, orient & 2 == 2);
    let flip = |(u, v): (f32, f32)| (if fu { 1.0 - u } else { u }, if fv { 1.0 - v } else { v });
    match kind {
        CropOverlay::Triangle | CropOverlay::Spiral => out.into_iter().map(|l| l.into_iter().map(flip).collect()).collect(),
        _ => out,
    }
}

fn golden_spiral(w: f32, h: f32) -> Vec<Vec<(f32, f32)>> {
    const PHI: f32 = std::f32::consts::GOLDEN_RATIO;
    let portrait = h > w;
    let (rw, rh) = (PHI, 1.0);
    let (mut x, mut y, mut cw, mut ch) = (0.0f32, 0.0f32, rw, rh);
    let mut curve = Vec::new();
    let mut squares = Vec::new();
    for k in 0..10 {
        let s = cw.min(ch);
        if s < rw.min(rh) * 0.01 {
            break;
        }
        let (sx, sy, cx, cy, a0) = match k % 4 {
            0 => (x, y, x + s, y + s, 180.0f32),
            1 => (x, y, x, y + s, 270.0),
            2 => (x + cw - s, y, x + cw - s, y, 0.0),
            _ => (x, y + ch - s, x + s, y + ch - s, 90.0),
        };
        for i in 0..=12 {
            let a = (a0 + 90.0 * i as f32 / 12.0).to_radians();
            curve.push((cx + s * a.cos(), cy + s * a.sin()));
        }
        squares.push(vec![(sx, sy), (sx + s, sy), (sx + s, sy + s), (sx, sy + s), (sx, sy)]);
        match k % 4 {
            0 => {
                x += s;
                cw -= s;
            }
            1 => {
                y += s;
                ch -= s;
            }
            2 => cw -= s,
            _ => ch -= s,
        }
    }
    let norm = |(px, py): (f32, f32)| if portrait { (py / rh, px / rw) } else { (px / rw, py / rh) };
    squares.push(curve);
    squares.into_iter().map(|l| l.into_iter().map(norm).collect()).collect()
}

/// Hit-test Guided Upright endpoints first, then lines.
pub fn hit_guides(guides: &[[ScreenPoint; 2]], q: ScreenPoint) -> Option<GuideHit> {
    let endpoint = guides.iter().enumerate().find_map(|(index, [a, b])| {
        if (a.x - q.x).hypot(a.y - q.y) <= 7.0 {
            Some(GuideHit::Endpoint { index, end: 0 })
        } else if (b.x - q.x).hypot(b.y - q.y) <= 7.0 {
            Some(GuideHit::Endpoint { index, end: 1 })
        } else {
            None
        }
    });
    if endpoint.is_some() {
        return endpoint;
    }
    guides.iter().enumerate().find_map(|(index, [a, b])| (point_segment_distance(q, *a, *b) <= 6.0).then_some(GuideHit::Line { index }))
}

/// Screen-space centre of a normalized rectangle after a projection.
pub fn offset_for_pan(centre: ScreenPoint, panned: ScreenPoint) -> (f32, f32) {
    (panned.x - centre.x, panned.y - centre.y)
}
