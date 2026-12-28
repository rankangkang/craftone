//! Scope tabs, settings, colour-space maths and measured display data.
//!
//! The raster measurements and texture uploads stay with the host. These models carry the plain
//! numbers and pure geometry the standalone scopes view needs.

/// One scope the Edit panel can show under its histogram.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScopeKind {
    Vectorscope,
    Waveform,
}

impl ScopeKind {
    pub const ALL: [Self; 2] = [Self::Vectorscope, Self::Waveform];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Vectorscope => "vectorscope",
            Self::Waveform => "waveform",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|scope| scope.id() == s)
    }
}

/// One scope's menu, tab and announcement metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScopeRow {
    pub kind: ScopeKind,
    /// The toggling command (it takes no params to toggle).
    pub command: &'static str,
    /// The English label, also the key of its translation.
    pub label: &'static str,
    /// The automation id of its row in the histogram's menu.
    pub widget: &'static str,
    /// What the menu announces after the scope is shown, and after it is hidden.
    pub shown_message: &'static str,
    pub hidden_message: &'static str,
    /// What the tabs announce when this scope comes to the front.
    pub front_message: &'static str,
    /// The automation id of its tab.
    pub tab_widget: &'static str,
}

pub const SCOPES: [ScopeRow; 2] = [
    ScopeRow {
        kind: ScopeKind::Vectorscope,
        command: "view.vectorscope",
        label: "Vectorscope",
        widget: "histogramMenu:vectorscope",
        shown_message: "Vectorscope shown",
        hidden_message: "Vectorscope hidden",
        front_message: "Vectorscope in front",
        tab_widget: "scopeTab:vectorscope",
    },
    ScopeRow {
        kind: ScopeKind::Waveform,
        command: "view.waveform",
        label: "Waveform",
        widget: "histogramMenu:waveform",
        shown_message: "Waveform shown",
        hidden_message: "Waveform hidden",
        front_message: "Waveform in front",
        tab_widget: "scopeTab:waveform",
    },
];

pub fn row_of(kind: ScopeKind) -> &'static ScopeRow {
    SCOPES.iter().find(|row| row.kind == kind).unwrap_or(&SCOPES[0])
}

/// The room around the tab strip, which is part of the scope card.
pub const TABS_INSET: i8 = 12;
pub const TABS_TOP: i8 = 6;
pub const TABS_BOTTOM: i8 = 2;

/// The long edge of the scopes' render, in pixels.
pub const EDGE: usize = 512;

/// Which scopes are on, in the order they were turned on, and which is in front.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScopeStack {
    on: Vec<ScopeKind>,
    front: Option<ScopeKind>,
}

impl ScopeStack {
    pub fn new(mut on: Vec<ScopeKind>, front: Option<ScopeKind>) -> Self {
        let mut unique = Vec::new();
        for scope in on.drain(..) {
            if !unique.contains(&scope) {
                unique.push(scope);
            }
        }
        let front = front.filter(|f| unique.contains(f)).or_else(|| unique.last().copied());
        Self { on: unique, front }
    }

    pub fn on(&self) -> &[ScopeKind] {
        &self.on
    }

    pub fn front(&self) -> Option<ScopeKind> {
        self.front
    }

    pub fn is_on(&self, scope: ScopeKind) -> bool {
        self.on.contains(&scope)
    }

    pub fn is_empty(&self) -> bool {
        self.on.is_empty()
    }

    /// Turn `scope` on (after the others, if it was off) and bring it to the front.
    pub fn show(&mut self, scope: ScopeKind) {
        if !self.is_on(scope) {
            self.on.push(scope);
        }
        self.front = Some(scope);
    }

    /// Turn `scope` off. When it was in front, the next one in order comes forward, else the previous.
    pub fn hide(&mut self, scope: ScopeKind) {
        let Some(at) = self.on.iter().position(|s| *s == scope) else { return };
        self.on.remove(at);
        if self.front == Some(scope) {
            self.front = self.on.get(at).or_else(|| at.checked_sub(1).and_then(|p| self.on.get(p))).copied();
        }
    }

