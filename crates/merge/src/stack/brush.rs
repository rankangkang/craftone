//! Source decisions in upright, normalized reference coordinates. Rasterize
//! only the footprint of each segment. Source indices in recipes are one-based.
use crate::{Frame, MergeError, Result};
use lightcraft_geom::Orientation;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    #[default]
    Keep,
    Exclude,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stroke {
    pub source: usize,
    pub action: Action,
    /// Fraction of the shorter side of the image.
    pub radius: f32,
    pub points: Vec<[f32; 2]>,
}

pub(super) fn validate(strokes: &[Stroke], active: &[usize]) -> Result<()> {
    let mut remaining = 65536usize;
    for s in strokes {
        if s.source == 0
            || active.binary_search(&(s.source - 1)).is_err()
            || s.points.is_empty()
            || s.points.len() > remaining
            || !(0.0 < s.radius && s.radius <= 0.5)
            || !s.points.iter().flatten().all(|v| (0.0..=1.0).contains(v))
        {
            return Err(MergeError::Mismatch("Check the painted source, radius and points. Use active sources and at most 65536 points.".into()));
        }
        remaining -= s.points.len();
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Geometry {
    orientation: Orientation,
    w: usize,
    h: usize,
}
impl Geometry {
    fn point(self, [x, y]: [f32; 2]) -> [f32; 2] {
        let (x, y) = self.orientation.inverse().map(f64::from(x), f64::from(y), 1.0, 1.0);
        [x as f32 * self.w as f32, y as f32 * self.h as f32]
    }

    fn raster(self, s: &Stroke, mut visit: impl FnMut(usize)) {
        let r = (s.radius * self.w.min(self.h) as f32).max(0.75);
        let mut a = self.point(s.points[0]);
        for &pt in &s.points {
            let b = self.point(pt);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let inv = 1.0 / (dx * dx + dy * dy).max(1e-12);
            let x0 = (a[0].min(b[0]) - r) as usize;
            let x1 = ((a[0].max(b[0]) + r).ceil() as usize).min(self.w);
            let y0 = (a[1].min(b[1]) - r) as usize;
            let y1 = ((a[1].max(b[1]) + r).ceil() as usize).min(self.h);
            for y in y0..y1 {
                for x in x0..x1 {
                    let (u, v) = (x as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1]);
                    let t = ((u * dx + v * dy) * inv).clamp(0.0, 1.0);
                    if (u - t * dx).powi(2) + (v - t * dy).powi(2) <= r * r {
                        visit(y * self.w + x);
                    }
                }
            }
            a = b;
        }
    }
}

pub(super) struct Masks<'a> {
    geometry: Geometry,
    strokes: &'a [Stroke],
    // 0 = automatic, MAX = an exclusion, otherwise the preferred source.
    pub marks: Vec<usize>,
}
impl<'a> Masks<'a> {
    pub fn new(frame: &Frame, strokes: &'a [Stroke]) -> Self {
        let geometry = Geometry { orientation: frame.orientation, w: frame.width(), h: frame.height() };
        let mut marks = if strokes.is_empty() { Vec::new() } else { vec![0; frame.image.data.len()] };
        for stroke in strokes {
            geometry.raster(stroke, |i| match stroke.action {
                Action::Keep => marks[i] = stroke.source,
                Action::Exclude if marks[i] == 0 => marks[i] = usize::MAX,
                _ => {}
            });
        }
        Self { geometry, strokes, marks }
    }

    pub fn apply(&self, index: usize, valid: &mut [bool]) {
        let source = index + 1;
        for (v, &mark) in valid.iter_mut().zip(&self.marks) {
            *v &= mark == 0 || mark == usize::MAX || mark == source;
        }
        for stroke in self.strokes.iter().filter(|s| s.action == Action::Exclude && s.source == source) {
            self.geometry.raster(stroke, |i| valid[i] = false);
        }
    }
}
