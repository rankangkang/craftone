//! Scene-linear stacks in the geometry of the first photo. Keep a reference
//! descriptor and a running result so focus series need no full-frame cache.
use crate::{Frame, FrameColor, MergeError, Progress, Result, align, check, features};
use lightcraft_raster::{Plane, Rgb32f, blur::gaussian};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    #[default]
    Focus,
    Mean,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Options {
    pub mode: Mode,
    pub align: bool,
}

pub struct Stack {
    pub frame: Frame,
    pub alignments: Vec<align::Alignment>,
}

fn validate(frame: &Frame) -> Result<()> {
    let (w, h) = (frame.width(), frame.height());
    if w == 0 || h == 0 || w.checked_mul(h) != Some(frame.image.data.len()) || !frame.image.data.par_iter().all(|p| p.iter().all(|x| x.is_finite())) {
        return Err(MergeError::Mismatch("Invalid frame size or non-finite stack pixels".into()));
    }
    Ok(())
}

fn compatible(a: &Frame, b: &Frame) -> bool {
    let color = match (&a.color, &b.color) {
        (FrameColor::Camera(x), FrameColor::Camera(y)) => {
            x.color_matrix == y.color_matrix && x.analog_balance == y.analog_balance && a.metadata.model == b.metadata.model
        }
        _ => a.color == b.color,
    };
    (a.width(), a.height(), a.orientation, a.raw) == (b.width(), b.height(), b.orientation, b.raw) && color
}

fn describe(image: &Rgb32f) -> (features::Features, f64) {
    let gain = (0.18 / align::median_luma(image, 1.0)).clamp(0.125, 16.0);
    let (work, scale) = align::work_image(image, gain, align::WORK_EDGE);
    (features::detect(&work, 1600), scale)
}

// Sum-modified Laplacian (Nayar and Nakagawa). Absolute horizontal and
// vertical differences cannot cancel at a saddle. Pool two scales, smooth
// the evidence before weighting and ignore stencils crossing warped edges.
fn focus(image: &Rgb32f, valid: &[bool]) -> Plane {
    let (w, h) = (image.width, image.height);
    let l = image.map(|rgb| align::luma(rgb).max(0.0).sqrt());
    let mut scores = Plane::new(w, h);
    scores.data.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, out) in row.iter_mut().enumerate() {
            let i = y * w + x;
            if !valid[i] {
                continue;
            }
            for (r, gain) in [(1, 1.0), (2, 0.5)] {
                if x < r || y < r || x + r >= w || y + r >= h {
                    continue;
                }
                for d in [r, r * w] {
                    if valid[i - d] && valid[i + d] {
                        *out += gain * (2.0 * l.data[i] - l.data[i - d] - l.data[i + d]).abs();
                    }
                }
            }
        }
    });
    let mut pooled = gaussian(&scores, 2.0);
    pooled.data.par_iter_mut().zip(valid).for_each(|(s, v)| {
        *s = if *v { (*s + 0.002).powi(4) } else { 0.0 };
    });
    pooled
}

fn contribution(mode: Mode, image: &Rgb32f, valid: &[bool]) -> Plane {
    match mode {
        Mode::Focus => focus(image, valid),
        Mode::Mean => Plane::from_fn(image.width, image.height, |x, y| if valid[y * image.width + x] { 1.0 } else { 0.0 }),
    }
}

pub fn combine(count: usize, options: &Options, mut load: impl FnMut(usize) -> Result<Frame>, progress: &Progress) -> Result<Stack> {
    if count < 2 {
        return Err(MergeError::TooFew(count, 2));
    }
    check(progress, 0.0, "Reading reference")?;
    let mut frame = load(0)?;
    validate(&frame)?;
    let reference = options.align.then(|| describe(&frame.image).0);
    let mut alignments = vec![align::Alignment::identity()];
    let mut weights = contribution(options.mode, &frame.image, &vec![true; frame.image.data.len()]);
    for i in 1..count {
        check(progress, i as f32 / count as f32, "Reading stack")?;
        let next = load(i)?;
        validate(&next)?;
        if !compatible(&frame, &next) {
            return Err(MergeError::Mismatch(format!("Photo {} differs in size, orientation or color space", i + 1)));
        }
        let a = if let Some(r) = &reference {
            let (f, s) = describe(&next.image);
            align::align_pair(r, &f, s, frame.width(), frame.height(), i as u64 + 1)
        } else {
            align::Alignment::identity()
        };
        let (img, valid) = if a.model == "identity" { (next.image, vec![true; frame.image.data.len()]) } else { align::warp(&next.image, &a.h) };
        alignments.push(a);
        check(progress, (i as f32 + 0.5) / count as f32, "Combining stack")?;
        let scores = contribution(options.mode, &img, &valid);
        frame.image.data.par_iter_mut().zip(&mut weights.data).enumerate().for_each(|(j, (p, total))| {
            let score = scores.data[j];
            *total += score;
            let mix = score / *total;
            for (a, b) in p.iter_mut().zip(img.data[j]) {
                *a += (b - *a) * mix;
            }
        });
    }
    if let Some(wb) = frame.wb_multipliers {
        frame.color.set_as_shot_multipliers(wb);
    }
    check(progress, 1.0, "Finishing stack")?;
    Ok(Stack { frame, alignments })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mean_reduces_zero_mean_noise_without_clipping_highlights() {
        let base = |x: usize| if x.is_multiple_of(2) { 0.1 } else { 1.5 };
        let result = combine(
            4,
            &Options { mode: Mode::Mean, align: false },
            |i| Ok(Frame::from_linear_rec2020(Rgb32f::from_fn(24, 16, |x, y| [base(x) + [-0.2, 0.4, 0.1, -0.3][(x + y + i) % 4]; 3]), None)),
            &crate::no_progress,
        )
        .unwrap();
        assert!(result.frame.image.data.iter().enumerate().all(|(x, p)| (p[0] - base(x)).abs() < 1e-6));
    }

    #[test]
    fn focus_recovers_opposite_sharp_regions_and_preserves_flat_tones() {
        // Original synthetic stripes, the opposite half defocused to their mean.
        let result = combine(
            2,
            &Options::default(),
            |i| {
                Ok(Frame::from_linear_rec2020(
                    Rgb32f::from_fn(96, 32, |x, _| {
                        let sharp = (x < 48) == (i == 0) && !(40..56).contains(&x);
                        [if sharp { if x % 4 < 2 { 0.9 } else { 0.1 } } else { 0.5 }; 3]
                    }),
                    None,
                ))
            },
            &crate::no_progress,
        )
        .unwrap();
        let p = |x| result.frame.image.get(x, 10)[1];
        assert!(p(20) - p(22) > 0.7 && p(76) - p(78) > 0.7);
        assert!((p(48) - 0.5).abs() < 0.001);
    }

    #[test]
    fn rejects_size_changes_and_stops_before_reading_the_next_photo() {
        let frame = |w| Frame::from_linear_rec2020(Rgb32f::new(w, 16), None);
        assert!(matches!(combine(2, &Options::default(), |i| Ok(frame(16 + i)), &crate::no_progress), Err(MergeError::Mismatch(_))));
        let mut reads = 0;
        let result = combine(
            10,
            &Options::default(),
            |_| {
                reads += 1;
                Ok(frame(16))
            },
            &|f, _| f == 0.0,
        );
        assert!(matches!(result, Err(MergeError::Cancelled)) && reads == 1);
    }
}
