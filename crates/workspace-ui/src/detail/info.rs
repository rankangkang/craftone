//! Canvas filename/capture readouts, Loupe Info, Focus Point, filter and status pills.

use std::sync::Arc;

use egui::{Color32, FontId, Id, Painter, Pos2, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use lightcraft_workspace_api::{
    Flag,
    detail::{
        Bounds,
        info::{self as api, InfoSnapshot, InfoState, Intent as InfoIntent, QuickSource, RenderingWait},
    },
};

use crate::{
    form::{measuring, register},
    icons::{Icon, paint},
    material::key_edges,
    one_line,
    registry::{register_geometry, register_response},
    target::{self, Target},
    text::{FormatArg, Text},
    theme::{Tokens, palette},
};

pub use lightcraft_workspace_api::detail::info::RENDERING_AFTER_SECS;

pub const FILTER_PILL_INSET: f32 = 3.0;
pub const FILTER_PILL_HEIGHT: f32 = 20.0;
pub const INFO_OVERLAY_TOP: f32 = 12.0;
const INFO_OVERLAY_GAP: f32 = 3.0;
const INFO_OVERLAY_BELOW_PILL: f32 = 6.0;
const OVERLAY_BADGES_H: f32 = 17.0;

const NIKON_PREVIEW_KEY: &str = "Nikon High Efficiency NEF (HE / HE★) uses intoPIX TicoRAW compression. Craftone does not currently have a license for this codec, so only the camera's embedded JPEG preview is available, not the raw sensor data. To edit raw data, shoot Lossless compressed NEF or convert existing HE files to DNG using a licensed converter.";
const PREVIEW_KEY: &str = "Craftone can't decode this raw variant yet ({}). You're editing the camera's embedded JPEG preview, which already includes the camera's picture style (e.g. Monochrome) and white balance.";

/// Strings resolved by the host through [`Text`] (or [`LabelsText`](crate::text::LabelsText)).
pub const KEYS: &[&str] = &[
    "Camera Info",
    "Filters",
    "Click to clear these filters",
    "Filtered: {label}",
    "Camera preview",
    "The camera's own JPEG, shown until Craftone has rendered the raw. Judge colour and tone on the rendered photo.",
    "Preview only",
    "Preview only — editing the camera's embedded JPEG ({})",
    PREVIEW_KEY,
    NIKON_PREVIEW_KEY,
    "Rendering…",
    "Original offline · no smart preview",
    "This photo can't be opened",
];

/// What the photo canvas readout needs from the host placement.
#[derive(Clone, Copy, Debug)]
pub struct Readout {
    pub canvas: Rect,
    pub image: Rect,
    pub occupied: f32,
    pub develop: bool,
    pub panels: bool,
    pub split: bool,
    pub fullscreen: bool,
    pub right_is_tool: bool,
    pub tool_empty: bool,
    pub soft_proof: bool,
}

/// Draw the filename above and capture details below the photo.
pub fn canvas_readout(ui: &mut Ui, snapshot: &InfoSnapshot, readout: Readout, text: &dyn Text, camera_card: &mut dyn FnMut(&mut Ui)) {
    if !readout.develop || !readout.panels || readout.occupied > 0.0 || readout.fullscreen || snapshot.preview_only.is_some() || readout.split {
        return;
    }
    let image = readout.image.intersect(readout.canvas);
    if image.width() < 60.0 || !image.is_positive() {
        return;
    }
    let t = Tokens::get(ui.ctx());
    let ink = if readout.soft_proof { Color32::from_gray(60) } else { palette(ui, &t).ink };
    let above = (image.top() - readout.canvas.top()).min(30.0);
    let below = (readout.canvas.bottom() - image.bottom()).min(30.0);
    if above >= 23.0 && (!readout.soft_proof || image.top() - readout.canvas.top() >= 60.0) {
        let row = Rect::from_min_max(image.left_top() - vec2(0.0, above), image.right_top());
        canvas_filename(ui, snapshot, row, ink, text, camera_card);
    }
    if below >= 23.0 && !readout.right_is_tool && readout.tool_empty {
        let row = Rect::from_min_max(image.left_bottom(), image.right_bottom() + vec2(0.0, below));
        canvas_capture(ui, snapshot, row, ink);
    }
}

fn canvas_filename(ui: &mut Ui, snapshot: &InfoSnapshot, row: Rect, ink: Color32, text: &dyn Text, camera_card: &mut dyn FnMut(&mut Ui)) {
    let t = Tokens::get(ui.ctx());
    let p = ui.painter_at(row);
    let name = snapshot.file_name.as_str();
    let format = snapshot.format.trim();
    let mut available = row.width();
    if !format.is_empty() && available > 144.0 {
        let label = one_line(&p, format, t.font(11.5), ink, available * 0.26);
        let size = label.size();
        let at = row.right_center() - vec2(size.x, size.y / 2.0);
        p.galley(at, label, ink);
        available -= size.x + 12.0;
    }
    let display = one_line(&p, name, t.semibold(12.0), ink, (available - 22.0).min(360.0));
    let r = Rect::from_min_size(row.left_center() - vec2(0.0, 11.0), vec2(display.size().x + 22.0, 22.0));
    if measuring(ui) {
        p.galley(r.left_center() - vec2(0.0, display.size().y / 2.0), display, ink);
        paint(&p, Rect::from_center_size(r.right_center() - vec2(11.0, 0.0), vec2(14.0, 14.0)), Icon::ChevronDown, ink);
        return;
    }
    let resp = ui.interact(r, Id::unique("canvas-filename"), Sense::click());
    let expanded = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    let target_name = format!("{name} · {format} · {}", text.label("Camera Info"));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, resp.enabled(), target_name.clone()));
    ui.ctx().accesskit_node_builder(resp.id, |node| {
        node.set_expanded(expanded);
        node.set_live(egui::accesskit::Live::Polite);
    });
    register_response("edit:camera", r, &resp);
    if resp.hovered() || expanded {
        p.rect_filled(r, 3.0, ink.gamma_multiply(0.09));
    }
    p.galley(r.left_center() - vec2(0.0, display.size().y / 2.0), display, ink);
    paint(&p, Rect::from_center_size(r.right_center() - vec2(11.0, 0.0), vec2(14.0, 14.0)), Icon::ChevronDown, ink);
    key_edges(ui, &palette(ui, &t), &resp, false);
    egui::Popup::menu(&resp).show(|ui| {
        ui.set_width((ui.ctx().content_rect().width() - 36.0).clamp(160.0, 284.0));
        ui.add(egui::Label::new(RichText::new(name).strong()).wrap());
        camera_card(ui);
    });
    let _ = resp.on_hover_text(name);
}

