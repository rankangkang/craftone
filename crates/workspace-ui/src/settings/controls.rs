//! Shared Settings controls: headings, rows, checks, choice banks, paths, and SDK buttons,
//! sliders and colour wells.
//!
//! Every display string arrives translated from the composition layer. Controls publish no
//! automation targets and change no values during sizing or measurement passes.

use craft::behavior::{EditEvent, Mixed};
use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _, Sizing};
use craft::ui::form::{SliderField, SliderFieldLayout};
use craft::ui::popover::Popover;
use craft::ui::runtime::env::Label;
use craft::ui::value_drag::SliderScale;
use egui::{Align, Color32, FontId, Label as EguiLabel, RichText, Sense, Ui, vec2};

use crate::labels::Labels;
use crate::registry;
use crate::theme::Tokens;

use super::{GOTO, PageChrome};

pub const LABEL_W: f32 = 150.0;

pub const KEYS: &[&str] = &["Cut", "Copy", "Paste", "Select All", "Red", "Green", "Blue", "Hex"];

/// Whether this pass acts: never a sizing pass or the framework's measuring pass.
pub fn live(ui: &Ui) -> bool {
    !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx())
}

/// The identity a control called `name` keeps its framework state under.
pub fn owner(name: &str) -> egui::Id {
    egui::Id::unique(("settings-control", name))
}

pub fn heading(ui: &mut Ui, t: &Tokens, key: &str, shown: &str) {
    ui.add_space(4.0);
    let r = ui.label(RichText::new(shown).font(t.semibold(12.5)).color(t.text));
    if !live(ui) {
        return;
    }
    registry::register(ui, format!("heading:{key}"), r.rect);
    if ui.data(|data| data.get_temp::<(&'static str, String)>(egui::Id::unique(GOTO))).is_some_and(|(_, section)| section == key) {
        r.scroll_to_me(Some(egui::Align::TOP));
    }
}

pub fn row<R>(ui: &mut Ui, t: &Tokens, shown: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(LABEL_W, 24.0), egui::Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(LABEL_W);
            ui.add(EguiLabel::new(RichText::new(shown).color(t.text_label)).wrap());
        });
        let wrapped = egui::Layout::left_to_right(Align::Center).with_main_wrap(true);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 24.0), wrapped, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            add(ui)
        })
        .inner
    })
    .inner
}

pub fn hint(ui: &mut Ui, t: &Tokens, shown: &str) {
    ui.label(RichText::new(shown).size(11.0).color(t.text_dim));
}

fn announce_selected(response: &egui::Response, name: &str, selected: bool) {
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, response.enabled(), selected, name.to_owned()));
}

/// A checkbox addressable as `check:{id}`; true when toggled on a live, enabled pass.
pub fn check(ui: &mut Ui, id: &str, value: &mut bool, shown: &str) -> bool {
    check_enabled(ui, id, value, shown, true)
}

/// [`check`] with an explicit enabled state, keeping the same owner id.
pub fn check_enabled(ui: &mut Ui, id: &str, value: &mut bool, shown: &str, enabled: bool) -> bool {
    use craft::ui::choice::Checkbox;

    let out = Checkbox::new(Bind::given(*value)).id_salt(("settings-check", id)).label(shown.to_owned()).enabled(enabled).show(ui);
    if !live(ui) {
        return false;
    }
    registry::register_response(format!("check:{id}"), out.response.rect, &out.response);
    if let Some(&on) = out.events.committed()
        && ui.is_enabled()
        && enabled
        && on != *value
    {
        *value = on;
        return true;
    }
    false
}

/// [`check`] with its real response, for tooltips and accessibility hints.
pub fn check_response(ui: &mut Ui, id: &str, value: &mut bool, shown: &str) -> (bool, egui::Response) {
    use craft::ui::choice::Checkbox;

    let out = Checkbox::new(Bind::given(*value)).id_salt(("settings-check", id)).label(shown.to_owned()).show(ui);
    if !live(ui) {
        return (false, out.response);
    }
    registry::register_response(format!("check:{id}"), out.response.rect, &out.response);
    if let Some(&on) = out.events.committed()
        && ui.is_enabled()
        && on != *value
    {
        *value = on;
        return (true, out.response);
    }
    (false, out.response)
}

