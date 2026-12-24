//! Regions, Masking shapes, pins, gradient geometry and typed canvas intents.
//!
//! All values are standalone snapshot or geometry types. Session resolution, engine command
//! adaptation and egui painting stay in their own layers.

use super::{Bounds, InteractionOwner, Point, ScreenPoint};
use crate::{PhotoRef, geometry::Rect, tool_overlay};

/// Side of a region resize handle's square as drawn.
pub const HANDLE_SQUARE: f32 = 7.0;
/// Eight resize handles of a region box as fractions of its width and height.
pub const REGION_HANDLES: [(f32, f32); 8] = [(0.0, 0.0), (0.5, 0.0), (1.0, 0.0), (1.0, 0.5), (1.0, 1.0), (0.5, 1.0), (0.0, 1.0), (0.0, 0.5)];
/// A gradient being drawn uses the drag origin offset as its pseudo-handle.
pub const PLACE_GRADIENT: u8 = 6;

fn translated(rect: Rect, dx: f32, dy: f32) -> Rect {
    Rect::new(rect.min_x + dx, rect.min_y + dy, rect.max_x + dx, rect.max_y + dy)
}

/// A region's semantic kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RegionKind {
    #[default]
    Face,
    Pet,
    Focus,
    Other,
}

/// One face, pet or other region in the photo's upright normalized frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub rect: Bounds,
    pub kind: RegionKind,
    pub name: Option<String>,
    pub description: Option<String>,
}

/// The normalized orientation applied on top of the upright photo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Orientation {
    #[default]
    Normal,
    FlipH,
    Rotate180,
    FlipV,
    Rotate90,
    Transpose,
    Transverse,
    Rotate270,
}

impl Orientation {
    pub fn inverse(self) -> Self {
        match self {
            Self::Rotate90 => Self::Rotate270,
            Self::Rotate270 => Self::Rotate90,
            other => other,
        }
    }

    fn parts(self) -> (bool, u8) {
        match self {
            Self::Normal => (false, 0),
            Self::Rotate90 => (false, 1),
            Self::Rotate180 => (false, 2),
            Self::Rotate270 => (false, 3),
            Self::FlipH => (true, 0),
            Self::Transverse => (true, 1),
            Self::FlipV => (true, 2),
            Self::Transpose => (true, 3),
        }
    }

    /// Map a normalized point from the upright photo into the user-oriented frame.
    pub fn map_point(self, p: Point) -> Point {
        let (flip, turns) = self.parts();
        let (mut x, mut y) = if flip { (1.0 - p.x, p.y) } else { (p.x, p.y) };
        for _ in 0..turns {
            (x, y) = (1.0 - y, x);
        }
        Point::new(x, y)
    }

    /// Map a normalized rectangle from the upright photo into the user-oriented frame.
    pub fn map_bounds(self, bounds: Bounds) -> Bounds {
        let a = self.map_point(Point::new(bounds.x0, bounds.y0));
        let b = self.map_point(Point::new(bounds.x1, bounds.y1));
        Bounds::new(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y))
    }
}

/// Read-only face/pet region snapshot for one photo.
#[derive(Clone, Debug, PartialEq)]
pub struct RegionSnapshot {
    pub photo: PhotoRef,
    pub library_generation: u64,
    pub revision: u64,
    pub orientation: Orientation,
    pub regions: Vec<Region>,
    /// The camera focus point, when the catalog has one, in the upright photo frame.
    pub focus_box: Option<Bounds>,
    /// Whether dragging a box body is allowed while the current tool is open.
    pub movable: bool,
}

/// What the user did to a region box this frame.
#[derive(Clone, Debug, PartialEq)]
pub enum RegionEdit {
    Remove(usize),
    /// The region's new box in the upright normalized frame.
    Resize(usize, Bounds),
    Name(usize, String),
    SetUp,
}

/// Typed region edit intent for the runtime.
#[derive(Clone, Debug, PartialEq)]
pub enum RegionIntent {
    Remove { photo: PhotoRef, index: usize },
    Resize { photo: PhotoRef, index: usize, rect: Bounds },
    Name { photo: PhotoRef, index: usize, name: String },
    SetUp { photo: PhotoRef },
}

impl RegionIntent {
    pub fn photo(&self) -> PhotoRef {
        match self {
            Self::Remove { photo, .. } | Self::Resize { photo, .. } | Self::Name { photo, .. } | Self::SetUp { photo } => *photo,
        }
    }
}

/// The eight resize handle centres of a region box on screen.
pub fn region_handle_centers(rect: Rect) -> [ScreenPoint; 8] {
    REGION_HANDLES.map(|(fx, fy)| ScreenPoint::new(rect.left() + fx * rect.width(), rect.top() + fy * rect.height()))
}

/// The eight wider handle hit rectangles of a region box.
pub fn region_handle_rects(rect: Rect) -> [Rect; 8] {
    region_handle_centers(rect).map(|c| Rect::from_center_size(c.x, c.y, 14.0, 14.0))
}

/// Resize a region box by dragging `handle` to `pointer`, never closer than `min_size` to the
/// opposite edge.
pub fn resize_region(rect: Rect, handle: usize, pointer: ScreenPoint, min_size: f32) -> Rect {
    let Some(&(fx, fy)) = REGION_HANDLES.get(handle) else { return rect };
    let mut out = rect;
    if fx == 0.0 {
        out.min_x = pointer.x.min(out.max_x - min_size);
    } else if fx == 1.0 {
        out.max_x = pointer.x.max(out.min_x + min_size);
    }
    if fy == 0.0 {
        out.min_y = pointer.y.min(out.max_y - min_size);
    } else if fy == 1.0 {
        out.max_y = pointer.y.max(out.min_y + min_size);
    }
    out
}