fn canvas_capture(ui: &mut Ui, snapshot: &InfoSnapshot, row: Rect, ink: Color32) {
    let camera = snapshot.camera_name.as_str();
    let exposure = snapshot.exposure_parts.join("    ");
    if exposure.is_empty() && camera.is_empty() {
        return;
    }
    let t = Tokens::get(ui.ctx());
    let p = ui.painter_at(row);
    let mut available = row.width();
    if !exposure.is_empty() {
        let g = p.layout_no_wrap(exposure.clone(), t.font(11.5), ink);
        if g.size().x + if camera.is_empty() { 0.0 } else { 90.0 } <= available {
            available -= g.size().x + 12.0;
            p.galley(row.right_center() - vec2(g.size().x, g.size().y / 2.0), g, ink);
        }
    }
    if !camera.is_empty() {
        let g = one_line(&p, camera, t.font(11.5), ink, available);
        p.galley(row.left_center() - vec2(0.0, g.size().y / 2.0), g, ink);
    }
    if measuring(ui) {
        return;
    }
    let label = format!("{camera}    {exposure}");
    let resp = ui.interact(row, Id::unique("canvas-capture"), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, label.trim()));
    register(ui, "canvas:capture", row);
    let _ = resp.on_hover_text(label.trim());
}

/// Draw the camera AF frame over the displayed photo, green corner brackets with a dark keyline.
pub fn draw_focus_point(p: &Painter, img: Rect, focus: Option<Bounds>, key: &str) {
    draw_focus_point_with(p, img, focus, key, !measuring_ctx(p.ctx()));
}

/// Draw the camera AF frame and skip registry writes during sizing and measurement passes.
pub fn draw_focus_point_in(ui: &Ui, p: &Painter, img: Rect, focus: Option<Bounds>, key: &str) {
    draw_focus_point_with(p, img, focus, key, !measuring(ui));
}

