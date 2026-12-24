//! Camera-oriented creative profiles. A look operates on a temporary render plan after
//! sensor calibration. Switching it never bakes a contrast curve into the user's sliders.
use lightcraft_develop::{DevelopSettings, Wheel};

mod family_f;
mod family_s;

#[derive(Clone, Copy)]
enum Filter {
    Clear,
    Yellow,
    Red,
    Green,
}

pub struct Style {
    pub id: &'static str,
    pub name: &'static str,
    pub make: &'static str,
    pub group: &'static str,
    /// Contrast, highlights, shadows and black point.
    tone: [f64; 4],
    /// Vibrance, saturation and local contrast.
    color: [f64; 3],
    /// Skin luminance, foliage hue, sky saturation and sky luminance.
    palette: [f64; 4],
    /// Highlight and shadow hue, saturation pairs.
    tint: [f64; 4],
    mono: Option<Filter>,
}

impl Style {
    const fn new(
        id: &'static str,
        name: &'static str,
        make: &'static str,
        group: &'static str,
        tone: [f64; 4],
        color: [f64; 3],
        palette: [f64; 4],
    ) -> Self {
        Self { id, name, make, group, tone, color, palette, tint: [0.; 4], mono: None }
    }

    const fn tint(mut self, values: [f64; 4]) -> Self {
        self.tint = values;
        self
    }

    const fn mono(mut self, filter: Filter) -> Self {
        self.mono = Some(filter);
        self
    }

    pub fn is_monochrome(&self) -> bool {
        self.mono.is_some()
    }

    pub(super) fn apply(&self, src: &DevelopSettings, amount: f64) -> DevelopSettings {
        let mut s = src.clone();
        let add = |v: &mut f64, delta: f64| {
            if delta != 0. {
                *v = (*v + amount * delta).clamp(-100., 100.);
            }
        };
        let [contrast, highlights, shadows, blacks] = self.tone;
        add(&mut s.light.contrast, contrast);
        add(&mut s.light.highlights, highlights);
        add(&mut s.light.shadows, shadows);
        add(&mut s.light.blacks, blacks);
        let [vibrance, saturation, clarity] = self.color;
        add(&mut s.color.vibrance, vibrance);
        add(&mut s.color.saturation, saturation);
        add(&mut s.effects.clarity, clarity);
        let [skin, foliage, blue, sky] = self.palette;
        add(&mut s.mixer.orange.lum, skin);
        add(&mut s.mixer.green.hue, foliage);
        add(&mut s.mixer.blue.sat, blue);
        add(&mut s.mixer.blue.lum, sky);
        if let Some(filter) = self.mono {
            s.treatment = lightcraft_develop::Treatment::Bw;
            let [red, orange, yellow, green, aqua, blue] = match filter {
                Filter::Clear => [0.; 6],
                Filter::Yellow => [7., 10., 18., 4., -11., -19.],
                Filter::Red => [32., 23., 8., -13., -27., -43.],
                Filter::Green => [-18., -7., 6., 29., 8., -9.],
            };
            add(&mut s.bw_mix.red, red);
            add(&mut s.bw_mix.orange, orange);
            add(&mut s.bw_mix.yellow, yellow);
            add(&mut s.bw_mix.green, green);
            add(&mut s.bw_mix.aqua, aqua);
            add(&mut s.bw_mix.blue, blue);
        }
        let [warmth, warm, coolness, cool] = self.tint;
        tint(&mut s.grading.highlights, warmth, amount * warm);
        tint(&mut s.grading.shadows, coolness, amount * cool);
        s
    }
}

/// Add chroma as vectors, so a user's existing grade retains its direction and lightness.
fn tint(wheel: &mut Wheel, hue: f64, strength: f64) {
    if strength == 0. {
        return;
    }
    let (y, x) = wheel.hue.to_radians().sin_cos();
    let (dy, dx) = hue.to_radians().sin_cos();
    let (x, y) = (x * wheel.sat + dx * strength, y * wheel.sat + dy * strength);
    wheel.hue = y.atan2(x).to_degrees().rem_euclid(360.);
    wheel.sat = x.hypot(y).min(100.);
}

const GENERAL: &str = "Camera styles · General";
const COMMON: &[Style] = &[
    Style::new("lc.camera.daylight", "Clear daylight", "", GENERAL, [6., -12., 5., -3.], [6., 2., 3.], [2., -2., 4., -4.]),
    Style::new("lc.camera.shade", "Open shade", "", GENERAL, [-7., -17., 18., 4.], [4., -4., -3.], [6., -4., -7., 3.]).tint([42., 5., 220., 2.]),
    Style::new("lc.camera.dusk", "Deep dusk", "", GENERAL, [14., -19., -8., -4.], [2., -12., 5.], [3., 10., 7., -11.]).tint([35., 8., 212., 8.]),
];

pub fn styles() -> impl Iterator<Item = &'static Style> {
    COMMON.iter().chain(family_f::STYLES).chain(family_s::STYLES)
}

pub fn find(id: &str) -> Option<&'static Style> {
    if !id.starts_with("lc.camera.") {
        return None;
    }
    styles().find(|s| s.id == id)
}

pub fn monochrome(s: &DevelopSettings) -> bool {
    s.profile.amount > 0. && find(&s.profile.id).is_some_and(Style::is_monochrome)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn style_strength_interpolates_and_the_users_grade_survives() {
        let mut original = DevelopSettings::default();
        original.grading.highlights = Wheel { hue: 260., sat: 22., lum: 10. };
        original.profile.id = "lc.camera.shade".into();
        original.profile.amount = 0.;
        assert_eq!(*crate::profiles::effective(&original), original);
        original.profile.amount = 50.;
        let half = crate::profiles::effective(&original).into_owned();
        original.profile.amount = 100.;
        let full = crate::profiles::effective(&original);
        assert!(original.light.shadows < half.light.shadows && half.light.shadows < full.light.shadows);
        assert_eq!(full.grading.highlights.lum, original.grading.highlights.lum);
        assert_ne!(full.grading.highlights.hue, original.grading.highlights.hue);
        assert!(full.grading.highlights.sat < original.grading.highlights.sat);
    }
}