/// Move a region box by a normalized drag delta, keeping its size inside the photo.
pub fn move_region(shown: Bounds, start: Point, now: Point) -> Bounds {
    let (w, h) = (shown.width(), shown.height());
    let x0 = (shown.x0 + now.x - start.x).clamp(0.0, (1.0 - w).max(0.0));
    let y0 = (shown.y0 + now.y - start.y).clamp(0.0, (1.0 - h).max(0.0));
    Bounds::new(x0, y0, x0 + w, y0 + h)
}

/// Where a region box's remove button goes: in its top-right corner when the box has room,
/// else clear beside the box, or inside it when neither side has room, always inside `clip` and
/// clear of the handles.
pub fn remove_button(rect: Rect, clip: Rect) -> Rect {
    let size = (16.0, 16.0);
    let mut c = if rect.width() >= 66.0 && rect.height() >= 66.0 {
        (rect.right() - 17.0, rect.top() + 17.0)
    } else if rect.right() + 24.0 <= clip.right() {
        (rect.right() + 16.0, rect.top() + 8.0)
    } else if rect.left() - 24.0 >= clip.left() {
        (rect.left() - 16.0, rect.top() + 8.0)
    } else {
        (rect.right() - 17.0, rect.top() + 8.0)
    };
    let inset = (size.0 / 2.0 + 2.0, size.1 / 2.0 + 2.0);
    let lo = (clip.min_x + inset.0, clip.min_y + inset.1);
    let hi = ((clip.max_x - inset.0).max(lo.0), (clip.max_y - inset.1).max(lo.1));
    c = (c.0.clamp(lo.0, hi.0), c.1.clamp(lo.1, hi.1));
    let handles = region_handle_rects(rect);
    let at = |c: (f32, f32)| Rect::from_center_size(c.0, c.1, size.0, size.1);
    let clear = |c: (f32, f32)| !handles.iter().any(|h| h.intersects(at(c)));
    if clear(c) {
        return at(c);
    }
    let fits = |q: (f32, f32)| q.0 >= lo.0 && q.0 <= hi.0 && q.1 >= lo.1 && q.1 <= hi.1;
    let stepped = handles.iter().filter(|h| h.intersects(at(c))).find_map(|h| {
        [(h.left() - inset.0, c.1), (h.right() + inset.0, c.1), (c.0, h.top() - inset.1), (c.0, h.bottom() + inset.1)]
            .into_iter()
            .find(|&q| fits(q) && clear(q))
    });
    at(stepped.unwrap_or(c))
}

/// Where a box's label of `size` goes, avoiding `placed` and the pane edges.
pub fn place_label(rect: Rect, size: (f32, f32), clip: Rect, placed: &[Rect], caret: f32) -> (Rect, Option<(f32, f32)>) {
    let left = (rect.center_x() - size.0 / 2.0).clamp(clip.left(), (clip.right() - size.0).max(clip.left()));
    let above = Rect::from_min_size(left, rect.top() - caret - size.1, size.0, size.1);
    let below = Rect::from_min_size(left, rect.bottom() + caret, size.0, size.1);
    if !rect.intersects(clip) {
        return (above, Some((rect.top() - 1.0, rect.top() - caret - 1.0)));
    }
    let free = |l: &Rect| !placed.iter().any(|o| o.intersects(*l));
    let fits_above = above.top() >= clip.top();
    if fits_above && free(&above) {
        return (above, Some((rect.top() - 1.0, rect.top() - caret - 1.0)));
    }
    if free(&below) && below.bottom() <= clip.bottom() {
        return (below, Some((rect.bottom() + 1.0, rect.bottom() + caret + 1.0)));
    }
    let into_view = |l: Rect| translated(l, 0.0, l.top().clamp(clip.top(), (clip.bottom() - size.1).max(clip.top())) - l.top());
    let start = into_view(if fits_above { above } else { below });
    let shift = |down: bool| {
        let mut label = start;
        for _ in 0..placed.len() {
            let hit = placed.iter().filter(|o| o.intersects(label));
            let by = if down {
                hit.map(|o| o.bottom()).reduce(f32::max).map(|b| b + 2.0 - label.top())
            } else {
                hit.map(|o| o.top()).reduce(f32::min).map(|t| t - 2.0 - label.bottom())
            };
            match by {
                Some(by) => label = translated(label, 0.0, by),
                None => break,
            }
        }
        label
    };
    let inside = |l: &Rect| l.top() >= clip.top() && l.bottom() <= clip.bottom();
    let down = shift(true);
    if inside(&down) && free(&down) {
        return (down, None);
    }
    let up = shift(false);
    if inside(&up) && free(&up) {
        return (up, None);
    }
    (into_view(down), None)
}

fn region_controls_contain(rect: Rect, clip: Rect, h: ScreenPoint) -> bool {
    let button = remove_button(rect, clip).expand(2.0);
    let (left, right) = if button.center_x() > rect.right() {
        (rect.right().min(button.left()), button.right())
    } else if button.center_x() < rect.left() {
        (button.left(), rect.left().max(button.right()))
    } else {
        (button.left(), button.right())
    };
    Rect::new(left, button.top(), right, button.bottom()).contains(h.x, h.y) || region_handle_rects(rect).iter().any(|r| r.contains(h.x, h.y))
}

fn region_handle_square_contains(rect: Rect, h: ScreenPoint) -> bool {
    region_handle_rects(rect)
        .iter()
        .any(|r| Rect::from_center_size(r.center_x(), r.center_y(), HANDLE_SQUARE + 2.0, HANDLE_SQUARE + 2.0).contains(h.x, h.y))
}

