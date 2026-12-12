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
    RobustMean,
    Median,
    Add,
    Lighten,
    Darken,
    Screen,
    StarTrails,
}

pub const MAX_TRAIL_FRAMES: usize = 2048;
pub mod brush;
mod trails;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Options {
    pub mode: Mode,
    pub align: bool,
    /// One-based source position. The dark frame never votes.
    pub dark_frame: Option<usize>,
    pub gap_pixels: u8,
    pub trail_decay: u8,
    pub strokes: Vec<brush::Stroke>,
    pub disabled: Vec<usize>,
}

pub struct Stack {
    pub frame: Frame,
    pub alignments: Vec<align::Alignment>,
    pub used: Vec<usize>,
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

impl Mode {
    pub fn needs_samples(self) -> bool {
        matches!(self, Self::RobustMean | Self::Median)
    }

    pub fn check_memory(self, count: usize, pixels: usize, budget: usize) -> Result<()> {
        // Includes the current frame, an alignment warp and scratch for decoding/encoding.
        let stride = if self.needs_samples() { count.saturating_mul(13).saturating_add(72) } else { 84 };
        if pixels.saturating_mul(stride) > budget {
            return Err(MergeError::Mismatch("This stack exceeds available merge memory. Use smaller images or fewer frames.".into()));
        }
        Ok(())
    }
}

fn median(v: &mut [f32]) -> f32 {
    v.sort_unstable_by(f32::total_cmp);
    let high = v.len() / 2;
    0.5 * v[high] + 0.5 * v[(v.len() - 1) / 2]
}

// One pass of symmetric rejection about the median. Only valid pixels
// participate, including for the count at a partially covered border.
fn robust_mean(values: &mut [f32], scratch: &mut Vec<f32>) -> f32 {
    let center = median(values);
    if values.len() < 3 {
        return center;
    }
    scratch.clear();
    scratch.extend(values.iter().map(|x| (x - center).abs()));
    let threshold = (3.0 * 1.4826 * median(scratch)).max(1e-6);
    let (sum, n) = values.iter().filter(|&&x| (x - center).abs() <= threshold).fold((0.0f64, 0usize), |(s, n), &v| (s + f64::from(v), n + 1));
    if n == 0 { center } else { (sum / n as f64) as f32 }
}

fn reduce(mode: Mode, image: &mut Rgb32f, reference_valid: &[bool], frames: &[(Rgb32f, Vec<bool>)], progress: &Progress) -> Result<()> {
    let n = image.data.len();
    // Keep the source order statistic buffers on each worker and check
    // cancellation between bands. Do not allocate scratch for each pixel.
    let band = image.width * 64;
    for (k, rows) in image.data.chunks_mut(band).enumerate() {
        check(progress, 0.55 + 0.45 * ((k * band) as f32 / n as f32), if mode == Mode::Median { "Finding median" } else { "Rejecting outliers" })?;
        rows.par_iter_mut().enumerate().for_each_init(
            || (Vec::new(), Vec::new()),
            |(v, scratch), (j, p)| {
                let i = k * band + j;
                for (c, out) in p.iter_mut().enumerate() {
                    v.clear();
                    if reference_valid[i] {
                        v.push(*out);
                    }
                    v.extend(frames.iter().filter(|(_, valid)| valid[i]).map(|(img, _)| img.data[i][c]));
                    *out = if mode == Mode::Median { median(v) } else { robust_mean(v, scratch) };
                }
            },
        );
    }
    Ok(())
}

fn contribution(mode: Mode, image: &Rgb32f, valid: &[bool]) -> Plane {
    match mode {
        Mode::Focus => focus(image, valid),
        _ => Plane::from_fn(image.width, image.height, |x, y| if valid[y * image.width + x] { 1.0 } else { 0.0 }),
    }
}

fn calibrate(image: &mut Frame, dark: &Frame) -> Result<()> {
    let m = &image.metadata;
    let d = &dark.metadata;
    let model = m.model.as_deref().is_some_and(|s| !s.trim().is_empty()) && m.model == d.model && m.make == d.make;
    let shutter = m.exposure_time.zip(d.exposure_time).is_some_and(|(x, y)| x > 0.0 && y > 0.0 && (x / y - 1.0).abs() < 0.001);
    if !compatible(image, dark) || !model || m.serial_number != d.serial_number || !shutter || m.iso.unwrap_or(0) == 0 || m.iso != d.iso {
        return Err(MergeError::Mismatch(
            "Dark calibration requires matching camera, size, orientation, color, ISO and exposure time with metadata".into(),
        ));
    }
    image.image.data.par_iter_mut().zip(&dark.image.data).for_each(|(light, black)| {
        for (p, b) in light.iter_mut().zip(black) {
            *p -= b.max(0.0);
        }
    });
    Ok(())
}

impl Options {
    pub fn light_indices(&self, total: usize) -> Result<Vec<usize>> {
        if self.trail_decay > 100 || (self.trail_decay > 0 && self.mode != Mode::StarTrails) {
            return Err(MergeError::Mismatch("Trail decay requires star trails and a percentage from 0 to 100".into()));
        }
        if self.gap_pixels > 8 || (self.gap_pixels > 0 && self.mode != Mode::StarTrails) {
            return Err(MergeError::Mismatch("Gap filling requires star trails and a gap of 0 to 8 pixels".into()));
        }
        if self.dark_frame.is_some_and(|i| i == 0 || i > total) {
            return Err(MergeError::Mismatch("Select a dark frame in the source list".into()));
        }
        let disabled: std::collections::HashSet<_> = self.disabled.iter().copied().collect();
        if disabled.len() != self.disabled.len() || disabled.iter().any(|&i| i == 0 || i > total || Some(i) == self.dark_frame) {
            return Err(MergeError::Mismatch("Disable a light frame only once, using its number from the source list".into()));
        }
        let count = total - usize::from(self.dark_frame.is_some()) - disabled.len();
        if self.mode == Mode::StarTrails {
            if self.align {
                return Err(MergeError::Mismatch("Turn off alignment to preserve star motion".into()));
            }
            if count > MAX_TRAIL_FRAMES {
                return Err(MergeError::Mismatch(format!("Use at most {MAX_TRAIL_FRAMES} star trail frames")));
            }
        }
        let minimum = if self.mode == Mode::RobustMean { 3 } else { 2 };
        if count < minimum {
            return Err(MergeError::TooFew(count, minimum));
        }
        let indices: Vec<_> = (0..total).filter(|i| self.dark_frame != Some(i + 1)).collect();
        brush::validate(&self.strokes, &indices)?;
        Ok(indices.into_iter().filter(|i| !disabled.contains(&(i + 1))).collect())
    }
}

pub fn combine(count: usize, options: &Options, load: impl FnMut(usize) -> Result<Frame>, progress: &Progress) -> Result<Stack> {
    combine_with(count, options, load, progress, |_| Ok(()))
}

/// Observe each cumulative star-trail image, including the first exposure.
pub fn combine_with(
    count: usize,
    options: &Options,
    mut load: impl FnMut(usize) -> Result<Frame>,
    progress: &Progress,
    mut observe: impl FnMut(&Frame) -> Result<()>,
) -> Result<Stack> {
    let used = options.light_indices(count)?;
    let count = used.len();
    check(progress, 0.0, "Reading reference")?;
    let dark = if let Some(n) = options.dark_frame {
        let d = load(n - 1)?;
        validate(&d)?;
        Some(d)
    } else {
        None
    };
    let mut read = |index| -> Result<Frame> {
        let mut f = load(index)?;
        validate(&f)?;
        if let Some(d) = &dark {
            calibrate(&mut f, d)?;
        }
        Ok(f)
    };
    let mut frame = read(used[0])?;
    let reference = options.align.then(|| describe(&frame.image).0);
    let active_strokes: std::borrow::Cow<'_, [brush::Stroke]> = if options.disabled.is_empty() {
        std::borrow::Cow::Borrowed(&options.strokes)
    } else {
        std::borrow::Cow::Owned(options.strokes.iter().filter(|s| used.binary_search(&(s.source - 1)).is_ok()).cloned().collect())
    };
    let masks = brush::Masks::new(&frame, &active_strokes);
    let mut reference_valid = vec![true; frame.image.data.len()];
    masks.apply(used[0], &mut reference_valid);
    let mut covered = reference_valid.clone();
    if !masks.marks.is_empty() {
        for (p, ok) in frame.image.data.iter_mut().zip(&reference_valid) {
            if !*ok {
                *p = [0.0; 3];
            }
        }
    }
    if options.mode == Mode::StarTrails {
        observe(&frame)?;
    }
    let mut previous = (options.gap_pixels > 0).then(|| frame.image.clone());
    let mut alignments = vec![align::Alignment::identity()];
    let sample = options.mode.needs_samples();
    let mut frames = Vec::new();
    let span = if sample { 0.55 } else { 1.0 };
    let blend = matches!(options.mode, Mode::Add | Mode::Lighten | Mode::Darken | Mode::Screen);
    let mut weights = if sample || blend || options.mode == Mode::StarTrails {
        Plane::new(0, 0)
    } else {
        contribution(options.mode, &frame.image, &reference_valid)
    };
    for (i, &index) in used.iter().enumerate().skip(1) {
        check(progress, span * i as f32 / count as f32, "Reading stack")?;
        let next = read(index)?;
        if !compatible(&frame, &next) {
            return Err(MergeError::Mismatch(format!("Photo {} differs in size, orientation or color space", index + 1)));
        }
        let a = if let Some(r) = &reference {
            let (f, s) = describe(&next.image);
            align::align_pair(r, &f, s, frame.width(), frame.height(), i as u64 + 1)
        } else {
            align::Alignment::identity()
        };
        let (mut img, mut valid) =
            if a.model == "identity" { (next.image, vec![true; frame.image.data.len()]) } else { align::warp(&next.image, &a.h) };
        alignments.push(a);
        check(progress, span * (i as f32 + 0.5) / count as f32, "Combining stack")?;
        if !masks.marks.is_empty() {
            masks.apply(index, &mut valid);
            for (j, ok) in valid.iter_mut().enumerate() {
                if !*ok {
                    img.data[j] = [0.0; 3];
                } else if !covered[j] {
                    if blend && options.mode != Mode::Add {
                        frame.image.data[j] = img.data[j];
                        *ok = false;
                    }
                    covered[j] = true;
                }
            }
        }
        if sample {
            frames.push((img, valid));
            continue;
        }
        if options.mode == Mode::StarTrails {
            let retention = 1.0 - f32::from(options.trail_decay) * 0.01;
            frame.image.data.par_iter_mut().zip(&img.data).enumerate().for_each(|(j, (out, p))| {
                if !valid[j] {
                    return;
                }
                *out = out.map(|c| c * retention);
                if masks.marks.get(j) == Some(&(index + 1)) || align::luma(*p) > align::luma(*out) {
                    *out = *p;
                }
            });
            if let Some(prev) = previous.as_mut() {
                trails::bridge(&mut frame.image, prev, &img, options.gap_pixels, retention, &masks.marks);
                *prev = img;
            }
            observe(&frame)?;
            continue;
        }
        if blend {
            frame.image.data.par_iter_mut().enumerate().for_each(|(j, p)| {
                if valid[j] {
                    for (a, b) in p.iter_mut().zip(img.data[j]) {
                        *a = match options.mode {
                            Mode::Lighten => a.max(b),
                            Mode::Darken => a.min(b),
                            Mode::Screen => 1.0 - (1.0 - a.clamp(0.0, 1.0)) * (1.0 - b.clamp(0.0, 1.0)),
                            _ => *a + b,
                        };
                    }
                }
            });
            continue;
        }
        let scores = contribution(options.mode, &img, &valid);
        frame.image.data.par_iter_mut().zip(&mut weights.data).enumerate().for_each(|(j, (p, total))| {
            let score = scores.data[j];
            if score == 0.0 {
                return;
            }
            *total += score;
            let mix = score / *total;
            for (a, b) in p.iter_mut().zip(img.data[j]) {
                *a += (b - *a) * mix;
            }
        });
    }
    if covered.contains(&false) {
        return Err(MergeError::Mismatch("The source brush left pixels without a usable source. Revise the strokes or alignment.".into()));
    }
    if sample {
        reduce(options.mode, &mut frame.image, &reference_valid, &frames, progress)?;
    }
    validate(&frame)?;
    if let Some(wb) = frame.wb_multipliers {
        frame.color.set_as_shot_multipliers(wb);
    }
    check(progress, 1.0, "Finishing stack")?;
    Ok(Stack { frame, alignments, used })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(mode: Mode, colors: &[[f32; 3]]) -> [f32; 3] {
        combine(
            colors.len(),
            &Options { mode, align: false, ..Default::default() },
            |i| Ok(Frame::from_linear_rec2020(Rgb32f::from_fn(4, 4, |_, _| colors[i]), None)),
            &crate::no_progress,
        )
        .unwrap()
        .frame
        .image
        .get(1, 1)
    }

