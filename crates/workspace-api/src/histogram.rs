//! Histogram display data, tonal zone geometry and typed monitor actions.
//!
//! Everything here is plain data and arithmetic: the host reads rendered bins and engine
//! control specs, while the standalone view draws and emits actions.
use crate::{PhotoRef, scopes::ScopeKind};

/// One tonal zone across the histogram's plot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    /// The develop control the zone adjusts: an id of `lightcraft_develop::controls`.
    pub control: &'static str,
    /// The zone's span of the plot's width, normalized 0 (left) to 1 (right).
    pub from: f32,
    pub to: f32,
}

/// The five histogram regions, left to right: Blacks, Shadows, Exposure, Highlights, Whites.
pub const ZONES: [Zone; 5] = [
    Zone { control: "light.blacks", from: 0.00, to: 0.15 },
    Zone { control: "light.shadows", from: 0.15, to: 0.35 },
    Zone { control: "light.exposure", from: 0.35, to: 0.65 },
    Zone { control: "light.highlights", from: 0.65, to: 0.85 },
    Zone { control: "light.whites", from: 0.85, to: 1.00 },
];

/// Whether `control` is one of the histogram's tonal zone controls.
pub fn controlled_by_zone(control: &str) -> bool {
    ZONES.iter().any(|zone| zone.control == control)
}

/// How far a sideways drag moves a control: crossing the whole plot sweeps the control's whole range.
const SENSITIVITY: f64 = 1.0;
/// Shift is a tenth of the travel, as on the sliders.
const FINE: f64 = 0.1;

/// The zone covering `fx`, a position across the plot normalized to 0..1. `None` off the plot (NaN
/// too); 1.0 is the last zone's, whose right edge is the plot's.
pub fn zone_at(fx: f32) -> Option<Zone> {
    if !(0.0..=1.0).contains(&fx) {
        return None;
    }
    ZONES.iter().copied().find(|zone| fx >= zone.from && fx < zone.to).or_else(|| ZONES.last().copied())
}

/// The value `base` moved by a sideways drag of `dx` points over a plot `width` points wide. The
/// result is clamped to the control's range; a drag that can't be measured (no width, a hostile
/// delta) or a non-finite `base` leaves `base` alone.
pub fn dragged(base: f64, dx: f32, width: f32, fine: bool, min: f64, max: f64) -> f64 {
    if !width.is_finite() || width <= 0.0 {
        return base;
    }
    let travel = f64::from(dx) / f64::from(width) * if fine { FINE } else { SENSITIVITY };
    let v = base + travel * (max - min);
    if v.is_finite() { v.clamp(min, max) } else { base }
}

/// `v` on the control's own steps, as the panel's sliders round and dispatch it. A non-finite `v`
/// gives the control's default.
pub fn quantized(v: f64, min: f64, max: f64, step: f64, default: f64) -> f64 {
    if !v.is_finite() {
        return default;
    }
    let step = step.max(1e-9);
    ((v / step).round() * step).clamp(min, max)
}

/// The display range, step and default of one tonal-zone control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoneControl {
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub step: f64,
    pub decimals: u8,
}

impl ZoneControl {
    /// `v` on this control's steps, clamped to its range.
    pub fn quantize(self, v: f64) -> f64 {
        quantized(v, self.min, self.max, self.step, self.default)
    }

    /// The control's value as the panel's sliders show it.
    pub fn shown(self, v: f64) -> String {
        let text = format!("{:.*}", usize::from(self.decimals), v);
        if v.is_finite() && !text.bytes().any(|b| matches!(b, b'1'..=b'9')) {
            return text.trim_start_matches('-').to_string();
        }
        if v > 0.0 && self.min < 0.0 { format!("+{text}") } else { text }
    }
}

/// One zone's live control state, for a display model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoneState {
    pub zone: Zone,
    /// The English label, also the key of its translation.
    pub label: &'static str,
    pub control: ZoneControl,
    /// The control's current value on the photo.
    pub value: f64,
}

impl ZoneState {
    pub fn quantized(self, value: f64) -> f64 {
        self.control.quantize(value)
    }

    pub fn is_exposure(self) -> bool {
        self.zone.control == "light.exposure"
    }

    /// The readout under the histogram: "Exposure: +0.45 EV", "Shadows: +25".
    pub fn readout(self, label: &str, value: f64) -> String {
        let shown = self.control.shown(value);
        let value = if self.is_exposure() { format!("{shown} EV") } else { shown };
        format!("{label}: {value}")
    }
}