/// Mutually exclusive buttons (`button:{id}-{index}`). `joined` selects the workspace's connected
/// key-bank face when all choices fit; Classic keeps separate buttons with their own gaps.
pub fn choices<V: PartialEq + Copy>(ui: &mut Ui, id: &str, options: &[(V, &str)], value: &mut V, joined: bool) -> bool {
    let widths = options.iter().map(|(_, label)| crate::text_button::size(ui, label) + 10.).collect::<Vec<_>>();
    let join = joined && widths.iter().sum::<f32>() <= ui.available_width();
    let t = Tokens::get(ui.ctx());
    let spacing = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = if join { 0. } else { 4. };
    let before = *value;
    let real = live(ui);
    for (i, ((v, label), width)) in options.iter().zip(widths).enumerate() {
        let key = format!("{id}-{i}");
        let r = if join {
            let (_, r) = ui.allocate_exact_size(vec2(width, 24.), Sense::click());
            announce_selected(&r, label, before == *v);
            crate::material::segment(ui, &crate::theme::palette(ui, &t), &r, label, before == *v, crate::material::Join::at(i, options.len()));
            if real {
                registry::register_response(format!("button:{key}"), r.rect, &r);
            }
            r
        } else {
            let out = crate::text_button::show(ui, &key, label, before == *v);
            out.response
        };
        if real && ui.is_enabled() && r.clicked() {
            *value = *v;
        }
    }
    ui.spacing_mut().item_spacing.x = spacing;
    real && ui.is_enabled() && *value != before
}

pub fn button(ui: &mut Ui, name: &str, label: &str, enabled: bool) -> bool {
    let real = live(ui);
    let shown = Button::new(label.to_owned()).id_salt(("settings-button", name)).enabled(enabled).show(ui);
    if real {
        registry::register_response(format!("button:{name}"), shown.response.rect, &shown.response);
    }
    real && enabled && ui.is_enabled() && shown.clicked()
}

/// The full-label workspace checkbox used by Interface ▸ Reduce motion; Classic uses egui's
/// checkbox as before.
pub fn option_check(ui: &mut Ui, value: &mut bool, shown: &str, workspace: bool) -> egui::Response {
    if !workspace {
        return ui.checkbox(value, shown);
    }
    let t = Tokens::get(ui.ctx());
    let available = ui.available_width().max(24.);
    let text = ui.painter().layout(shown.to_owned(), t.font(12.5), t.text_label, (available - 27.).max(1.));
    let size = vec2((text.size().x + 27.).min(available), (text.size().y + 5.).max(24.));
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_enabled() && response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *value, shown.to_owned()));
    let cap = egui::Rect::from_center_size(egui::pos2(rect.left() + 10., rect.top() + 12.), vec2(17., 17.));
    let held = response.is_pointer_button_down_on();
    let fill = if held || *value {
        t.tool_active
    } else if response.hovered() {
        t.hover
    } else {
        t.button
    };
    let painter = ui.painter();
    painter.add(crate::material::key_face(cap, fill, t.divider, held || *value));
    painter.rect_stroke(cap, 2., egui::Stroke::new(1., if response.has_focus() { t.accent } else { t.text_dim }), egui::StrokeKind::Inside);
    if *value {
        crate::icons::paint(painter, cap.shrink(1.5), crate::icons::Icon::Check, t.accent);
    }
    if response.has_focus() {
        painter.rect_stroke(rect, 2., egui::Stroke::new(1., t.text), egui::StrokeKind::Inside);
    }
    let ink = if *value || response.hovered() { t.text } else { t.text_label };
    painter.galley_with_override_text_color(egui::pos2(rect.left() + 24., rect.center().y - text.size().y / 2.), text, ink);
    response
}

pub struct Shape<'a> {
    /// Already translated caption.
    pub label: &'a str,
    pub lo: f64,
    pub hi: f64,
    pub unit: &'a str,
    pub step: f64,
    pub log: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Begin(Option<f64>),
    Preview(f64),
    Save(f64),
    End,
}

pub fn value_step(step: Step) -> lightcraft_workspace_api::settings::ValueStep {
    match step {
        Step::Begin(before) => lightcraft_workspace_api::settings::ValueStep::Begin(before),
        Step::Preview(value) => lightcraft_workspace_api::settings::ValueStep::Preview(value),
        Step::Save(value) => lightcraft_workspace_api::settings::ValueStep::Save(value),
        Step::End => lightcraft_workspace_api::settings::ValueStep::End,
    }
}