    #[test]
    fn disabled_frames_are_not_read_and_their_brushwork_is_suspended() {
        let mut opts = Options {
            mode: Mode::Mean,
            disabled: vec![1],
            strokes: vec![brush::Stroke { source: 1, action: brush::Action::Keep, radius: 0.15, points: vec![[0.5, 0.5]] }],
            ..Default::default()
        };
        let frame = |i: usize| Ok(Frame::from_linear_rec2020(Rgb32f::from_fn(32, 32, |_, _| [[0.9, 0.2, 0.4][i]; 3]), None));
        let partial = combine(
            3,
            &opts,
            |i| {
                assert_ne!(i, 0);
                frame(i)
            },
            &crate::no_progress,
        )
        .unwrap();
        assert_eq!(partial.used, [1, 2]);
        assert_eq!(partial.frame.image.get(16, 16), partial.frame.image.get(0, 0));
        opts.disabled.clear();
        let full = combine(3, &opts, frame, &crate::no_progress).unwrap();
        assert!(full.frame.image.get(16, 16)[1] > full.frame.image.get(0, 0)[1]);
        for invalid in [vec![2, 3], vec![1, 1], vec![4], vec![0]] {
            opts.disabled = invalid;
            assert!(combine(3, &opts, |_| panic!("invalid configuration should not read files"), &crate::no_progress).is_err());
        }
    }