    /// Bring `scope` to the front; false, and no change, when it is off.
    pub fn bring_to_front(&mut self, scope: ScopeKind) -> bool {
        let on = self.is_on(scope);
        if on {
            self.front = Some(scope);
        }
        on
    }
}

/// The colour spaces the scopes can measure in, in menu order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ScopeSpaceId {
    #[default]
    Srgb,
    DisplayP3,
    AdobeRgb,
    Rec2020,
}

impl ScopeSpaceId {
    pub const ALL: [Self; 4] = [Self::Srgb, Self::DisplayP3, Self::AdobeRgb, Self::Rec2020];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Srgb => "srgb",
            Self::DisplayP3 => "displayP3",
            Self::AdobeRgb => "adobeRgb",
            Self::Rec2020 => "rec2020",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|space| space.id() == s)
    }

    /// The English display name, as the settings menus show it.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Srgb => "sRGB",
            Self::DisplayP3 => "Display P3",
            Self::AdobeRgb => "Adobe RGB (1998) compatible",
            Self::Rec2020 => "Rec. 2020",
        }
    }

    /// A space's short name for a scope's header: the full label without "compatible".
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::AdobeRgb => "Adobe RGB (1998)",
            other => other.label(),
        }
    }
}

/// The transfer curve of a [`ScopeSpace`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScopeTrc {
    Srgb,
    Gamma(f32),
    Rec709,
}

impl ScopeTrc {
    const fn positive(g: f32) -> f32 {
        if g.is_finite() && g > 0.0 { g } else { 1.0 }
    }

    pub fn encode(self, v: f32) -> f32 {
        let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
        match self {
            ScopeTrc::Srgb => srgb::linear_to_srgb(v),
            ScopeTrc::Gamma(g) => v.powf(1.0 / Self::positive(g)),
            ScopeTrc::Rec709 => {
                if v < 0.018 {
                    v * 4.5
                } else {
                    1.099 * v.powf(0.45) - 0.099
                }
            }
        }
    }

    pub fn decode(self, e: f32) -> f32 {
        let e = if e.is_finite() { e.clamp(0.0, 1.0) } else { 0.0 };
        match self {
            ScopeTrc::Srgb => srgb::srgb_to_linear(e),
            ScopeTrc::Gamma(g) => e.powf(Self::positive(g)),
            ScopeTrc::Rec709 => {
                if e < 0.081 {
                    e / 4.5
                } else {
                    ((e + 0.099) / 1.099).powf(1.0 / 0.45)
                }
            }
        }
    }
}

/// Plain sRGB transfer functions, matching `lightcraft_color::transfer` bit for bit.
pub mod srgb {
    #[inline]
    pub fn srgb_to_linear(v: f32) -> f32 {
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    }

    #[inline]
    pub fn linear_to_srgb(v: f32) -> f32 {
        if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
    }
}

/// A plain, engine-free description of a colour space's scope geometry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScopeSpace {
    pub luma: [f32; 3],
    pub from_srgb: [[f32; 3]; 3],
    pub to_srgb: [[f32; 3]; 3],
    pub trc: ScopeTrc,
    cb_div: f32,
    cr_div: f32,
}