fn draw_focus_point_with(p: &Painter, img: Rect, focus: Option<Bounds>, key: &str, register: bool) {
    let Some(r) = focus else { return };
    let at = |x: f64, y: f64| pos2(img.left() + x as f32 * img.width(), img.top() + y as f32 * img.height());
    let b = Rect::from_two_pos(at(r.x0, r.y0), at(r.x1, r.y1));
    let b = Rect::from_center_size(b.center(), b.size().max(vec2(14.0, 14.0)));
    let arm = (b.width().min(b.height()) * 0.3).max(5.0);
    let green = Color32::from_rgb(90, 230, 110);
    for (c, dx, dy) in [(b.left_top(), 1.0, 1.0), (b.right_top(), -1.0, 1.0), (b.left_bottom(), 1.0, -1.0), (b.right_bottom(), -1.0, -1.0)] {
        let pts = vec![c + vec2(dx * arm, 0.0), c, c + vec2(0.0, dy * arm)];
        p.add(egui::Shape::line(pts.clone(), Stroke::new(4.0, Color32::from_black_alpha(170))));
        p.add(egui::Shape::line(pts, Stroke::new(2.0, green)));
    }
    let c = b.center();
    p.circle_filled(c, 2.5, Color32::from_black_alpha(170));
    p.circle_filled(c, 1.5, green);
    if register {
        register_geometry(p.ctx(), key, b);
    }
}

fn measuring_ctx(ctx: &egui::Context) -> bool {
    craft::ui::runtime::measure::active(ctx)
}

fn info_overlay_top(state: &InfoState, t: &Tokens) -> f32 {
    let controls = state.fullscreen && state.integrated_titlebar && !state.window_is_fullscreen;
    if controls {
        t.top_bar_h
    } else if !state.fullscreen && state.filter_shown {
        FILTER_PILL_INSET + FILTER_PILL_HEIGHT + INFO_OVERLAY_BELOW_PILL
    } else {
        INFO_OVERLAY_TOP
    }
}

fn info_overlay_font(t: &Tokens, i: usize) -> FontId {
    if i == 0 { t.semibold(15.0) } else { t.font(12.5) }
}

pub fn label_badge_rect(photo: Rect, pane: Rect, text: egui::Vec2, top_inset: f32) -> Rect {
    super::egui_rect(api::label_badge_rect(super::api_rect(photo), super::api_rect(pane), (text.x, text.y), top_inset))
}

fn has_overlay_badges(snapshot: &InfoSnapshot) -> bool {
    snapshot.rating > 0 || snapshot.flag != Flag::None
}

fn overlay_badges(p: &Painter, t: &Tokens, at: Pos2, snapshot: &InfoSnapshot, register: bool) -> f32 {
    let flag = match snapshot.flag {
        Flag::Pick => Some((Icon::FlagPickFilled, Color32::WHITE)),
        Flag::Reject => Some((Icon::FlagReject, t.reject)),
        Flag::None => None,
    };
    if !has_overlay_badges(snapshot) {
        return at.y;
    }
    let stars = snapshot.rating.min(5);
    let mut icons: Vec<(Icon, Color32)> = vec![(Icon::StarFilled, Color32::WHITE); usize::from(stars)];
    icons.extend(flag);
    let side = 12.0;
    let mut x = at.x;
    for (i, (icon, color)) in icons.into_iter().enumerate() {
        if i > 0 && i == usize::from(stars) {
            x += 5.0;
        }
        let r = Rect::from_min_size(pos2(x, at.y + 1.0), vec2(side, side));
        paint(p, r.translate(vec2(1.0, 1.0)), icon, Color32::from_black_alpha(200));
        paint(p, r, icon, color);
        x += side + 2.0;
    }
    if register {
        register_geometry(p.ctx(), "canvas:infoOverlayBadges", Rect::from_min_max(at, pos2(x, at.y + side + 2.0)));
    }
    at.y + OVERLAY_BADGES_H
}

/// Draw the configured Loupe info lines and rating/flag badges at the canvas' top left.
pub fn info_overlay(p: &Painter, canvas: Rect, snapshot: &InfoSnapshot, state: &InfoState) {
    info_overlay_with(p, canvas, snapshot, state, !measuring_ctx(p.ctx()));
}

/// Draw the Loupe info overlay and skip registry writes during sizing and measurement passes.
pub fn info_overlay_in(ui: &Ui, p: &Painter, canvas: Rect, snapshot: &InfoSnapshot, state: &InfoState) {
    info_overlay_with(p, canvas, snapshot, state, !measuring(ui));
}

fn info_overlay_with(p: &Painter, canvas: Rect, snapshot: &InfoSnapshot, state: &InfoState, register: bool) {
    let lines = api::selected_lines(snapshot, state);
    if lines.is_empty() {
        return;
    }
    let t = Tokens::get(p.ctx());
    let mut y = canvas.top() + info_overlay_top(state, &t);
    for (i, line) in lines.iter().enumerate() {
        let g = p.layout_no_wrap(line.clone(), info_overlay_font(&t, i), Color32::PLACEHOLDER);
        let at = pos2(canvas.left() + 14.0, y);
        p.galley(at + vec2(1.0, 1.0), g.clone(), Color32::from_black_alpha(200));
        p.galley(at, g.clone(), Color32::WHITE);
        y += g.size().y + INFO_OVERLAY_GAP;
    }
    y = overlay_badges(p, &t, pos2(canvas.left() + 14.0, y), snapshot, register);
    if register {
        register_geometry(p.ctx(), "canvas:infoOverlay", Rect::from_min_max(canvas.min, pos2(canvas.left() + 320.0, y)));
    }
}

