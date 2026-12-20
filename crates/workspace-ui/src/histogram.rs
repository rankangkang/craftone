//! Standalone histogram view: SDR/HDR curves, clipping corners, tonal zones, EXIF strip and scope
//! context menu. Engine render lookups and command execution stay with the host.
use craft::ui::contract::{Props as _, Show as _};
use craft::ui::menu::MenuItem;
use egui::epaint::{Mesh, Vertex};
use egui::{Align2, Color32, Pos2, Rect, Sense, Shape, Stroke, pos2, vec2};
use lightcraft_workspace_api::{
    PhotoRef,
    histogram::{
        Action, CameraSummary, Clipping, ClippingSide, HDR_BANDS, HdrBins, Histogram, Zone, ZoneAction, ZoneActionKind, ZoneDrag, ZoneState, dragged,
        histogram_heights, is_greyscale, morph_curve, quantized, sdr_white_at, zone_at,
    },
    scopes::SCOPES,
};

use crate::{
    icons::{Icon, paint},
    labels::Labels,
    registry,
    target::{self, Target},
    theme::Tokens,
};

pub const KEYS: &[&str] = &[
    "About the HDR histogram",
    "Blacks",
    "Click to hide clipping warnings for shadows and highlights.",
    "Click to show clipping warnings for shadows and highlights.",
    "Clipping detected in this preview.",
    "Exposure",
    "HDR",
    "Hide this warning. J turns both warnings off.",
    "Highlight clipping",
    "Highlights",
    "Histogram",
    "Histogram not yet available.",
    "Left: the standard (SDR) range up to SDR white. Right: the HDR range, one band per stop above SDR white (the orange line: the HDR headroom). With Visualize HDR range on, the bands take its colours.",
    "No clipping detected in this preview.",
    "SDR",
    "Shadow clipping",
    "Shadows",
    "Shift+F10 or the context-menu key opens the scope menu",
    "Show this warning. J toggles both warnings.",
    "Vectorscope",
    "Waveform",
    "Whites",
];

/// The clipping buttons' rectangles for a plot and scroll-bar geometry.
pub fn clipping_rects_in(plot: Rect, scroll_bar_width: f32, scroll_bar_outer_margin: f32) -> [Rect; 2] {
    let inset = lightcraft_workspace_api::histogram::CLIPPING_INSET + scroll_bar_width + scroll_bar_outer_margin;
    [
        Rect::from_center_size(pos2(plot.left() + inset, plot.top() + 14.0), vec2(24.0, 22.0)),
        Rect::from_center_size(pos2(plot.right() - inset, plot.top() + 14.0), vec2(24.0, 22.0)),
    ]
}

/// The plot's SDR and HDR layers for one frame.
pub struct Curve<'a> {
    /// The histogram whose clipping fractions are shown.
    pub current: Option<&'a Histogram>,
    /// The SDR layer while the layout is SDR or morphing towards it.
    pub sdr: Option<&'a Histogram>,
    /// The HDR layer while the layout is HDR or morphing towards it.
    pub hdr: Option<&'a Histogram>,
    /// The histogram being left mid-flow, when no current one exists yet.
    pub leaving: Option<&'a Histogram>,
    /// 0 (SDR layout) to 1 (HDR layout).
    pub morph: f32,
    /// Where SDR white sits in the HDR histogram's bins.
    pub from: f32,
    /// The HDR split while the legend is open.
    pub hdr_bins: Option<HdrBins>,
    /// The photo's HDR headroom limit in EV.
    pub headroom: Option<f32>,
    /// Draw the legend's bands in their visualizer colours.
    pub visualize_hdr: bool,
}

/// One histogram render's input.
pub struct Model<'a> {
    pub photo: PhotoRef,
    /// The Edit panel's workspace styling.
    pub workspace: bool,
    /// The plot's height (the legend grows below it).
    pub height: f32,
    pub curve: Curve<'a>,
    pub zones: &'a [ZoneState],
    pub clipping: Clipping,
    /// Whether clipping was detected in the preview.
    pub clipped: Option<(bool, bool)>,
    pub exif: Option<&'a CameraSummary>,
    /// Whether each scope in `SCOPES` is on.
    pub scopes: [bool; 2],
}

/// Persistent drag state kept by the host between frames.
#[derive(Clone, Debug, Default)]
pub struct State {
    pub drag: Option<ZoneDrag>,
}

