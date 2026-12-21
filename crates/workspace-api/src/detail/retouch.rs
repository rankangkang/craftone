//! Remove-tool spots, Red Eye geometry, hit testing and typed intents.

use std::collections::HashMap;

use super::{InteractionOwner, Point, ScreenPoint};
use crate::{PhotoRef, geometry::Rect, tool_overlay};

/// How far outside a spot's blend its outline runs, in screen points.
pub const OUTLINE_GAP: f32 = 3.0;

/// The kind of body a Remove spot paints with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SpotMode {
    #[default]
    Remove,
    Heal,
    Clone,
    Fill,
}

impl SpotMode {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Remove => "remove",
            Self::Heal => "heal",
            Self::Clone => "clone",
            Self::Fill => "fill",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "remove" => Some(Self::Remove),
            "heal" => Some(Self::Heal),
            "clone" => Some(Self::Clone),
            "fill" => Some(Self::Fill),
            _ => None,
        }
    }
}

/// The `spot.add` mode the Remove panel's Mode paints with, or `None` while no brush is chosen.
pub fn spot_brush(tool: &str) -> Option<&'static str> {
    match tool {
        "remove" => Some("remove"),
        "fill" => Some("fill"),
        "heal" => Some("heal"),
        "clone" => Some("clone"),
        _ => None,
    }
}

/// One Remove spot in the standalone snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub mode: SpotMode,
    pub points: Vec<Point>,
    /// Radius as a fraction of the photo's long edge.
    pub size: f64,
    /// 0..100.
    pub feather: f64,
    /// 0..100.
    pub opacity: f64,
    /// Source offset from the target in normalized photo coordinates.
    pub source_offset: Option<Point>,
    pub auto_source: Option<bool>,
}

/// Read-only Remove overlay snapshot for one photo.
#[derive(Clone, Debug, PartialEq)]
pub struct SpotSnapshot {
    pub photo: PhotoRef,
    pub library_generation: u64,
    pub revision: u64,
    pub spots: Vec<Spot>,
    pub active: Option<usize>,
}

/// What of each Remove spot can be grabbed, as last drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct SpotBody {
    pub spot: usize,
    pub source: bool,
    pub points: Vec<ScreenPoint>,
    pub radius: f32,
}

/// Screen-space spot bodies cached for the wheel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpotBodies {
    pub photo: Option<PhotoRef>,
    pub bodies: Vec<SpotBody>,
    pub active: Option<usize>,
    pub long: f64,
}

pub const SPOT_BODIES: &str = "remove-spot-bodies";

/// Where a spot of radius `r` starts and stops blending: Fill feathers outside the radius, while
/// Heal/Clone/Remove feather inside it.
pub fn feather_band(outside: bool, r: f32, feather: f32) -> (f32, f32) {
    let f = (feather / 100.0).clamp(0.0, 1.0);
    if outside { (r, r * (1.0 + 0.3 * f)) } else { (r * (1.0 - 0.8 * f), r) }
}

/// The outer outline radius of a spot or brush.
pub fn spot_band(band: (f32, f32)) -> (f32, f32) {
    (band.0, band.1 + OUTLINE_GAP)
}

/// How far from its stroke a spot is drawn and can be grabbed.
pub fn grab_radius(spot: &Spot, long: f64) -> f32 {
    feather_band(spot.mode == SpotMode::Fill, (spot.size * long) as f32, spot.feather as f32).1 + OUTLINE_GAP
}

/// The target or source among `bodies` under `q` as `(spot, is_source, distance)`: the selected
/// spot first, then the nearest.
pub fn spot_under(bodies: &[SpotBody], active: Option<usize>, q: ScreenPoint) -> Option<(usize, bool, f32)> {
    bodies
        .iter()
        .filter_map(|body| Some((body.spot, body.source, grab_distance(&body.points, q, body.radius.max(8.0))?)))
        .min_by(|a, b| (Some(a.0) != active, a.2).partial_cmp(&(Some(b.0) != active, b.2)).unwrap_or(std::cmp::Ordering::Equal))
}

