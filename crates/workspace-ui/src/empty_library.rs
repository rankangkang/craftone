//! Centred empty-library state and its import actions.

use craft::ui::contract::{Props as _, Show as _};
use egui::{Align, Color32, FontId, Rect, Ui, pos2, vec2};
use lightcraft_workspace_api::empty_library::{Hint, Intent, Snapshot};

use crate::{
    form::measuring,
    icons::{Icon, paint},
    material, registry,
    text::Text,
    theme::{Tokens, palette},
};

const BUTTON_H: f32 = 30.0;
const GAP: f32 = 8.0;

fn centred(ui: &Ui, text: &str, font: FontId, color: Color32, wrap: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, wrap);
    job.halign = Align::Center;
    ui.painter().layout_job(job)
}

fn hint_text(hint: &Hint, text: &dyn Text) -> String {
    lightcraft_workspace_api::empty_library::assemble_hint(text.label(hint.drop_key), hint.shortcut.as_deref())
}

/// Draw the centred empty-library message and return the action activated in a live pass.
pub fn show(ui: &mut Ui, rect: Rect, snapshot: &Snapshot, text: &dyn Text) -> Option<Intent> {
    let t = Tokens::get(ui.ctx());
    let wrap = (rect.width() - 48.0).max(80.0);
    let title = centred(ui, text.label(snapshot.title_key), t.semibold(18.0), t.text_label, wrap);
    let body = centred(ui, text.label(snapshot.body_key), t.font(13.0), t.text_dim, wrap);
    let hint = snapshot.hint.as_ref().map(|hint| centred(ui, &hint_text(hint, text), t.font(12.0), t.text_dim, wrap));
    let labels: Vec<String> = snapshot.actions.iter().map(|action| text.label(action.label_key()).to_owned()).collect();
    let widths: Vec<f32> = labels.iter().map(|label| ui.painter().layout_no_wrap(label.clone(), t.semibold(13.0), t.text).size().x + 32.0).collect();
    let row_w = widths.iter().sum::<f32>() + GAP * widths.len().saturating_sub(1) as f32;
    let side_by_side = row_w <= wrap;
    let buttons_h = match (snapshot.actions.len(), side_by_side) {
        (0, _) => 0.0,
        (_, true) => BUTTON_H,
        (count, false) => count as f32 * BUTTON_H + (count - 1) as f32 * GAP,
    };
    let gap_above_buttons = if snapshot.actions.is_empty() { 0.0 } else { 20.0 };
    let hint_h = hint.as_ref().map_or(0.0, |galley| 12.0 + galley.size().y);
    let block = title.size().y + 6.0 + body.size().y + gap_above_buttons + buttons_h + hint_h;
    let welcome = snapshot.workspace && !snapshot.actions.is_empty() && rect.height() > block + 128.0 && rect.width() > 250.0;
    let top = rect.center().y - block / 2.0 + if welcome { 38.0 } else { 0.0 };
    let painter = ui.painter().clone();
    if welcome {
        let frame = Rect::from_center_size(pos2(rect.center().x, top - 47.0), vec2(82.0, 56.0));
        let line = egui::Stroke::new(1.5, t.text_dim);
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            let corner = frame.center() + vec2(x * 41.0, y * 28.0);
            painter.line_segment([corner, corner - vec2(x * 12.0, 0.0)], line);
            painter.line_segment([corner, corner - vec2(0.0, y * 12.0)], line);
        }
        paint(&painter, Rect::from_center_size(frame.center(), vec2(38.0, 38.0)), Icon::Photos, t.text_label);
    }
    let body_top = top + title.size().y + 6.0;
    let buttons_top = body_top + body.size().y + gap_above_buttons;
    painter.galley(pos2(rect.center().x, top), title.clone(), t.text_label);
    painter.galley(pos2(rect.center().x, body_top), body.clone(), t.text_dim);
    if let Some(galley) = &hint {
        painter.galley(pos2(rect.center().x, buttons_top + buttons_h + 12.0), galley.clone(), t.text_dim);
    }
    if snapshot.workspace && !measuring(ui) {
        let region = Rect::from_center_size(pos2(rect.center().x, top + block / 2.0), vec2(wrap, block));
        let message = ui.interact(region, ui.scope_id().with("empty-message"), egui::Sense::hover());
        message.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{} {}", title.text(), body.text())));
    }
    if measuring(ui) {
        return None;
    }
    let mut clicked = None;
    let mut x = rect.center().x - row_w / 2.0;
    for (i, ((action, label), width)) in snapshot.actions.iter().zip(&labels).zip(&widths).enumerate() {
        let target = if side_by_side {
            let target = Rect::from_min_size(pos2(x, buttons_top), vec2(*width, BUTTON_H));
            x += *width + GAP;
            target
        } else {
            let width = widths.iter().copied().fold(0.0, f32::max).min(wrap);
            Rect::from_min_size(pos2(rect.center().x - width / 2.0, buttons_top + i as f32 * (BUTTON_H + GAP)), vec2(width, BUTTON_H))
        };
        let shown = craft::ui::buttons::Button::new(label.clone())
            .id_salt(("empty-state-action", action.widget_id()))
            .variant(if i == 0 { craft::theme::Variant::PRIMARY } else { craft::theme::Variant::SECONDARY })
            .show_at(ui, target);
        if snapshot.workspace {
            material::key_edges(ui, &palette(ui, &t), &shown.response, ui.is_enabled() && shown.response.is_pointer_button_down_on());
        }
        registry::register_response(action.widget_id(), shown.response.rect, &shown.response);
        if ui.is_enabled() && shown.clicked() {
            clicked = Some(Intent::Run(*action));
        }
    }
    clicked
}
