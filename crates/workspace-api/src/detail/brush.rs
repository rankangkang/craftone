//! Detail brush-wheel policy, brush bounds and pen-pressure sampling.
//!
//! These calculations are toolkit-independent so the standalone UI and the session runtime use
//! the same limits for the brush in hand and for the Remove spot under the pointer.

use super::{InteractionOwner, Point, retouch::SpotMode};
use crate::PhotoRef;

/// One wheel notch multiplies the brush size by this factor.
pub const WHEEL_SIZE_STEP: f32 = 1.1;
/// One Shift+wheel notch adds this much feather.
pub const WHEEL_FEATHER_STEP: f32 = 5.0;
/// Most notches applied from one frame's wheel events.
pub const WHEEL_NOTCH_LIMIT: f32 = 10.0;
/// Seconds without a wheel turn before a spot edit ends.
pub const WHEEL_EDIT_PAUSE: f64 = 0.5;

/// Stored Remove spot size bounds (fraction of the photo's long edge).
pub const SPOT_SIZE_MIN: f64 = 0.001;
/// Stored Remove spot size bounds (fraction of the photo's long edge).
pub const SPOT_SIZE_MAX: f64 = 0.25;
/// The Remove tool's next-stroke brush size bounds.
pub const REMOVE_BRUSH_SIZE_MIN: f64 = 0.001;
/// The Remove tool's next-stroke brush size bounds.
pub const REMOVE_BRUSH_SIZE_MAX: f64 = 0.25;
/// The Masking brush's size bounds.
pub const MASK_BRUSH_SIZE_MIN: f64 = 0.002;
/// The Masking brush's size bounds.
pub const MASK_BRUSH_SIZE_MAX: f64 = 0.5;
/// Feather is stored as a percentage.
pub const FEATHER_MIN: f64 = 0.0;
/// Feather is stored as a percentage.
pub const FEATHER_MAX: f64 = 100.0;

/// The points and pen pressure of the freehand stroke currently being painted.
#[derive(Clone, Debug, PartialEq)]
pub struct BrushGesture {
    /// The photo this stroke began on.
    pub photo: PhotoRef,
    pub points: Vec<Point>,
    pub pressure: Vec<f32>,
    /// When (app time) a live stroke last went to the photo and how many points it had then.
    pub live: Option<(f64, usize)>,
}

/// One spot's size and feather for the brush wheel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelSpot {
    pub index: usize,
    pub size: f64,
    pub feather: f64,
    pub mode: SpotMode,
}

impl WheelSpot {
    /// Screen radius the wheel hit-test uses for this spot.
    pub fn grab_radius(self, long: f64) -> f32 {
        super::retouch::feather_band(self.mode == SpotMode::Fill, (self.size * long) as f32, self.feather as f32).1 + super::retouch::OUTLINE_GAP
    }
}

/// Read-only brush-wheel snapshot for one photo.
#[derive(Clone, Debug, PartialEq)]
pub struct WheelSnapshot {
    pub photo: PhotoRef,
    pub library_generation: u64,
    pub revision: u64,
    pub spots: Vec<WheelSpot>,
    pub active_spot: Option<usize>,
}

/// Which brush the canvas wheel resizes when no Remove spot is under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrushKind {
    Remove,
    Mask,
}

impl BrushKind {
    pub const fn size_bounds(self) -> (f64, f64) {
        match self {
            Self::Remove => (REMOVE_BRUSH_SIZE_MIN, REMOVE_BRUSH_SIZE_MAX),
            Self::Mask => (MASK_BRUSH_SIZE_MIN, MASK_BRUSH_SIZE_MAX),
        }
    }
}

/// The wheel modifiers that control the brush: plain resizes, Shift feathers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelModifiers {
    None,
    Shift,
    Other,
}

/// Summed notches for one frame: positive size grows, positive feather softens.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelDelta {
    pub size: f32,
    pub feather: f32,
}

impl WheelDelta {
    pub fn is_zero(self) -> bool {
        self.size == 0.0 && self.feather == 0.0
    }
}

/// Convert one raw wheel event to notches. Point deltas are divided by the platform's line
/// scroll speed; Shift+wheel accepts the sideways axis some platforms produce.
pub fn wheel_delta(points: bool, line_scroll_speed: f32, delta_x: f32, delta_y: f32, modifiers: WheelModifiers) -> Option<WheelDelta> {
    if !delta_x.is_finite() || !delta_y.is_finite() {
        return None;
    }
    let line = if line_scroll_speed.is_finite() { line_scroll_speed.max(1.0) } else { 1.0 };
    let (dx, dy) = if points { (delta_x / line, delta_y / line) } else { (delta_x, delta_y) };
    match modifiers {
        WheelModifiers::None => Some(WheelDelta { size: dy, feather: 0.0 }),
        WheelModifiers::Shift => Some(WheelDelta { size: 0.0, feather: dy + dx }),
        WheelModifiers::Other => None,
    }
}

