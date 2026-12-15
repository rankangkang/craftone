//! Parameter groups and direct manipulation of colour wheels and curves.
use crate::Palette;
use egui::{Align2, Color32, Rect, Stroke, pos2, vec2};

/// A wheel's modifier state. Shift keeps the hue, Cmd/Ctrl the saturation (Shift wins when both
/// are down: keeping both would freeze the puck), Alt fine-adjusts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WheelMods {
    pub keep_hue: bool,
    pub keep_sat: bool,
    pub fine: bool,
}

impl WheelMods {
    pub fn from_modifiers(m: egui::Modifiers) -> Self {
        Self { keep_hue: m.shift, keep_sat: m.command && !m.shift, fine: m.alt }
    }
}

/// What a constraint holds still while the pointer moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WheelLock {
    /// Keep this hue (degrees): only the saturation changes, along the spoke at that hue.
    Hue(f32),
    /// Keep this saturation (0..100): only the hue changes, round the circle at that radius.
    Sat(f32),
}

/// Pointer travel to puck travel with Alt held, as for a slider's fine adjust.
const WHEEL_FINE: f32 = 0.1;

/// The puck as it was when the pointer grabbed it (or a modifier last changed): the hue and
/// saturation a constraint keeps, and the origin a fine adjust measures the pointer's travel from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelGrab {
    pub mods: WheelMods,
    /// The puck's hue (degrees) and saturation (0..100) at the grab.
    hue: f32,
    sat: f32,
    /// The pointer at the grab, as an offset from the wheel's centre.
    origin: egui::Vec2,
}

impl WheelGrab {
    /// Grab a puck at `hue` / `sat` with the pointer `origin` from the centre of a wheel of
    /// radius `rad`. The kept hue is the puck's own, never the angle the pointer happens to be
    /// at. A puck at the centre (saturation under 1) has no hue yet, so there it is the angle of
    /// the pointer at the grab; the same rule covers a non-finite hue.
    pub fn new(mods: WheelMods, hue: f32, sat: f32, origin: egui::Vec2, rad: f32) -> Self {
        let sat = if sat.is_finite() { sat.clamp(0.0, 100.0) } else { 0.0 };
        let hue = if hue.is_finite() && sat >= 1.0 { hue.rem_euclid(360.0) } else { wheel_pick(origin, rad, None).0 };
        Self { mods, hue, sat, origin }
    }

    /// The constraint this grab holds, if any.
    pub fn lock(&self) -> Option<WheelLock> {
        if self.mods.keep_hue {
            Some(WheelLock::Hue(self.hue))
        } else if self.mods.keep_sat {
            Some(WheelLock::Sat(self.sat))
        } else {
            None
        }
    }

    /// The new hue and saturation for the pointer at offset `v` from the centre.
    pub fn pick(&self, v: egui::Vec2, rad: f32) -> (f32, f32) {
        let v = if self.mods.fine {
            // the puck where it was, moved a tenth of the pointer's travel since the grab
            let a = self.hue.to_radians();
            let puck = vec2(a.cos(), -a.sin()) * rad.max(1.0) * (self.sat / 100.0);
            puck + (v - self.origin) * WHEEL_FINE
        } else {
            v
        };
        wheel_pick(v, rad, self.lock())
    }
}

/// Hue (degrees) and saturation (0..100) for a pointer at offset `v` from a wheel's centre.
/// `lock`: hold the hue (the saturation is `v` projected onto that hue's spoke) or hold the
/// saturation (the hue is the angle of `v`). A non-finite `v` gives a finite answer (the locked
/// value, else 0).
pub fn wheel_pick(v: egui::Vec2, rad: f32, lock: Option<WheelLock>) -> (f32, f32) {
    let rad = rad.max(1.0);
    let v = if v.x.is_finite() && v.y.is_finite() { v } else { egui::Vec2::ZERO };
    let angle = || ((-v.y).atan2(v.x).to_degrees() + 360.0) % 360.0;
    match lock {
        Some(WheelLock::Hue(h)) => {
            let h = if h.is_finite() { h } else { 0.0 };
            let a = h.to_radians();
            let along = v.x * a.cos() - v.y * a.sin();
            (h, (along / rad * 100.0).clamp(0.0, 100.0))
        }
        Some(WheelLock::Sat(s)) => (angle(), if s.is_finite() { s.clamp(0.0, 100.0) } else { 0.0 }),
        None => (angle(), (v.length() / rad * 100.0).min(100.0)),
    }
}