/// A drag that has locked its zone until the pointer is released.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoneDrag {
    pub photo: PhotoRef,
    pub control: &'static str,
    /// The unrounded value accumulated across the drag.
    pub value: f64,
}

impl ZoneDrag {
    /// The display zone matching this drag's control.
    pub fn zone(self) -> Option<Zone> {
        ZONES.iter().copied().find(|zone| zone.control == self.control)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ZoneActionKind {
    Begin { control: &'static str, value: f64 },
    Set { control: &'static str, value: f64 },
    End { control: &'static str },
    Cancel { control: &'static str },
    Reset { control: &'static str, value: f64 },
}

/// One tonal-zone gesture step to map to registered develop commands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoneAction {
    pub photo: PhotoRef,
    pub kind: ZoneActionKind,
}

/// Which clipping warning a click targets: `None` toggles both (the histogram's background and
/// the classic corner controls).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClippingSide {
    Shadows,
    Highlights,
}

impl ClippingSide {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Shadows => "shadows",
            Self::Highlights => "highlights",
        }
    }
}

/// The clipping warnings' on/off state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clipping {
    pub show: bool,
    /// `None` means both warnings when `show`, or neither when hidden.
    pub side: Option<ClippingSide>,
}

impl Clipping {
    pub fn enabled(self, side: ClippingSide) -> bool {
        self.show && self.side.is_none_or(|active| active == side)
    }

    /// The state after `view.clipping` with `side`; `None` toggles both as the command does.
    pub fn toggled(self, side: Option<ClippingSide>) -> Self {
        let mut low = self.enabled(ClippingSide::Shadows);
        let mut high = self.enabled(ClippingSide::Highlights);
        match side {
            Some(ClippingSide::Shadows) => low = !low,
            Some(ClippingSide::Highlights) => high = !high,
            None => (low, high) = (!self.show, !self.show),
        }
        Self {
            show: low || high,
            side: match (low, high) {
                (true, false) => Some(ClippingSide::Shadows),
                (false, true) => Some(ClippingSide::Highlights),
                _ => None,
            },
        }
    }
}

/// Views of the histogram: a zone gesture, clipping warnings or the scope menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Zone(ZoneAction),
    Clipping(Option<ClippingSide>),
    ToggleScope(ScopeKind),
}

/// One EXIF camera summary for the strip under the plot.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CameraSummary {
    pub iso: Option<u32>,
    pub focal_mm: Option<f32>,
    pub aperture: Option<f32>,
    pub shutter: String,
}

impl CameraSummary {
    /// The populated fields in display order.
    pub fn parts(&self) -> Vec<String> {
        [
            self.iso.map(|i| format!("ISO {i}")),
            self.focal_mm.map(|f| format!("{f:.0}mm")),
            self.aperture.map(|a| format!("f/{a:.1}")),
            (!self.shutter.is_empty()).then(|| self.shutter.clone()),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// The joined summary: wide workspace strips space the parts apart, else the middle dot.
    pub fn text(&self, workspace: bool, width: f32) -> Option<String> {
        let parts = self.parts();
        (!parts.is_empty()).then(|| parts.join(if workspace && width > 270.0 { "     " } else { " · " }))
    }
}

/// The histogram's 256-bin display data: SDR luma and RGB, or the same bins extended above SDR
/// white in equal HDR stops.
pub const BINS: usize = 256;

/// The HDR part of a [`Histogram`]: bins `from..256` cover `0..stops` stops above SDR white.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HdrBins {
    pub from: usize,
    pub stops: f32,
}

/// One histogram: SDR bins and, optionally, the HDR extension.
#[derive(Clone, Debug, PartialEq)]
pub struct Histogram {
    pub r: [u32; BINS],
    pub g: [u32; BINS],
    pub b: [u32; BINS],
    pub luma: [u32; BINS],
    pub total: u32,
    pub hdr: Option<HdrBins>,
    pub hdr_union: Option<u32>,
}

impl Default for Histogram {
    fn default() -> Self {
        Self { r: [0; BINS], g: [0; BINS], b: [0; BINS], luma: [0; BINS], total: 0, hdr: None, hdr_union: None }
    }
}

impl Histogram {
    /// Build a histogram from channel slices; `None` when any channel isn't [`BINS`] long.
    pub fn from_slices(r: &[u32], g: &[u32], b: &[u32], luma: &[u32], total: u32, hdr: Option<HdrBins>, hdr_union: Option<u32>) -> Option<Self> {
        let copy = |v: &[u32]| -> Option<[u32; BINS]> { v.try_into().ok() };
        Some(Self { r: copy(r)?, g: copy(g)?, b: copy(b)?, luma: copy(luma)?, total, hdr, hdr_union })
    }