/// Which region's controls show: the one being dragged, else the smallest box whose handles,
/// box or nearby controls contain the pointer, preserving `shown` while a button is down.
pub fn hot_region(
    boxes: &[(Bounds, Rect)],
    dragged: Option<usize>,
    pointer: Option<ScreenPoint>,
    clip: Rect,
    shown: Option<usize>,
    pressed: bool,
) -> Option<usize> {
    let shown = shown.filter(|&i| i < boxes.len());
    let near = |i: usize, h: ScreenPoint| {
        let r = boxes[i].1.expand(8.0);
        r.contains(h.x, h.y) || region_controls_contain(boxes[i].1, clip, h)
    };
    let smallest =
        |pred: &dyn Fn(usize) -> bool| (0..boxes.len()).filter(|&i| pred(i)).min_by(|&a, &b| boxes[a].1.area().total_cmp(&boxes[b].1.area()));
    dragged.or_else(|| shown.filter(|_| pressed)).or_else(|| {
        let h = pointer?;
        if let Some(i) = shown.filter(|&i| region_controls_contain(boxes[i].1, clip, h)) {
            return Some(i);
        }
        smallest(&|i| region_handle_square_contains(boxes[i].1, h))
            .or_else(|| smallest(&|i| boxes[i].1.contains(h.x, h.y)))
            .or_else(|| smallest(&|i| near(i, h)))
    })
}

/// The operations a Linear or Radial Gradient drag can perform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GradientKind {
    Linear,
    Radial,
}

impl GradientKind {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::Radial => "radial",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Linear => "New linear gradient (Return adds it)",
            Self::Radial => "New radial gradient (Return adds it)",
        }
    }
}

/// Parse `draw:linear`, `draw:radial`, `draw:linear:subtract`, and similar tool ids.
pub fn gradient_tool(tool: &str) -> Option<(&str, Option<&str>)> {
    let tool = tool.strip_prefix("draw:")?;
    let (kind, op) = match tool.split_once(':') {
        Some((kind, op)) => (kind, Some(op)),
        None => (tool, None),
    };
    matches!(kind, "linear" | "radial").then_some((kind, op))
}

/// One brush stroke in a mask.
#[derive(Clone, Debug, PartialEq)]
pub struct BrushStroke {
    pub points: Vec<Point>,
    pub size: f64,
    pub feather: f64,
    pub flow: f64,
    pub density: f64,
    pub erase: bool,
    pub auto_mask: bool,
    pub pressure: Vec<f32>,
}

impl BrushStroke {
    pub fn pressure_at(&self, index: usize) -> f32 {
        let p = self.pressure.get(index).or(self.pressure.last()).copied().unwrap_or(1.0);
        if p.is_nan() { 1.0 } else { p.clamp(0.0, 1.0) }
    }

    pub fn empty() -> Self {
        Self { points: Vec::new(), size: 0.03, feather: 50.0, flow: 100.0, density: 100.0, erase: false, auto_mask: false, pressure: Vec::new() }
    }
}

/// How a mask component combines with the mask's other components.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MaskOp {
    #[default]
    Add,
    Subtract,
    Intersect,
}

/// Drawing-preserving mask shape snapshot.
#[derive(Clone, Debug, PartialEq)]
pub enum MaskShape {
    Brush { strokes: Vec<BrushStroke> },
    Linear { start: Point, end: Point },
    Radial { center: Point, rx: f64, ry: f64, angle: f64, feather: f64, invert: bool },
    ColorRange { samples: Vec<[f64; 3]>, refine: f64 },
    Object { bounds: Option<Bounds>, hint: Vec<Point>, exclude: Vec<Point>, seg: Option<Point> },
    Prompt { text: String, seg: Option<Point> },
    People { person: u32, parts: Vec<String>, seg: Option<Point> },
    LuminanceRange { lo: f64, hi: f64, lo_feather: f64, hi_feather: f64 },
    DepthRange { lo: f64, hi: f64, feather: f64 },
    Subject,
    Sky,
    Background,
    Landscape { class: String },
}

/// One mask component in a snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct MaskComponent {
    pub name: Option<String>,
    pub op: MaskOp,
    pub invert: bool,
    pub shape: MaskShape,
}

/// One mask in a snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct Mask {
    pub id: u32,
    pub name: String,
    pub visible: bool,
    pub invert: bool,
    pub on_photo: bool,
    pub components: Vec<MaskComponent>,
}

/// SAM point prompts still waiting for the model.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingClicks {
    pub photo: PhotoRef,
    pub mask: u32,
    pub component: usize,
    pub bounds: Option<Bounds>,
    pub hint: Vec<Point>,
    pub exclude: Vec<Point>,
}

/// Read-only Masking overlay snapshot for one photo.
#[derive(Clone, Debug, PartialEq)]
pub struct MaskSnapshot {
    pub photo: PhotoRef,
    pub library_generation: u64,
    pub revision: u64,
    pub active: Option<u32>,
    pub masks: Vec<Mask>,
    pub pending: Option<PendingClicks>,
}

/// Host-owned Masking view inputs for one pass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaskView<'a> {
    pub tool: &'a str,
    pub mask_pins: bool,
    pub mask_overlay_all: bool,
    pub tool_overlay: tool_overlay::Mode,
    pub pins_live: bool,
    pub adjusting: bool,
    pub workflow_active: bool,
    pub component_preview: Option<(u32, usize)>,
    pub focused_component: Option<usize>,
    /// The coloured overlay tint for the stroke being painted, when it shows on screen.
    pub tint: Option<([u8; 3], f32)>,
    pub brush: MaskBrush,
}

impl MaskView<'_> {
    pub fn placing(&self) -> bool {
        self.workflow_active && matches!(self.tool, "radial" | "linear")
    }
}

/// Masking brush controls supplied by the host each pass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaskBrush {
    pub size: f64,
    pub feather: f64,
    pub flow: f64,
    pub density: f64,
    pub erase: bool,
    pub auto_mask: bool,
    pub pressure: bool,
}

impl Default for MaskBrush {
    fn default() -> Self {
        Self { size: 0.04, feather: 50.0, flow: 100.0, density: 100.0, erase: false, auto_mask: false, pressure: false }
    }
}