pub struct Wheel {
    pub center: egui::Pos2,
    pub dot: egui::Pos2,
    pub radius: f32,
    pub hidden: bool,
    pub grab: Option<WheelGrab>,
}
pub fn guides(ui: &egui::Ui, t: &Palette, wheel: Wheel, label: &str) {
    let Wheel { center: c, dot, radius: rad, hidden, grab } = wheel;
    // while a constraint is held: the guide for the one move left (the whole spoke for the hue,
    // the circle for the saturation)
    let guide = Stroke::new(1.5, Color32::from_white_alpha(170));
    match grab.and_then(|g| g.lock()) {
        Some(WheelLock::Hue(h)) => {
            let a = h.to_radians();
            ui.painter().line_segment([c, c + vec2(a.cos(), -a.sin()) * rad], guide);
        }
        Some(WheelLock::Sat(s)) => {
            ui.painter().circle_stroke(c, rad * s / 100.0, guide);
        }
        None => {}
    }
    // the neutral centre (issue #559), under the point
    ui.painter().circle_filled(c, 2.0, Color32::WHITE);
    ui.painter().circle_filled(dot, 5.0, if hidden { Color32::from_gray(150) } else { Color32::WHITE });
    ui.painter().circle_stroke(dot, 5.0, Stroke::new(1.0, Color32::BLACK));
    ui.painter().text(pos2(c.x, c.y + rad + 12.0), Align2::CENTER_CENTER, label, t.font(12.0), t.text_label);
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}
impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}
/// The closest two points of a point curve may be in x (a fraction of the graph's width). A drag
/// stops there, and no point is added closer than that to one already on the graph: the curve would
/// fall off a cliff between the two.
const POINT_GAP: f64 = 0.01;

/// `pts` with a point added at (`x`, `y`), and where it went; `None` when a point is already within
/// [`POINT_GAP`] of `x` (a click level with a point, above or below it).
pub fn with_point(pts: &[Point], x: f64, y: f64) -> Option<(usize, Vec<Point>)> {
    if pts.iter().any(|p| (p.x - x).abs() < POINT_GAP) {
        return None;
    }
    let i = pts.iter().position(|p| p.x > x).unwrap_or(pts.len());
    let mut v = pts.to_vec();
    v.insert(i, Point::new(x, y));
    Some((i, v))
}

/// `pts` with point `i` moved to (`x`, `y`), kept [`POINT_GAP`] clear of its neighbours; `None`
/// when there is no point `i`.
pub fn with_moved(pts: &[Point], i: usize, mut x: f64, y: f64) -> Option<Vec<Point>> {
    let n = pts.len();
    if i >= n {
        return None;
    }
    let lo = if i == 0 { 0.0 } else { pts[i - 1].x + POINT_GAP };
    let hi = if i + 1 >= n { 1.0 } else { pts[i + 1].x - POINT_GAP };
    if i == 0 {
        x = x.min(hi);
    } else if i + 1 == n {
        x = x.max(lo);
    } else if lo <= hi {
        x = x.clamp(lo, hi);
    } else {
        // neighbours closer than twice the gap (points
        // from a file) leave no room: the point stays midway (`clamp` would panic: min above max)
        x = (pts[i - 1].x + pts[i + 1].x) / 2.0;
    }
    let mut v = pts.to_vec();
    v[i] = Point::new(x, y);
    Some(v)
}

