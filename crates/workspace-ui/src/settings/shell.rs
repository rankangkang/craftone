//! Settings shell: Craftone category rail / Classic tab bar, filter and result list, scrolling
//! page slot and pinned preview callback.

use std::sync::Arc;

use egui::{Align, Context, Id, RawInput, Rect, RichText, Ui, Vec2, pos2, vec2};
use lightcraft_workspace_api::settings::{DrawnPage, Section, TABS};

use crate::labels::Labels;
use crate::registry;
use crate::theme::Tokens;

use super::controls::{self, hint};
use super::{GOTO, PageChrome};

pub const PAGE_SIZE: Vec2 = vec2(560.0, 640.0);
pub const PAGE_MIN_HEIGHT: f32 = 120.0;
const PINNED_PREVIEW_SHARE: f32 = 0.4;
const PREVIEW_CHROME: f32 = 82.0;
const PREVIEW_CHROME_DRAWN: f32 = 104.0;
const PINNED_PAGE_MIN_HEIGHT: f32 = 100.0;
pub const READING_FOR_FILTER: &str = "settingsReadingForFilter";

pub const KEYS: &[&str] = &[
    "Filter settings",
    "No setting matches what is typed.",
    "Try one word, or part of one: the names of tabs and sections, labels and explanations are all looked through.",
    "General",
    "Import",
    "Performance",
    "Display",
    "Interface",
    "Slideshow",
    "Map",
    "Faces",
    "AI Denoise",
    "AI Defringe",
    "AI Agents",
];

/// What the filter holds between adjacent passes. Kept under `settings-filter` so the host's
/// dialog-level Escape handling and unit hooks observe the same state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub pass: u64,
    pub text: String,
}

/// The shell chrome passed by the host.
pub struct Shell<'a> {
    pub tab: &'a mut String,
    pub rail: bool,
    pub chrome: PageChrome,
    pub max_height: f32,
    pub preview_min_height: f32,
    pub labels: &'a Labels,
}

/// Host-owned pages and filter-section reads.
pub trait Pages {
    fn popup_open(&mut self, ctx: &Context) -> bool;
    fn page(&mut self, ui: &mut Ui, tab: &str, preview_pinned: bool);
    fn preview(&mut self, ui: &mut Ui, height: f32);
    fn sections(&mut self, ctx: &Context, now: f64) -> Arc<Vec<Section>>;
    fn clear_sections(&mut self, ctx: &Context);
}

/// A host page source used by [`read_pages`] in a scratch context.
pub trait FilterPages {
    fn prepare(&mut self, ctx: &Context) -> Result<(), String>;
    fn draw(&mut self, ui: &mut Ui, tab: &'static str);
}

/// Draw the Settings shell and its current page (or the filter results).
pub fn window(ui: &mut Ui, shell: Shell<'_>, pages: &mut dyn Pages) {
    let Shell { tab, rail, chrome, max_height, preview_min_height, labels } = shell;
    if rail {
        let old = tab.clone();
        ui.horizontal_top(|ui| {
            let t = Tokens::get(ui.ctx());
            egui::Frame::NONE.fill(t.inset).inner_margin(8).show(ui, |ui| {
                ui.set_width(148.);
                let height = (max_height - 16.).clamp(60., PAGE_SIZE.y + 24.);
                ui.set_min_height(height);
                ui.vertical(|ui| {
                    egui::ScrollArea::vertical().id_salt("settings-categories").max_height(height).show(ui, |ui| {
                        for (id, label) in TABS {
                            let response = crate::material::page_row(ui, labels.text(label), tab == id);
                            if controls::live(ui) {
                                registry::register_response(format!("button:settingsTab-{id}"), response.rect, &response);
                            }
                            if controls::live(ui) && ui.is_enabled() && response.clicked() {
                                *tab = id.to_string();
                                ui.data_mut(|data| data.remove::<Filter>(Id::unique("settings-filter")));
                            }
                        }
                    });
                });
            });
            ui.add_space(8.);
            ui.vertical(|ui| {
                settings_content(ui, tab, pages, Content { chrome, max_height, preview_min_height, labels }, old, true);
            });
        });
    } else {
        let shown = tab.clone();
        settings_content(ui, tab, pages, Content { chrome, max_height, preview_min_height, labels }, shown, false);
    }
}

#[derive(Clone, Copy)]
struct Content<'a> {
    chrome: PageChrome,
    max_height: f32,
    preview_min_height: f32,
    labels: &'a Labels,
}

