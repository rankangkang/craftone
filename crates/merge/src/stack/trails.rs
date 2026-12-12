//! Short, local interpolation between consecutive exposures.
//! Mark disappearing and arriving bright samples with opposite signs.
//! Reciprocal matches avoid drawing fans through crowded areas.
use crate::align::luma;
use lightcraft_raster::Rgb32f;
use rayon::prelude::*;

fn nearest(changes: &[f32], w: usize, i: usize, radius: usize) -> Option<usize> {
    let (x, y) = (i % w, i / w);
    let old = changes[i];
    let mut best = None;
    let mut distance = radius * radius + 1;
    for v in y.saturating_sub(radius)..=(y + radius).min(changes.len() / w - 1) {
        for u in x.saturating_sub(radius)..=(x + radius).min(w - 1) {
            let j = v * w + u;
            let target = changes[j];
            if target == 0.0 || target.is_sign_positive() == old.is_sign_positive() || !(0.5..=2.0).contains(&(-target / old)) {
                continue;
            }
            let d = x.abs_diff(u).pow(2) + y.abs_diff(v).pow(2);
            if d < distance {
                distance = d;
                best = Some(j);
            } else if d == distance {
                best = None;
            }
        }
    }
    best
}

pub(super) fn bridge(out: &mut Rgb32f, prev: &Rgb32f, now: &Rgb32f, gap: u8, retention: f32, marks: &[usize]) {
    let w = out.width;
    let radius = usize::from(gap) + 1;
    let changes: Vec<f32> = prev
        .data
        .par_iter()
        .zip(&now.data)
        .map(|(&a, &b)| {
            let (a, b) = (luma(a), luma(b));
            if (a - b).abs() <= (0.25 * a.max(b)).max(0.0005) {
                0.0
            } else if a > b {
                a.max(0.0)
            } else {
                -b.max(0.0)
            }
        })
        .collect();
    for (i, &old) in changes.iter().enumerate() {
        if old <= 0.0 || marks.get(i).is_some_and(|&v| v != 0) {
            continue;
        }
        let Some(j) = nearest(&changes, w, i, radius) else { continue };
        let (x, y) = (i % w, i / w);
        let (u, v) = (j % w, j / w);
        let n = x.abs_diff(u).max(y.abs_diff(v));
        if n < 2 || marks.get(j).is_some_and(|&v| v != 0) || nearest(&changes, w, j, radius) != Some(i) {
            continue;
        }
        let (a, b) = (prev.data[i], now.data[j]);
        // Reject unrelated colors. Match in the same linear space as fusion.
        if (0..3).any(|c| (a[c] / old - b[c] / (-changes[j])).abs() > 0.4) {
            continue;
        }
        for k in 1..n {
            let t = k as f32 / n as f32;
            let xx = (x * (n - k) + u * k + n / 2) / n;
            let yy = (y * (n - k) + v * k + n / 2) / n;
            let p = std::array::from_fn(|c| a[c] * retention * (1.0 - t) + b[c] * t);
            if marks.get(yy * w + xx).is_some_and(|&v| v != 0) {
                continue;
            }
            let dest = &mut out.data[yy * w + xx];
            if luma(p) > luma(*dest) {
                *dest = p;
            }
        }
    }
}