/// Whether the discs of radius `r` at `points` can show in `clip`.
pub fn touches(points: &[ScreenPoint], r: f32, clip: Rect) -> bool {
    points.iter().any(|q| clip.expand(r).contains(q.x, q.y))
}

/// Whether a pointer at `q` adds a point to a stroke whose last stored point is `last`, for a
/// brush of radius `r`. A point comes every `r / 4` (at least 2 points); on release only `r / 8`.
pub fn adds_point(last: ScreenPoint, q: ScreenPoint, r: f32, end: bool) -> bool {
    let d = last.distance(q);
    let min = if end { r / 8.0 } else { (r / 4.0).max(2.0) };
    d.is_finite() && d > 0.0 && d >= min
}

/// The distance from `q` to the nearest of `centres`, when it is within `r`.
pub fn grab_distance(centres: &[ScreenPoint], q: ScreenPoint, r: f32) -> Option<f32> {
    let d = centres.iter().map(|c| c.distance(q)).filter(|d| d.is_finite()).min_by(f32::total_cmp)?;
    (d < r).then_some(d)
}

/// The boundary of the union of the discs of radius `r` at `centres`, as polylines of the arcs
/// no other disc covers.
pub fn union_outline(centres: &[ScreenPoint], r: f32) -> Vec<Vec<ScreenPoint>> {
    const TAU: f32 = std::f32::consts::TAU;
    const SAMPLES: (f32, f32) = (24.0, 128.0);
    if !r.is_finite() || r <= 0.0 {
        return Vec::new();
    }
    let mut cs: Vec<ScreenPoint> = Vec::new();
    for &c in centres {
        if c.finite() && cs.last().is_none_or(|l| l.distance(c) >= r / 16.0) {
            cs.push(c);
        }
    }
    const MAX_CENTRES: usize = 1024;
    if cs.len() > MAX_CENTRES {
        let stride = cs.len().div_ceil(MAX_CENTRES);
        cs = cs.into_iter().step_by(stride).collect();
    }
    let same2 = (r * 0.01) * (r * 0.01);
    let step = TAU / (r * 0.5).clamp(SAMPLES.0, SAMPLES.1).floor();
    let (mut out, mut arcs) = (Vec::new(), Vec::new());
    for (i, &c) in cs.iter().enumerate() {
        let d2 = |o: &ScreenPoint| (o.x - c.x).powi(2) + (o.y - c.y).powi(2);
        if cs[..i].iter().any(|o| d2(o) <= same2) {
            continue;
        }
        let mut covered: Vec<(f32, f32)> = Vec::new();
        for o in cs.iter().filter(|o| d2(o) > same2 && d2(o) < 4.0 * r * r) {
            let (dx, dy) = (o.x - c.x, o.y - c.y);
            let half = (dx.hypot(dy) / (2.0 * r)).clamp(0.0, 1.0).acos();
            let mid = dy.atan2(dx).rem_euclid(TAU);
            let (lo, hi) = (mid - half, mid + half);
            if lo < 0.0 {
                covered.extend([(lo + TAU, TAU), (0.0, hi)]);
            } else if hi > TAU {
                covered.extend([(lo, TAU), (0.0, hi - TAU)]);
            } else {
                covered.push((lo, hi));
            }
        }
        covered.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut free: Vec<(f32, f32)> = Vec::new();
        let mut from = 0.0f32;
        for (lo, hi) in covered {
            if lo > from {
                free.push((from, lo));
            }
            from = from.max(hi);
        }
        if from < TAU {
            free.push((from, TAU));
        }
        if let (true, Some(&(_, end))) = (free.len() > 1 && free[0].0 == 0.0, free.last())
            && end == TAU
        {
            let (_, head) = free.remove(0);
            if let Some(last) = free.last_mut() {
                last.1 = TAU + head;
            }
        }
        for (a, b) in free {
            let m = (((b - a) / step).ceil() as usize).max(1);
            let mut line: Vec<ScreenPoint> = (0..=m)
                .map(|k| {
                    let t = a + (b - a) * k as f32 / m as f32;
                    ScreenPoint::new(c.x + r * t.cos(), c.y + r * t.sin())
                })
                .collect();
            if b - a >= TAU {
                line[m] = line[0];
                out.push(line);
            } else if b - a > 1e-4 {
                arcs.push(line);
            }
        }
    }
    out.extend(chain(arcs, (r * 0.01).max(0.25)));
    out
}