fn settings_content(ui: &mut Ui, tab: &mut String, pages: &mut dyn Pages, content: Content<'_>, shown: String, rail: bool) {
    let Content { chrome, max_height, preview_min_height, labels } = content;
    ui.set_width((ui.ctx().content_rect().width() - 64.0).clamp(240.0, PAGE_SIZE.x));
    let top = ui.cursor().top();
    let filter_id = Id::unique("settings-filter");
    let pass = ui.ctx().cumulative_pass_nr();
    let kept: Option<Filter> = ui.data(|data| data.get_temp(filter_id));
    let mut filter = kept.filter(|kept| kept.pass == pass || kept.pass.checked_add(1) == Some(pass)).unwrap_or_default();
    filter.pass = pass;
    let had_text = !filter.text.is_empty();
    let to_first = controls::live(ui) && ui.is_enabled() && crate::text_field::focused(ui.ctx(), "field:settingsFilter") && {
        use craft::ui::runtime::keys::{self, Intent, MoveMods, NavMove};
        let id = Some(crate::text_field::id("field:settingsFilter"));
        let mut intents = keys::intents_of(ui.ctx(), id, false);
        let down = intents.take_exact(&Intent::Move(NavMove::Down, MoveMods::PLAIN));
        if down {
            keys::settle(ui.ctx(), id, &intents);
        }
        down || ui.input(|input| input.key_pressed(egui::Key::ArrowDown))
    };
    let escape_pressed = ui.input(|input| input.key_pressed(egui::Key::Escape))
        || (controls::live(ui)
            && ui.is_enabled()
            && had_text
            && !pages.popup_open(ui.ctx())
            && craft::ui::runtime::keys::with_window_intents(ui.ctx(), false, |intents| intents.take(craft::ui::runtime::keys::Intent::Cancel)));
    let options = controls::text_options(ui, labels, chrome.workspace);
    let typed = crate::text_field::TextField::singleline("field:settingsFilter", &mut filter.text)
        .hint(labels.text("Filter settings"))
        .width(ui.available_width())
        .show(ui, options);
    let filter_row = ui.cursor().top() - top;
    let owns_keys = ui.is_enabled();
    let escape = owns_keys && had_text && !registry::escape_taken(ui.ctx()) && escape_pressed;
    if owns_keys && (typed.cancelled() || escape) {
        filter.text.clear();
        if had_text {
            registry::take_escape(ui.ctx());
            crate::text_field::focus(ui.ctx(), "field:settingsFilter");
        }
    }
    if filter.text.trim().is_empty() {
        pages.clear_sections(ui.ctx());
    }
    let open_first = typed.ending == Some(crate::text_field::Ending::Return);
    let filtering = !filter.text.trim().is_empty();
    let active_tab = tab.clone();
    if !rail {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for (id, label) in TABS {
                if crate::text_button::show(ui, &format!("settingsTab-{id}"), labels.text(label), shown == *id && !filtering).clicked() {
                    *tab = id.to_string();
                    ui.ctx().request_repaint();
                    filter.text.clear();
                    pages.clear_sections(ui.ctx());
                }
            }
        });
    }
    ui.separator();
    let words = filter.text.trim().to_lowercase();
    let now = ui.input(|input| input.time);
    let found = (!words.is_empty()).then(|| {
        let all = pages.sections(ui.ctx(), now);
        all.iter().filter(|section| section.has(&words)).cloned().collect::<Vec<_>>()
    });
    let mut goto = None;
    let room = max_height - (ui.cursor().top() - top) - 1.0;
    let mut height = room.min(PAGE_SIZE.y);
    let mut pinned = false;
    if shown == "slideshow" && found.is_none() && room >= PAGE_MIN_HEIGHT {
        let slide_h = ((room + filter_row).min(PAGE_SIZE.y) * PINNED_PREVIEW_SHARE - PREVIEW_CHROME).max(preview_min_height);
        if height - (slide_h + PREVIEW_CHROME_DRAWN) >= PINNED_PAGE_MIN_HEIGHT {
            let before = ui.cursor().top();
            pages.preview(ui, slide_h);
            ui.add_space(2.0);
            ui.separator();
            height = (height - (ui.cursor().top() - before)).max(PINNED_PAGE_MIN_HEIGHT);
            pinned = true;
        }
    }
    let mut page = |ui: &mut Ui| match &found {
        Some(found) => goto = results(ui, found, &words, open_first, to_first, labels),
        None => {
            if ui
                .data(|data| data.get_temp::<(&'static str, String)>(Id::unique(GOTO)))
                .is_some_and(|(to, section)| to == active_tab.as_str() && section.is_empty())
            {
                ui.scroll_to_cursor(Some(Align::TOP));
            }
            pages.page(ui, &shown, pinned);
            if controls::live(ui) {
                registry::register(ui, "settings:page", ui.min_rect());
            }
        }
    };
    if room < PAGE_MIN_HEIGHT {
        page(ui);
    } else {
        ui.spacing_mut().scroll.dormant_handle_opacity = 0.6;
        let salt = if found.is_some() { "found" } else { shown.as_str() };
        let area = egui::ScrollArea::vertical()
            .id_salt(("settings-page", salt))
            .max_height(height)
            .min_scrolled_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(2.0);
                page(ui);
            });
        if controls::live(ui) {
            registry::register(ui, "settings:pageRoom", area.inner_rect);
        }
    }
    let goto_id = Id::unique(GOTO);
    if let Some((to, section)) = goto {
        *tab = to.to_string();
        filter.text.clear();
        pages.clear_sections(ui.ctx());
        ui.data_mut(|data| data.insert_temp(goto_id, (to, section)));
        ui.ctx().request_repaint();
    } else if ui.data(|data| data.get_temp::<(&'static str, String)>(goto_id)).is_some_and(|(to, _)| to == tab.as_str()) {
        ui.data_mut(|data| data.remove::<(&'static str, String)>(goto_id));
    }
    ui.data_mut(|data| data.insert_temp(filter_id, filter));
}

/// The sections found, each a row to choose (`settingsFound:{tab}:{section}`).
pub fn results(ui: &mut Ui, found: &[Section], words: &str, open_first: bool, focus_first: bool, labels: &Labels) -> Option<(&'static str, String)> {
    let t = Tokens::get(ui.ctx());
    if found.is_empty() {
        ui.add_space(8.0);
        ui.label(RichText::new(labels.text("No setting matches what is typed.")).color(t.text_label));
        hint(ui, &t, labels.text("Try one word, or part of one: the names of tabs and sections, labels and explanations are all looked through."));
        return None;
    }
    use craft::ui::buttons::Button;
    use craft::ui::contract::{Props as _, Show as _, Sizing};
    use craft::ui::runtime::focus::{self, FocusTarget};

    let real = controls::live(ui);
    let mut chosen = (real && ui.is_enabled() && open_first).then(|| found.first().map(|first| (first.tab, first.name.clone()))).flatten();
    for (place, section) in found.iter().enumerate() {
        let heading = labels.text(&section.name);
        let detail = section.detail(words, heading);
        let id = Id::unique(("settings-result", section.tab, &section.name));
        if real && ui.is_enabled() && focus_first && place == 0 {
            focus::request(ui.ctx(), FocusTarget::Id(id));
        }
        let row =
            Button::new(section.title(heading)).id(id).detail(detail).align(craft::ui::primitives::HAlign::Start).sizing(Sizing::FillWidth).show(ui);
        if real {
            registry::register_response(format!("settingsFound:{}:{}", section.tab, section.name), row.response.rect, &row.response);
            if ui.is_enabled() && row.clicked() {
                chosen = Some((section.tab, section.name.clone()));
            }
        }
    }
    chosen
}

/// Read every Settings tab once in a context of its own and return the drawn heading and text
/// positions. Nothing of the scratch pass reaches the window's screen, widgets or memory.
pub fn read_pages(now: f64, labels: &Labels, pages: &mut dyn FilterPages) -> Result<Vec<DrawnPage>, String> {
    fn texts(shape: &egui::Shape, out: &mut Vec<(f32, String)>) {
        match shape {
            egui::Shape::Text(text) => out.push((text.pos.y, text.galley.job.text.clone())),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, out)),
            _ => {}
        }
    }
    let scratch = Context::default();
    scratch.data_mut(|data| data.insert_temp(Id::unique(READING_FOR_FILTER), true));
    pages.prepare(&scratch)?;
    let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(PAGE_SIZE.x + 32.0, 20_000.0));
    let mut all = Vec::with_capacity(TABS.len());
    for (tab, label) in TABS {
        let input = RawInput { screen_rect: Some(screen), time: Some(now), ..Default::default() };
        let mut output = scratch.run_ui(input, |ui| {
            ui.set_width(PAGE_SIZE.x);
            pages.draw(ui, tab);
        });
        output.textures_delta.clear();
        let mut headings: Vec<(f32, String)> = registry::take_registry(&scratch)
            .into_iter()
            .filter_map(|(id, rect)| Some((rect.top(), id.strip_prefix("heading:")?.to_owned())))
            .collect();
        headings.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut drawn = Vec::new();
        output.shapes.iter().for_each(|clipped| texts(&clipped.shape, &mut drawn));
        drawn.sort_by(|a, b| a.0.total_cmp(&b.0));
        all.push(DrawnPage { tab, tab_name: labels.text(label).to_owned(), headings, texts: drawn });
    }
    Ok(all)
}