const IDENTITY: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn apply(m: &[[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
}

const fn chroma_divisor(k: f32) -> f32 {
    let d = 2.0 * (1.0 - k);
    if d > f32::EPSILON { d } else { f32::EPSILON }
}

impl ScopeSpace {
    /// sRGB with BT.709 luma.
    pub const SRGB: ScopeSpace =
        ScopeSpace { luma: [0.2126, 0.7152, 0.0722], from_srgb: IDENTITY, to_srgb: IDENTITY, trc: ScopeTrc::Srgb, cb_div: 1.8556, cr_div: 1.5748 };

    pub fn new(luma: [f32; 3], from_srgb: [[f32; 3]; 3], to_srgb: [[f32; 3]; 3], trc: ScopeTrc) -> ScopeSpace {
        ScopeSpace { luma, from_srgb, to_srgb, trc, cb_div: chroma_divisor(luma[2]), cr_div: chroma_divisor(luma[0]) }
    }

    pub fn is_srgb(&self) -> bool {
        *self == Self::SRGB
    }

    fn encode_from_srgb(&self, rgb: [f32; 3]) -> [f32; 3] {
        let lin = rgb.map(srgb::srgb_to_linear);
        apply(&self.from_srgb, lin).map(|v| self.trc.encode(v))
    }

    /// An sRGB-encoded colour as this space's encoded 8-bit values.
    pub fn from_srgb8(&self, rgb: [u8; 3]) -> [u8; 3] {
        let e = self.encode_from_srgb(rgb.map(|c| f32::from(c) / 255.0));
        e.map(|v| (v * 255.0 + 0.5) as u8)
    }

    /// A colour encoded in this space as sRGB 8-bit, clipped to the sRGB gamut.
    pub fn to_srgb8(&self, rgb: [u8; 3]) -> [u8; 3] {
        let lin = rgb.map(|c| self.trc.decode(f32::from(c) / 255.0));
        let s = apply(&self.to_srgb, lin);
        s.map(|v| {
            let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
            (srgb::linear_to_srgb(v) * 255.0 + 0.5) as u8
        })
    }

    fn luma_unit(&self, [r, g, b]: [f32; 3]) -> f32 {
        self.luma[0] * r + self.luma[1] * g + self.luma[2] * b
    }

    fn chroma_unit(&self, rgb: [f32; 3]) -> [f32; 2] {
        let y = self.luma_unit(rgb);
        [(rgb[2] - y) / self.cb_div, (rgb[0] - y) / self.cr_div]
    }

    /// The chroma of this space's own red, magenta, blue, cyan, green and yellow, in that order.
    pub fn targets(&self) -> [[f32; 2]; 6] {
        [[255, 0, 0], [255, 0, 255], [0, 0, 255], [0, 255, 255], [0, 255, 0], [255, 255, 0]].map(|c| chroma_in(c, self))
    }
}

/// Luma (Y') of a colour encoded in `space` (0..=255 per channel), 0..1.
pub fn luma_in(rgb: [u8; 3], space: &ScopeSpace) -> f32 {
    let [r, g, b] = rgb.map(|c| f32::from(c) / 255.0);
    space.luma[0] * r + space.luma[1] * g + space.luma[2] * b
}

/// Cb and Cr of a colour encoded in `space` (0..=255 per channel).
pub fn chroma_in(rgb: [u8; 3], space: &ScopeSpace) -> [f32; 2] {
    space.chroma_unit(rgb.map(|c| f32::from(c) / 255.0))
}

/// BT.709 luma of an sRGB-encoded colour.
pub fn luma(rgb: [u8; 3]) -> f32 {
    luma_in(rgb, &ScopeSpace::SRGB)
}

/// BT.709 Cb and Cr of an sRGB-encoded colour.
pub fn chroma(rgb: [u8; 3]) -> [f32; 2] {
    chroma_in(rgb, &ScopeSpace::SRGB)
}

/// Chroma below this reads as grey.
pub const NEUTRAL: f32 = 0.02;

/// The angle of a chroma point in degrees, 0..360, counter-clockwise from +Cb. `None` for grey.
pub fn hue_degrees([cb, cr]: [f32; 2]) -> Option<f32> {
    if !(cb.is_finite() && cr.is_finite()) || cb.hypot(cr) <= NEUTRAL {
        return None;
    }
    let h = cr.atan2(cb).to_degrees().rem_euclid(360.0);
    Some(if h >= 360.0 { 0.0 } else { h })
}

fn hue_bin(c: [f32; 2], bins: usize) -> usize {
    hue_degrees(c).map_or(0, |h| (h / 360.0 * bins as f32) as usize % bins.max(1))
}

/// The outline of the sRGB gamut on a plot measured in `space`: per hue bin, the highest chroma
/// any sRGB colour reaches there.
pub fn srgb_outline(space: &ScopeSpace, bins: usize) -> Vec<f32> {
    const GRID: usize = 33;
    let mut out = vec![0.0_f32; bins];
    if bins == 0 {
        return out;
    }
    let mut seen = vec![false; bins];
    for axis in 0..3 {
        for fixed in [0.0_f32, 1.0] {
            for i in 0..GRID {
                for j in 0..GRID {
                    let (u, v) = (i as f32 / (GRID - 1) as f32, j as f32 / (GRID - 1) as f32);
                    let mut rgb = [u, v, fixed];
                    rgb.rotate_right(axis);
                    let c = space.chroma_unit(space.encode_from_srgb(rgb));
                    let r = c[0].hypot(c[1]);
                    if r > NEUTRAL {
                        let bin = hue_bin(c, bins);
                        if let (Some(o), Some(s)) = (out.get_mut(bin), seen.get_mut(bin)) {
                            *o = o.max(r);
                            *s = true;
                        }
                    }
                }
            }
        }
    }
    let known: Vec<usize> = (0..bins).filter(|&b| seen[b]).collect();
    if known.is_empty() {
        return out;
    }
    for b in (0..bins).filter(|&b| !seen[b]) {
        let back = (1..bins).find(|d| seen[(b + bins - d) % bins]).unwrap_or(1);
        let ahead = (1..bins).find(|d| seen[(b + d) % bins]).unwrap_or(1);
        let (lo, hi) = (out[(b + bins - back) % bins], out[(b + ahead) % bins]);
        let t = back as f32 / (back + ahead) as f32;
        out[b] = lo + (hi - lo) * t;
    }
    out
}

/// The range of hues human skin falls in on the plot.
pub struct SkinTones;

impl SkinTones {
    pub const CENTER: f32 = 127.0;
    pub const HALF_WIDTH: f32 = 12.0;
    pub const MIN_CHROMA: f32 = 0.04;
    pub const MAX_CHROMA: f32 = 0.3;

    pub fn contains(c: [f32; 2]) -> bool {
        Self::contains_around(c, Self::CENTER)
    }

    pub fn center_in(space: &ScopeSpace) -> f32 {
        if space.is_srgb() {
            return Self::CENTER;
        }
        let (y, r) = (0.5_f32, 0.15_f32);
        let a = Self::CENTER.to_radians();
        let (cb, cr) = (r * a.cos(), r * a.sin());
        let (red, blue) = (y + 1.5748 * cr, y + 1.8556 * cb);
        let green = (y - 0.2126 * red - 0.0722 * blue) / 0.7152;
        let c = space.chroma_unit(space.encode_from_srgb([red, green, blue]));
        hue_degrees(c).unwrap_or(Self::CENTER)
    }

    pub fn contains_in(c: [f32; 2], space: &ScopeSpace) -> bool {
        Self::contains_around(c, Self::center_in(space))
    }

    fn contains_around(c: [f32; 2], center: f32) -> bool {
        let r = c[0].hypot(c[1]);
        let Some(h) = hue_degrees(c) else { return false };
        let d = (h - center).abs();
        (Self::MIN_CHROMA..=Self::MAX_CHROMA).contains(&r) && d.min(360.0 - d) <= Self::HALF_WIDTH
    }
}

/// Chroma geometry of the vectorscope plot.
pub struct VectorscopeGeometry;

impl VectorscopeGeometry {
    pub const SIZE: usize = 160;
    pub const REACH: f32 = 0.6;
    pub const EXTENT_BINS: usize = 72;

    /// Position of a chroma point on a plot whose edge is at chroma `reach`.
    pub fn plot_position_within(c: [f32; 2], reach: f32) -> [f32; 2] {
        let [cb, cr] = if c[0].is_finite() && c[1].is_finite() { c.map(f64::from) } else { [0.0, 0.0] };
        let reach = f64::from(if reach.is_finite() && reach > 0.0 { reach } else { Self::REACH });
        let r = cb.hypot(cr);
        let k = if r > reach { reach / r } else { 1.0 };
        [(0.5 + 0.5 * cb * k / reach) as f32, (0.5 - 0.5 * cr * k / reach) as f32]
    }
}

/// How strongly the vectorscope draws its points.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TraceBrightness {
    Low,
    #[default]
    Normal,
    High,
}

impl TraceBrightness {
    pub const ALL: [Self; 3] = [Self::Low, Self::Normal, Self::High];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Normal => "normal",
            Self::High => "high",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Low => "Dim",
            Self::Normal => "Normal",
            Self::High => "Bright",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.id() == s)
    }
}