fn chain(arcs: Vec<Vec<ScreenPoint>>, tol: f32) -> Vec<Vec<ScreenPoint>> {
    let cell = |p: ScreenPoint| ((p.x / tol).floor() as i32, (p.y / tol).floor() as i32);
    let first = |i: usize| arcs[i][0];
    let last = |i: usize| arcs[i][arcs[i].len() - 1];
    let grid = |at: &dyn Fn(usize) -> ScreenPoint| {
        let mut g: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for i in 0..arcs.len() {
            g.entry(cell(at(i))).or_default().push(i);
        }
        g
    };
    let find = |g: &HashMap<(i32, i32), Vec<usize>>, at: &dyn Fn(usize) -> ScreenPoint, p: ScreenPoint, ok: &dyn Fn(usize) -> bool| {
        let (cx, cy) = cell(p);
        (-1..=1)
            .flat_map(|dx| (-1..=1).map(move |dy| (cx.saturating_add(dx), cy.saturating_add(dy))))
            .find_map(|c| g.get(&c)?.iter().copied().find(|&j| ok(j) && at(j).distance(p) <= tol))
    };
    let (by_start, by_end) = (grid(&first), grid(&last));
    let heads: Vec<usize> = (0..arcs.len()).filter(|&i| find(&by_end, &last, first(i), &|j| j != i).is_none()).collect();
    let mut used = vec![false; arcs.len()];
    let mut out = Vec::new();
    for i in heads.into_iter().chain(0..arcs.len()) {
        if std::mem::replace(&mut used[i], true) {
            continue;
        }
        let mut line = arcs[i].clone();
        while let Some(j) = line.last().and_then(|&end| find(&by_start, &first, end, &|j| !used[j])) {
            used[j] = true;
            line.extend(arcs[j].iter().skip(1));
        }
        if let (Some(&a), Some(&b)) = (line.first(), line.last())
            && line.len() > 2
            && a.distance(b) <= tol
        {
            line.push(a);
        }
        out.push(line);
    }
    out
}

/// One Red Eye / Pet Eye correction.
///
/// `center` is both the middle of the circle and the pin that selects or moves it on the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye {
    pub center: Point,
    pub rx: f64,
    pub ry: f64,
    pub pupil_size: f64,
    pub darken: f64,
    pub pet: bool,
    pub catchlight: Option<Point>,
}

/// Read-only Red Eye overlay snapshot for one photo.
#[derive(Clone, Debug, PartialEq)]
pub struct EyeSnapshot {
    pub photo: PhotoRef,
    pub library_generation: u64,
    pub revision: u64,
    pub eyes: Vec<Eye>,
    pub selected: Option<usize>,
    pub pet: bool,
}

/// Screen radius around an eye's centre pin that grabs it.
pub const EYE_PIN_RADIUS: f32 = 10.0;

/// Whether `q` is inside an eye ellipse drawn with `per_long` screen points per long-edge unit.
pub fn eye_contains(eye: &Eye, center: ScreenPoint, per_long: f32, q: ScreenPoint) -> bool {
    let (dx, dy) = ((q.x - center.x) / (eye.rx as f32 * per_long).max(4.0), (q.y - center.y) / (eye.ry as f32 * per_long).max(4.0));
    dx.is_finite() && dy.is_finite() && dx * dx + dy * dy <= 1.0
}