/// The typed actions emitted by one pass.
#[derive(Default)]
pub struct Output {
    pub actions: Vec<Action>,
}

#[derive(Clone, Copy, Debug)]
pub struct Active {
    pub zone: Zone,
    pub value: f64,
    pub dragging: bool,
}

/// The tonal-zone input model for one frame.
pub struct ZoneModel<'a> {
    pub photo: PhotoRef,
    pub zones: &'a [ZoneState],
}

fn zone_state<'a>(zones: &'a [ZoneState], control: &str) -> Option<&'a ZoneState> {
    zones.iter().find(|z| z.zone.control == control)
}

fn zone_rect(zone: Zone, plot: Rect) -> Rect {
    let x = |f: f32| plot.left() + plot.width() * f;
    Rect::from_min_max(pos2(x(zone.from), plot.top()), pos2(x(zone.to), plot.bottom()))
}

/// Draw the histogram and return its typed actions. Sizing and measuring passes draw identically
/// but register no controls, do not open menus and emit nothing.
pub fn show(ui: &mut egui::Ui, model: &Model<'_>, state: &mut State, text: &Labels) -> Output {
    let t = Tokens::get(ui.ctx());
    let w = ui.available_width();
    let legend = if model.curve.hdr_bins.is_some() { 26.0 * model.curve.morph } else { 0.0 };
    let live = target::live(ui);
    let (r, _) = ui.allocate_exact_size(vec2(w, model.height + legend), Sense::hover());
    let mut output = Output::default();
    let target = live.then(|| target::target(ui, ("edit-histogram", model.photo), r, Target::new(text.text("Histogram")).drag()));
    let resp = target.as_ref().map_or_else(|| ui.response(), |target| target.response.clone());
    if let Some(target) = &target {
        registry::register_response("histogram", r, &target.response);
        ui.ctx().accesskit_node_builder(target.response.id, |node| {
            node.set_description(text.text("Shift+F10 or the context-menu key opens the scope menu").to_string());
        });
        target::context_menu(ui, &target.response, text.text("Histogram"), |ui| scope_menu(ui, model, text, &mut output.actions));
    }
    let p = ui.painter().clone();
    let palette = crate::theme::palette(ui, &t);
    let plot = crate::develop::histogram_surface(ui, &palette, r, legend, model.workspace);
    let zone = if live { interact(ui, &ZoneModel { photo: model.photo, zones: model.zones }, state, &resp, plot, &mut output.actions) } else { None };
    if let Some(a) = &zone {
        paint_zone(&p, plot, a, &t);
    }
    let x0 = plot.left() + plot.width() * sdr_white_at(model.curve.from, model.curve.morph);
    if model.curve.hdr_bins.is_some() {
        paint_legend(&p, ui, model, Legend { plot, legend, x0, text, live }, &t);
    }
    if let Some(drawn) = model.curve.current.or(model.curve.leaving) {
        if let Some(b) = model.curve.hdr_bins {
            let stops = b.stops.round().max(1.0) as usize;
            for k in 1..stops {
                let x = x0 + (plot.right() - x0) * k as f32 / stops as f32;
                let mut y = plot.top();
                while y < plot.bottom() {
                    p.line_segment([pos2(x, y), pos2(x, (y + 5.0).min(plot.bottom()))], Stroke::new(1.0, Color32::from_gray(150)));
                    y += 9.0;
                }
            }
            p.line_segment([pos2(x0, plot.top()), pos2(x0, plot.bottom())], Stroke::new(1.5, Color32::from_gray(160)));
            if let Some(limit) = model.curve.headroom.filter(|l| l.is_finite() && *l >= 0.0 && *l < b.stops - 0.05) {
                let x = x0 + (plot.right() - x0) * (limit / b.stops).clamp(0.0, 1.0);
                p.rect_filled(Rect::from_min_max(pos2(x, plot.top()), plot.max), 0.0, Color32::from_black_alpha(70));
                p.line_segment([pos2(x, plot.top()), pos2(x, plot.bottom())], Stroke::new(1.0, Color32::from_rgb(230, 150, 60)));
            }
        }
        paint_curves(&p, plot, &model.curve, drawn, model.workspace.then_some(ui.visuals().dark_mode));
    }
    let plot_clicked = live && resp.clicked() && !resp.secondary_clicked();
    if model.workspace {
        if live {
            clipping_buttons(ui, model, plot, &t, text, plot_clicked, &mut output.actions);
        }
    } else {
        clipping_warnings(ui, model, plot, &t, Warning { text, live }, plot_clicked, &mut output.actions);
    }
    if let Some(text_out) = zone.and_then(|a| zone_state(model.zones, a.zone.control).map(|zs| zs.readout(text.text(zs.label), a.value))) {
        if live {
            registry::register(ui, "histogramReadout", r);
        }
        p.text(pos2(r.left() + r.width() / 2.0, r.bottom() - 13.0), Align2::CENTER_CENTER, text_out, t.font(12.5), t.text_label);
    } else if let Some(exif) = model.exif
        && let Some(summary) = exif.text(model.workspace, w)
    {
        let y = r.bottom() - 13.0;
        let x = r.left() + r.width() / 2.0;
        let galley = crate::one_line(&p, &summary, t.font(if model.workspace { 11.5 } else { 12.5 }), t.text_label, w - 8.0);
        p.galley(pos2(x, y) - galley.size() / 2.0, galley, t.text_label);
    }
    output
}