/// Sum per-event wheel deltas.
pub fn sum_wheel_deltas(deltas: impl IntoIterator<Item = WheelDelta>) -> WheelDelta {
    deltas.into_iter().fold(WheelDelta::default(), |a, b| WheelDelta { size: a.size + b.size, feather: a.feather + b.feather })
}

/// The scale and feather delta produced by one frame's notches.
pub fn notch_step(delta: WheelDelta) -> (f32, f32) {
    let size = delta.size.clamp(-WHEEL_NOTCH_LIMIT, WHEEL_NOTCH_LIMIT);
    let feather = delta.feather.clamp(-WHEEL_NOTCH_LIMIT, WHEEL_NOTCH_LIMIT);
    (WHEEL_SIZE_STEP.powf(size), WHEEL_FEATHER_STEP * feather)
}

/// Resize the brush in hand for the next stroke, clamped to the brush's limits.
pub fn resized_brush(kind: BrushKind, size: f64, feather: f64, delta: WheelDelta) -> (f64, f64) {
    let (scale, feather_delta) = notch_step(delta);
    let (min, max) = kind.size_bounds();
    let next_size = if scale.is_finite() { (size * f64::from(scale)).clamp(min, max) } else { size.clamp(min, max) };
    let next_feather = if feather_delta.is_finite() {
        (feather + f64::from(feather_delta)).clamp(FEATHER_MIN, FEATHER_MAX)
    } else {
        feather.clamp(FEATHER_MIN, FEATHER_MAX)
    };
    (next_size, next_feather)
}

/// Resize a Remove spot under the pointer, clamped to the stored spot bounds.
pub fn resized_spot(size: f64, feather: f64, delta: WheelDelta) -> (f64, f64) {
    let (scale, feather_delta) = notch_step(delta);
    let next_size =
        if scale.is_finite() { (size * f64::from(scale)).clamp(SPOT_SIZE_MIN, SPOT_SIZE_MAX) } else { size.clamp(SPOT_SIZE_MIN, SPOT_SIZE_MAX) };
    let next_feather = if feather_delta.is_finite() {
        (feather + f64::from(feather_delta)).clamp(FEATHER_MIN, FEATHER_MAX)
    } else {
        feather.clamp(FEATHER_MIN, FEATHER_MAX)
    };
    (next_size, next_feather)
}

/// What a wheel turn over the canvas changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelTarget {
    Spot(usize),
    Brush(BrushKind),
}

/// Typed wheel intents. The runtime validates the photo/library (and interaction, when present) and
/// maps the spot commands; resizing the host-owned next-stroke brush is validation-only.
#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    SelectSpot { photo: PhotoRef, index: Option<usize> },
    BeginSpotEdit { photo: PhotoRef, index: usize },
    UpdateSpot { photo: PhotoRef, owner: Option<InteractionOwner>, index: usize, size: Option<f64>, feather: Option<f64> },
    EndSpotEdit { photo: PhotoRef, owner: Option<InteractionOwner> },
    ResizeBrush { photo: PhotoRef, kind: BrushKind, size: f64, feather: f64, delta: WheelDelta },
}

impl Intent {
    pub fn photo(&self) -> PhotoRef {
        match self {
            Self::SelectSpot { photo, .. }
            | Self::BeginSpotEdit { photo, .. }
            | Self::UpdateSpot { photo, .. }
            | Self::EndSpotEdit { photo, .. }
            | Self::ResizeBrush { photo, .. } => *photo,
        }
    }
}

/// Hovered Remove spots take precedence over the global brush; the brush only owns the wheel
/// while its tool is active.
pub fn wheel_target(brush_in_use: bool, kind: BrushKind, hovered: Option<usize>) -> Option<WheelTarget> {
    if !brush_in_use {
        return None;
    }
    match (kind, hovered) {
        (BrushKind::Remove, Some(index)) => Some(WheelTarget::Spot(index)),
        (kind, _) => Some(WheelTarget::Brush(kind)),
    }
}

/// The active spot-wheel edit: one undo step across consecutive turns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelEdit {
    pub spot: usize,
    pub last: f64,
}

/// Whether an open wheel edit continues or ends this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditDecision {
    Idle,
    Continue,
    End,
}

/// A wheel gesture over a spot ends after a pause, off that spot, when a pointer button goes
/// down, or when its brush tool is no longer active.
pub fn wheel_edit_decision(edit: Option<WheelEdit>, in_use: bool, pressed: bool, hovered: Option<usize>, now: f64) -> EditDecision {
    let Some(edit) = edit else { return EditDecision::Idle };
    let paused = !now.is_finite() || !edit.last.is_finite() || now - edit.last > WHEEL_EDIT_PAUSE;
    if !in_use || pressed || hovered != Some(edit.spot) || paused { EditDecision::End } else { EditDecision::Continue }
}

/// Whether a wheel edit must be committed even though its overlay is no longer drawing.
pub fn settle_wheel_edit(edit: Option<WheelEdit>, drawn: bool, now: f64) -> bool {
    let Some(edit) = edit else { return false };
    let paused = !now.is_finite() || !edit.last.is_finite() || now - edit.last > WHEEL_EDIT_PAUSE;
    !drawn || paused
}