/// A slider with its number field in one line (`slider:{name}`, `sliderValue:{name}`).
pub fn slider(ui: &mut Ui, owner: egui::Id, name: &str, shape: &Shape<'_>, value: f64) -> Vec<Step> {
    let real = live(ui);
    let id = owner.with(("slider", name));
    let (out, record) = craft::ui::runtime::inspect::record(ui, id.with("inspect"), |ui| {
        let mut field = SliderField::new(shape.label.to_owned(), Bind::given(value), shape.lo..=shape.hi)
            .id(id)
            .layout(SliderFieldLayout::Inline)
            .field_sizing(Sizing::Content)
            .step(shape.step)
            .sizing(Sizing::FillWidth);
        if !shape.unit.is_empty() {
            field = field.unit(shape.unit.to_owned());
        }
        if shape.log {
            field = field.scale(SliderScale::Log);
        }
        field.show(ui)
    });
    let mut steps = Vec::new();
    if !real {
        return steps;
    }
    if let Some(record) = record {
        for (index, element) in record.elements.iter().enumerate() {
            let Some(facts) = &element.facts else { continue };
            let prefix = match facts.role.as_str() {
                "Slider" => "slider",
                "SpinButton" => "sliderValue",
                _ => continue,
            };
            let mut response = ui.ctx().read_response(element.id).unwrap_or_else(|| {
                let mut response = out.response.clone();
                response.id = element.id;
                response.rect = record.stop_rect(index).unwrap_or(element.rect);
                response.interact_rect = response.rect.intersect(ui.clip_rect());
                response
            });
            response.interact_rect = response.interact_rect.intersect(ui.clip_rect());
            registry::register_response(format!("{prefix}:{name}"), response.rect, &response);
        }
    }
    if !ui.is_enabled() {
        return steps;
    }
    for event in &out.events {
        match event {
            EditEvent::Begin { before: Mixed::Same(before), .. } => steps.push(Step::Begin(Some(*before))),
            EditEvent::Begin { .. } => steps.push(Step::Begin(None)),
            EditEvent::Update { value, .. } => steps.push(Step::Preview(*value)),
            EditEvent::Commit { before: Mixed::Same(before), after, .. } => {
                steps.push(Step::Preview(*before));
                if after != before {
                    steps.push(Step::Save(*after));
                }
                steps.push(Step::End);
            }
            EditEvent::Commit { .. } => steps.push(Step::End),
            EditEvent::Set { before, after, .. } => {
                if !matches!(before, Mixed::Same(value) if value == after) {
                    match before {
                        Mixed::Same(before) => steps.push(Step::Begin(Some(*before))),
                        _ => steps.push(Step::Begin(None)),
                    }
                    steps.push(Step::Save(*after));
                    steps.push(Step::End);
                }
            }
            EditEvent::Cancel { before: Some(Mixed::Same(before)), .. } => {
                steps.push(Step::Preview(*before));
                steps.push(Step::End);
            }
            EditEvent::Cancel { .. } => steps.push(Step::End),
            _ => {}
        }
    }
    steps
}

/// `#rrggbb` (or `rrggbb`, `#rgb`) as a colour.
pub fn parse_hex(text: &str) -> Option<[u8; 3]> {
    let digits = text.trim().trim_start_matches('#');
    let value = |hex: &str| u8::from_str_radix(hex, 16).ok();
    match digits.len() {
        6 if digits.is_ascii() => Some([value(&digits[0..2])?, value(&digits[2..4])?, value(&digits[4..6])?]),
        3 if digits.is_ascii() => Some([value(&digits[0..1])? * 17, value(&digits[1..2])? * 17, value(&digits[2..3])? * 17]),
        _ => None,
    }
}