/// The subset of a mask shape that canvas gestures can move or create.
#[derive(Clone, Debug, PartialEq)]
pub enum EditableShape {
    Brush { strokes: Vec<BrushStroke> },
    Linear { start: Point, end: Point },
    Radial { center: Point, rx: f64, ry: f64, angle: f64, feather: f64, invert: bool },
}

impl EditableShape {
    pub fn from_snapshot(shape: &MaskShape) -> Option<Self> {
        match shape {
            MaskShape::Brush { strokes } => Some(Self::Brush { strokes: strokes.clone() }),
            MaskShape::Linear { start, end } => Some(Self::Linear { start: *start, end: *end }),
            MaskShape::Radial { center, rx, ry, angle, feather, invert } => {
                Some(Self::Radial { center: *center, rx: *rx, ry: *ry, angle: *angle, feather: *feather, invert: *invert })
            }
            _ => None,
        }
    }

    pub fn to_snapshot(&self) -> MaskShape {
        match self {
            Self::Brush { strokes } => MaskShape::Brush { strokes: strokes.clone() },
            Self::Linear { start, end } => MaskShape::Linear { start: *start, end: *end },
            Self::Radial { center, rx, ry, angle, feather, invert } => {
                MaskShape::Radial { center: *center, rx: *rx, ry: *ry, angle: *angle, feather: *feather, invert: *invert }
            }
        }
    }

    pub fn finite(&self) -> bool {
        match self {
            Self::Brush { strokes } => strokes.iter().all(|s| {
                s.points.iter().all(|p| p.finite())
                    && [s.size, s.feather, s.flow, s.density].iter().all(|v| v.is_finite())
                    && s.pressure.iter().all(|v| v.is_finite())
            }),
            Self::Linear { start, end } => start.finite() && end.finite(),
            Self::Radial { center, rx, ry, angle, feather, .. } => center.finite() && [*rx, *ry, *angle, *feather].iter().all(|v| v.is_finite()),
        }
    }
}

/// The middle of what a segmentation selects, or of its covered part when empty.
pub fn seg_center(side: u32, bounds: [f64; 4], logits: &[f32]) -> Option<Point> {
    if side == 0 || bounds.iter().any(|v| !v.is_finite()) || bounds[2] <= bounds[0] || bounds[3] <= bounds[1] {
        return None;
    }
    let side = side as usize;
    let cells = side.checked_mul(side)?;
    if logits.len() < cells {
        return None;
    }
    let (mut sx, mut sy, mut n) = (0.0, 0.0, 0usize);
    for (i, _) in logits.iter().take(cells).enumerate().filter(|(_, l)| **l > 0.0) {
        sx += (i % side) as f64 + 0.5;
        sy += (i / side) as f64 + 0.5;
        n += 1;
    }
    let cells = n as f64 * side as f64;
    let (u, v) = if n == 0 { (0.5, 0.5) } else { (sx / cells, sy / cells) };
    Some(Point::new(bounds[0] + u * (bounds[2] - bounds[0]), bounds[1] + v * (bounds[3] - bounds[1])))
}

/// Where a mask component's pin sits, when its shape has a meaningful place on the photo.
pub fn component_pin(shape: &MaskShape) -> Option<Point> {
    match shape {
        MaskShape::Radial { center, .. } => Some(*center),
        MaskShape::Linear { start, end } => Some(Point::new((start.x + end.x) / 2.0, (start.y + end.y) / 2.0)),
        MaskShape::Brush { strokes } => strokes.iter().find(|s| !s.erase).and_then(|s| s.points.first()).copied(),
        MaskShape::Object { hint, seg, .. } => hint.first().copied().or(*seg),
        MaskShape::Prompt { seg, .. } | MaskShape::People { seg, .. } => *seg,
        _ => None,
    }
}

/// Long-edge units to normalized x and y from screen lengths.
pub fn frame_long_norm(origin: ScreenPoint, x: ScreenPoint, y: ScreenPoint) -> (f64, f64) {
    let dx = f64::from(x.distance(origin));
    let dy = f64::from(y.distance(origin));
    if !dx.is_finite() || !dy.is_finite() || dx <= 0.0 || dy <= 0.0 {
        return (1.0, 1.0);
    }
    let long = dx.max(dy);
    (long / dx, long / dy)
}

/// The point of a radial ellipse at parameter `a` radians, in normalized coordinates.
pub fn ellipse_point(center: Point, rx: f64, ry: f64, angle: f64, a: f64, long: (f64, f64)) -> Point {
    let (s, co) = angle.to_radians().sin_cos();
    let (x, y) = (rx * a.cos(), ry * a.sin());
    Point::new(center.x + (x * co - y * s) * long.0, center.y + (x * s + y * co) * long.1)
}

/// A linear gradient drawn from `a` (full effect) to `b` (none). Shift snaps to an axis; Alt
/// grows both ways from `a`.
pub fn drawn_linear(a: Point, b: Point, long: (f64, f64), alt: bool, shift: bool) -> (Point, Point) {
    let mut end = b;
    if shift {
        if ((b.x - a.x) / long.0).abs() >= ((b.y - a.y) / long.1).abs() {
            end.y = a.y;
        } else {
            end.x = a.x;
        }
    }
    let start = if alt { Point::new(2.0 * a.x - end.x, 2.0 * a.y - end.y) } else { a };
    (start, end)
}

/// A radial gradient centred on `a` with a corner at `b`. Alt puts `a` and `b` at opposite
/// corners; Shift makes it a circle.
pub fn drawn_radial(a: Point, b: Point, long: (f64, f64), alt: bool, shift: bool) -> (Point, f64, f64) {
    let (mut dx, mut dy) = ((b.x - a.x) / long.0, (b.y - a.y) / long.1);
    if shift {
        let side = dx.abs().max(dy.abs());
        (dx, dy) = (side.copysign(dx), side.copysign(dy));
    }
    if alt {
        (Point::new(a.x + dx * 0.5 * long.0, a.y + dy * 0.5 * long.1), (dx * 0.5).abs().max(0.01), (dy * 0.5).abs().max(0.01))
    } else {
        (a, dx.abs().max(0.01), dy.abs().max(0.01))
    }
}

