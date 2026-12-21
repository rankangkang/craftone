//! Active-filter chip strip, overflow menu and count text.

use craft::ui::buttons::IconButton;
use craft::ui::contract::{Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::primitives::{Glyph, IconSpec};
use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use lightcraft_workspace_api::chips::{self, CountText, Intent, Snapshot};

use crate::{
    form::measuring,
    registry,
    text::{FormatArg, Text},
    text_button::{self, Face},
    theme::Tokens,
};

pub const HEIGHT: f32 = chips::HEIGHT;

pub fn count_text(matching: usize, total: Option<usize>, filtering: bool, text: &dyn Text) -> String {
    match chips::count_model(matching, total, filtering) {
        CountText::OfTotal { matching, total } => {
            text.format(chips::COUNT_OF_TOTAL_KEY, &[("matching", FormatArg::Count(matching)), ("t", FormatArg::Count(total))])
        }
        CountText::Plain { matching } => text.format(chips::COUNT_PLAIN_KEY, &[("matching", FormatArg::Count(matching))]),
    }
}

/// The existing seven-point cross, painted by the public SDK icon-button lifecycle.
#[derive(craft::ui::contract::MemoProps)]
struct ChipClose;

impl Glyph for ChipClose {
    fn paint(&self, painter: &egui::Painter, _: &craft::ui::style::UiTokens, rect: Rect, color: Color32, _: bool) {
        let (a, b) = (rect.center() - vec2(3.5, 3.5), rect.center() + vec2(3.5, 3.5));
        painter.line_segment([a, b], Stroke::new(1.3, color));
        painter.line_segment([pos2(a.x, b.y), pos2(b.x, a.y)], Stroke::new(1.3, color));
    }
}

/// Draws the strip; does nothing without chips. Returns one typed removal/clear intent.
pub fn show(ui: &mut Ui, snapshot: &Snapshot, text: &dyn Text) -> Option<Intent> {
    if snapshot.chips.is_empty() {
        return None;
    }
    let t = Tokens::get(ui.ctx());
    let real = !measuring(ui);
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    ui.painter().rect_filled(bar, 0.0, t.canvas);
    if real {
        registry::register(ui, "filterchips", bar);
    }
    let font = t.font(12.0);
    let text_widths: Vec<f32> =
        snapshot.chips.iter().map(|chip| ui.painter().layout_no_wrap(chip.label.clone(), font.clone(), Color32::WHITE).size().x).collect();
    let fold = chips::fold(&text_widths, bar.width());
    let right = bar.right() - chips::RIGHT_INSET;
    let mut x = bar.left() + chips::LEFT_INSET;
    let mut action = None;
    for (index, width) in fold.widths.iter().enumerate() {
        let Some(chip) = snapshot.chips.get(index) else { break };
        let r = Rect::from_min_size(pos2(x, bar.center().y - 11.0), vec2(*width, 22.0));
        ui.painter().rect(r, 11.0, t.field, Stroke::new(1.0, t.accent.gamma_multiply(0.6)), StrokeKind::Inside);
        let text_rect = Rect::from_min_max(r.min, pos2(r.right() - chips::CLOSE_ROOM, r.max.y));
        ui.painter().with_clip_rect(text_rect).text(pos2(r.left() + 10.0, r.center().y), Align2::LEFT_CENTER, &chip.label, font.clone(), t.text);
        if real {
            let xr = Rect::from_center_size(pos2(r.right() - 12.0, r.center().y), vec2(18.0, 18.0));
            let name = format!("{}: {}", text.label("Remove this filter"), chip.label);
            let remove = IconButton::new(IconSpec::glyph(&ChipClose))
                .id(egui::Id::unique(("filter-chip-x", chip.id)))
                .label(name)
                .tooltip(text.label("Remove this filter").to_owned())
                .show_at(ui, xr);
            registry::register_response(chip.automation_id(), xr, &remove.response);
            if remove.clicked() {
                action = Some(Intent::Remove { library: snapshot.library, id: chip.id });
            }
        }
        x = r.right() + chips::GAP;
    }
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_max(pos2(x, bar.top() + 4.0), pos2(right, bar.bottom() - 4.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 8.0;
    let hidden = snapshot.chips.get(fold.shown..).unwrap_or_default();
    if !hidden.is_empty() {
        let more_label = text.format("+{} more", &[("", FormatArg::Count(hidden.len()))]);
        let more = text_button::show_face(&mut child, "chipsMore", &more_label, false, Face::Outlined);
        if real {
            Menu::new(more_label).id_salt("lc-chips-more").opened_by(&more.response, Trigger::Click).show(&mut child, |ui, _| {
                for (index, chip) in hidden.iter().enumerate() {
                    let label = chip.label.replace('&', "&&");
                    let item = MenuItem::new(format!("{label}  ×"))
                        .id_salt(("lc-chips-more-item", index))
                        .tooltip(text.label("Remove this filter").to_owned())
                        .show(ui);
                    if item.ran {
                        action = Some(Intent::Remove { library: snapshot.library, id: chip.id });
                    }
                }
            });
        }
    }
    let clear = text_button::show_face(&mut child, "chipsClearAll", text.label("Clear all"), false, Face::Quiet);
    if real && clear.clicked() {
        action = Some(Intent::ClearAll { library: snapshot.library });
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::format_template;

    struct English;
    impl Text for English {
        fn label<'a>(&'a self, key: &'a str) -> &'a str {
            key
        }
    }

    #[test]
    fn count_uses_the_existing_translation_keys() {
        assert_eq!(count_text(0, Some(14), true, &English), "0 of 14 photos");
        assert_eq!(count_text(14, Some(14), true, &English), "14 photos");
        assert_eq!(format_template("+{} more", &[("", FormatArg::Count(2))]), "+2 more");
    }
}