/// How far below the canvas' top the info overlay reaches, for labels that sit below it.
pub fn info_overlay_extent(p: &Painter, snapshot: &InfoSnapshot, state: &InfoState) -> f32 {
    let lines = api::selected_lines(snapshot, state);
    if lines.is_empty() {
        return 0.0;
    }
    let t = Tokens::get(p.ctx());
    let text = lines.iter().enumerate().fold(info_overlay_top(state, &t), |y, (i, line)| {
        y + p.layout_no_wrap(line.clone(), info_overlay_font(&t, i), Color32::PLACEHOLDER).size().y + INFO_OVERLAY_GAP
    });
    text + if has_overlay_badges(snapshot) { OVERLAY_BADGES_H } else { 0.0 }
}

fn preview_only_explanation(reason: &str, text: &dyn Text) -> String {
    if reason.starts_with("Nikon High Efficiency NEF (") {
        return text.label(NIKON_PREVIEW_KEY).to_owned();
    }
    text.format(PREVIEW_KEY, &[("", FormatArg::Text(api::preview_only_variant(reason)))])
}

/// The active-filter pill in the loupe's top-left corner. Returns a clear-filter intent on click.
pub fn filter_pill(ui: &mut Ui, canvas: Rect, labels: &[String], library: u64, text: &dyn Text) -> Option<InfoIntent> {
    if labels.is_empty() || measuring(ui) {
        return None;
    }
    let t = Tokens::get(ui.ctx());
    let p = ui.painter_at(canvas);
    let label = labels.join("  ·  ");
    let formatted = text.format("Filtered: {label}", &[("label", FormatArg::Text(&label))]);
    let g = p.layout_no_wrap(formatted, t.font(12.0), Color32::from_gray(225));
    let inset = FILTER_PILL_INSET;
    let w = (g.size().x + 40.0).min((canvas.width() - 2.0 * inset).max(60.0));
    let r = Rect::from_min_size(canvas.min + vec2(inset, inset), vec2(w, FILTER_PILL_HEIGHT));
    let resp = target::target(
        ui,
        "loupe-filter-pill",
        r,
        Target::new(text.label("Filters").to_owned()).tooltip(text.label("Click to clear these filters").to_owned()),
    );
    if target::live(ui) {
        register_response("loupe:filters", r, &resp);
    }
    p.rect_filled(r, 10.0, Color32::from_black_alpha(if resp.hovered() { 225 } else { 185 }));
    let text_clip = Rect::from_min_max(r.min, pos2(r.right() - 24.0, r.max.y));
    p.with_clip_rect(text_clip).galley(pos2(r.left() + 10.0, r.center().y - g.size().y / 2.0), g, Color32::from_gray(225));
    let (c, m) = (pos2(r.right() - 13.0, r.center().y), 3.0);
    let cross = Stroke::new(1.3, if resp.hovered() { Color32::WHITE } else { Color32::from_gray(190) });
    p.line_segment([c - vec2(m, m), c + vec2(m, m)], cross);
    p.line_segment([c - vec2(m, -m), c + vec2(m, -m)], cross);
    resp.clicked().then_some(InfoIntent::ClearFilters { library })
}

/// A "Camera preview" label at the photo's top right while the embedded JPEG is shown.
pub fn camera_preview_badge(ui: &mut Ui, canvas: Rect, over: Rect, text: &dyn Text) {
    if measuring(ui) {
        return;
    }
    let t = Tokens::get(ui.ctx());
    let p = ui.painter_at(canvas);
    let label = text.label("Camera preview");
    let g = p.layout_no_wrap(label.to_owned(), t.font(11.5), Color32::from_gray(225));
    let size = vec2(g.size().x + 16.0, 18.0);
    let over = if over.is_positive() { over } else { canvas };
    let r = Rect::from_min_size(pos2(over.right() - size.x - 8.0, over.top() + 8.0), size);
    p.rect_filled(r, 9.0, Color32::from_black_alpha(165));
    p.galley(pos2(r.left() + 8.0, r.center().y - g.size().y / 2.0), g, Color32::from_gray(225));
    register(ui, "loupe:cameraPreview", r);
    let tip = text.label("The camera's own JPEG, shown until Craftone has rendered the raw. Judge colour and tone on the rendered photo.");
    let _ = target::target(ui, "camera-preview-badge", r, Target::new(format!("{label}: {tip}")).hover_only().tooltip(tip.to_owned()));
}