/// The normalized ellipse half-axes of a new eye dragged between two screen points.
pub fn eye_half_radii(a: ScreenPoint, b: ScreenPoint, per_long: f32) -> Option<(f64, f64)> {
    let scale = f64::from(per_long.max(1e-6));
    let rx = f64::from((b.x - a.x).abs()) / 2.0 / scale;
    let ry = f64::from((b.y - a.y).abs()) / 2.0 / scale;
    if rx <= 0.002 || ry <= 0.002 || !rx.is_finite() || !ry.is_finite() {
        return None;
    }
    Some((rx, ry))
}

/// The eye pin under `q`: the selected eye's first, then the nearest.
pub fn eye_pin_under(centres: &[ScreenPoint], selected: Option<usize>, q: ScreenPoint) -> Option<usize> {
    centres
        .iter()
        .enumerate()
        .filter_map(|(index, centre)| {
            let distance = centre.distance(q);
            (distance.is_finite() && distance < EYE_PIN_RADIUS).then_some((index, distance))
        })
        .min_by(|a, b| (Some(a.0) != selected, a.1).partial_cmp(&(Some(b.0) != selected, b.1)).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(index, _)| index)
}

/// Typed Remove-spot update fields.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpotUpdate {
    pub move_by: Option<(f64, f64)>,
    pub move_source: Option<(f64, f64)>,
    pub source: Option<(f64, f64)>,
    pub size: Option<f64>,
    pub feather: Option<f64>,
    pub opacity: Option<f64>,
    pub mode: Option<SpotMode>,
}

/// Typed Remove / Red Eye intents for the runtime to validate and map to registered commands.
#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    AddSpot { photo: PhotoRef, mode: SpotMode, points: Vec<Point>, size: f64, feather: f64, opacity: f64 },
    SelectSpot { photo: PhotoRef, index: Option<usize> },
    UpdateSpot { photo: PhotoRef, owner: Option<InteractionOwner>, index: usize, update: SpotUpdate },
    BeginSpotEdit { photo: PhotoRef, index: usize },
    EndSpotEdit { photo: PhotoRef, owner: Option<InteractionOwner> },
    AddEye { photo: PhotoRef, center: Point, rx: f64, ry: f64, pet: bool },
    SelectEye { photo: PhotoRef, index: usize },
    BeginEyeEdit { photo: PhotoRef, index: usize },
    MoveEye { photo: PhotoRef, owner: Option<InteractionOwner>, index: usize, center: Point },
    EndEyeEdit { photo: PhotoRef, owner: Option<InteractionOwner> },
    DeleteEye { photo: PhotoRef, index: usize },
}

impl Intent {
    pub fn photo(&self) -> PhotoRef {
        match self {
            Self::AddSpot { photo, .. }
            | Self::SelectSpot { photo, .. }
            | Self::UpdateSpot { photo, .. }
            | Self::BeginSpotEdit { photo, .. }
            | Self::EndSpotEdit { photo, .. }
            | Self::AddEye { photo, .. }
            | Self::SelectEye { photo, .. }
            | Self::BeginEyeEdit { photo, .. }
            | Self::MoveEye { photo, .. }
            | Self::EndEyeEdit { photo, .. }
            | Self::DeleteEye { photo, .. } => *photo,
        }
    }
}