/// Move or resize an editable mask shape.
pub fn moved_shape(shape: &EditableShape, handle: u8, dn: Point, at: Point, long: (f64, f64), alt: bool, shift: bool) -> EditableShape {
    let mv = |p: Point| Point::new(p.x + dn.x, p.y + dn.y);
    match shape.clone() {
        EditableShape::Radial { center, rx, ry, angle, feather, invert } => match handle {
            1 | 3 => {
                let (dx, dy) = ((at.x - center.x) / long.0, (at.y - center.y) / long.1);
                let (s, co) = angle.to_radians().sin_cos();
                let new_rx = (dx * co + dy * s).abs().max(0.01);
                let mut new_ry = ry;
                if alt {
                    new_ry = ry * (new_rx / rx.max(0.01));
                }
                if (new_rx - new_ry).abs() / new_rx.max(new_ry) < 0.05 {
                    new_ry = new_rx;
                }
                EditableShape::Radial { center, rx: new_rx, ry: new_ry, angle, feather, invert }
            }
            2 | 4 => {
                let (dx, dy) = ((at.x - center.x) / long.0, (at.y - center.y) / long.1);
                let (s, co) = angle.to_radians().sin_cos();
                let new_ry = (dx * -s + dy * co).abs().max(0.01);
                let mut new_rx = rx;
                if alt {
                    new_rx = rx * (new_ry / ry.max(0.01));
                }
                if (new_rx - new_ry).abs() / new_rx.max(new_ry) < 0.05 {
                    new_rx = new_ry;
                }
                EditableShape::Radial { center, rx: new_rx, ry: new_ry, angle, feather, invert }
            }
            5 => {
                let dx = (at.x - center.x) / long.0;
                let dy = (at.y - center.y) / long.1;
                EditableShape::Radial { center, rx, ry, angle: dy.atan2(dx).to_degrees(), feather, invert }
            }
            PLACE_GRADIENT => {
                let (center, rx, ry) = drawn_radial(Point::new(at.x - dn.x, at.y - dn.y), at, long, alt, shift);
                EditableShape::Radial { center, rx, ry, angle, feather, invert }
            }
            _ => EditableShape::Radial { center: mv(center), rx, ry, angle, feather, invert },
        },
        EditableShape::Linear { start, end } => match handle {
            PLACE_GRADIENT => EditableShape::Linear { start: Point::new(at.x - dn.x, at.y - dn.y), end: at },
            1 => EditableShape::Linear { start: at, end },
            2 => EditableShape::Linear { start, end: at },
            7 => {
                let (start, end) = drawn_linear(Point::new(at.x - dn.x, at.y - dn.y), at, long, alt, shift);
                EditableShape::Linear { start, end }
            }
            _ => EditableShape::Linear { start: mv(start), end: mv(end) },
        },
        EditableShape::Brush { mut strokes } => {
            for stroke in &mut strokes {
                stroke.points.iter_mut().for_each(|p| *p = mv(*p));
            }
            EditableShape::Brush { strokes }
        }
    }
}

/// Hit the geometric ellipse of a radial component, independently of feather/inversion.
pub fn radial_body_contains(shape: &EditableShape, at: Point, long: (f64, f64)) -> bool {
    let EditableShape::Radial { center, rx, ry, angle, .. } = shape else { return false };
    if !rx.is_finite() || !ry.is_finite() || *rx <= 0.0 || *ry <= 0.0 {
        return false;
    }
    let (dx, dy) = ((at.x - center.x) / long.0, (at.y - center.y) / long.1);
    let (s, co) = angle.to_radians().sin_cos();
    let x = (dx * co + dy * s) / rx;
    let y = (-dx * s + dy * co) / ry;
    x * x + y * y <= 1.0
}

/// A radial gradient's ellipse as screen runs, cut at missing or jumping warp inverse samples.
pub fn radial_outline(
    center: Point,
    rx: f64,
    ry: f64,
    angle: f64,
    long: (f64, f64),
    project: &dyn Fn(Point) -> Option<ScreenPoint>,
) -> Vec<Vec<ScreenPoint>> {
    loop_runs(96, |a| project(ellipse_point(center, rx, ry, angle, a, long)))
}

/// A closed curve sampled in `steps` steps, cut wherever a step jumps or cannot be placed.
pub fn loop_runs(steps: usize, at: impl Fn(f64) -> Option<ScreenPoint>) -> Vec<Vec<ScreenPoint>> {
    let param = |i: usize| i as f64 / steps.max(1) as f64 * std::f64::consts::TAU;
    let mut samples: Vec<Option<ScreenPoint>> = Vec::with_capacity(steps + 2);
    let mut prev: Option<(f64, ScreenPoint)> = None;
    for i in 0..=steps {
        let a = param(i);
        let q = at(a);
        if let (Some(from), Some(to)) = (prev, q)
            && !unbroken_step(&at, from, (a, to))
        {
            samples.push(None);
        }
        samples.push(q);
        prev = q.map(|q| (a, q));
    }
    split_jumps(runs(samples))
}

fn unbroken_step(at: impl Fn(f64) -> Option<ScreenPoint>, from: (f64, ScreenPoint), to: (f64, ScreenPoint)) -> bool {
    let len = from.1.distance(to.1);
    if !len.is_finite() || len <= 2.0 {
        return len.is_finite();
    }
    let (mut lo, mut hi) = (from, to);
    for _ in 0..10 {
        let m = (lo.0 + hi.0) / 2.0;
        let Some(q) = at(m) else { return false };
        if lo.1.distance(q) >= q.distance(hi.1) {
            hi = (m, q);
        } else {
            lo = (m, q);
        }
    }
    lo.1.distance(hi.1) < len / 4.0
}

