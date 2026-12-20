//! Standalone Vectorscope view: graticule, targets, skin-tone band, trace texture slot and hover
//! marker. The raster measurement and texture upload stay with the host.
use std::sync::Arc;

use craft::ui::buttons::IconButton;
use craft::ui::contract::{Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::display::Divider;
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::primitives::IconSpec;
use egui::emath::Rot2;
use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Align2, Color32, Pos2, Rect, Shape, Stroke, TextureId, Ui, pos2, vec2};
use lightcraft_workspace_api::{
    PhotoRef,
    scopes::{
        ScopeAction, SkinTones, TraceBrightness, VectorscopeChange, VectorscopeData, VectorscopeGeometry, VectorscopeOrientation,
        VectorscopeSettings, chroma, chroma_in, srgb_outline,
    },
};

use super::{Data, Measurement, Model, SPACE_LINE, space_rows, space_wraps};
use crate::{
    icons::Icon,
    labels::Labels,
    registry,
    target::{self, IconGlyph, Target},
    theme::Tokens,
};

pub const KEYS: &[&str] = &[
    "1×",
    "2×",
    "4×",
    "Bright",
    "Brightness",
    "Color",
    "Color Targets",
    "Dim",
    "Extents",
    "Guides",
    "Measuring…",
    "No vectorscope for this photo",
    "Normal",
    "Points",
    "Red",
    "Red on the Right",
    "Saturation Rings",
    "Skin Tone Line",
    "Skin tone range",
    "Skin tones of every complexion fall along this line",
    "Vectorscope",
    "Vectorscope settings",
    "Zoom",
    "{color} at 75 % saturation",
    "Magenta",
    "Blue",
    "Cyan",
    "Green",
    "Yellow",
];

/// The strip above the plot, with its name; and the room under the plot.
const HEADER: f32 = 22.0;
const FOOTER: f32 = 6.0;
/// The plot's largest side, in points; it shrinks with a narrow panel.
const MAX_SIDE: f32 = 220.0;
const MIN_SIDE: f32 = 80.0;
/// Room round the plot's rim for the dots and the skin badge that sit on it.
const MARGIN: f32 = 9.0;
/// The 100 % primaries and secondaries, counter-clockwise from red, and their names.
const TARGETS: [[u8; 3]; 6] = [[255, 0, 0], [255, 0, 255], [0, 0, 255], [0, 255, 255], [0, 255, 0], [255, 255, 0]];
const TARGET_NAMES: [&str; 6] = ["Red", "Magenta", "Blue", "Cyan", "Green", "Yellow"];
/// The skin badge's radius.
const BADGE: f32 = 8.5;
/// How many hue bins the sRGB gamut outline is drawn with.
const GAMUT_BINS: usize = 180;