fn scope_menu(ui: &mut egui::Ui, model: &Model<'_>, text: &Labels, actions: &mut Vec<Action>) {
    for (index, row) in SCOPES.iter().enumerate() {
        let on = model.scopes.get(index).copied().unwrap_or(false);
        let shown = MenuItem::new(text.text(row.label).to_owned()).id_salt(("histogram-scope-menu", row.widget)).entry_checked(on).show(ui);
        if !target::live(ui) {
            continue;
        }
        registry::register_response(row.widget, shown.response.rect, &shown.response);
        if shown.ran {
            actions.push(Action::ToggleScope(row.kind));
        }
    }
}

struct Legend<'a> {
    plot: Rect,
    legend: f32,
    x0: f32,
    text: &'a Labels,
    live: bool,
}

fn paint_legend(p: &egui::Painter, ui: &mut egui::Ui, model: &Model<'_>, legend: Legend<'_>, t: &Tokens) {
    let Legend { plot, legend, x0, text, live } = legend;
    let Some(b) = model.curve.hdr_bins else { return };
    let clipped = p.with_clip_rect(Rect::from_min_max(pos2(plot.left(), plot.bottom()), pos2(plot.right(), plot.bottom() + legend)));
    let bar =
        |a: f32, z: f32, c: Color32| clipped.rect_filled(Rect::from_min_max(pos2(a, plot.bottom() + 2.0), pos2(z, plot.bottom() + 7.0)), 0.0, c);
    let white = Color32::from_rgb(228, 228, 230);
    bar(plot.left(), x0 - 1.0, white);
    let stops = b.stops.round().max(1.0) as usize;
    for k in 0..stops {
        let c = if model.curve.visualize_hdr { HDR_BANDS.get(k).or(HDR_BANDS.last()).copied().unwrap_or([255, 255, 255]) } else { [228, 228, 230] };
        let (a, z) = (x0 + (plot.right() - x0) * k as f32 / stops as f32, x0 + (plot.right() - x0) * (k + 1) as f32 / stops as f32);
        bar(a + 1.0, z - 1.0, Color32::from_rgb(c[0], c[1], c[2]));
    }
    let y = plot.bottom() + 18.0;
    clipped.text(pos2((plot.left() + x0) / 2.0, y), Align2::CENTER_CENTER, text.text("SDR"), t.font(12.5), t.text_label);
    clipped.text(pos2((x0 + plot.right()) / 2.0, y), Align2::CENTER_CENTER, text.text("HDR"), t.font(12.5), t.text_label);
    let info = Rect::from_center_size(pos2(plot.right() - 16.0, y), vec2(14.0, 14.0));
    paint(p, info, Icon::Info, t.text_label);
    if live {
        let _ = target::target(
            ui,
            "hdrHistogramInfo",
            info,
            Target::new(text.text("About the HDR histogram")).tooltip(text.text(
                "Left: the standard (SDR) range up to SDR white. Right: the HDR range, one band per stop above SDR white (the orange line: the HDR headroom). With Visualize HDR range on, the bands take its colours.",
            )),
        );
    }
}

