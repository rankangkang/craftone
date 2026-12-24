//! First-run tour view.

use craft::behavior::Proposal;
use craft::theme::Variant;
use craft::ui::buttons::Button;
use craft::ui::contract::{LeastWidth, Props as _, Show as _};
use egui::{Align, Layout, RichText, Sense, Ui, vec2};
use lightcraft_workspace_api::dialogs::common::{WELCOME_NEXT, WELCOME_START, WELCOME_TITLE};

use crate::form::measuring;
use crate::registry;
use crate::text::Text;
use crate::theme::Tokens;

pub const KEYS: &[&str] = &[
    WELCOME_TITLE,
    WELCOME_NEXT,
    WELCOME_START,
    "Back",
    "Skip",
    "Choose Develop to adjust the active photo. Choose Library to return to your grid or comparison. Auto Sync applies adjustments to the selected photos.",
];

#[derive(Clone, Copy)]
pub struct Labels<'a> {
    pub next: &'a str,
    pub start: &'a str,
}

fn tour_button(ui: &mut Ui, id: &str, label: &str, enabled: bool, variant: Variant, least_width: LeastWidth) -> craft::ui::buttons::ButtonOutput {
    let shown = Button::new(label.to_owned()).id_salt(("welcome", id)).enabled(enabled).least_width(least_width).variant(variant).show(ui);
    if !measuring(ui) {
        registry::register_response(format!("button:{id}"), shown.response.rect, &shown.response);
    }
    shown
}

/// The first-run tour: one page at a time, Back / Skip / Next under it. Returns true when the
/// tour is finished (Next on the last page) or skipped.
pub fn body(
    ui: &mut Ui,
    pages: &[(&str, &str, &str)],
    page: &mut usize,
    opening: &str,
    workspace_page: bool,
    text: &impl Text,
    labels: Labels<'_>,
) -> bool {
    let Some(last) = pages.len().checked_sub(1) else { return true };
    let real = !measuring(ui);
    if real {
        *page = (*page).min(last);
    }
    let current = (*page).min(last);
    let (title, body, _) = pages[current];
    let body = if workspace_page {
        "Choose Develop to adjust the active photo. Choose Library to return to your grid or comparison. Auto Sync applies adjustments to the selected photos."
    } else {
        body
    };
    let t = Tokens::get(ui.ctx());
    ui.add_space(2.0);
    ui.label(RichText::new(text.label(title)).font(t.semibold(16.0)).color(t.text));
    ui.label(RichText::new(text.label(body)).color(t.text_label));
    ui.add_space(2.0);
    ui.label(RichText::new(opening).color(t.text_dim));
    ui.add_space(8.0);
    let spacing = 12.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
    let x0 = rect.center().x - spacing * (last as f32) / 2.0;
    for i in 0..pages.len() {
        let c = egui::pos2(x0 + i as f32 * spacing, rect.center().y);
        ui.painter().circle_filled(c, if i == current { 2.5 } else { 1.5 }, if i == current { t.accent } else { t.text_dim });
    }
    ui.add_space(8.0);
    let mut close = false;
    let row_w = ui.available_width().max(ui.min_rect().width()).max(1.0);
    let next_label = if current == last { text.label(labels.start) } else { text.label(labels.next) };
    let gap = ui.spacing().item_spacing.x;
    let skip_w = Button::new(text.label("Skip").to_owned()).least_width(LeastWidth::DialogButton).measure_in(ui, Proposal::Ideal).x;
    let next_w = Button::new(next_label.to_owned()).least_width(LeastWidth::DialogButton).measure_in(ui, Proposal::Ideal).x;
    ui.allocate_ui_with_layout(vec2(row_w, 30.0), Layout::left_to_right(Align::Center), |ui| {
        let back = tour_button(ui, "welcomeBack", text.label("Back"), current > 0, Variant::SECONDARY, LeastWidth::DialogButton);
        if real && ui.is_enabled() && back.clicked() && current > 0 {
            *page -= 1;
        }
        ui.add_space((ui.available_width() - skip_w - next_w - 2.0 * gap).max(0.0));
        let skip = tour_button(ui, "welcomeSkip", text.label("Skip"), true, Variant::GHOST, LeastWidth::DialogButton);
        let next = tour_button(ui, "welcomeNext", next_label, true, Variant::PRIMARY, LeastWidth::DialogButton);
        if real && ui.is_enabled() {
            if skip.clicked() {
                close = true;
            }
            if next.clicked() {
                if current == last {
                    close = true;
                } else {
                    *page += 1;
                }
            }
        }
    });
    close
}