pub(super) fn show(ui: &mut Ui, model: &Model<'_>, text: &Labels, actions: &mut Vec<ScopeAction>) {
    let t = Tokens::get(ui.ctx());
    let w = ui.available_width();
    let side = (w - 24.0).clamp(MIN_SIDE, MAX_SIDE);
    let set = model.vectorscope;
    let labels = header_labels(set, text);
    let wraps = space_wraps(ui, &t, w, &labels, model.space, text);
    let header_h = HEADER + if wraps { SPACE_LINE } else { 0.0 };
    let (r, _) = ui.allocate_exact_size(vec2(w, header_h + side + FOOTER), egui::Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(r, 0.0, t.field);
    p.line_segment([r.left_top(), r.right_top()], Stroke::new(1.0, t.divider));
    header(ui, model, r, &labels, wraps, text, actions);
    let space = model.space;
    let metrics = model.metrics;
    let outer = Rect::from_center_size(pos2(r.center().x, r.top() + header_h + side / 2.0), vec2(side, side));
    let plot = Plot::new(outer.shrink(MARGIN), set.orientation, metrics);
    let reach = VectorscopeGeometry::REACH / set.zoom_factor();
    paint_backdrop(&p, plot.rect, &t);
    let mut status = None;
    match &model.measurement {
        Measurement::Measured { data: Data::Vectorscope(data), trace } => {
            if let Some(trace) = trace {
                p.add(Shape::mesh(plot.density_mesh(trace.id)));
            }
            if set.extents {
                paint_extents(&p, plot, data, &t);
            }
        }
        Measurement::Measured { .. } => {}
        Measurement::Measuring => status = Some(text.text("Measuring…").to_owned()),
        Measurement::Unavailable => status = Some(text.text("No vectorscope for this photo").to_owned()),
    }
    paint_graticule(&p, plot, &t, reach, set, metrics);
    if let Some(hover) = model.hover.filter(|h| h.space == space) {
        paint_marker(&p, plot, reach, hover.rgb, &t, metrics);
    }
    if let Some(status) = status {
        p.text(plot.rect.center(), Align2::CENTER_CENTER, status, t.font(12.5), t.text_label);
    }
    if target::live(ui) {
        targets(ui, model.photo, plot, reach, set, metrics, text);
    }
}

/// The header's labels before the colour space.
fn header_labels(set: VectorscopeSettings, text: &Labels) -> Vec<String> {
    let mut labels = vec![text.text("Vectorscope").to_owned()];
    if set.zoom_factor() > 1.0 {
        labels.push(format!("{}×", set.zoom));
    }
    labels
}

fn header(ui: &mut Ui, model: &Model<'_>, r: Rect, labels: &[String], wraps: bool, text: &Labels, actions: &mut Vec<ScopeAction>) {
    let t = Tokens::get(ui.ctx());
    let set = model.vectorscope;
    let space = model.space;
    let p = ui.painter().clone();
    let y = r.top() + HEADER / 2.0 + 2.0;
    super::paint_header_labels(&p, pos2(r.left() + 12.0, y), &t, labels, space, wraps, text);
    let at = Rect::from_center_size(pos2(r.right() - 18.0, y), vec2(24.0, 20.0));
    let glyph = IconGlyph(Icon::More);
    let shown = IconButton::new(IconSpec::glyph(&glyph))
        .id_salt("vectorscope-settings")
        .label(text.text("Vectorscope settings").to_owned())
        .tooltip(text.text("Vectorscope settings").to_owned())
        .show_at(ui, at);
    let live = target::live(ui);
    if live {
        registry::register_response("button:vectorscopeSettings", at, &shown.response);
    }
    if live {
        let mut picked: Option<ScopeAction> = None;
        Menu::new(text.text("Vectorscope settings").to_owned()).id_salt("vectorscope-settings-menu").opened_by(&shown.response, Trigger::Click).show(
            ui,
            |ui, _| {
                if let Some(change) = settings_menu(ui, set, space, text) {
                    picked = Some(ScopeAction::Vectorscope(change));
                }
            },
        );
        if let Some(action) = picked {
            actions.push(action);
        }
    }
}

fn settings_menu(
    ui: &mut Ui,
    set: VectorscopeSettings,
    space: lightcraft_workspace_api::scopes::ScopeSpaceId,
    text: &Labels,
) -> Option<VectorscopeChange> {
    let live = target::live(ui);
    let mut picked = None;
    let mut row = |ui: &mut Ui, label: &str, checked: bool, change: VectorscopeChange| {
        let shown = MenuItem::new(text.text(label).to_owned()).id_salt(("vectorscope-setting", label)).check(checked).keep_open(true).show(ui);
        if live && shown.ran {
            picked = Some(change);
        }
        shown.response
    };
    MenuItem::heading(text.text("Points").to_owned()).show(ui);
    row(ui, "Color", set.color, VectorscopeChange::Color(!set.color));
    row(ui, "Extents", set.extents, VectorscopeChange::Extents(!set.extents));
    Divider::horizontal().show(ui);
    MenuItem::heading(text.text("Guides").to_owned()).show(ui);
    row(ui, "Skin Tone Line", set.skin_tones, VectorscopeChange::SkinTones(!set.skin_tones));
    row(ui, "Saturation Rings", set.rings, VectorscopeChange::Rings(!set.rings));
    row(ui, "Color Targets", set.targets, VectorscopeChange::Targets(!set.targets));
    let red_right = set.orientation == VectorscopeOrientation::RedRight;
    let next = if red_right { VectorscopeOrientation::Standard } else { VectorscopeOrientation::RedRight };
    let toggle = row(ui, "Red on the Right", red_right, VectorscopeChange::Orientation(next));
    if live {
        registry::register_response("vectorscopeOrientation", toggle.rect, &toggle);
    }
    Divider::horizontal().show(ui);
    MenuItem::heading(text.text("Zoom").to_owned()).show(ui);
    for (z, label) in VectorscopeSettings::ZOOMS.into_iter().zip(ZOOM_LABELS) {
        row(ui, label, set.zoom == z, VectorscopeChange::Zoom(z));
    }
    Divider::horizontal().show(ui);
    MenuItem::heading(text.text("Brightness").to_owned()).show(ui);
    for b in TraceBrightness::ALL {
        row(ui, b.label(), set.brightness == b, VectorscopeChange::Brightness(b));
    }
    Divider::horizontal().show(ui);
    if let Some(space) = space_rows(ui, "vectorscopeSpace", "vectorscope-space", space, text) {
        picked = Some(VectorscopeChange::Space(space));
    }
    picked
}

const ZOOM_LABELS: [&str; 3] = ["1×", "2×", "4×"];

fn targets(
    ui: &mut Ui,
    photo: PhotoRef,
    plot: Plot,
    reach: f32,
    set: VectorscopeSettings,
    space: &lightcraft_workspace_api::scopes::ScopeSpace,
    text: &Labels,
) {
    let shown = target::target(ui, ("vectorscope", photo), plot.rect, Target::new(text.text("Vectorscope")));
    registry::register_response("vectorscope", plot.rect, &shown.response);
    if set.targets {
        for (c, name) in space.targets().into_iter().zip(TARGET_NAMES) {
            let Some(at) = target_box(plot, reach, c) else { continue };
            let what = text.format("{color} at 75 % saturation", &[("color", text.text(name).to_owned())]);
            let area = at.expand(3.0);
            let shown = target::target(ui, ("vectorscopeTarget", name, photo), area, Target::new(what.clone()).tooltip(what).hover_only());
            registry::register_response(format!("vectorscopeTarget:{}", name.to_lowercase()), area, &shown.response);
        }
    }
    if set.skin_tones {
        let badge = Rect::from_center_size(at_angle(plot, SkinTones::center_in(space), plot.rect.width() / 2.0), vec2(BADGE * 2.0, BADGE * 2.0));
        let tip = text.text("Skin tones of every complexion fall along this line");
        let skin = target::target(ui, ("vectorscopeSkin", photo), badge, Target::new(text.text("Skin tone range")).tooltip(tip));
        registry::register_response("vectorscopeSkin", badge, &skin.response);
    }
}

fn paint_extents(p: &egui::Painter, plot: Plot, data: &VectorscopeData<'_>, t: &Tokens) {
    if data.extents.iter().all(|&e| e <= 0.0) {
        return;
    }
    let n = data.extents.len() as f32;
    let points: Vec<Pos2> = data
        .extents
        .iter()
        .enumerate()
        .map(|(i, &e)| {
            let degrees = (i as f32 + 0.5) / n * 360.0;
            at_angle(plot, degrees, (e / data.reach).min(1.0) * plot.rect.width() / 2.0)
        })
        .collect();
    p.add(Shape::closed_line(points, Stroke::new(1.25, t.text)));
}

#[derive(Clone, Copy)]
pub struct Plot {
    pub rect: Rect,
    pub rotation: Rot2,
}

impl Plot {
    pub fn new(rect: Rect, orientation: VectorscopeOrientation, space: &lightcraft_workspace_api::scopes::ScopeSpace) -> Self {
        let rotation = match orientation {
            VectorscopeOrientation::Standard => Rot2::IDENTITY,
            VectorscopeOrientation::RedRight => {
                let [cb, cr] = chroma_in([255, 0, 0], space);
                Rot2::from_angle(cr.atan2(cb))
            }
        };
        Self { rect, rotation }
    }

    pub fn point(self, reach: f32, chroma: [f32; 2]) -> Pos2 {
        let c = self.rect.center();
        c + self.rotation * (on_plot(self.rect, reach, chroma) - c)
    }

    pub fn density_mesh(self, texture: TextureId) -> Mesh {
        let mut mesh = Mesh::with_texture(texture);
        mesh.add_rect_with_uv(self.rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        mesh.rotate(self.rotation, self.rect.center());
        mesh
    }
}

pub fn on_plot(plot: Rect, reach: f32, c: [f32; 2]) -> Pos2 {
    let [u, v] = VectorscopeGeometry::plot_position_within(c, reach);
    pos2(plot.left() + u * plot.width(), plot.top() + v * plot.height())
}

pub fn at_angle(plot: Plot, degrees: f32, radius: f32) -> Pos2 {
    let a = degrees.to_radians();
    plot.rect.center() + plot.rotation * vec2(a.cos(), -a.sin()) * radius
}

fn paint_backdrop(p: &egui::Painter, plot: Rect, t: &Tokens) {
    p.circle_filled(plot.center(), plot.width() / 2.0, t.inset);
}

pub fn target_box(plot: Plot, reach: f32, c: [f32; 2]) -> Option<Rect> {
    let three_quarters = c.map(|v| v * 0.75);
    (three_quarters[0].hypot(three_quarters[1]) < reach).then(|| Rect::from_center_size(plot.point(reach, three_quarters), vec2(7.0, 7.0)))
}

fn paint_graticule(
    p: &egui::Painter,
    plot: Plot,
    t: &Tokens,
    reach: f32,
    set: VectorscopeSettings,
    space: &lightcraft_workspace_api::scopes::ScopeSpace,
) {
    let (c, rim) = (plot.rect.center(), plot.rect.width() / 2.0);
    if set.rings {
        paint_rings(p, plot, t, reach);
    }
    if !space.is_srgb() {
        paint_srgb_gamut(p, plot, t, reach, space);
    }
    if set.targets {
        paint_targets(p, plot, t, reach, space);
    }
    if set.skin_tones {
        paint_skin_range(p, plot, t, reach, space);
    }
    let steps = 120;
    for i in 0..steps {
        let (a, b) = (360.0 * i as f32 / steps as f32, 360.0 * (i + 1) as f32 / steps as f32);
        let color = vivid(hue_color_at((a + b) / 2.0));
        p.line_segment([at_angle(plot, a, rim), at_angle(plot, b, rim)], Stroke::new(2.5, color));
    }
    for (rgb, chroma) in TARGETS.into_iter().zip(space.targets()) {
        let dot = c + (plot.point(VectorscopeGeometry::REACH, chroma) - c).normalized() * rim;
        p.circle_filled(dot, 4.5, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
        p.circle_stroke(dot, 4.5, Stroke::new(1.5, t.field));
    }
    if set.skin_tones {
        paint_skin_badge(p, at_angle(plot, SkinTones::center_in(space), rim), t);
    }
}

fn paint_srgb_gamut(p: &egui::Painter, plot: Plot, t: &Tokens, reach: f32, space: &lightcraft_workspace_api::scopes::ScopeSpace) {
    let outline = srgb_outline_cached(p.ctx(), space);
    let n = outline.len().max(1) as f32;
    let mut points: Vec<Pos2> = outline
        .iter()
        .enumerate()
        .map(|(i, &e)| at_angle(plot, (i as f32 + 0.5) / n * 360.0, (e / reach).min(1.0) * plot.rect.width() / 2.0))
        .collect();
    if let Some(&first) = points.first() {
        points.push(first);
        p.extend(Shape::dashed_line(&points, Stroke::new(1.0, t.text_dim), 4.0, 3.0));
    }
}

fn srgb_outline_cached(ctx: &egui::Context, space: &lightcraft_workspace_api::scopes::ScopeSpace) -> Arc<[f32]> {
    type Made = (lightcraft_workspace_api::scopes::ScopeSpace, usize, Arc<[f32]>);
    let id = egui::Id::unique("vectorscope-srgb-outline");
    if let Some((s, bins, outline)) = ctx.data(|d| d.get_temp::<Made>(id))
        && s == *space
        && bins == GAMUT_BINS
    {
        return outline;
    }
    let outline: Arc<[f32]> = srgb_outline(space, GAMUT_BINS).into();
    ctx.data_mut(|d| d.insert_temp(id, (*space, GAMUT_BINS, outline.clone())));
    outline
}

fn paint_rings(p: &egui::Painter, plot: Plot, t: &Tokens, reach: f32) {
    let (c, rim) = (plot.rect.center(), plot.rect.width() / 2.0);
    for f in [0.25f32, 0.5, 0.75] {
        let radius = rim * VectorscopeGeometry::REACH * f / reach;
        if radius > rim * 0.97 {
            continue;
        }
        let n = (radius * std::f32::consts::TAU / 2.0).max(8.0) as usize;
        let ring: Vec<Pos2> = (0..=n).map(|k| c + plot.rotation * egui::Vec2::angled(k as f32 / n as f32 * std::f32::consts::TAU) * radius).collect();
        p.extend(Shape::dashed_line(&ring, Stroke::new(0.8, t.text_dim.gamma_multiply(0.5)), 4.0, 3.5));
    }
}

fn paint_targets(p: &egui::Painter, plot: Plot, t: &Tokens, reach: f32, space: &lightcraft_workspace_api::scopes::ScopeSpace) {
    let (c, rim) = (plot.rect.center(), plot.rect.width() / 2.0);
    for chroma in space.targets() {
        let dir = (plot.point(VectorscopeGeometry::REACH, chroma) - c).normalized();
        p.extend(Shape::dashed_line(&[c, c + dir * rim], Stroke::new(1.0, t.text_dim.gamma_multiply(0.7)), 3.0, 3.0));
        if let Some(target) = target_box(plot, reach, chroma) {
            p.rect_stroke(target, 1.0, Stroke::new(1.0, t.text_dim), egui::StrokeKind::Middle);
        }
    }
}

fn paint_skin_range(p: &egui::Painter, plot: Plot, t: &Tokens, reach: f32, space: &lightcraft_workspace_api::scopes::ScopeSpace) {
    let center = SkinTones::center_in(space);
    let rim = plot.rect.width() / 2.0;
    let (inner, outer) = ((rim * SkinTones::MIN_CHROMA / reach).min(rim), (rim * SkinTones::MAX_CHROMA / reach).min(rim));
    let (from, to) = (center - SkinTones::HALF_WIDTH, center + SkinTones::HALF_WIDTH);
    let fill = t.text_label.gamma_multiply(0.2);
    let mut mesh = Mesh::default();
    let steps = 16u32;
    for i in 0..=steps {
        let a = from + (to - from) * i as f32 / steps as f32;
        for radius in [inner, outer] {
            mesh.vertices.push(Vertex { pos: at_angle(plot, a, radius), uv: WHITE_UV, color: fill });
        }
    }
    for i in 0..steps {
        let (k, n) = (i * 2, (i + 1) * 2);
        mesh.add_triangle(k, n, k + 1);
        mesh.add_triangle(n, n + 1, k + 1);
    }
    p.add(Shape::mesh(mesh));
    let edge = Stroke::new(1.0, t.text_label.gamma_multiply(0.7));
    let arc = |radius: f32| (0..=steps).map(move |i| at_angle(plot, from + (to - from) * i as f32 / steps as f32, radius));
    let mut outline: Vec<Pos2> = arc(outer).collect();
    outline.extend(arc(inner).collect::<Vec<_>>().into_iter().rev());
    p.add(Shape::closed_line(outline, edge));
    p.line_segment([plot.rect.center(), at_angle(plot, center, rim)], Stroke::new(1.25, t.text_label));
}

fn paint_skin_badge(p: &egui::Painter, at: Pos2, t: &Tokens) {
    p.circle_filled(at, BADGE, t.field);
    p.circle_stroke(at, BADGE, Stroke::new(1.25, t.text_label));
    p.circle_filled(at + vec2(0.0, -2.4), 2.4, t.text_label);
    let shoulders: Vec<Pos2> = (0..=10)
        .map(|i| {
            let a = std::f32::consts::PI * i as f32 / 10.0;
            at + vec2(-a.cos() * 4.4, 5.6 - a.sin() * 4.4)
        })
        .collect();
    p.add(Shape::convex_polygon(shoulders, t.text_label, Stroke::NONE));
}

fn paint_marker(p: &egui::Painter, plot: Plot, reach: f32, rgb: [u8; 3], t: &Tokens, space: &lightcraft_workspace_api::scopes::ScopeSpace) {
    let at = plot.point(reach, chroma_in(rgb, space));
    let [r, g, b] = space.to_srgb8(rgb);
    p.circle_filled(at, 5.0, Color32::from_rgb(r, g, b));
    p.circle_stroke(at, 6.0, Stroke::new(2.5, t.canvas));
    p.circle_stroke(at, 6.0, Stroke::new(1.25, t.text));
    p.line_segment([at - vec2(11.0, 0.0), at - vec2(8.0, 0.0)], Stroke::new(1.25, t.text));
    p.line_segment([at + vec2(8.0, 0.0), at + vec2(11.0, 0.0)], Stroke::new(1.25, t.text));
    p.line_segment([at - vec2(0.0, 11.0), at - vec2(0.0, 8.0)], Stroke::new(1.25, t.text));
    p.line_segment([at + vec2(0.0, 8.0), at + vec2(0.0, 11.0)], Stroke::new(1.25, t.text));
}

/// Whether a backdrop is dark (points glow on it).
pub fn is_dark(c: Color32) -> bool {
    0.2126 * f32::from(c.r()) + 0.7152 * f32::from(c.g()) + 0.0722 * f32::from(c.b()) < 128.0
}

/// How the vectorscope's points are drawn.
#[derive(Clone, Copy)]
pub struct Look {
    pub neutral: Color32,
    pub dark: bool,
    pub color: bool,
    pub brightness: TraceBrightness,
    pub space: lightcraft_workspace_api::scopes::ScopeSpace,
}

pub fn opacity(share: f32, brightness: TraceBrightness) -> f32 {
    let share = share.clamp(0.0, 1.0);
    match brightness {
        TraceBrightness::Low => 0.12 + 0.68 * share * share,
        TraceBrightness::Normal => 0.35 + 0.65 * share,
        TraceBrightness::High => 0.65 + 0.35 * share.sqrt(),
    }
}

/// The colour a trace point is drawn in for the mean colour `rgb` of the pixels it stands for.
pub fn trace_color(rgb: [u8; 3], space: &lightcraft_workspace_api::scopes::ScopeSpace, neutral: Color32, dark: bool, color: bool) -> [u8; 3] {
    let rgb = space.to_srgb8(rgb);
    let c = chroma(rgb);
    let [r, g, b] = rgb.map(|v| f32::from(v) / 255.0);
    let top = r.max(g).max(b).max(1e-3);
    let (scale, lift) = if dark { (1.0 / top, 0.25) } else { (0.7 / top, 0.0) };
    let shown = [r, g, b].map(|v| v * scale * (1.0 - lift) + lift);
    let gray = if color { (1.0 - c[0].hypot(c[1]) / 0.06).clamp(0.0, 1.0) } else { 1.0 };
    let mix = |v: f32, n: u8| ((v * (1.0 - gray) + f32::from(n) / 255.0 * gray).clamp(0.0, 1.0) * 255.0).round() as u8;
    [mix(shown[0], neutral.r()), mix(shown[1], neutral.g()), mix(shown[2], neutral.b())]
}

/// Render the vectorscope's density image for upload by the host.
pub fn density_image(scope: &VectorscopeData<'_>, look: Look) -> egui::ColorImage {
    let Look { neutral, dark, color, brightness, space } = look;
    let n = scope.size;
    let ln_peak = (1.0 + scope.peak() as f32).ln().max(1e-6);
    let pixels = (0..n * n)
        .map(|i| {
            let (Some(count), Some(rgb)) = (scope.counts.get(i).copied(), scope.mean_color(i)) else {
                return Color32::TRANSPARENT;
            };
            let alpha = opacity((1.0 + count as f32).ln() / ln_peak, brightness);
            let [r, g, b] = trace_color(rgb, &space, neutral, dark, color);
            Color32::from_rgba_unmultiplied(r, g, b, (alpha.clamp(0.0, 1.0) * 255.0) as u8)
        })
        .collect();
    egui::ColorImage { size: [n, n], source_size: vec2(n as f32, n as f32), pixels }
}

/// The colour of the hue at `degrees` on the plot, 0..1 per channel.
pub fn hue_color_at(degrees: f32) -> [f32; 3] {
    let a = degrees.to_radians();
    let (cb, cr) = (a.cos() * 0.45, a.sin() * 0.45);
    let y = 0.5;
    let r = y + 1.5748 * cr;
    let b = y + 1.8556 * cb;
    let g = (y - 0.2126 * r - 0.0722 * b) / 0.7152;
    [r, g, b].map(|v| v.clamp(0.0, 1.0))
}

/// A 0..1 colour at full brightness, as a paint colour.
pub fn vivid(c: [f32; 3]) -> Color32 {
    let top = c[0].max(c[1]).max(c[2]).max(1e-3);
    let [r, g, b] = c.map(|v| (v / top * 255.0).round() as u8);
    Color32::from_rgb(r, g, b)
}