/// Cut screen runs where a step is far longer than the run's usual step.
pub fn split_jumps(runs: Vec<Vec<ScreenPoint>>) -> Vec<Vec<ScreenPoint>> {
    let mut out = Vec::new();
    for run in runs {
        let mut steps: Vec<f32> = run.windows(2).filter_map(|w| Some(w.first()?.distance(*w.get(1)?))).collect();
        steps.sort_by(f32::total_cmp);
        let usual = steps.get(steps.len() / 2).copied().unwrap_or(0.0);
        let limit = (8.0 * usual).max(2.0);
        let mut cur: Vec<ScreenPoint> = Vec::new();
        for q in run {
            if cur.last().is_some_and(|p: &ScreenPoint| p.distance(q) > limit) {
                if cur.len() >= 2 {
                    out.push(std::mem::take(&mut cur));
                }
                cur.clear();
            }
            cur.push(q);
        }
        if cur.len() >= 2 {
            out.push(cur);
        }
    }
    out
}

/// The unbroken runs (two points or more) of a sampled line whose missing samples cut it.
pub fn runs(samples: impl IntoIterator<Item = Option<ScreenPoint>>) -> Vec<Vec<ScreenPoint>> {
    let mut out: Vec<Vec<ScreenPoint>> = Vec::new();
    let mut cur: Vec<ScreenPoint> = Vec::new();
    for sample in samples {
        match sample {
            Some(q) => cur.push(q),
            None => {
                if cur.len() >= 2 {
                    out.push(std::mem::take(&mut cur));
                }
                cur.clear();
            }
        }
    }
    if cur.len() >= 2 {
        out.push(cur);
    }
    out
}

/// A linear gradient's perpendicular guide through `at` (start or end). In a warped on-photo
/// mask it follows the warp in steps, cutting where the inverse cannot be undone.
pub fn linear_guide(
    start: Point,
    end: Point,
    at: Point,
    long: (f64, f64),
    warped: bool,
    screen: &dyn Fn(Point) -> ScreenPoint,
    try_screen: &dyn Fn(Point) -> Option<ScreenPoint>,
) -> Vec<Vec<ScreenPoint>> {
    if !warped {
        let (a, b) = (screen(start), screen(end));
        let dir = b - a;
        let len = dir.length();
        if !len.is_finite() || len <= 1e-12 {
            return Vec::new();
        }
        let perp = ScreenPoint::new(-dir.y / len, dir.x / len).scale(3000.0);
        let q = screen(at);
        return vec![vec![q - perp, q + perp]];
    }
    let d = ((end.x - start.x) / long.0, (end.y - start.y) / long.1);
    let n = d.0.hypot(d.1);
    if !(n.is_finite() && n > 1e-12) {
        return Vec::new();
    }
    let perp = (-d.1 / n * long.0, d.0 / n * long.1);
    let pp = perp.0 * perp.0 + perp.1 * perp.1;
    if !(pp.is_finite() && pp > 1e-18) {
        return Vec::new();
    }
    let ts = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(x, y)| ((x - at.x) * perp.0 + (y - at.y) * perp.1) / pp);
    let (mut lo, mut hi) = ts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), t| (lo.min(*t), hi.max(*t)));
    let pad = 0.1 * (hi - lo);
    lo -= pad;
    hi += pad;
    if !(lo.is_finite() && hi.is_finite() && hi > lo) {
        return Vec::new();
    }
    let steps = ((hi - lo) * 16.0).ceil().clamp(48.0, 256.0) as usize;
    split_jumps(runs((0..=steps).map(|i| {
        let t = lo + (hi - lo) * i as f64 / steps as f64;
        try_screen(Point::new(at.x + perp.0 * t, at.y + perp.1 * t))
    })))
}

/// Enclose a dragged screen rectangle in its normalized photo coordinates, sampling every edge
/// so a perspective or lens warp is covered too.
pub fn box_on_photo(rect: Rect, norm: &dyn Fn(ScreenPoint) -> Point) -> Option<Bounds> {
    let mut b: [f64; 4] = [1.0, 1.0, 0.0, 0.0];
    for i in 0..=16 {
        let t = i as f32 / 16.0;
        let x = rect.left() + t * rect.width();
        let y = rect.top() + t * rect.height();
        for q in
            [ScreenPoint::new(x, rect.top()), ScreenPoint::new(x, rect.bottom()), ScreenPoint::new(rect.left(), y), ScreenPoint::new(rect.right(), y)]
        {
            let n = norm(q);
            if n.finite() {
                b = [b[0].min(n.x), b[1].min(n.y), b[2].max(n.x), b[3].max(n.y)];
            }
        }
    }
    let b = b.map(|v| v.clamp(0.0, 1.0));
    (b[0] < b[2] && b[1] < b[3]).then_some(Bounds::new(b[0], b[1], b[2], b[3]))
}

/// A mask pin/handle grip on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grip {
    pub mask: u32,
    pub component: usize,
    pub handle: u8,
    pub at: ScreenPoint,
}

/// The mask whose pin is under `q`, not counting the active mask's own pins.
pub fn other_pin_at(grips: &[Grip], active: Option<u32>, q: ScreenPoint) -> Option<u32> {
    grips
        .iter()
        .filter(|g| Some(g.mask) != active && g.handle == 0 && g.at.distance(q) < 10.0)
        .min_by(|a, b| a.at.distance(q).total_cmp(&b.at.distance(q)))
        .map(|g| g.mask)
}

/// Whether `q` is on one of the active mask's own pins.
pub fn own_pin_at(grips: &[Grip], active: Option<u32>, q: ScreenPoint) -> bool {
    active.is_some_and(|a| grips.iter().any(|g| g.mask == a && g.handle == 0 && g.at.distance(q) < 10.0))
}