pub fn colour(ui: &mut Ui, owner: egui::Id, name: &str, label: &str, channels: [&str; 3], hex_label: &str, value: [u8; 3]) -> Option<[u8; 3]> {
    let real = live(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(44.0, 24.0), Sense::hover());
    if !real {
        return None;
    }
    let action = label.to_owned();
    let draft_key = owner.with("colour-draft");
    let open_key = owner.with("colour-open");
    let stamp_key = open_key.with("pass");
    let pass = ui.ctx().cumulative_pass_nr();
    let (kept, previous) = ui.data(|data| (data.get_temp::<bool>(open_key).unwrap_or(false), data.get_temp::<u64>(stamp_key)));
    let mut open = kept && previous.is_some_and(|last| last == pass || last.checked_add(1) == Some(pass));
    let mut rgb: [u8; 3] = ui.data(|data| data.get_temp(draft_key)).unwrap_or(value);

    let chip = Button::new(action.clone()).id(owner.with("chip")).painted(Label::Empty).show_at(ui, rect);
    registry::register_response(format!("button:{name}"), rect, &chip.response);
    let face = rect.shrink2(vec2(7.0, 5.0));
    ui.painter().rect_filled(face, 3.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
    ui.painter().rect_stroke(face, 3.0, egui::Stroke::new(1.0, Color32::from_gray(128)), egui::StrokeKind::Inside);
    if ui.is_enabled() && chip.clicked() {
        open = !open;
    }

    let mut saved = false;
    let _editor =
        Popover::new(action, Bind::bound(&mut open)).id_salt(("settings-colour-editor", name)).opened_by(&chip.response).show(ui, |ui, _| {
            ui.set_min_width(240.0);
            for (i, (key, channel)) in ["Red", "Green", "Blue"].into_iter().zip(channels).enumerate() {
                let shape = Shape { label: channel, lo: 0.0, hi: 255.0, unit: "", step: 1.0, log: false };
                let steps = ui
                    .horizontal(|ui| {
                        ui.add_sized(vec2(48.0, 24.0), EguiLabel::new(channel));
                        slider(ui, owner, &format!("{name}{key}"), &shape, f64::from(rgb[i]))
                    })
                    .inner;
                for step in steps {
                    match step {
                        Step::Begin(_) | Step::End => {}
                        Step::Preview(v) | Step::Save(v) => {
                            rgb[i] = v.round().clamp(0.0, 255.0) as u8;
                            saved |= matches!(step, Step::Save(_));
                        }
                    }
                }
            }
            if let Some(typed) = hex_field(ui, owner, name, hex_label, rgb) {
                rgb = typed;
                saved = true;
            }
        });
    let editing = open;
    ui.data_mut(|data| {
        data.insert_temp(open_key, open);
        data.insert_temp(stamp_key, pass);
        if editing && !saved && rgb != value {
            data.insert_temp(draft_key, rgb);
        } else {
            data.remove::<[u8; 3]>(draft_key);
        }
    });
    (saved && ui.is_enabled() && rgb != value).then_some(rgb)
}

fn hex_field(ui: &mut Ui, owner: egui::Id, name: &str, hex_label: &str, rgb: [u8; 3]) -> Option<[u8; 3]> {
    use craft::ui::text::TextField;
    let key = owner.with("colour-hex");
    let field_id = key.with("field");
    let mut text: String = ui.data(|data| data.get_temp(key)).unwrap_or_else(|| format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]));
    let (rect, _) = ui.allocate_exact_size(vec2(96.0, 24.0), Sense::hover());
    if !live(ui) {
        return None;
    }
    let out = TextField::new(hex_label.to_owned(), Bind::bound(&mut text)).id(field_id).submits().show_at(ui, rect);
    registry::register_response(format!("field:{name}Hex"), out.response.rect, &out.response);
    let committed = out.events.committed().cloned();
    if (out.response.has_focus() || crate::text_field::has_focus_id(ui.ctx(), field_id)) && committed.is_none() {
        ui.data_mut(|data| data.insert_temp(key, text));
    } else {
        ui.data_mut(|data| data.remove::<String>(key));
    }
    committed.as_deref().and_then(parse_hex).filter(|typed| *typed != rgb)
}

fn elide_head(text: &str, max: f32, width: impl Fn(&str) -> f32) -> String {
    if width(text) <= max {
        return text.to_owned();
    }
    let mut rest = text;
    while let Some(i) = rest.find('/') {
        rest = rest.get(i + 1..).unwrap_or("");
        let candidate = format!("…/{rest}");
        if width(&candidate) <= max {
            return candidate;
        }
    }
    let n = rest.chars().count();
    for keep in (1..n).rev() {
        let candidate: String = rest.chars().take(keep).chain(std::iter::once('…')).collect();
        if width(&candidate) <= max {
            return candidate;
        }
    }
    "…".to_owned()
}