/// The orientation of the vectorscope's chroma axes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VectorscopeOrientation {
    #[default]
    Standard,
    RedRight,
}

impl VectorscopeOrientation {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::RedRight => "redRight",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "standard" => Some(Self::Standard),
            "redRight" => Some(Self::RedRight),
            _ => None,
        }
    }
}

/// How the vectorscope draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VectorscopeSettings {
    pub orientation: VectorscopeOrientation,
    pub skin_tones: bool,
    pub rings: bool,
    pub targets: bool,
    pub zoom: u8,
    pub color: bool,
    pub extents: bool,
    pub brightness: TraceBrightness,
}

impl VectorscopeSettings {
    pub const ZOOMS: [u8; 3] = [1, 2, 4];

    pub fn zoom_factor(&self) -> f32 {
        if Self::ZOOMS.contains(&self.zoom) { f32::from(self.zoom) } else { 1.0 }
    }
}

impl Default for VectorscopeSettings {
    fn default() -> Self {
        Self {
            orientation: VectorscopeOrientation::Standard,
            skin_tones: true,
            rings: false,
            targets: true,
            zoom: 1,
            color: true,
            extents: false,
            brightness: TraceBrightness::Normal,
        }
    }
}

/// One typed change from the vectorscope's settings menu or command mapping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VectorscopeChange {
    Orientation(VectorscopeOrientation),
    SkinTones(bool),
    Rings(bool),
    Targets(bool),
    Zoom(u8),
    Color(bool),
    Extents(bool),
    Brightness(TraceBrightness),
    Space(ScopeSpaceId),
}