    #[test]
    fn source_brush_applies_before_reduction_in_upright_coordinates() {
        use brush::{Action, Stroke};
        let keep = Stroke { source: 2, action: Action::Keep, radius: 0.05, points: vec![[0.25, 0.2], [0.25, 0.8]] };
        let exclude = Stroke { source: 1, action: Action::Exclude, radius: 0.08, points: vec![[0.75, 0.5]] };
        let frame = |i: usize| {
            let mut f = Frame::from_linear_rec2020(Rgb32f::from_fn(80, 40, |_, _| [[0.8, 0.1, 0.35][i]; 3]), None);
            f.orientation = lightcraft_geom::Orientation::Rotate90;
            Ok(f)
        };
        for mode in [Mode::Mean, Mode::RobustMean, Mode::Median, Mode::Focus, Mode::Add, Mode::Lighten, Mode::Darken, Mode::Screen, Mode::StarTrails]
        {
            let opts = Options { mode, strokes: vec![keep.clone(), exclude.clone()], ..Default::default() };
            let image = combine(3, &opts, frame, &crate::no_progress).unwrap().frame.image;
            assert!((image.get(40, 30)[0] - 0.1).abs() < 1e-6, "{mode:?}");
            let other = combine(
                2,
                &Options { mode: if mode == Mode::RobustMean { Mode::Mean } else { mode }, ..Default::default() },
                |i| frame(i + 1),
                &crate::no_progress,
            )
            .unwrap();
            let at = image.get(40, 10)[0];
            assert!((at - other.frame.image.get(40, 10)[0]).abs() < 1e-5, "{mode:?} {at}");
        }
        let conflict = Stroke { action: Action::Exclude, ..keep.clone() };
        assert!(combine(3, &Options { strokes: vec![keep, conflict], ..Default::default() }, frame, &crate::no_progress).is_err());
    }