/// `path` shortened to fit `max` by dropping leading folders so its end stays.
pub fn elide_path(path: &str, max: f32, width: impl Fn(&str) -> f32) -> String {
    if width(path) <= max {
        return path.to_owned();
    }
    let end = path.trim_end_matches(['/', '\\']).len();
    let mut rest = path;
    while let Some(i) = rest.find(['/', '\\']).filter(|i| path.len() - rest.len() + i + 1 < end) {
        let separator = if rest.get(i..).is_some_and(|tail| tail.starts_with('\\')) { '\\' } else { '/' };
        rest = rest.get(i + 1..).unwrap_or("");
        let shorter = format!("…{separator}{rest}");
        if width(&shorter) <= max {
            return shorter;
        }
    }
    let name = rest.trim_end_matches(['/', '\\']);
    if name.is_empty() { "…".to_owned() } else { elide_head(name, max, width) }
}

pub fn path_label(ui: &mut Ui, id: &str, path: &str, font: FontId, color: Color32, after: f32) {
    let shown =
        elide_path(path, (ui.available_width() - after).max(0.0), |text| ui.painter().layout_no_wrap(text.to_owned(), font.clone(), color).size().x);
    let response = ui.add(EguiLabel::new(RichText::new(&shown).font(font).color(color)).truncate().show_tooltip_when_elided(false));
    if live(ui) {
        registry::register(ui, format!("text:{id}"), response.rect);
    }
    if shown != path {
        response.on_hover_text(path);
    }
}

pub fn label_width(ui: &Ui, text: &str, style: egui::TextStyle) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), style.resolve(ui.style()), Color32::WHITE).size().x + ui.spacing().item_spacing.x
}

pub fn button_width(ui: &Ui, text: &str) -> f32 {
    label_width(ui, text, egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.x
}

/// Shared text options: translated edit-menu labels, with workspace field edges when requested.
pub fn text_options<'a>(ui: &Ui, labels: &'a Labels, workspace: bool) -> crate::text_field::Options<'a> {
    let edges = workspace.then(|| {
        let t = Tokens::get(ui.ctx());
        crate::text_field::Edges { accent: t.accent, dim: t.text_dim, border: t.button_border, divider: t.divider }
    });
    crate::text_field::Options { menu: [labels.text("Cut"), labels.text("Copy"), labels.text("Paste"), labels.text("Select All")], edges }
}

/// A Settings text field that consumes Escape on cancel, so Settings stays open.
pub fn field(ui: &mut Ui, field: crate::text_field::TextField<'_>, options: crate::text_field::Options<'_>) -> crate::text_field::TextFieldResponse {
    let shown = field.show(ui, options);
    if shown.cancelled() {
        registry::take_escape(ui.ctx());
    }
    shown
}

pub fn opts<'a>(ui: &Ui, labels: &'a Labels, chrome: PageChrome) -> crate::text_field::Options<'a> {
    text_options(ui, labels, chrome.workspace)
}

#[cfg(test)]
pub(crate) fn split_path_base(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::{elide_path, parse_hex, split_path_base};

    fn fit(path: &str, max: usize) -> String {
        elide_path(path, max as f32, |text| text.chars().count() as f32)
    }

    #[test]
    fn paths_keep_their_end_when_shortened() {
        assert_eq!(fit("/Users/me/Pictures", 18), "/Users/me/Pictures");
        assert_eq!(fit("/Users/me/Pictures/Library", 20), "…/Pictures/Library");
        assert_eq!(fit(r"C:\Users\me\Pictures\Library", 20), r"…\Pictures\Library");
        assert_eq!(fit("/Users/me/a-very-long-folder-name", 8), "a-very-…");
        assert_eq!(split_path_base(r"C:\Users\me\Library"), "Library");
    }

    #[test]
    fn hex_colours_read_with_or_without_the_hash_and_in_short_form() {
        assert_eq!(parse_hex("#203040"), Some([0x20, 0x30, 0x40]));
        assert_eq!(parse_hex("ff8000"), Some([0xff, 0x80, 0x00]));
        assert_eq!(parse_hex(" #f80 "), Some([0xff, 0x88, 0x00]));
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(parse_hex("#gg0000"), None);
        assert_eq!(parse_hex(""), None);
    }
}