/// Which values the waveform plots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WaveformChannels {
    #[default]
    Luma,
    Rgb,
    Red,
    Green,
    Blue,
}

impl WaveformChannels {
    pub const ALL: [Self; 5] = [Self::Luma, Self::Rgb, Self::Red, Self::Green, Self::Blue];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Luma => "luma",
            Self::Rgb => "rgb",
            Self::Red => "red",
            Self::Green => "green",
            Self::Blue => "blue",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Luma => "Luma",
            Self::Rgb => "RGB",
            Self::Red => "Red",
            Self::Green => "Green",
            Self::Blue => "Blue",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.id() == s)
    }
}

/// How the waveform draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaveformSettings {
    pub channels: WaveformChannels,
    pub color: bool,
    pub graticule: bool,
    pub clipping: bool,
    pub gain: f32,
}

impl WaveformSettings {
    pub const GAINS: [f32; 5] = [0.25, 0.5, 1.0, 2.0, 4.0];

    pub fn gain_factor(&self) -> f32 {
        if Self::GAINS.contains(&self.gain) { self.gain } else { 1.0 }
    }
}

impl Default for WaveformSettings {
    fn default() -> Self {
        Self { channels: WaveformChannels::Luma, color: true, graticule: true, clipping: true, gain: 1.0 }
    }
}

/// One typed change from the waveform's settings menu or command mapping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WaveformChange {
    Channels(WaveformChannels),
    Color(bool),
    Graticule(bool),
    Clipping(bool),
    Gain(f32),
    Space(ScopeSpaceId),
}