pub fn paint_zone(painter: &egui::Painter, plot: Rect, active: &Active, tokens: &Tokens) {
    let tint = if active.dragging { tokens.pressed } else { tokens.hover };
    painter.rect_filled(zone_rect(active.zone, plot), 0.0, tint.gamma_multiply(if active.dragging { 0.75 } else { 0.45 }));
}

/// Paint the histogram curve for the current SDR/HDR flow.
pub fn paint_curves(p: &egui::Painter, plot: Rect, curve: &Curve<'_>, shown: &Histogram, workspace_dark: Option<bool>) {
    let sdr = curve.sdr.map(histogram_heights);
    let hdr = curve.hdr.map(histogram_heights);
    let pts = morph_curve(sdr.as_ref(), hdr.as_ref(), curve.from, curve.morph);
    let to = |x: f32, v: f32| pos2(plot.left() + plot.width() * x, plot.bottom() - plot.height() * v);
    if let Some(dark) = workspace_dark {
        let colors = if dark { [[174, 103, 101], [92, 154, 108], [98, 108, 173]] } else { [[200, 49, 28], [16, 134, 71], [29, 80, 201]] };
        let grey = is_greyscale(shown);
        for (channel, [r, g, b]) in colors.into_iter().enumerate() {
            if grey && channel != 0 {
                break;
            }
            let c = if grey { if dark { Color32::LIGHT_GRAY } else { Color32::DARK_GRAY } } else { Color32::from_rgb(r, g, b) };
            let mut mesh = Mesh::default();
            let mut path = Vec::with_capacity(pts.len());
            for (i, (x, hs)) in pts.iter().enumerate() {
                let top = to(*x, hs[channel + 1]);
                path.push(top);
                let fill = |a| if dark { c.additive().gamma_multiply(a) } else { c.gamma_multiply(a * 0.72) };
                mesh.colored_vertex(top, fill(0.57));
                mesh.colored_vertex(pos2(top.x, plot.bottom()), fill(0.5));
                if i > 0 {
                    let k = i as u32 * 2;
                    mesh.add_triangle(k - 2, k - 1, k);
                    mesh.add_triangle(k - 1, k + 1, k);
                }
            }
            p.add(mesh);
            p.add(Shape::line(path, Stroke::new(0.85, c.gamma_multiply(0.55))));
        }
        return;
    }
    let mut mesh = Mesh::default();
    for (i, (x, hs)) in pts.iter().enumerate() {
        let top = to(*x, hs[0]);
        mesh.vertices.push(Vertex { pos: top, uv: Pos2::ZERO, color: Color32::from_gray(120).gamma_multiply(0.35) });
        mesh.vertices.push(Vertex { pos: pos2(top.x, plot.bottom()), uv: Pos2::ZERO, color: Color32::from_gray(120).gamma_multiply(0.35) });
        if i > 0 {
            let k = (i as u32) * 2;
            mesh.indices.extend([k - 2, k - 1, k, k - 1, k + 1, k]);
        }
    }
    p.add(mesh);
    let line = |j: usize, c: Color32| Shape::line(pts.iter().map(|(x, hs)| to(*x, hs[j])).collect(), Stroke::new(1.5, c));
    if is_greyscale(shown) {
        p.add(line(2, Color32::from_gray(200)));
    } else {
        for (j, c) in [(1, Color32::from_rgb(0xdf, 0x39, 0x39)), (2, Color32::from_rgb(0x44, 0xb0, 0x72)), (3, Color32::from_rgb(0x3b, 0x6f, 0xe0))] {
            p.add(line(j, c));
        }
    }
}