/// A mask handle's untranslated screen-reader name part.
pub fn mask_handle_name(shape: &MaskShape, handle: u8) -> &'static str {
    match (shape, handle) {
        (_, 0) => "pin",
        (MaskShape::Radial { .. }, 1) => "right edge",
        (MaskShape::Radial { .. }, 2) => "bottom edge",
        (MaskShape::Radial { .. }, 3) => "left edge",
        (MaskShape::Radial { .. }, 4) => "top edge",
        (MaskShape::Radial { .. }, _) => "rotation",
        (MaskShape::Linear { .. }, 1) => "start",
        (MaskShape::Linear { .. }, _) => "end",
        _ => "handle",
    }
}

/// The state of one mask handle or component drag.
#[derive(Clone, Debug, PartialEq)]
pub struct MaskDrag {
    pub photo: PhotoRef,
    pub mask: u32,
    pub component: usize,
    pub handle: u8,
    pub original: EditableShape,
    pub owner: Option<InteractionOwner>,
}

/// Geometry to create a new gradient mask or component.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GradientGeometry {
    Linear { start: Point, end: Point },
    Radial { center: Point, rx: f64, ry: f64 },
}

/// Typed Masking canvas intents.
#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    Select {
        photo: PhotoRef,
        id: Option<u32>,
    },
    BeginInteraction {
        photo: PhotoRef,
        label: &'static str,
    },
    EndInteraction {
        photo: PhotoRef,
        owner: Option<InteractionOwner>,
    },
    UpdateShape {
        photo: PhotoRef,
        owner: Option<InteractionOwner>,
        mask: u32,
        component: usize,
        shape: EditableShape,
    },
    DrawGradient {
        photo: PhotoRef,
        owner: Option<InteractionOwner>,
        mask: Option<u32>,
        component: Option<usize>,
        kind: GradientKind,
        op: Option<&'static str>,
        /// `None` places the engine default (the keyboard Return path).
        geometry: Option<GradientGeometry>,
    },
    BrushStroke {
        photo: PhotoRef,
        owner: Option<InteractionOwner>,
        mask: Option<u32>,
        component: Option<usize>,
        stroke: BrushStroke,
        connect: bool,
        continue_stroke: bool,
    },
    SampleColor {
        photo: PhotoRef,
        mask: Option<u32>,
        component: Option<usize>,
        point: Point,
        add: bool,
    },
    ObjectPoint {
        photo: PhotoRef,
        mask: Option<u32>,
        point: Point,
        exclude: bool,
    },
    ObjectBox {
        photo: PhotoRef,
        mask: Option<u32>,
        component: Option<usize>,
        bounds: Bounds,
    },
}

impl Intent {
    pub fn photo(&self) -> PhotoRef {
        match self {
            Self::Select { photo, .. }
            | Self::BeginInteraction { photo, .. }
            | Self::EndInteraction { photo, .. }
            | Self::UpdateShape { photo, .. }
            | Self::DrawGradient { photo, .. }
            | Self::BrushStroke { photo, .. }
            | Self::SampleColor { photo, .. }
            | Self::ObjectPoint { photo, .. }
            | Self::ObjectBox { photo, .. } => *photo,
        }
    }
}