/// Brush size after an Alt+Ctrl drag across the canvas.
pub fn drag_brush_size(start: f64, dx: f32) -> f64 {
    if dx.is_finite() { start * (f64::from(dx) / 200.0).exp() } else { start }
}

/// Brush feather after an Alt+Ctrl drag up or down the canvas.
pub fn drag_brush_feather(start: f64, dy: f32) -> f64 {
    if dy.is_finite() { (start + f64::from(dy) * 0.3).clamp(FEATHER_MIN, FEATHER_MAX) } else { start.clamp(FEATHER_MIN, FEATHER_MAX) }
}

/// Record pen pressure for the point at `index`: a reported force applies to all earlier points
/// when this is the first one, otherwise replaces the current value; no force repeats the last.
pub fn record_pressure(pressure: &mut Vec<f32>, index: usize, force: Option<f32>) {
    let force = force.filter(|f| f.is_finite()).map(|f| f.clamp(0.0, 1.0));
    match (force, pressure.last().copied()) {
        (Some(f), _) if pressure.is_empty() => pressure.extend(std::iter::repeat_n(f, index + 1)),
        (Some(f), _) => pressure.push(f),
        (None, Some(last)) => pressure.push(last),
        (None, None) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_notches_scale_size_and_feather_with_bounds() {
        let delta = sum_wheel_deltas([WheelDelta { size: 2.0, feather: 0.0 }, WheelDelta { size: 0.0, feather: -1.0 }]);
        let (scale, feather) = notch_step(delta);
        assert!((scale - 1.21).abs() < 1e-6);
        assert_eq!(feather, -5.0);
        let (size, next_feather) = resized_brush(BrushKind::Remove, 0.04, 40.0, delta);
        assert!((size - 0.0484).abs() < 1e-6);
        assert_eq!(next_feather, 35.0);
        assert_eq!(resized_brush(BrushKind::Mask, 0.5, 99.0, WheelDelta { size: 10.0, feather: 10.0 }), (0.5, 100.0));
        assert_eq!(resized_brush(BrushKind::Remove, 0.001, 1.0, WheelDelta { size: -10.0, feather: -10.0 }), (0.001, 0.0));
    }

    #[test]
    fn wheel_point_deltas_shift_axis_and_other_modifiers_are_ignored() {
        assert_eq!(wheel_delta(false, 24.0, 0.0, 1.0, WheelModifiers::None), Some(WheelDelta { size: 1.0, feather: 0.0 }));
        assert_eq!(wheel_delta(true, 24.0, 0.0, 48.0, WheelModifiers::None), Some(WheelDelta { size: 2.0, feather: 0.0 }));
        assert_eq!(wheel_delta(true, 24.0, 24.0, -48.0, WheelModifiers::Shift), Some(WheelDelta { size: 0.0, feather: -1.0 }));
        assert_eq!(wheel_delta(false, 24.0, 0.0, 1.0, WheelModifiers::Other), None);
        assert_eq!(wheel_delta(false, 24.0, f32::NAN, 1.0, WheelModifiers::None), None);
    }

    #[test]
    fn wheel_dispatch_and_pause_finish_policy_keep_one_spot_gesture() {
        assert_eq!(wheel_target(false, BrushKind::Remove, Some(2)), None);
        assert_eq!(wheel_target(true, BrushKind::Remove, Some(2)), Some(WheelTarget::Spot(2)));
        assert_eq!(wheel_target(true, BrushKind::Remove, None), Some(WheelTarget::Brush(BrushKind::Remove)));
        assert_eq!(wheel_target(true, BrushKind::Mask, Some(2)), Some(WheelTarget::Brush(BrushKind::Mask)));
        let edit = Some(WheelEdit { spot: 2, last: 10.0 });
        assert_eq!(wheel_edit_decision(edit, true, false, Some(2), 10.2), EditDecision::Continue);
        assert_eq!(wheel_edit_decision(edit, true, false, Some(2), 10.6), EditDecision::End);
        assert_eq!(wheel_edit_decision(edit, true, false, Some(1), 10.2), EditDecision::End);
        assert_eq!(wheel_edit_decision(edit, true, true, Some(2), 10.2), EditDecision::End);
        assert_eq!(wheel_edit_decision(edit, false, false, Some(2), 10.2), EditDecision::End);
        assert_eq!(wheel_edit_decision(None, true, false, None, 10.0), EditDecision::Idle);
        assert!(settle_wheel_edit(edit, false, 10.2));
        assert!(settle_wheel_edit(edit, true, 10.6));
        assert!(!settle_wheel_edit(edit, true, 10.2));
    }

    #[test]
    fn pressure_recording_covers_earlier_points_and_repeats_last_force() {
        let mut p = Vec::new();
        record_pressure(&mut p, 0, None);
        assert!(p.is_empty());
        record_pressure(&mut p, 2, Some(0.4));
        record_pressure(&mut p, 3, None);
        record_pressure(&mut p, 4, Some(0.9));
        assert_eq!(p, vec![0.4, 0.4, 0.4, 0.4, 0.9]);
    }
}
