//! Help ▸ Keyboard Shortcuts: the searchable shortcut table, recording buttons and fixed keys.

use craft::ui::buttons::Button;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Props as _, Show as _};
use craft::ui::primitives::IconSpec;
use craft::ui::text::TextField;
use egui::{RichText, Sense, Ui, vec2};
use lightcraft_workspace_api::dialogs::keymap::{self as api, BindingRow, FixedKeyRow, Intent};

use crate::dialogs::controls;
use crate::form::measuring;
use crate::icons::{self, Icon};
use crate::text::{FormatArg, Text};
use crate::theme::Tokens;

/// The restore button's ↺: our own arrow drawing (the UI font has no ↺).
#[derive(craft::ui::contract::MemoProps)]
struct RestoreGlyph(Icon);

impl craft::ui::primitives::Glyph for RestoreGlyph {
    fn paint(&self, painter: &egui::Painter, _: &craft::ui::style::UiTokens, rect: egui::Rect, color: egui::Color32, _: bool) {
        icons::paint(painter, rect, self.0, color);
    }
}

const SEARCH: &str = "shortcuts-search";
const SHOW_ALL: &str = "shortcuts-show-all";

pub struct View<'a> {
    pub rows: &'a [BindingRow],
    pub fixed: &'a [FixedKeyRow],
    pub can_reset_all: bool,
    pub mac: bool,
    /// The scrolling list height the host fitted to the window.
    pub list_height: f32,
}

/// Draw the Keyboard Shortcuts editor and return the host action, if any.
pub fn body(ui: &mut Ui, text: &impl Text, view: View<'_>) -> Option<Intent> {
    let t = Tokens::get(ui.ctx());
    ui.set_min_width(560.0);
    let (search_id, all_id) = (egui::Id::unique(SEARCH), egui::Id::unique(SHOW_ALL));
    let search: String = ui.data(|data| data.get_temp(search_id)).unwrap_or_default();
    let show_all: bool = ui.data(|data| data.get_temp(all_id)).unwrap_or(false);
    let mut draft_search = search.clone();
    let mut draft_show_all = show_all;
    let mut intent = None;
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(220.0, 24.0), Sense::hover());
        let shown = TextField::new(text.label("Search commands or keys").to_owned(), Bind::bound(&mut draft_search))
            .id_salt(SEARCH)
            .placeholder(text.label("Search commands or keys").to_owned())
            .limit(None)
            .show_at(ui, rect);
        controls::register(ui, "field:shortcutsSearch", &shown.response);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let shown = Button::new(text.label("Reset All").to_owned()).id_salt("shortcutsResetAll").enabled(view.can_reset_all).show(ui);
            controls::register(ui, "button:shortcutsResetAll", &shown.response);
            if !measuring(ui) && shown.clicked() {
                intent = Some(Intent::ResetAll);
            }
        });
    });
    let shown =
        Checkbox::new(Bind::given(draft_show_all)).id_salt(SHOW_ALL).label(text.label("Show commands without a shortcut").to_owned()).show(ui);
    controls::register(ui, "check:shortcuts.showAll", &shown.response);
    if !measuring(ui)
        && let Some(&on) = shown.events.committed()
    {
        draft_show_all = on;
    }
    if !measuring(ui) {
        ui.data_mut(|data| {
            data.insert_temp(search_id, draft_search.clone());
            data.insert_temp(all_id, draft_show_all);
        });
    }
    ui.label(RichText::new(text.label("Click a shortcut, then press the new keys (Esc cancels).")).size(11.0).color(t.text_dim));
    ui.add_space(4.0);

    let rows = api::visible_rows(view.rows, &draft_search, draft_show_all, view.mac, |key| text.label(key).to_owned());
    let fixed = api::visible_fixed(view.fixed, &draft_search, view.mac, |key| text.label(key).to_owned());
    let h = if view.list_height.is_finite() { view.list_height.max(120.0) } else { 400.0 };
    egui::ScrollArea::vertical().max_height(h).min_scrolled_height(h).auto_shrink([false, false]).id_salt("shortcuts-list").show(ui, |ui| {
        ui.visuals_mut().faint_bg_color = t.text.gamma_multiply(0.05);
        egui::Grid::new("shortcuts").striped(true).num_columns(4).spacing([12.0, 4.0]).show(ui, |ui| {
            for row in &rows {
                if let Some(action) = row_ui(ui, &t, row, view.mac, text) {
                    intent = Some(action);
                }
            }
            if rows.is_empty() {
                ui.label(RichText::new(text.label("No matching commands")).color(t.text_dim));
                ui.end_row();
            }
        });
        if !fixed.is_empty() {
            ui.add_space(8.0);
            ui.label(RichText::new(text.label("Fixed keys")).font(t.semibold(12.5)).color(t.text));
            egui::Grid::new("shortcuts-fixed").striped(true).num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                for row in &fixed {
                    ui.label(RichText::new(text.label(row.label)).color(t.text_label));
                    let mut shortcut = RichText::new(api::menu_text(&row.shortcut, view.mac)).color(t.text_dim);
                    if row.struck {
                        shortcut = shortcut.strikethrough();
                    }
                    ui.label(shortcut);
                    ui.end_row();
                }
            });
        }
    });
    intent
}