/// The full scope presentation state shared by the commands, the stack and the two settings.
#[derive(Clone, Debug, PartialEq)]
pub struct ScopeSettings {
    pub stack: ScopeStack,
    pub vectorscope: VectorscopeSettings,
    pub waveform: WaveformSettings,
    pub space: ScopeSpaceId,
}

impl Default for ScopeSettings {
    fn default() -> Self {
        Self {
            stack: ScopeStack::default(),
            vectorscope: VectorscopeSettings::default(),
            waveform: WaveformSettings::default(),
            space: ScopeSpaceId::Srgb,
        }
    }
}

impl ScopeSettings {
    pub fn apply_vectorscope(&mut self, change: VectorscopeChange) {
        match change {
            VectorscopeChange::Orientation(v) => self.vectorscope.orientation = v,
            VectorscopeChange::SkinTones(v) => self.vectorscope.skin_tones = v,
            VectorscopeChange::Rings(v) => self.vectorscope.rings = v,
            VectorscopeChange::Targets(v) => self.vectorscope.targets = v,
            VectorscopeChange::Zoom(v) => self.vectorscope.zoom = v,
            VectorscopeChange::Color(v) => self.vectorscope.color = v,
            VectorscopeChange::Extents(v) => self.vectorscope.extents = v,
            VectorscopeChange::Brightness(v) => self.vectorscope.brightness = v,
            VectorscopeChange::Space(v) => self.space = v,
        }
    }

    pub fn apply_waveform(&mut self, change: WaveformChange) {
        match change {
            WaveformChange::Channels(v) => self.waveform.channels = v,
            WaveformChange::Color(v) => self.waveform.color = v,
            WaveformChange::Graticule(v) => self.waveform.graticule = v,
            WaveformChange::Clipping(v) => self.waveform.clipping = v,
            WaveformChange::Gain(v) => self.waveform.gain = v,
            WaveformChange::Space(v) => self.space = v,
        }
    }

    pub fn toggle(&mut self, scope: ScopeKind) {
        match self.stack.is_on(scope) {
            true => self.stack.hide(scope),
            false => self.stack.show(scope),
        }
    }
}

/// One typed action produced by the scopes surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScopeAction {
    Toggle(ScopeKind),
    Front(ScopeKind),
    Vectorscope(VectorscopeChange),
    Waveform(WaveformChange),
}

/// A measured vectorscope, borrowed from the host's raster measurement.
pub struct VectorscopeData<'a> {
    pub size: usize,
    pub counts: &'a [u32],
    pub sums: &'a [[u32; 3]],
    pub total: u32,
    pub reach: f32,
    pub extents: &'a [f32],
}

impl VectorscopeData<'_> {
    pub fn peak(&self) -> u32 {
        self.counts.iter().copied().max().unwrap_or(0)
    }

    pub fn mean_color(&self, i: usize) -> Option<[u8; 3]> {
        let count = *self.counts.get(i)?;
        let sum = *self.sums.get(i)?;
        (count > 0).then(|| sum.map(|s| ((s + count / 2) / count).min(255) as u8))
    }
}

/// One channel grid of a measured waveform, borrowed from the host.
pub struct ColumnGridData<'a> {
    pub columns: usize,
    pub levels: usize,
    pub counts: &'a [u32],
    pub column_pixels: &'a [u32],
    pub total: u32,
    pub clipped_high: u32,
    pub clipped_low: u32,
    pub high_columns: &'a [bool],
    pub low_columns: &'a [bool],
}