pub fn grid(p: &egui::Painter, r: Rect) {
    for i in 1..4 {
        let f = i as f32 / 4.0;
        p.line_segment(
            [pos2(r.left() + r.width() * f, r.top()), pos2(r.left() + r.width() * f, r.bottom())],
            Stroke::new(1.0, Color32::from_gray(52)),
        );
        p.line_segment(
            [pos2(r.left(), r.top() + r.height() * f), pos2(r.right(), r.top() + r.height() * f)],
            Stroke::new(1.0, Color32::from_gray(52)),
        );
    }
    p.line_segment([r.left_bottom(), r.right_top()], Stroke::new(1.0, Color32::from_gray(70)));
}
pub struct Points<'a> {
    pub points: &'a [Point],
    pub color: Color32,
    pub selected: Option<usize>,
    pub dragging: Option<usize>,
    pub hovered: Option<usize>,
}
pub fn handles(ui: &egui::Ui, t: &Palette, r: Rect, model: Points<'_>) {
    let Points { points: pts, color, selected, dragging, hovered } = model;
    let p = ui.painter();
    let to_screen = |x: f64, y: f64| pos2(r.left() + x as f32 * r.width(), r.bottom() - y as f32 * r.height());
    if dragging.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if hovered.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    for (i, q) in pts.iter().enumerate() {
        let c = to_screen(q.x, q.y);
        if dragging == Some(i) || (dragging.is_none() && hovered == Some(i)) || selected == Some(i) {
            p.circle_filled(c, 5.5, color);
            p.circle_stroke(c, 5.5, Stroke::new(1.0, t.canvas));
        } else {
            p.circle_filled(c, 4.0, color);
        }
    }
    // input / output readout of the point being dragged (0–255 like the histogram)
    if let Some(q) = dragging.and_then(|i| pts.get(i)) {
        p.text(
            r.left_top() + vec2(6.0, 4.0),
            egui::Align2::LEFT_TOP,
            format!("{} / {}", (q.x * 255.0).round(), (q.y * 255.0).round()),
            t.font(11.0),
            t.text_dim,
        );
    }
}
pub const LIGHT: &[&str] = &["light.exposure", "light.contrast", "light.highlights", "light.shadows", "light.whites", "light.blacks"];
pub const SDR: &[&str] = &["hdr.sdrBrightness", "hdr.sdrContrast", "hdr.sdrHighlights", "hdr.sdrShadows", "hdr.sdrWhites", "hdr.sdrClarity"];
pub const EFFECTS: &[&str] = &["effects.texture", "effects.clarity", "effects.dehaze"];
pub const VIGNETTE: &[&str] = &["vignette.amount", "vignette.midpoint", "vignette.feather", "vignette.roundness", "vignette.highlights"];
pub const GRAIN: &[&str] = &["grain.amount", "grain.size", "grain.roughness"];
pub const SHARPEN: &[&str] = &["detail.sharpenAmount", "detail.sharpenRadius", "detail.sharpenDetail", "detail.sharpenMasking"];
pub const NOISE: &[&str] =
    &["detail.nrLuminance", "detail.nrDetail", "detail.nrContrast", "detail.nrColor", "detail.nrColorDetail", "detail.nrColorSmoothness"];
pub const LENS: &[&str] = &["optics.profileDistortion", "optics.profileVignetting"];
pub const OPTICS: &[&str] = &["optics.distortion", "optics.vignetting"];
pub const COLOR: &[&str] = &["color.vibrance", "color.saturation"];

pub fn histogram_surface(ui: &egui::Ui, t: &Palette, r: Rect, legend: f32, workspace: bool) -> Rect {
    let p = ui.painter();

    if workspace {
        p.rect_filled(r.expand(2.), 4., t.divider);
        p.rect_filled(r.expand(1.).translate(vec2(0., 0.7)), 3., t.button);
        p.rect_filled(r, 3., t.divider);
        p.rect_filled(r.shrink(1.), 2., t.field);
        let mut inner = r.shrink(1.);
        inner.max.y = inner.min.y + 4.;
        p.add(crate::material::ramp(inner, Color32::from_black_alpha(64), Color32::TRANSPARENT));
        p.hline(r.x_range(), r.bottom() - 26., Stroke::new(1., t.divider));
    } else {
        p.rect_filled(r, 0., t.button);
    }
    let inset = if workspace { 4. } else { 0. };
    let plot = Rect::from_min_max(r.min + vec2(inset, 6.0), pos2(r.right() - inset, r.bottom() - 26.0 - legend));
    if workspace {
        let line = egui::Stroke::new(0.7, t.text_dim.gamma_multiply(0.18));
        for f in [0.1, 0.3, 0.7, 0.9] {
            p.vline(egui::lerp(plot.x_range(), f), plot.y_range(), line);
        }
        for f in [1. / 3., 2. / 3.] {
            p.hline(plot.x_range(), egui::lerp(plot.y_range(), f), line);
        }
    }
    plot
}

pub fn histogram_height(workspace: bool, tool: bool, ui: &egui::Ui) -> f32 {
    if !workspace {
        118.
    } else if tool && ui.ctx().content_rect().height() < 800. {
        68.
    } else if ui.available_height() < 600. {
        82.
    } else if ui.ctx().content_rect().height() >= 900. {
        132.
    } else {
        112.
    }
}