pub fn interact(
    ui: &egui::Ui,
    model: &ZoneModel<'_>,
    state: &mut State,
    resp: &egui::Response,
    plot: Rect,
    actions: &mut Vec<Action>,
) -> Option<Active> {
    let width = plot.width();
    let clips = clipping_rects_in(plot, ui.spacing().scroll.bar_width, ui.spacing().scroll.bar_outer_margin);
    let in_plot = |q: Pos2| plot.contains(q) && !clips.iter().any(|c| c.contains(q));
    let zone_of = |q: Pos2| in_plot(q).then(|| (q.x - plot.left()) / width).and_then(zone_at);
    let hovered = resp.hover_pos().and_then(zone_of);
    let pressed = ui.input(|i| i.pointer.press_origin()).or_else(|| resp.interact_pointer_pos()).and_then(zone_of);
    if let Some(drag) = state.drag
        && (drag.photo != model.photo || zone_state(model.zones, drag.control).is_none())
    {
        state.drag = None;
    }
    let was_dragging = state.drag.is_some();
    if was_dragging
        && !resp.drag_stopped()
        && !ui.input(|i| i.pointer.any_down())
        && let Some(drag) = state.drag.take()
    {
        actions.push(Action::Zone(ZoneAction { photo: model.photo, kind: ZoneActionKind::End { control: drag.control } }));
    }
    // 1. The press locks its zone: one interaction holds the whole drag as one undo step.
    if resp.drag_started()
        && !was_dragging
        && let Some(zone) = pressed
        && let Some(zs) = zone_state(model.zones, zone.control)
    {
        state.drag = Some(ZoneDrag { photo: model.photo, control: zone.control, value: zs.value });
        actions.push(Action::Zone(ZoneAction { photo: model.photo, kind: ZoneActionKind::Begin { control: zone.control, value: zs.value } }));
    }
    // 2. The drag moves the locked zone's control, wherever the pointer has gone since.
    if let Some(drag) = state.drag
        && let Some(zs) = zone_state(model.zones, drag.control)
    {
        if resp.dragged() || resp.drag_stopped() {
            let dx = if resp.drag_started() {
                ui.input(|i| i.pointer.total_drag_delta()).map_or(resp.drag_delta().x, |d| d.x)
            } else {
                resp.drag_delta().x
            };
            let next = dragged(drag.value, dx, width, ui.input(|i| i.modifiers.shift), zs.control.min, zs.control.max);
            state.drag = Some(ZoneDrag { value: next, ..drag });
            let v = quantized(next, zs.control.min, zs.control.max, zs.control.step, zs.control.default);
            if zs.value != v {
                actions.push(Action::Zone(ZoneAction { photo: model.photo, kind: ZoneActionKind::Set { control: drag.control, value: v } }));
            }
        }
        if resp.drag_stopped() {
            state.drag = None;
            actions.push(Action::Zone(ZoneAction { photo: model.photo, kind: ZoneActionKind::End { control: drag.control } }));
        }
    }
    // 3. A double-click in a zone puts that control back to its default, in one undo step.
    if resp.double_clicked()
        && let Some(zone) = pressed
        && let Some(zs) = zone_state(model.zones, zone.control)
    {
        actions
            .push(Action::Zone(ZoneAction { photo: model.photo, kind: ZoneActionKind::Reset { control: zone.control, value: zs.control.default } }));
    }
    let zone = match state.drag {
        Some(drag) => drag.zone(),
        None => hovered,
    }?;
    let zs = zone_state(model.zones, zone.control)?;
    let dragging = state.drag.is_some();
    if dragging || hovered.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    registry::register(ui, "histogram:zone", zone_rect(zone, plot));
    let value = state.drag.map_or(zs.value, |drag| quantized(drag.value, zs.control.min, zs.control.max, zs.control.step, zs.control.default));
    Some(Active { zone, value, dragging })
}

struct Warning<'a> {
    text: &'a Labels,
    live: bool,
}

fn clipping_warnings(
    ui: &mut egui::Ui,
    model: &Model<'_>,
    plot: Rect,
    t: &Tokens,
    warning: Warning<'_>,
    plot_clicked: bool,
    actions: &mut Vec<Action>,
) {
    let Warning { text, live } = warning;
    let p = ui.painter().clone();
    let mut clicked = plot_clicked;
    let [shadow_rect, highlight_rect] = clipping_rects_in(plot, ui.spacing().scroll.bar_width, ui.spacing().scroll.bar_outer_margin);
    for (name, rect, label, clipped) in [
        ("shadows", shadow_rect, "Shadow clipping", model.clipped.map(|(lo, _)| lo)),
        ("highlights", highlight_rect, "Highlight clipping", model.clipped.map(|(_, hi)| hi)),
    ] {
        let active = model.clipping.show;
        let status = match clipped {
            Some(true) => "Clipping detected in this preview.",
            Some(false) => "No clipping detected in this preview.",
            None => "Histogram not yet available.",
        };
        let tip = format!(
            "{}\n{}\n{}",
            text.text(label),
            text.text(if active {
                "Click to hide clipping warnings for shadows and highlights."
            } else {
                "Click to show clipping warnings for shadows and highlights."
            }),
            text.text(status)
        );
        let key = ui.scope_id().with(("histogram-clipping", name));
        let response = live.then(|| target::target(ui, key, rect, Target::new(text.text(label)).selected(active).tooltip(tip)));
        if let Some(response) = &response {
            registry::register_response(format!("histogram:{name}"), rect, response);
            clicked |= response.clicked();
        }
        let box_rect = rect.shrink2(vec2(2.0, 2.0));
        let (tile, mark) = clip_button_colors(t, active, response.as_ref().is_some_and(|r| r.hovered()), clipped == Some(true));
        p.rect_filled(box_rect, 3.0, tile);
        if active {
            p.rect_stroke(box_rect, 3.0, Stroke::new(1.0, t.text), egui::StrokeKind::Inside);
        }
        paint(&p, Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), Icon::ChevronDown, mark);
    }
    if clicked {
        actions.push(Action::Clipping(None));
    }
}

