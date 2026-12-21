//! Lens Blur focus-ellipse geometry, brush snapshots and typed intents.

use super::{InteractionOwner, Point, ScreenPoint};
use crate::PhotoRef;

/// Smallest and largest focus-shape radius in long-edge units.
pub const MIN_RADIUS: f64 = 0.02;
/// Smallest and largest focus-shape radius in long-edge units.
pub const MAX_RADIUS: f64 = 1.0;

/// A fixed focus ellipse in normalized displayed-photo coordinates, with radii in long-edge units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FocusEllipse {
    pub center: Point,
    pub rx: f64,
    pub ry: f64,
}

impl FocusEllipse {
    pub fn sanitized(self) -> Self {
        let r = |v: f64, default: f64| if v.is_finite() { v.clamp(MIN_RADIUS, MAX_RADIUS) } else { default };
        let c = |v: f64| if v.is_finite() { v.clamp(-1.0, 2.0) } else { 0.5 };
        Self { center: Point::new(c(self.center.x), c(self.center.y)), rx: r(self.rx, 0.22), ry: r(self.ry, 0.22) }
    }
}

/// Which part of the focus ellipse a pointer grabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Move,
    Width,
    Height,
}

impl Handle {
    pub const fn id(self) -> u8 {
        match self {
            Self::Move => 0,
            Self::Width => 1,
            Self::Height => 2,
        }
    }

    pub fn from_id(id: u8) -> Option<Self> {
        match id {
            0 => Some(Self::Move),
            1 => Some(Self::Width),
            2 => Some(Self::Height),
            _ => None,
        }
    }
}

/// Read-only Lens Blur focus-shape snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeSnapshot {
    pub photo: PhotoRef,
    pub library_generation: u64,
    pub revision: u64,
    pub area: Option<FocusEllipse>,
}

/// Read-only Lens Blur refinement-brush snapshot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BrushMode {
    Focus,
    Blur,
}

/// The Lens Blur brush state supplied by the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushSnapshot {
    pub photo: PhotoRef,
    pub library_generation: u64,
    pub revision: u64,
    pub mode: BrushMode,
    pub size: f64,
    pub feather: f64,
    pub flow: f64,
    pub amount: f64,
    pub auto_mask: bool,
    pub pressure: bool,
}

/// Lens Blur brush controls supplied by the host each pass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushSettings {
    pub mode: BrushMode,
    pub size: f64,
    pub feather: f64,
    pub flow: f64,
    pub amount: f64,
    pub auto_mask: bool,
    pub pressure: bool,
}

/// The normalized points of an upright ellipse drawn in long-edge units.
pub fn ellipse_points(area: FocusEllipse, long: (f64, f64), samples: usize) -> Vec<Point> {
    let n = samples.max(3);
    (0..n)
        .map(|i| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            Point::new(area.center.x + area.rx * a.cos() * long.0, area.center.y + area.ry * a.sin() * long.1)
        })
        .collect()
}

/// The focus shape's screen outline.
pub fn outline(area: FocusEllipse, long: (f64, f64), samples: usize, screen: impl Fn(Point) -> ScreenPoint) -> Vec<ScreenPoint> {
    ellipse_points(area, long, samples).into_iter().map(screen).collect()
}

/// The screen positions of the centre pin and its width and height handles.
pub fn handles(area: FocusEllipse, long: (f64, f64), screen: impl Fn(Point) -> ScreenPoint) -> (ScreenPoint, ScreenPoint, ScreenPoint) {
    (
        screen(area.center),
        screen(Point::new(area.center.x + area.rx * long.0, area.center.y)),
        screen(Point::new(area.center.x, area.center.y + area.ry * long.1)),
    )
}

/// Which focus handle `q` grabs: the edge handles win, then the centre pin or anywhere inside.
pub fn hit(area: FocusEllipse, long: (f64, f64), at: (ScreenPoint, ScreenPoint, ScreenPoint), q: ScreenPoint, norm: Point) -> Option<Handle> {
    let (center, width, height) = at;
    if q.distance(width) < 10.0 {
        return Some(Handle::Width);
    }
    if q.distance(height) < 10.0 {
        return Some(Handle::Height);
    }
    let ex = (norm.x - area.center.x) / (area.rx * long.0).max(1e-9);
    let ey = (norm.y - area.center.y) / (area.ry * long.1).max(1e-9);
    (q.distance(center) < 10.0 || (ex.is_finite() && ey.is_finite() && ex * ex + ey * ey <= 1.0)).then_some(Handle::Move)
}