fn row_ui(ui: &mut Ui, t: &Tokens, row: &BindingRow, mac: bool, text: &impl Text) -> Option<Intent> {
    let mut name = RichText::new(text.label(row.label)).color(t.text);
    if row.changed {
        name = name.strong();
    }
    let hover = match row.hover_extra() {
        Some(extra) => format!("{} — {}", row.id, text.label(extra)),
        None => row.id.clone(),
    };
    ui.label(name).on_hover_text(hover);
    let shown_text = if row.recording {
        text.label("Press keys…").to_owned()
    } else {
        row.shortcut.as_deref().map_or_else(|| "—".to_owned(), |shortcut| api::menu_text(shortcut, mac))
    };
    // The SDK's stand-alone chord recorder is crate-private. A normal egui Button
    // routes Tab, activation and Escape as intents instead of leaving raw chords
    // for capture(). Keep this one focus owner native until the recorder is public.
    let response = ui.add(egui::Button::new(shown_text).min_size(vec2(110.0, 0.0)).selected(row.recording));
    controls::register(ui, format!("button:shortcut-{}", row.id), &response);
    let mut intent = None;
    if !measuring(ui) && response.clicked() {
        if row.recording {
            intent = Some(Intent::StopRecording);
        } else {
            response.request_focus();
            intent = Some(Intent::StartRecording(row.id.clone()));
        }
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let shown = Button::new(text.label("Remove shortcut").to_owned())
            .painted("×")
            .id_salt(("shortcutClear", row.id.as_str()))
            .enabled(row.shortcut.is_some())
            .show(ui);
        let clicked = !measuring(ui) && shown.clicked();
        let response = shown.response.on_hover_text(text.label("Remove shortcut"));
        controls::register(ui, format!("button:shortcutClear-{}", row.id), &response);
        if clicked {
            intent = Some(Intent::Clear(row.id.clone()));
        }
        let restore = match row.default {
            Some(default) => {
                let chord = api::menu_text(default, mac);
                text.format("Restore {}", &[("", FormatArg::Text(&chord))])
            }
            None => text.label("Restore (no shortcut)").to_owned(),
        };
        let glyph = RestoreGlyph(Icon::Rotate);
        let shown = Button::new(restore.clone())
            .painted(String::new())
            .icon(IconSpec::glyph(&glyph))
            .id_salt(("shortcutReset", row.id.as_str()))
            .enabled(row.changed)
            .show(ui);
        let clicked = !measuring(ui) && shown.clicked();
        let response = shown.response.on_hover_text(restore);
        controls::register(ui, format!("button:shortcutReset-{}", row.id), &response);
        if clicked {
            intent = Some(Intent::Reset(row.id.clone()));
        }
    });
    ui.label(RichText::new(&row.id).size(10.5).color(t.text_dim));
    ui.end_row();
    intent
}