    #[test]
    fn comet_decay_dims_older_samples_while_stationary_background_is_replenished() {
        let stack = |trail_decay| {
            combine(
                3,
                &Options { mode: Mode::StarTrails, trail_decay, gap_pixels: 1, ..Default::default() },
                |i| {
                    Ok(Frame::from_linear_rec2020(
                        Rgb32f::from_fn(12, 8, |x, y| if x == 2 + i * 2 && y == 3 { [1.0, 0.7, 0.3] } else { [0.01; 3] }),
                        None,
                    ))
                },
                &crate::no_progress,
            )
            .unwrap()
            .frame
            .image
        };
        let normal = stack(0);
        let faded = stack(30);
        assert_eq!(normal.get(2, 3), normal.get(6, 3));
        assert_eq!(normal.get(6, 3), faded.get(6, 3));
        assert!((2..6).all(|x| faded.get(x, 3)[0] < faded.get(x + 1, 3)[0]));
        assert_eq!(normal.get(5, 2), faded.get(5, 2));
    }

    #[test]
    fn trail_gap_only_connects_reciprocal_motion_within_range() {
        let image = |gap_pixels| {
            combine(
                2,
                &Options { mode: Mode::StarTrails, gap_pixels, ..Default::default() },
                |i| {
                    Ok(Frame::from_linear_rec2020(
                        Rgb32f::from_fn(24, 12, |x, y| {
                            let hit = (y == 2 && x == 3 + i * 4) || (y == 8 && x == 3 + i * 10) || (y == 2 && (x == 16 || x == 20));
                            [if hit { 0.9 } else { 0.02 }; 3]
                        }),
                        None,
                    ))
                },
                &crate::no_progress,
            )
            .unwrap()
            .frame
            .image
        };
        let plain = image(0);
        let filled = image(3);
        assert!(filled.get(5, 2)[0] > plain.get(5, 2)[0]);
        for (x, y) in [(8, 8), (18, 2), (5, 1)] {
            assert_eq!(filled.get(x, y), plain.get(x, y));
        }
    }