/// Apply one drag to the focus shape. `press` is where the gesture went down in normalized
/// coordinates; `now` is the current pointer. The result is sanitized.
pub fn update(original: FocusEllipse, handle: Handle, press: Point, now: Point, long: (f64, f64)) -> FocusEllipse {
    let moved = match handle {
        Handle::Move => FocusEllipse { center: Point::new(original.center.x + now.x - press.x, original.center.y + now.y - press.y), ..original },
        Handle::Width => FocusEllipse { rx: (now.x - original.center.x).abs() / long.0.max(1e-9), ..original },
        Handle::Height => FocusEllipse { ry: (now.y - original.center.y).abs() / long.1.max(1e-9), ..original },
    };
    moved.sanitized()
}

/// The visible brush radius and its hard inner edge, in screen points.
pub fn brush_radii(size: f64, feather: f64, long: f64) -> (f32, f32) {
    let outer = (size * long) as f32;
    let hard = outer * (1.0 - (feather / 100.0).clamp(0.0, 1.0) as f32).max(0.05);
    (outer, hard)
}

/// The interaction state of one focus-shape drag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeGesture {
    pub photo: PhotoRef,
    pub handle: Handle,
    pub original: FocusEllipse,
    pub owner: Option<InteractionOwner>,
}

/// Typed Lens Blur canvas intents.
#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    BeginShape {
        photo: PhotoRef,
    },
    UpdateShape {
        photo: PhotoRef,
        owner: Option<InteractionOwner>,
        area: FocusEllipse,
    },
    EndShape {
        photo: PhotoRef,
        owner: Option<InteractionOwner>,
    },
    BrushStroke {
        photo: PhotoRef,
        owner: Option<InteractionOwner>,
        mode: BrushMode,
        points: Vec<Point>,
        size: f64,
        feather: f64,
        flow: f64,
        amount: f64,
        erase: bool,
        auto_mask: bool,
        pressure: Vec<f32>,
    },
}

impl Intent {
    pub fn photo(&self) -> PhotoRef {
        match self {
            Self::BeginShape { photo } | Self::UpdateShape { photo, .. } | Self::EndShape { photo, .. } | Self::BrushStroke { photo, .. } => *photo,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(p: Point) -> ScreenPoint {
        ScreenPoint::new(100.0 + p.x as f32 * 200.0, 100.0 + p.y as f32 * 200.0)
    }

    #[test]
    fn focus_handles_hit_edges_pin_and_inside() {
        let area = FocusEllipse { center: Point::new(0.5, 0.5), rx: 0.2, ry: 0.15 };
        let long = (1.0, 1.0);
        let at = handles(area, long, screen);
        assert_eq!(hit(area, long, at, at.1 + ScreenPoint::new(2.0, 1.0), Point::new(0.7, 0.5)), Some(Handle::Width));
        assert_eq!(hit(area, long, at, at.2, Point::new(0.5, 0.65)), Some(Handle::Height));
        assert_eq!(hit(area, long, at, at.0, Point::new(0.5, 0.5)), Some(Handle::Move));
        assert_eq!(hit(area, long, at, screen(Point::new(0.55, 0.52)), Point::new(0.55, 0.52)), Some(Handle::Move));
        assert_eq!(hit(area, long, at, screen(Point::new(0.9, 0.9)), Point::new(0.9, 0.9)), None);
    }

    #[test]
    fn focus_drag_moves_resizes_and_sanitizes() {
        let area = FocusEllipse { center: Point::new(0.5, 0.5), rx: 0.22, ry: 0.22 };
        let moved = update(area, Handle::Move, Point::new(0.5, 0.5), Point::new(0.6, 0.45), (1.0, 1.0));
        assert!((moved.center.x - 0.6).abs() < 1e-9 && (moved.center.y - 0.45).abs() < 1e-9);
        assert_eq!((moved.rx, moved.ry), (area.rx, area.ry));
        let wide = update(area, Handle::Width, Point::new(0.5, 0.5), Point::new(0.8, 0.5), (1.0, 1.0));
        assert!((wide.rx - 0.3).abs() < 1e-9);
        let tiny = update(area, Handle::Height, Point::new(0.5, 0.5), Point::new(0.5, 0.5), (1.0, 1.0));
        assert_eq!(tiny.ry, MIN_RADIUS);
    }

    #[test]
    fn ellipse_outline_stays_on_the_focus_shape() {
        let area = FocusEllipse { center: Point::new(0.5, 0.5), rx: 0.2, ry: 0.1 };
        let pts = ellipse_points(area, (1.0, 1.0), 72);
        assert_eq!(pts.len(), 72);
        for p in pts {
            let x = (p.x - 0.5) / 0.2;
            let y = (p.y - 0.5) / 0.1;
            assert!((x * x + y * y - 1.0).abs() < 1e-9);
        }
    }
}
