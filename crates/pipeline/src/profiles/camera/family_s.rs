//! Original interpretations for the ten capture modes of the ILCE-7RM5 family.
use super::{Filter, Style};

const fn look(id: &'static str, name: &'static str, tone: [f64; 4], color: [f64; 3], palette: [f64; 4]) -> Style {
    Style::new(id, name, "SONY", "SONY · Approximate styles", tone, color, palette)
}

pub(super) const STYLES: &[Style] = &[
    look("lc.camera.s.st", "Balanced light", [5., -8., 3., -2.], [4., 1., 4.], [1., 2., 3., -2.]),
    look("lc.camera.s.pt", "Gentle skin", [-6., -15., 12., 3.], [2., -5., -7.], [10., -4., -4., 2.]).tint([33., 3., 18., 1.]),
    look("lc.camera.s.nt", "Low chroma", [-13., -21., 14., 5.], [-6., -11., -6.], [3., 0., -3., 4.]),
    look("lc.camera.s.vv", "Bold color", [14., -11., -5., -7.], [14., 10., 4.], [2., -4., 12., -6.]),
    look("lc.camera.s.vv2", "Bright detail", [11., 5., 9., -4.], [21., 8., 12.], [7., -5., 8., 6.]),
    look("lc.camera.s.fl", "Deep greens", [23., -19., -8., 3.], [-6., -14., 6.], [4., 15., 8., -13.]).tint([45., 5., 200., 7.]),
    look("lc.camera.s.in", "Matte color", [-19., -15., 14., 21.], [-8., -17., -5.], [5., -6., -7., 8.]).tint([46., 7., 220., 4.]),
    look("lc.camera.s.sh", "Airy light", [-12., 9., 27., 9.], [15., -2., -9.], [11., 5., 2., 12.]),
    look("lc.camera.s.bw", "Graphite", [14., -11., 4., -9.], [0., 0., 7.], [0.; 4]).mono(Filter::Clear),
    look("lc.camera.s.se", "Warm bronze", [7., -14., 12., 6.], [0., 0., 0.], [0.; 4]).mono(Filter::Clear).tint([46., 15., 25., 17.]),
];