    #[test]
    fn subtracts_dark_in_sensor_coordinates_and_refuses_mismatched_or_unknown_capture() {
        let options = Options { mode: Mode::Mean, dark_frame: Some(1), ..Default::default() };
        let source = |i: usize| {
            let mut frame = Frame::from_linear_rec2020(
                Rgb32f::from_fn(8, 8, |x, y| {
                    let hot = if (x, y) == (3, 4) { 0.6 } else { 0.0 };
                    [hot + 0.1 * i as f32; 3]
                }),
                None,
            );
            frame.metadata.model = Some("Test sensor".into());
            frame.metadata.serial_number = Some("synthetic".into());
            frame.metadata.iso = Some(800);
            frame.metadata.exposure_time = Some(30.0);
            frame
        };
        let calibrated = combine(3, &options, |i| Ok(source(i)), &crate::no_progress).unwrap();
        let img = &calibrated.frame.image;
        assert_eq!(calibrated.used, [1, 2]);
        assert!((img.get(3, 4)[1] - img.get(4, 4)[1]).abs() < 1e-6);
        assert!((img.get(3, 4)[1] - 0.15).abs() < 1e-6);
        for kind in 0..4 {
            let invalid = combine(
                3,
                &options,
                |i| {
                    let mut f = source(i);
                    if i == 2 {
                        match kind {
                            0 => f.metadata.iso = None,
                            1 => f.metadata.serial_number = Some("second test sensor".into()),
                            2 => f.metadata.exposure_time = Some(2.0),
                            _ => f.metadata.iso = Some(100),
                        }
                    }
                    Ok(f)
                },
                &crate::no_progress,
            );
            assert!(matches!(invalid, Err(MergeError::Mismatch(_))));
        }
    }

    #[test]
    fn trails_retain_the_brightest_color_across_a_long_ordered_series() {
        let mut loaded = 0;
        let trails = Options { mode: Mode::StarTrails, align: false, ..Default::default() };
        let star = [0.4, 0.9, 0.6];
        let background = [0.6, 0.01, 0.02];
        let image = combine(
            2048,
            &trails,
            |i| {
                assert_eq!(loaded, i);
                loaded += 1;
                Ok(Frame::from_linear_rec2020(
                    Rgb32f::from_fn(32, 2, |x, y| if x == i / 64 && y == 0 && i % 64 == 63 { star } else { background }),
                    None,
                ))
            },
            &crate::no_progress,
        )
        .unwrap()
        .frame
        .image;
        for x in 0..32 {
            assert_eq!(image.get(x, 0), star);
            assert_eq!(image.get(x, 1), background);
        }
        assert!(combine(2049, &trails, |_| panic!("should reject before decoding"), &crate::no_progress).is_err());
        assert!(combine(2, &Options { align: true, ..trails }, |_| panic!("cannot align"), &crate::no_progress).is_err());
    }