/// A pill at the canvas' top centre while a raw is shown from its embedded JPEG.
pub fn preview_only_pill(ui: &mut Ui, canvas: Rect, reason: &str, text: &dyn Text) {
    if measuring(ui) {
        return;
    }
    let t = Tokens::get(ui.ctx());
    let p = ui.painter_at(canvas);
    let variant = api::preview_only_variant(reason);
    let label = text.format("Preview only — editing the camera's embedded JPEG ({})", &[("", FormatArg::Text(variant))]);
    let g = p.layout_no_wrap(label, t.font(12.0), Color32::WHITE);
    let size = vec2(g.size().x + 40.0, 26.0);
    let r = Rect::from_min_size(pos2(canvas.center().x - size.x / 2.0, canvas.top() + 12.0), size);
    p.rect_filled(r, 13.0, Color32::from_black_alpha(185));
    paint(&p, Rect::from_center_size(pos2(r.left() + 16.0, r.center().y), vec2(15.0, 15.0)), Icon::Info, t.caution);
    p.galley(pos2(r.left() + 29.0, r.center().y - g.size().y / 2.0), g, Color32::WHITE);
    register(ui, "notice:previewOnly:loupe", r);
    let _ = target::target(
        ui,
        "preview-only-pill",
        r,
        Target::new(text.label("Preview only").to_owned()).hover_only().tooltip(preview_only_explanation(reason, text)),
    );
}

/// A bottom pill over the photo, or above the navigator when it is in the way.
pub fn loupe_pill(ui: &Ui, canvas: Rect, over: Rect, navigator: Option<Rect>, id: &str, label: &str, caution: bool) -> Rect {
    let t = Tokens::get(ui.ctx());
    let p = ui.painter_at(canvas);
    let g = p.layout_no_wrap(label.to_owned(), t.font(12.0), Color32::from_gray(225));
    let r = super::egui_rect(api::loupe_pill_rect(super::api_rect(over), navigator.map(super::api_rect), (g.size().x, g.size().y), caution));
    p.rect_filled(r, 10.0, Color32::from_black_alpha(185));
    if caution {
        paint(&p, Rect::from_center_size(pos2(r.left() + 16.0, r.center().y), vec2(13.0, 13.0)), Icon::Info, t.caution);
    }
    let inset = if caution { 29.0 } else { 10.0 };
    p.galley(pos2(r.left() + inset, r.center().y - g.size().y / 2.0), g, Color32::from_gray(225));
    register(ui, id, r);
    r
}

/// The failure or offline reason shown by [`failed_pill`].
pub struct Failed<'a> {
    pub canvas: Rect,
    pub over: Rect,
    pub navigator: Option<Rect>,
    pub id: &'a str,
    pub error: &'a str,
    pub offline: bool,
}

/// A caution pill saying the pixels on screen are the only ones that will show.
pub fn failed_pill(ui: &mut Ui, spec: Failed<'_>, text: &dyn Text) {
    let label = text.label(if spec.offline { "Original offline · no smart preview" } else { "This photo can't be opened" });
    let r = loupe_pill(ui, spec.canvas, spec.over, spec.navigator, spec.id, label, true);
    if measuring(ui) {
        return;
    }
    let _ = target::target(
        ui,
        ("render-failed", spec.id),
        r,
        Target::new(format!("{label}: {}", spec.error)).hover_only().tooltip(spec.error.to_owned()),
    );
}

pub fn quick_name(source: QuickSource) -> &'static str {
    source.name()
}

/// Stateful render-delay indicator shared with the host.
pub fn rendering_overdue(wait: &mut RenderingWait, keys: [Option<u64>; 4], coming: bool, now: f64) -> bool {
    api::rendering_overdue(wait, keys, coming, now)
}

/// Whether a filter pill has something to show.
pub fn filter_pill_shown(workflow: bool, labels: &[String]) -> bool {
    !workflow && !labels.is_empty()
}

/// A dark label pill for "Before" and hovered presets.
pub fn paint_badge(p: &Painter, bg: Rect, g: Arc<egui::Galley>) {
    p.rect_filled(bg, 4.0, Color32::from_black_alpha(160));
    p.galley(bg.min + vec2(8.0, 4.0), g, Color32::WHITE);
}