/// The brush stroke preview handed to the host's pipeline-aware renderer.
#[derive(Clone, Copy, Debug)]
pub struct StrokePreview<'a> {
    pub points: &'a [Point],
    pub pressure: &'a [f32],
    pub radius: f32,
    pub feather: f64,
    pub flow: f64,
    pub density: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::new(x0, y0, x1, y1)
    }

    #[test]
    fn region_orientation_round_trips() {
        let b = Bounds::new(0.1, 0.2, 0.4, 0.6);
        for o in [
            Orientation::Normal,
            Orientation::FlipH,
            Orientation::Rotate180,
            Orientation::FlipV,
            Orientation::Rotate90,
            Orientation::Transpose,
            Orientation::Transverse,
            Orientation::Rotate270,
        ] {
            let back = o.inverse().map_bounds(o.map_bounds(b));
            assert!((back.x0 - b.x0).abs() < 1e-9 && (back.y0 - b.y0).abs() < 1e-9);
            assert!((back.x1 - b.x1).abs() < 1e-9 && (back.y1 - b.y1).abs() < 1e-9);
        }
    }

    #[test]
    fn face_box_remove_button_stays_in_view() {
        let clip = rect(0.0, 0.0, 400.0, 400.0);
        for b in [
            rect(100.0, 100.0, 120.0, 120.0),
            rect(370.0, 100.0, 398.0, 120.0),
            rect(0.0, 100.0, 390.0, 120.0),
            rect(100.0, 100.0, 166.0, 166.0),
            rect(200.0, -100.0, 700.0, 300.0),
            rect(-300.0, -300.0, 700.0, 700.0),
            rect(-100.0, 390.0, 890.0, 1000.0),
            rect(-100.0, -600.0, 890.0, 8.0),
        ] {
            let x = remove_button(b, clip);
            assert!(x.min_x >= clip.min_x && x.max_x <= clip.max_x && x.min_y >= clip.min_y && x.max_y <= clip.max_y, "{b:?}");
            assert!(!region_handle_rects(b).iter().any(|h| h.intersects(x)), "{b:?}");
        }
    }

    #[test]
    fn labels_on_overlapping_face_boxes_stay_apart() {
        let clip = rect(0.0, 0.0, 1000.0, 800.0);
        let size = (90.0, 28.0);
        let a = rect(400.0, 300.0, 500.0, 420.0);
        let b = translated(a, 30.0, 10.0);
        let (first, caret) = place_label(a, size, clip, &[], 5.0);
        assert!(first.bottom() <= a.top() && caret.is_some());
        let (second, _) = place_label(b, size, clip, &[first], 5.0);
        assert!(!second.intersects(first));
        let (third, _) = place_label(b, size, clip, &[first, second], 5.0);
        assert!(!third.intersects(first) && !third.intersects(second));
        let low = rect(400.0, 755.0, 500.0, 767.0);
        let (one, _) = place_label(low, size, clip, &[], 5.0);
        let (two, _) = place_label(low, size, clip, &[one], 5.0);
        let (three, _) = place_label(low, size, clip, &[one, two], 5.0);
        assert!(clip.min_x <= three.min_x && three.max_x <= clip.max_x && clip.min_y <= three.min_y && three.max_y <= clip.max_y);
        assert!(!three.intersects(one) && !three.intersects(two));
    }

    #[test]
    fn pointer_on_a_big_face_box_keeps_its_controls_beside_a_small_one() {
        let clip = rect(0.0, 0.0, 400.0, 400.0);
        let norm = Bounds::new(0.0, 0.0, 0.1, 0.1);
        let boxes = [(norm, rect(80.0, 80.0, 240.0, 240.0)), (norm, rect(150.0, 150.0, 166.0, 166.0))];
        assert_eq!(hot_region(&boxes, None, Some(ScreenPoint::new(145.0, 158.0)), clip, None, false), Some(0));
        assert_eq!(hot_region(&boxes, None, Some(ScreenPoint::new(158.0, 158.0)), clip, None, false), Some(1));
    }

    #[test]
    fn pointer_from_a_big_face_box_reaches_a_small_boxs_handle() {
        let clip = rect(0.0, 0.0, 400.0, 400.0);
        let norm = Bounds::new(0.0, 0.0, 0.1, 0.1);
        let (big, small) = (rect(80.0, 80.0, 240.0, 240.0), rect(150.0, 150.0, 166.0, 166.0));
        let boxes = [(norm, big), (norm, small)];
        let outside_corner = ScreenPoint::new(small.min_x - (HANDLE_SQUARE / 2.0 - 1.0), small.min_y - (HANDLE_SQUARE / 2.0 - 1.0));
        assert!(big.contains(outside_corner.x, outside_corner.y) && !small.contains(outside_corner.x, outside_corner.y));
        let first = hot_region(&boxes, None, Some(ScreenPoint::new(120.0, 120.0)), clip, None, false);
        let second = hot_region(&boxes, None, Some(outside_corner), clip, None, false);
        assert_eq!([first, second], [Some(0), Some(1)]);
    }

    #[test]
    fn moved_mask_shapes_preserve_pins_and_geometry() {
        let shape = EditableShape::Linear { start: Point::new(0.2, 0.3), end: Point::new(0.8, 0.7) };
        let moved = moved_shape(&shape, 0, Point::new(0.1, -0.1), Point::new(0.5, 0.5), (1.0, 1.0), false, false);
        assert!(matches!(moved, EditableShape::Linear { .. }));
        if let EditableShape::Linear { start, end } = moved {
            assert!((start.x - 0.3).abs() < 1e-12 && (start.y - 0.2).abs() < 1e-12);
            assert!((end.x - 0.9).abs() < 1e-12 && (end.y - 0.6).abs() < 1e-12);
        }
        let endpoint = moved_shape(&shape, 1, Point::new(0.0, 0.0), Point::new(0.1, 0.2), (1.0, 1.0), false, false);
        if let EditableShape::Linear { start, end } = endpoint {
            assert!((start.x - 0.1).abs() < 1e-12 && (start.y - 0.2).abs() < 1e-12);
            assert!((end.x - 0.8).abs() < 1e-12 && (end.y - 0.7).abs() < 1e-12);
        }
        let radial = EditableShape::Radial { center: Point::new(0.5, 0.5), rx: 0.2, ry: 0.1, angle: 0.0, feather: 50.0, invert: false };
        assert!(radial_body_contains(&radial, Point::new(0.5, 0.5), (1.0, 1.0)));
        assert!(!radial_body_contains(&radial, Point::new(0.9, 0.9), (1.0, 1.0)));
    }

    #[test]
    fn radial_outline_cuts_branches_where_the_warp_jumps() {
        const STEPS: usize = 96;
        let step = std::f64::consts::TAU / STEPS as f64;
        let circle = |a: f64| ScreenPoint::new(300.0 + 100.0 * a.cos() as f32, 200.0 + 60.0 * a.sin() as f32);
        let warp = |lo: usize, hi: usize, jump: Option<usize>| {
            move |a: f64| {
                let i = a / step;
                if i < lo as f64 - 0.5 || i > hi as f64 + 0.5 {
                    return None;
                }
                Some(if jump.is_some_and(|j| i > j as f64 + 0.5) { circle(a) + ScreenPoint::new(1200.0, 300.0) } else { circle(a) })
            }
        };
        let longest = |rs: &[Vec<ScreenPoint>]| rs.iter().flat_map(|r| r.windows(2).map(|w| w[0].distance(w[1]))).fold(0.0_f32, f32::max);
        for (lo, hi, jump) in [(10, 11, 10), (20, 22, 21), (30, 32, 30)] {
            let new = loop_runs(STEPS, warp(lo, hi, Some(jump)));
            assert!(longest(&new) < 50.0, "{lo}..={hi}: {new:?}");
        }
    }

    #[test]
    fn split_runs_drop_single_points_and_cut_far_chords() {
        let (a, b, c) = (ScreenPoint::new(1.0, 1.0), ScreenPoint::new(2.0, 2.0), ScreenPoint::new(3.0, 3.0));
        assert_eq!(runs([Some(a), Some(b), None, Some(c), None, None, Some(a), Some(b)]), vec![vec![a, b], vec![a, b]]);
        assert!(runs([None, Some(a), None]).is_empty());
        let line: Vec<ScreenPoint> =
            (0..10).map(|i| ScreenPoint::new(i as f32, 0.0)).chain((0..10).map(|i| ScreenPoint::new(200.0 + i as f32, 0.0))).collect();
        let cut = split_jumps(vec![line]);
        assert_eq!(cut.len(), 2);
    }
}