    #[test]
    fn extrema_and_screen_are_channelwise_and_preserve_frame_order_independence() {
        let mut colors = [[0.7, 0.5, 0.1], [0.0, 0.8, 0.6], [0.1, 0.0, 0.2]];
        let upper = solid(Mode::Lighten, &colors);
        let lower = solid(Mode::Darken, &colors);
        let screened = solid(Mode::Screen, &colors);
        colors.reverse();
        let reversed = solid(Mode::Screen, &colors);
        for c in 0..3 {
            assert!(colors.iter().all(|p| lower[c] <= p[c] && upper[c] >= p[c]));
            assert!(colors.iter().any(|p| p[c] == upper[c]) && colors.iter().any(|p| p[c] == lower[c]));
            assert!(screened[c] > upper[c] && screened[c] < 1.0);
            assert!((screened[c] - reversed[c]).abs() < 1e-6);
        }
        assert!(solid(Mode::Screen, &[[0.0; 3], colors[0]]).iter().zip(colors[0]).all(|(a, b)| (a - b).abs() < 1e-6));
    }

    #[test]
    fn additive_retains_energy_above_white_and_negative_values() {
        let colors = [[0.6, 0.7, -0.25], [0.8, 0.5, 0.125], [0.5, 0.0, 0.0]];
        let sum = solid(Mode::Add, &colors);
        let avg = solid(Mode::Mean, &colors);
        assert!(sum[0] > 1.0 && sum[2] < 0.0);
        assert!(sum.iter().zip(avg).all(|(s, a)| (s - a * colors.len() as f32).abs() < 1e-5));
    }

    #[test]
    fn median_removes_a_moving_object_and_centers_an_even_sample() {
        let stack = |n| {
            combine(
                n,
                &Options { mode: Mode::Median, align: false, ..Default::default() },
                |i| {
                    Ok(Frame::from_linear_rec2020(
                        Rgb32f::from_fn(12, 8, |x, y| [if x == i { 1.0 } else { 0.1 * y as f32 }, [0.9, 0.3, 0.4, 0.1][i], 0.0]),
                        None,
                    ))
                },
                &crate::no_progress,
            )
            .unwrap()
            .frame
            .image
        };
        let odd = stack(3);
        let even = stack(4);
        for x in 0..4 {
            assert!((odd.get(x, 2)[0] - 0.2).abs() < 1e-6);
            assert!((even.get(x, 3)[1] - (0.3 + 0.4) * 0.5).abs() < 1e-6);
        }
    }

    #[test]
    fn robust_mean_excludes_impulses_on_either_side_and_averages_the_rest() {
        let levels = [0.58, 0.50, 0.50, 0.55, 0.52, 0.51, 0.01, 5.0];
        let result = combine(
            levels.len(),
            &Options { mode: Mode::RobustMean, align: false, ..Default::default() },
            |i| Ok(Frame::from_linear_rec2020(Rgb32f::from_fn(8, 8, |_, _| [levels[i], if i == 3 { 10.0 } else { 0.25 }, 0.0]), None)),
            &crate::no_progress,
        )
        .unwrap();
        let p = result.frame.image.get(0, 0);
        let clean = levels[..6].iter().sum::<f32>() / 6.0;
        assert!((p[0] - clean).abs() < 1e-5 && (p[1] - 0.25).abs() < 1e-5);
        assert!(Mode::RobustMean.check_memory(100, 32_000_000, 4_000_000_000).is_err());
        assert!(Mode::Mean.check_memory(100, 32_000_000, 4_000_000_000).is_ok());
    }

    #[test]
    fn mean_reduces_zero_mean_noise_without_clipping_highlights() {
        let base = |x: usize| if x.is_multiple_of(2) { 0.1 } else { 1.5 };
        let result = combine(
            4,
            &Options { mode: Mode::Mean, align: false, ..Default::default() },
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
