//! Original render recipes. Maker identifies compatible capture metadata only.
//! The descriptive names refer to the effect of each recipe in our pipeline.
use super::{Filter, Style};

const fn color(id: &'static str, name: &'static str, tone: [f64; 4], color: [f64; 3], palette: [f64; 4]) -> Style {
    Style::new(id, name, "FUJIFILM", "FUJIFILM · Approximate styles", tone, color, palette)
}
const fn mono(id: &'static str, name: &'static str, rich: bool, filter: Filter) -> Style {
    let (tone, clarity) = if rich { ([18., -12., 7., -11.], 12.) } else { ([6., -5., 4., -4.], 2.) };
    color(id, name, tone, [0., 0., clarity], [0.; 4]).mono(filter)
}
pub(super) const STYLES: &[Style] = &[
    color("lc.camera.f.normal", "Everyday color", [7., -9., 6., -3.], [6., 2., 2.], [2., -2., 4., -2.]),
    color("lc.camera.f.slide", "Brilliant landscape", [19., -8., -6., -8.], [19., 11., 5.], [0., -9., 15., -14.]),
    color("lc.camera.f.soft", "Soft daylight", [-9., -19., 14., 3.], [9., -2., -5.], [8., -3., 6., 3.]),
    color("lc.camera.f.documentary", "Muted documentary", [13., -12., -10., -4.], [-6., -20., 4.], [2., 10., -12., -9.]).tint([42., 4., 194., 7.]),
    color("lc.camera.f.clean", "Clean contrast", [12., -17., 6., -6.], [1., -3., 6.], [3., 0., 2., -3.]),
    color("lc.camera.f.portrait", "Portrait depth", [10., -12., 4., -6.], [0., -6., -2.], [9., 1., -3., -4.]),
    color("lc.camera.f.studio", "Studio softness", [-14., -23., 16., 7.], [-4., -8., -9.], [10., 0., -8., 6.]),
    color("lc.camera.f.negative", "Dense print", [21., -15., -11., -4.], [8., -5., 5.], [4., 14., -6., -8.]).tint([29., 7., 182., 8.]),
    color("lc.camera.f.amber", "Amber print", [8., -18., -2., 6.], [7., -6., -2.], [5., -8., -6., -4.]).tint([40., 16., 21., 6.]),
    color("lc.camera.f.cinema", "Quiet cinema", [-21., -28., 19., 10.], [-4., -19., -6.], [4., 4., -9., 3.]).tint([41., 3., 201., 4.]),
    color("lc.camera.f.silver", "Silver contrast", [32., -14., -13., -6.], [-9., -46., 13.], [2., -2., -12., -6.]),
    mono("lc.camera.f.ink", "Ink monochrome", true, Filter::Clear),
    mono("lc.camera.f.ink.yellow", "Ink · Yellow filter", true, Filter::Yellow),
    mono("lc.camera.f.ink.red", "Ink · Red filter", true, Filter::Red),
    mono("lc.camera.f.ink.green", "Ink · Green filter", true, Filter::Green),
    mono("lc.camera.f.gray", "Smooth monochrome", false, Filter::Clear),
    mono("lc.camera.f.gray.yellow", "Smooth · Yellow filter", false, Filter::Yellow),
    mono("lc.camera.f.gray.red", "Smooth · Red filter", false, Filter::Red),
    mono("lc.camera.f.gray.green", "Smooth · Green filter", false, Filter::Green),
    mono("lc.camera.f.toned", "Warm silver", false, Filter::Clear).tint([43., 18., 27., 13.]),
];

#[cfg(test)]
mod tests {
    use lightcraft_develop::DevelopSettings;
    #[test]
    fn camera_style_red_and_yellow_filters_darkening_a_blue_sky_have_different_strengths() {
        let mut s = DevelopSettings::default();
        let mut apply = |id: &str| {
            s.profile.id = id.to_owned();
            crate::profiles::effective(&s).into_owned()
        };
        let red = apply("lc.camera.f.ink.red");
        let yellow = apply("lc.camera.f.ink.yellow");
        let green = apply("lc.camera.f.ink.green");
        assert!(super::super::monochrome(&red));
        assert!(red.bw_mix.blue < yellow.bw_mix.blue && yellow.bw_mix.blue < 0.);
        assert!(green.bw_mix.green > red.bw_mix.green && green.bw_mix.red < red.bw_mix.red);
        assert_eq!(red.light, yellow.light);
    }
}