fn clipping_buttons(ui: &mut egui::Ui, model: &Model<'_>, plot: Rect, t: &Tokens, text: &Labels, plot_clicked: bool, actions: &mut Vec<Action>) {
    let p = ui.painter().clone();
    let mut clicked: Option<Option<ClippingSide>> = plot_clicked.then_some(None);
    let [shadow_rect, highlight_rect] = clipping_rects_in(plot, ui.spacing().scroll.bar_width, ui.spacing().scroll.bar_outer_margin);
    for (name, rect, label, side, clipped) in [
        ("shadows", shadow_rect, "Shadow clipping", ClippingSide::Shadows, model.clipped.map(|(lo, _)| lo)),
        ("highlights", highlight_rect, "Highlight clipping", ClippingSide::Highlights, model.clipped.map(|(_, hi)| hi)),
    ] {
        let response = ui.interact(rect, ui.scope_id().with(("histogram-clipping", name)), Sense::click());
        registry::register(ui, format!("histogram:{name}"), rect);
        let active = model.clipping.enabled(side);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), active, text.text(label)));
        if response.clicked() {
            clicked = Some(Some(side));
        }
        let box_rect = rect.shrink2(vec2(2.0, 2.0));
        let (tile, mark) = clip_button_colors(t, active, response.hovered(), clipped == Some(true));
        p.add(crate::material::key_face(box_rect.expand2(vec2(3.0, 0.0)), tile, t.divider, active));
        let left = side == ClippingSide::Shadows;
        let x = if left { rect.left() - 8.0 } else { rect.right() + 8.0 };
        crate::material::lamp(ui, &crate::theme::palette(ui, t), pos2(x, rect.center().y), clipped == Some(true));
        if response.has_focus() {
            p.rect_stroke(rect, 2.0, Stroke::new(1.0, t.text), egui::StrokeKind::Inside);
        }
        if active {
            p.rect_stroke(box_rect, 3.0, Stroke::new(1.0, t.text), egui::StrokeKind::Inside);
        }
        paint(&p, Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), Icon::Eye, mark);
        let status = match clipped {
            Some(true) => "Clipping detected in this preview.",
            Some(false) => "No clipping detected in this preview.",
            None => "Histogram not yet available.",
        };
        response.on_hover_text(format!(
            "{}\n{}\n{}",
            text.text(label),
            text.text(if active { "Hide this warning. J turns both warnings off." } else { "Show this warning. J toggles both warnings." }),
            text.text(status)
        ));
    }
    if let Some(side) = clicked {
        actions.push(Action::Clipping(side));
    }
}

/// The tile and chevron colours of a clipping button, from the theme's own raised fills.
pub fn clip_button_colors(t: &Tokens, active: bool, hovered: bool, clipped: bool) -> (Color32, Color32) {
    let tile = if active || hovered { t.pressed } else { t.hover };
    (tile, if clipped || active { t.text } else { t.text_dim })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipping_rectangles_sit_in_the_top_corners() {
        let plot = Rect::from_min_max(pos2(100.0, 20.0), pos2(400.0, 200.0));
        let [low, high] = clipping_rects_in(plot, 10.0, 4.0);
        assert!(plot.contains(low.center()) && plot.contains(high.center()));
        assert_eq!(low.top(), plot.top() + 3.0);
        assert_eq!((low.size(), high.size()), (vec2(24.0, 22.0), vec2(24.0, 22.0)));
        assert!((low.left() - plot.left() - (plot.right() - high.right())).abs() < 1e-4);
    }
}