/// The overlay view inputs owned by the host, not engine settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverlayView {
    pub tool: &'static str,
    pub tool_overlay: tool_overlay::Mode,
    pub pins_live: bool,
    pub painting_spot: bool,
    pub moving_spot: Option<usize>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: ScreenPoint, b: ScreenPoint) -> bool {
        (a.x - b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3
    }

    #[test]
    fn feather_and_grab_radius_follow_spot_mode_and_size() {
        let inner = feather_band(false, 100.0, 50.0);
        assert!((inner.0 - 60.0).abs() < 1e-4 && (inner.1 - 100.0).abs() < 1e-4);
        assert_eq!(feather_band(true, 100.0, 50.0), (100.0, 115.0));
        let spot = Spot {
            mode: SpotMode::Fill,
            points: vec![Point::new(0.5, 0.5)],
            size: 0.04,
            feather: 50.0,
            opacity: 100.0,
            source_offset: None,
            auto_source: None,
        };
        assert_eq!(grab_radius(&spot, 1000.0), 49.0);
        assert_eq!(feather_band(false, 40.0, 0.0), (40.0, 40.0));
    }

    #[test]
    fn spot_under_prefers_the_selected_spot_then_the_nearest() {
        let bodies = vec![
            SpotBody { spot: 0, source: false, points: vec![ScreenPoint::new(100.0, 100.0)], radius: 20.0 },
            SpotBody { spot: 1, source: true, points: vec![ScreenPoint::new(110.0, 100.0)], radius: 20.0 },
        ];
        let q = ScreenPoint::new(103.0, 100.0);
        assert_eq!(spot_under(&bodies, None, q).map(|v| (v.0, v.1)), Some((0, false)));
        assert_eq!(spot_under(&bodies, Some(1), q).map(|v| (v.0, v.1)), Some((1, true)));
        assert_eq!(spot_under(&bodies, None, ScreenPoint::new(200.0, 200.0)), None);
    }

    #[test]
    fn one_disc_is_one_closed_circle() {
        let (c, r) = (ScreenPoint::new(50.0, 40.0), 30.0);
        let lines = union_outline(&[c], r);
        assert_eq!(lines.len(), 1);
        let line = &lines[0];
        assert!(close(line[0], line[line.len() - 1]));
        assert!(line.iter().all(|p| (p.distance(c) - r).abs() < 1e-3));
    }

    #[test]
    fn two_overlapping_discs_leave_no_sample_inside_the_other() {
        let r = 40.0;
        let cs = [ScreenPoint::new(0.0, 0.0), ScreenPoint::new(r, 0.0)];
        let lines = union_outline(&cs, r);
        assert_eq!(lines.len(), 1);
        assert!(lines[0][0].distance(lines[0][lines[0].len() - 1]) < 1e-3);
        assert!(lines.iter().flatten().all(|p| cs.iter().all(|c| c.distance(*p) >= r * (1.0 - 1e-3))));
    }

    #[test]
    fn a_stroke_adds_points_a_quarter_radius_apart() {
        let (last, r) = (ScreenPoint::new(100.0, 100.0), 40.0);
        let at = |dx: f32| ScreenPoint::new(100.0 + dx, 100.0);
        assert!(!adds_point(last, last, r, false));
        assert!(!adds_point(last, at(9.0), r, false));
        assert!(adds_point(last, at(10.0), r, false));
        assert!(!adds_point(last, at(4.9), r, true));
        assert!(adds_point(last, at(5.0), r, true));
    }

    #[test]
    fn eye_pin_under_prefers_the_selected_eye_then_the_nearest() {
        let centres = [ScreenPoint::new(40.0, 40.0), ScreenPoint::new(48.0, 40.0)];
        let q = ScreenPoint::new(41.0, 40.0);
        assert_eq!(eye_pin_under(&centres, None, q), Some(0));
        assert_eq!(eye_pin_under(&centres, Some(1), q), Some(1));
        assert_eq!(eye_pin_under(&centres, None, ScreenPoint::new(200.0, 200.0)), None);
    }

    #[test]
    fn hostile_input_gives_an_empty_or_finite_outline() {
        for r in [0.0, -3.0, f32::NAN, f32::INFINITY] {
            assert!(union_outline(&[ScreenPoint::new(1.0, 1.0)], r).is_empty());
        }
        let lines = union_outline(&[ScreenPoint::new(f32::NAN, 0.0), ScreenPoint::new(5.0, 5.0), ScreenPoint::new(f32::INFINITY, 1.0)], 10.0);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].iter().all(|p| p.finite()));
    }
}