    /// Fraction of pixels clipped at black / white in any channel.
    pub fn clipping(&self) -> (f32, f32) {
        if self.total == 0 {
            return (0.0, 0.0);
        }
        let t = self.total as f32;
        let lo = self.r[0].max(self.g[0]).max(self.b[0]) as f32 / t;
        let hi = self.r[BINS - 1].max(self.g[BINS - 1]).max(self.b[BINS - 1]) as f32 / t;
        (lo, hi)
    }

    /// Fraction of pixels above SDR white in any channel (0 for SDR histograms).
    pub fn above_sdr(&self) -> f32 {
        let Some(b) = self.hdr else { return 0.0 };
        if self.total == 0 {
            return 0.0;
        }
        let over = |v: &[u32; BINS]| v.iter().skip(b.from).sum::<u32>();
        self.hdr_union.unwrap_or_else(|| over(&self.r).max(over(&self.g)).max(over(&self.b))) as f32 / self.total as f32
    }
}

/// The HDR legend's band colours, from SDR white upward.
pub const HDR_BANDS: [[u8; 3]; 4] = [[255, 214, 92], [255, 150, 40], [235, 64, 52], [214, 60, 210]];

/// The clipping controls' inset from the plot edges, their size and vertical centre.
pub const CLIPPING_INSET: f32 = 20.0;
pub const CLIPPING_SIZE: [f32; 2] = [24.0, 22.0];
pub const CLIPPING_CENTER_Y: f32 = 14.0;

/// The centres of the shadow (left) and highlight (right) clipping controls in the plot's top
/// corners, keeping clear of the panel's floating scroll bar.
pub fn clipping_centers(plot_left: f32, plot_top: f32, plot_right: f32, scroll_bar_width: f32, scroll_bar_outer_margin: f32) -> [[f32; 2]; 2] {
    let inset = CLIPPING_INSET + scroll_bar_width + scroll_bar_outer_margin;
    [[plot_left + inset, plot_top + CLIPPING_CENTER_Y], [plot_right - inset, plot_top + CLIPPING_CENTER_Y]]
}

/// SDR white across the plot (0..1), `morph` of the way to the HDR layout where it sits at bin `from`.
pub fn sdr_white_at(from: f32, morph: f32) -> f32 {
    1.0 + (from / 255.0 - 1.0) * morph
}

/// A histogram's display heights for luma, R, G and B: smoothed over 5 bins, then square-root
/// scaled against the R/G/B peak (the end bins left out) and capped at 1.
pub fn histogram_heights(h: &Histogram) -> [Vec<f32>; 4] {
    let smooth = |v: &[u32; BINS]| -> Vec<f32> {
        (0..BINS)
            .map(|i: usize| {
                let (a, b) = (i.saturating_sub(2), (i + 3).min(v.len()));
                let w = v.get(a..b).unwrap_or_default();
                w.iter().map(|x| *x as f32).sum::<f32>() / w.len().max(1) as f32
            })
            .collect()
    };
    let [l, r, g, b] = [smooth(&h.luma), smooth(&h.r), smooth(&h.g), smooth(&h.b)];
    let peak = [&r, &g, &b].iter().flat_map(|v| v.iter().skip(2).take(252)).fold(1.0f32, |a, b| a.max(*b));
    [l, r, g, b].map(|v| v.into_iter().map(|x| (x / peak).sqrt().min(1.0)).collect())
}

/// `v` at fractional bin `x`, linearly interpolated (clamped to its ends).
pub fn sample(v: &[f32], x: f32) -> f32 {
    let x = x.clamp(0.0, v.len().saturating_sub(1) as f32);
    let i = x.floor() as usize;
    let (a, b) = (v.get(i).copied().unwrap_or(0.0), v.get(i + 1).or(v.get(i)).copied().unwrap_or(0.0));
    a + (b - a) * (x - i as f32)
}

/// A greyscale image's histogram: its three channels coincide.
pub fn is_greyscale(h: &Histogram) -> bool {
    let spread: f32 = h.r.iter().zip(&h.g).zip(&h.b).map(|((r, g), b)| (*r as f32 - *g as f32).abs() + (*g as f32 - *b as f32).abs()).sum();
    spread / (h.g.iter().map(|x| *x as f32).sum::<f32>().max(1.0)) < 0.02
}

/// The histogram curve `morph` of the way from the SDR layout (0) to the HDR one (1), as
/// (x across the plot 0..1, heights for luma, R, G, B). Left of SDR white, the SDR histogram's
/// heights morph into the HDR histogram's SDR bins (`0..from`); right of it, the HDR bins fill
/// what has opened. Either histogram may be missing: the other is drawn alone.
pub fn morph_curve(sdr: Option<&[Vec<f32>; 4]>, hdr: Option<&[Vec<f32>; 4]>, from: f32, morph: f32) -> Vec<(f32, [f32; 4])> {
    let x0 = sdr_white_at(from, morph);
    let mut pts: Vec<(f32, [f32; 4])> = (0..=255)
        .map(|k| {
            let u = k as f32 / 255.0;
            let hs = std::array::from_fn(|j| match (sdr, hdr) {
                (Some(s), Some(c)) => {
                    let (a, z) = (sample(&s[j], u * 255.0), sample(&c[j], u * from));
                    a + (z - a) * morph
                }
                (Some(s), None) => sample(&s[j], u * 255.0),
                (None, Some(c)) => sample(&c[j], u * from),
                (None, None) => 0.0,
            });
            (x0 * u, hs)
        })
        .collect();
    if let Some(c) = hdr.filter(|_| morph > 0.0) {
        let n = (255.0 - from).max(1.0) as usize;
        pts.extend((1..=n).map(|k| {
            let u = k as f32 / n as f32;
            (x0 + (1.0 - x0) * u, std::array::from_fn(|j| sample(&c[j], from + u * (255.0 - from))))
        }));
    }
    pts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_zones_tile_the_plot() {
        assert_eq!(zone_at(0.0).map(|z| z.control), Some("light.blacks"));
        assert_eq!(zone_at(0.15).map(|z| z.control), Some("light.shadows"));
        assert_eq!(zone_at(0.5).map(|z| z.control), Some("light.exposure"));
        assert_eq!(zone_at(1.0).map(|z| z.control), Some("light.whites"));
        assert!(zone_at(f32::NAN).is_none());
        for pair in ZONES.windows(2) {
            assert_eq!(pair[0].to, pair[1].from);
        }
    }

    #[test]
    fn a_drag_and_the_clipping_toggle_follow_the_control_range() {
        assert_eq!(dragged(0.0, 200.0, 200.0, false, -100.0, 100.0), 100.0);
        assert!((dragged(0.0, 20.0, 200.0, true, -100.0, 100.0) - 2.0).abs() < 1e-9);
        assert_eq!(quantized(20.4, -100.0, 100.0, 1.0, 0.0), 20.0);
        assert_eq!(quantized(f64::NAN, -100.0, 100.0, 1.0, 0.0), 0.0);
        let both = Clipping::default().toggled(None);
        assert!(both.enabled(ClippingSide::Shadows) && both.enabled(ClippingSide::Highlights));
        let shadows_only = both.toggled(Some(ClippingSide::Highlights));
        assert!(shadows_only.enabled(ClippingSide::Shadows) && !shadows_only.enabled(ClippingSide::Highlights));
        assert_eq!(shadows_only.toggled(Some(ClippingSide::Shadows)), Clipping::default());
    }

    #[test]
    fn camera_summary_joins_only_present_fields() {
        let summary = CameraSummary { iso: Some(100), focal_mm: Some(35.0), aperture: Some(2.8), shutter: "1/125".into() };
        assert_eq!(summary.parts(), ["ISO 100", "35mm", "f/2.8", "1/125"]);
        assert_eq!(summary.text(false, 300.0).as_deref(), Some("ISO 100 · 35mm · f/2.8 · 1/125"));
        assert_eq!(summary.text(true, 300.0).as_deref(), Some("ISO 100     35mm     f/2.8     1/125"));
    }

    #[test]
    fn morph_curve_is_continuous_sdr_to_hdr() {
        let flat = |v: f32| -> [Vec<f32>; 4] { std::array::from_fn(|_| vec![v; 256]) };
        let (sdr, hdr) = (flat(0.2), flat(0.6));
        let mid = morph_curve(Some(&sdr), Some(&hdr), 128.0, 0.5);
        let x0 = sdr_white_at(128.0, 0.5);
        assert!((mid[255].0 - x0).abs() < 1e-6);
        assert!((mid[100].1[2] - 0.4).abs() < 1e-6);
        assert!((mid[256].1[2] - 0.6).abs() < 1e-6);
    }
}