impl ColumnGridData<'_> {
    fn share(&self, i: usize) -> Option<f32> {
        let count = *self.counts.get(i)?;
        let in_column = *self.column_pixels.get(i % self.columns.max(1))?;
        (in_column > 0).then_some(count as f32 / in_column as f32)
    }

    /// The share of its column a cell must hold to be drawn at full strength.
    pub fn reference(&self) -> f32 {
        let mut shares: Vec<f32> = (0..self.counts.len()).filter(|&i| self.counts[i] > 0).filter_map(|i| self.share(i)).collect();
        shares.sort_by(f32::total_cmp);
        let at = shares.len().saturating_sub(1) * 98 / 100;
        shares.get(at).copied().filter(|s| *s > 0.0).unwrap_or(1.0)
    }

    pub fn density(&self, i: usize, reference: f32) -> f32 {
        self.share(i).map_or(0.0, |s| (s / reference).clamp(0.0, 1.0))
    }

    pub fn clips_high(&self, col: usize) -> bool {
        self.high_columns.get(col).copied().unwrap_or(false)
    }

    pub fn clips_low(&self, col: usize) -> bool {
        self.low_columns.get(col).copied().unwrap_or(false)
    }
}

/// A measured waveform's four grids, borrowed from the host.
pub struct WaveformData<'a> {
    pub luma: ColumnGridData<'a>,
    pub sums: &'a [[u32; 3]],
    pub red: ColumnGridData<'a>,
    pub green: ColumnGridData<'a>,
    pub blue: ColumnGridData<'a>,
}

impl WaveformData<'_> {
    pub fn mean_color(&self, i: usize) -> Option<[u8; 3]> {
        let count = *self.luma.counts.get(i)?;
        let sum = *self.sums.get(i)?;
        (count > 0).then(|| sum.map(|s| ((s + count / 2) / count).min(255) as u8))
    }
}

/// The scopes' next render request parameters, without any engine types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameRequest {
    pub library: u64,
    pub photo: u64,
    pub space: ScopeSpaceId,
    pub soft_proof: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_stack_dedups_and_keeps_a_front() {
        let mut s = ScopeStack::new(vec![ScopeKind::Vectorscope, ScopeKind::Vectorscope], None);
        assert_eq!(s.on(), [ScopeKind::Vectorscope]);
        assert_eq!(s.front(), Some(ScopeKind::Vectorscope));
        s.show(ScopeKind::Waveform);
        s.bring_to_front(ScopeKind::Vectorscope);
        s.hide(ScopeKind::Waveform);
        assert_eq!(s.front(), Some(ScopeKind::Vectorscope));
        s.hide(ScopeKind::Vectorscope);
        assert!(!s.bring_to_front(ScopeKind::Waveform) && s.is_empty());
    }

    #[test]
    fn srgb_space_math_matches_known_chroma_and_targets() {
        let grey = chroma([128, 128, 128]);
        assert!(grey[0].abs() < 1e-6 && grey[1].abs() < 1e-6);
        let red = chroma([255, 0, 0]);
        assert!(red[1] > 0.0 && red[0] < 0.0);
        let targets = ScopeSpace::SRGB.targets();
        assert!(targets.iter().all(|t| t[0].hypot(t[1]) <= VectorscopeGeometry::REACH));
        assert!((luma([255, 255, 255]) - 1.0).abs() < 1e-6);
        assert_eq!(SkinTones::center_in(&ScopeSpace::SRGB), SkinTones::CENTER);
        assert!(hue_degrees(grey).is_none());
    }

    #[test]
    fn settings_apply_typed_changes() {
        let mut s = ScopeSettings::default();
        s.apply_vectorscope(VectorscopeChange::Zoom(2));
        s.apply_waveform(WaveformChange::Channels(WaveformChannels::Rgb));
        s.apply_waveform(WaveformChange::Space(ScopeSpaceId::DisplayP3));
        assert_eq!(s.vectorscope.zoom_factor(), 2.0);
        assert_eq!(s.waveform.channels, WaveformChannels::Rgb);
        assert_eq!(s.space, ScopeSpaceId::DisplayP3);
        s.toggle(ScopeKind::Waveform);
        assert_eq!(s.stack.front(), Some(ScopeKind::Waveform));
    }
}
