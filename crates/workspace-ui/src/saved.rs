//! Saved looks and history. The only retained resources are the host's thumbnail handles.
use crate::Palette;
use egui::{Align2, Color32, Rect, Response, Sense, Ui, pos2, vec2};
use lightcraft_workspace_api::saved::{Timeline, Version};

pub fn saved_row(ui: &mut Ui, t: &Palette, name: &str, current: bool) -> egui::Response {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, response.enabled(), current, name));
    if ui.is_rect_visible(r) {
        let p = ui.painter();
        if current {
            p.rect_filled(r, 1., t.tool_active);
            p.rect_filled(Rect::from_min_size(r.min, vec2(2., r.height())), 0., t.accent);
        } else if response.hovered() {
            p.rect_filled(r, 1., t.hover);
        }
        let ink = if current { t.text } else { t.text_label };
        let g = crate::one_line(p, name, if current { t.semibold(12.) } else { t.font(12.) }, ink, r.width() - 36.);
        p.galley(r.left_center() + vec2(30., -g.size().y / 2.), g, ink);
        crate::material::key_edges(ui, t, &response, false);
    }
    response.on_hover_text(name)
}

/// How a History row is drawn: the step the settings are at is highlighted, the steps after it
/// (still there to return to until a new edit) are greyed out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryRow {
    Done,
    Current,
    Undone,
}

pub fn history_row(i: usize, cursor: Option<usize>) -> HistoryRow {
    match cursor {
        Some(c) if i == c => HistoryRow::Current,
        Some(c) if i > c => HistoryRow::Undone,
        _ => HistoryRow::Done,
    }
}

pub fn preset_height(photo: &Timeline, height: f32, thumbs: bool) -> f32 {
    let reserve = 175. + (photo.versions.len().min(3) as f32) * 26. + (photo.history.len().saturating_sub(1).min(3) as f32) * 26.;
    let room = (height - reserve).clamp(138., 490.);
    if thumbs { room } else { 103. + ((room - 103.) / 32.).floor() * 32. }
}

pub fn step(ui: &Ui, t: &Palette, pressed: Color32, r: Rect, hovered: bool, row: HistoryRow, label: &str) -> Color32 {
    if row == HistoryRow::Current {
        ui.painter().rect_filled(r, 3., pressed);
    } else if hovered {
        ui.painter().rect_filled(r, 3., t.hover);
    }
    let (icon, text) = if row == HistoryRow::Undone { (t.text_disabled, t.text_disabled) } else { (t.icon, t.text_label) };
    ui.painter().text(pos2(r.left() + 24., r.center().y), Align2::LEFT_CENTER, label, t.font(12.5), text);
    icon
}
pub fn version(ui: &Ui, t: &Palette, r: Rect, response: &Response, version: &Version, time: &str) -> Rect {
    if response.hovered() {
        ui.painter().rect_filled(r, 4., t.hover.gamma_multiply(0.7));
    }
    let tr = Rect::from_min_size(r.min + vec2(4., 5.), vec2(72., 48.));
    ui.painter().rect_filled(tr, 2., t.canvas);
    let x = tr.right() + 10.;
    ui.painter().with_clip_rect(r.with_max_x(r.right() - 24.)).text(
        pos2(x, r.top() + 18.),
        Align2::LEFT_CENTER,
        &version.name,
        t.semibold(13.),
        t.text,
    );
    ui.painter().with_clip_rect(r).text(pos2(x, r.top() + 38.), Align2::LEFT_CENTER, time, t.font(11.), t.text_dim);
    tr
}
pub const COLUMNS: usize = 2;
pub fn profile_row(ui: &mut Ui, side: bool) -> ([Rect; COLUMNS], f32) {
    let gap = 8.;
    let margin = if side { 10. } else { 22. };
    let cw = ((ui.available_width() - margin * 2. - gap * (COLUMNS as f32 - 1.)) / COLUMNS as f32).max(40.);
    let th = (cw * 0.75).round();
    let (rr, _) = ui.allocate_exact_size(vec2(ui.available_width(), th + 30.), Sense::hover());
    (std::array::from_fn(|i| Rect::from_min_size(pos2(rr.left() + margin + i as f32 * (cw + gap), rr.top()), vec2(cw, th + 24.))), th)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileCellIntent {
    None,
    Favorite,
    Apply,
}
pub fn profile_intent(real: bool, favorite: bool, apply: bool, current: bool) -> ProfileCellIntent {
    if !real {
        ProfileCellIntent::None
    } else if favorite {
        ProfileCellIntent::Favorite
    } else if apply && !current {
        ProfileCellIntent::Apply
    } else {
        ProfileCellIntent::None
    }
}

pub fn sync_source(ui: &mut Ui, t: &Palette, source: &str, name: &str, count: &str) {
    egui::Frame::NONE.fill(t.inset).inner_margin(8).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(source).color(t.text_dim));
            let line = crate::one_line(ui.painter(), name, t.semibold(12.), t.text, 158.);
            ui.label(line).on_hover_text(name);
            ui.label("→");
            ui.label(count);
        });
    });
}

pub fn preview_page(ui: &mut Ui, key: egui::Id, len: usize, prev: &str, next: &str) -> std::ops::Range<usize> {
    const PAGE: usize = 16;
    let page_id = key.with("page");
    let mut start = ui.data(|d| d.get_temp::<usize>(page_id)).filter(|start| *start < len).unwrap_or(0);
    if len > PAGE {
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(start > 0, egui::Button::new(prev)).clicked() {
                start = start.saturating_sub(PAGE);
            }
            if ui.add_enabled(start + PAGE < len, egui::Button::new(next)).clicked() {
                start += PAGE;
            }
            ui.label(format!("{}–{} / {}", start + 1, (start + PAGE).min(len), len));
        });
        if !ui.is_sizing_pass() {
            ui.data_mut(|d| d.insert_temp(page_id, start));
        }
    }
    start..(start + PAGE).min(len)
}
