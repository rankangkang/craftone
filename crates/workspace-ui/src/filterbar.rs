//! Library filter bar above the grid: rating (≥ / = / ≤), flags, colour labels, kind,
//! edited state and camera / lens / keyword pickers. Every control returns a typed intent;
//! the host maps it to `library.filter` or a dialog command.

use craft::ui::buttons::{Button, ToggleButton};
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::controls::disclosure::DisclosureGlyph;
use craft::ui::display::{Shade, Text as CraftText};
use craft::ui::menu::{Menu, MenuItem, MenuItemOutput};
use craft::ui::primitives::IconSpec;
use craft::ui::style::TypeRole;
use egui::{Align2, Color32, Rect, Response, Sense, Stroke, StrokeKind, Ui, vec2};
use lightcraft_workspace_api::filterbar::{
    self, ColorLabel, FilterPatch, Flag, Intent, KindChoice, NamedField, Page, RatingOp, Snapshot, abbreviate,
};

use crate::{
    form::measuring,
    hit_area::{HitArea, HitAreaOutput, InlineMove},
    icons::{Icon, paint},
    material::{self, Join},
    registry,
    text::{FormatArg, Text},
    theme::{Tokens, label_color, palette},
};

pub const HEIGHT: f32 = filterbar::HEIGHT;
const STARS: u8 = 5;

/// What a filter toggle shows: one of the app's icons (in its own ink when `tint` is not
/// transparent, else the framework button's), or a colour-label swatch.
#[derive(Clone, Copy, craft::ui::contract::MemoProps)]
enum FilterGlyph {
    Icon { icon: Icon, tint: Color32 },
    Swatch(Color32),
}

impl craft::ui::primitives::Glyph for FilterGlyph {
    fn paint(&self, painter: &egui::Painter, _: &craft::ui::style::UiTokens, rect: Rect, color: Color32, _: bool) {
        match self {
            Self::Icon { icon, tint } => {
                let ink = if *tint == Color32::TRANSPARENT { color } else { *tint };
                paint(painter, Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), *icon, ink);
            }
            Self::Swatch(swatch) => {
                painter.circle_filled(rect.center(), 5.5, *swatch);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum BankGlyph {
    Icon(Icon),
    Swatch { color: Color32, tile: bool },
}

fn join_for(id: &str) -> Join {
    match id {
        "pick" | "label-red" => Join::at(0, 3),
        "reject" | "label-purple" => Join::at(2, 3),
        _ => Join::at(1, 3),
    }
}

fn caption(ui: &mut Ui, text: &str, t: &Tokens, workspace: bool) {
    if workspace {
        ui.label(egui::RichText::new(text).font(t.semibold(11.5)).color(t.text_label));
        ui.add_space(8.0);
    } else {
        CraftText::new(text.to_owned()).role(TypeRole::Caption).shade(Shade::Muted).show(ui);
    }
}

/// A square toggle with an icon or a colour swatch: the framework's icon-only toggle button,
/// published as `filter:<id>`. True when this pass switched it.
fn toggle(ui: &mut Ui, id: &str, on: bool, tip: &str, glyph: FilterGlyph) -> bool {
    let out = ToggleButton::new(tip.to_owned(), Bind::given(on))
        .id(egui::Id::unique(("filter-toggle", id)))
        .icon(IconSpec::glyph(&glyph))
        .icon_only()
        .tooltip(tip.to_owned())
        .show(ui);
    if measuring(ui) {
        return false;
    }
    registry::register_response(format!("filter:{id}"), out.response.rect, &out.response);
    ui.is_enabled() && out.events.committed().is_some()
}

/// The workspace bank-key toggle: a custom face over the framework's keyboard and pointer leaf.
fn bank_toggle(ui: &mut Ui, id: &str, on: bool, tip: &str, glyph: BankGlyph, t: &Tokens) -> bool {
    let flag = matches!(id, "pick" | "reject" | "none");
    let size = vec2(if flag { 32.0 } else { 23.0 }, 23.0);
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    let out = HitArea::new(tip.to_owned(), ui.scope_id().with(("filter-bank", id))).widget(format!("filter:{id}")).selected(on).show_at(ui, r);
    let real = !measuring(ui);
    let pal = palette(ui, t);
    let center = if real {
        material::bank_key(ui, &pal, &out.response, join_for(id), on)
    } else {
        ui.painter().add(material::key_face(r, t.button, t.divider, false));
        r.center()
    };
    if flag {
        material::lamp(ui, &pal, center - vec2(8.0, 0.0), on);
    }
    let tile = Rect::from_center_size(center + vec2(if flag { 4.0 } else { 0.0 }, 0.0), vec2(14.0, 14.0));
    match glyph {
        BankGlyph::Icon(icon) => paint(ui.painter(), tile, icon, t.text_label),
        BankGlyph::Swatch { color, tile: draw_tile } => {
            if draw_tile {
                let swatch = tile.shrink(1.5);
                ui.painter().rect_filled(swatch, 1.0, color);
                ui.painter().rect_stroke(swatch, 1.0, Stroke::new(0.7, t.text.gamma_multiply(0.38)), StrokeKind::Inside);
            } else {
                ui.painter().circle_filled(tile.center(), 5.5, color);
            }
        }
    }
    if !flag && on {
        paint(ui.painter(), tile, Icon::Check, t.text);
    }
    if real {
        material::key_edges(ui, &pal, &out.response, false);
        out.face_under_ring();
    }
    let clicked = real && out.clicked();
    let out = out.on_hover_text(tip.to_owned());
    clicked && out.response.enabled()
}

/// A dropdown face: the framework push button showing `text` and the menu chevron, lit while its
/// filter `active`, published as `dropdown:<id>`.
fn dropdown_face(ui: &mut Ui, id: &str, text: &str, active: bool) -> Response {
    let shown = Button::new(text.to_owned())
        .id(egui::Id::unique(("filter-dropdown", id)))
        .size(craft::theme::ControlSize::Sm)
        .variant(craft::theme::Variant::GHOST)
        .selected(active)
        .trailing_icon(DisclosureGlyph::dropdown())
        .show(ui);
    if !measuring(ui) {
        registry::register_response(format!("dropdown:{id}"), shown.response.rect, &shown.response);
    }
    shown.response
}

/// Before a dropdown's menu is shown: remember that a press on its opener (rather than a key) opens it.
fn note_opening(ui: &Ui, opener: &Response) {
    if ui.input(|i| i.pointer.any_pressed()) && opener.contains_pointer() {
        ui.data_mut(|d| d.insert_temp(opener.id.with("lc-menu-by-pointer"), true));
    }
}

/// When a dropdown's menu closes: one the pointer opened gives the keyboard back to the grid.
fn menu_closed(ui: &Ui, opener: &Response, closed: bool) {
    let by_pointer = opener.id.with("lc-menu-by-pointer");
    let release = opener.id.with("lc-menu-release");
    let pass = ui.ctx().cumulative_pass_nr();
    if closed {
        if ui.data(|d| d.get_temp::<bool>(by_pointer)).unwrap_or(false) {
            ui.data_mut(|d| d.insert_temp(release, pass));
        }
        ui.data_mut(|d| d.remove::<bool>(by_pointer));
    }
    let Some(since) = ui.data(|d| d.get_temp::<u64>(release)) else { return };
    if let Some(rec) = craft::ui::runtime::focus::focused_rec(ui.ctx()).filter(|rec| rec.stop.id == opener.id) {
        ui.memory_mut(|m| m.surrender_focus(rec.stop.root));
        ui.data_mut(|d| d.remove::<u64>(release));
    } else if pass.saturating_sub(since) > 60 {
        ui.data_mut(|d| d.remove::<u64>(release));
    }
}

struct Choice {
    label: String,
    patch: FilterPatch,
    selected: bool,
    literal: bool,
    widget: Option<String>,
}

fn value_row(ui: &mut Ui, salt: impl egui::AsIdSalt, caption: &str, checked: bool) -> MenuItemOutput {
    let row = MenuItem::new(caption.replace('&', "&&")).id_salt(salt).entry_checked(checked);
    let row = if checked { row.default_stop() } else { row };
    row.show(ui)
}

fn face(ui: &mut Ui, id: &str, shown: &str, active: bool, workspace: bool, text: &dyn Text) -> (Response, Option<HitAreaOutput>) {
    if workspace && id == "filter-ratingOp" {
        let t = Tokens::get(ui.ctx());
        let (r, _) = ui.allocate_exact_size(vec2(30.0, 23.0), Sense::hover());
        let label = format!("{} {shown}", text.label("Rating"));
        let out = HitArea::new(label, ui.scope_id().with(("filter-bank", id)))
            .widget(format!("dropdown:{id}"))
            .role(craft::ui::contract::Role::COMBO_BOX)
            .show_at(ui, r);
        let real = !measuring(ui);
        let pal = palette(ui, &t);
        let at = if real {
            material::bank_key(ui, &pal, &out.response, Join::at(0, 2), false)
        } else {
            ui.painter().add(material::key_face(r, t.button, t.divider, false));
            r.center()
        };
        ui.painter().text(at, Align2::CENTER_CENTER, shown, t.semibold(12.0), t.text);
        if real {
            material::key_edges(ui, &pal, &out.response, false);
            out.face_under_ring();
        }
        return (out.response.clone(), Some(out));
    }
    if workspace {
        let t = Tokens::get(ui.ctx());
        let out = crate::value_menu::dropdown(ui, id, shown, t.font(12.5), if active { t.text } else { t.text_label });
        (out.response.clone(), None)
    } else {
        (dropdown_face(ui, id, shown, active), None)
    }
}

fn picker(ui: &mut Ui, snapshot: &Snapshot, id: &str, shown: &str, active: bool, choices: Vec<Choice>, text: &dyn Text) -> Option<Intent> {
    let workspace = snapshot.presentation.workspace();
    let (response, _) = face(ui, &format!("filter-{id}"), shown, active, workspace, text);
    if active && workspace {
        let t = Tokens::get(ui.ctx());
        ui.painter().rect_stroke(response.rect.expand(2.0), 4.0, Stroke::new(1.0, t.accent.gamma_multiply(0.7)), StrokeKind::Outside);
    }
    if measuring(ui) {
        return None;
    }
    let mut chosen = None;
    note_opening(ui, &response);
    let title = shown.to_owned();
    let menu = Menu::new(title).id_salt(("filter-menu", id)).values().opened_by(&response, Trigger::Click).show(ui, |ui, _| {
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for choice in &choices {
                let caption = if choice.literal { choice.label.clone() } else { text.label(&choice.label).to_owned() };
                let out = value_row(ui, (id, choice.label.as_str()), &caption, choice.selected);
                if !measuring(ui) {
                    if let Some(widget) = &choice.widget {
                        registry::register_response(widget.clone(), out.response.rect, &out.response);
                    }
                    if out.ran {
                        chosen = Some(Intent::Filter(choice.patch.clone()));
                    }
                }
            }
        });
    });
    menu_closed(ui, &response, menu.output.closed.is_some());
    chosen
}

fn rating_op_picker(ui: &mut Ui, snapshot: &Snapshot, text: &dyn Text) -> Option<Intent> {
    let current = snapshot.rating_op.symbol();
    let choices = RatingOp::ALL
        .into_iter()
        .map(|op| Choice {
            label: format!(
                "{}  {}",
                op.symbol(),
                match op {
                    RatingOp::AtLeast => "at least",
                    RatingOp::Exactly => "exactly",
                    RatingOp::AtMost => "at most",
                }
            ),
            patch: FilterPatch::rating_op(op),
            selected: snapshot.rating_op == op,
            literal: false,
            widget: None,
        })
        .collect();
    picker(ui, snapshot, "ratingOp", current, false, choices, text)
}

fn kind_picker(ui: &mut Ui, snapshot: &Snapshot, text: &dyn Text) -> Option<Intent> {
    let current = snapshot.kind_choice();
    let active = snapshot.kind.is_some() || snapshot.merged.is_some();
    let workspace = snapshot.presentation.workspace();
    let shown = text.label(snapshot.kind_label_key());
    let (response, _) = face(ui, "filter-kind", shown, active, workspace, text);
    if active && workspace {
        let t = Tokens::get(ui.ctx());
        ui.painter().rect_stroke(response.rect.expand(2.0), 4.0, Stroke::new(1.0, t.accent.gamma_multiply(0.7)), StrokeKind::Outside);
    }
    if measuring(ui) {
        return None;
    }
    let mut chosen = None;
    note_opening(ui, &response);
    let menu =
        Menu::new(text.label("Type").to_owned()).id_salt("filter-kind-menu").values().opened_by(&response, Trigger::Click).show(ui, |ui, _| {
            for choice in KindChoice::ALL {
                let out = value_row(ui, choice.id(), text.label(choice.label_key()), choice == current);
                if !measuring(ui) {
                    registry::register_response(format!("filter:kind-{}", choice.id()), out.response.rect, &out.response);
                    if out.ran {
                        chosen = Some(Intent::Filter(choice.patch()));
                    }
                }
            }
        });
    menu_closed(ui, &response, menu.output.closed.is_some());
    chosen
}

fn named_picker(ui: &mut Ui, snapshot: &Snapshot, field: NamedField, text: &dyn Text) -> Option<Intent> {
    let current = snapshot.named_current(field).map(str::to_owned);
    let shown = current.clone().unwrap_or_else(|| text.label(field.label_key()).to_owned());
    let shown = abbreviate(&shown, 22);
    let active = current.is_some();
    let mut choices = vec![Choice {
        label: field.any_key().to_owned(),
        patch: FilterPatch::named(field, None),
        selected: current.is_none(),
        literal: false,
        widget: None,
    }];
    choices.extend(snapshot.named_options(field).iter().map(|value| Choice {
        label: value.clone(),
        patch: FilterPatch::named(field, Some(value)),
        selected: current.as_deref() == Some(value.as_str()),
        literal: true,
        widget: None,
    }));
    picker(ui, snapshot, field.key(), &shown, active, choices, text)
}

/// Framework buttons own both pointer and keyboard activation; sizing must not publish targets or run actions.
pub fn filter_action(ui: &mut Ui, widget: &str, label: &str, enabled: bool, text: &dyn Text) -> bool {
    let enabled = enabled && ui.is_enabled();
    let shown = Button::new(text.label(label).to_owned())
        .id(egui::Id::unique(widget))
        .size(craft::theme::ControlSize::Sm)
        .variant(craft::theme::Variant::GHOST)
        .enabled(enabled)
        .show(ui);
    if measuring(ui) {
        return false;
    }
    registry::register_response(widget, shown.response.rect, &shown.response);
    enabled && shown.clicked()
}

fn presets_menu(ui: &mut Ui, snapshot: &Snapshot, text: &dyn Text) -> Option<Intent> {
    let face = dropdown_face(ui, "filterPresets", text.label("Presets"), false);
    if !measuring(ui) {
        registry::register(ui, "button:filterPresets", face.rect);
    }
    if measuring(ui) {
        return None;
    }
    let mut action = None;
    note_opening(ui, &face);
    let menu = Menu::new(text.label("Presets").to_owned()).id_salt("filter-presets-menu").opened_by(&face, Trigger::Click).show(ui, |ui, _| {
        for name in &snapshot.presets {
            let row = MenuItem::new(name.replace('&', "&&")).id_salt(("filter-preset", name.as_str())).show(ui);
            if !measuring(ui) && row.ran {
                action = Some(Intent::ApplyPreset(name.clone()));
            }
            Menu::context(text.label("Filter preset").to_owned(), &row.response).id_salt(("filter-preset-context", name.as_str())).show(
                ui,
                |ui, _| {
                    let delete = MenuItem::new(text.label("Delete Preset").to_owned()).id_salt("delete").show(ui);
                    if !measuring(ui) && delete.ran {
                        action = Some(Intent::DeletePreset(name.clone()));
                    }
                },
            );
        }
        if snapshot.presets.is_empty() {
            MenuItem::heading(text.label("No filter presets yet").to_owned()).show(ui);
        }
        craft::ui::display::Divider::horizontal().show(ui);
        let save = MenuItem::new(text.label("Save Current Filter as Preset…").to_owned()).id_salt("save").enabled(snapshot.filtering).show(ui);
        if !measuring(ui) && snapshot.filtering && save.ran {
            action = Some(Intent::SavePreset);
        }
    });
    menu_closed(ui, &face, menu.output.closed.is_some());
    action
}

fn star_lit(index: u8, rating: u8, hover: Option<u8>) -> bool {
    index < hover.unwrap_or(rating)
}

fn clicked_rating(current: u8, n: u8) -> u8 {
    if current == n { 0 } else { n }
}

fn nudged_rating(current: u8, left: bool, right: bool) -> Option<u8> {
    match (left, right) {
        (true, false) if current > 0 => Some(current - 1),
        (false, true) if current < STARS => Some(current + 1),
        _ => None,
    }
}

/// The filter bar's five stars; classic uses the framework Rating, workspace draws bank keys.
fn rating_row(ui: &mut Ui, rating: u8, workspace: bool, t: &Tokens, text: &dyn Text) -> Option<u8> {
    let rating = rating.min(STARS);
    if workspace {
        return bank_rating_row(ui, rating, t);
    }
    use craft::ui::choice::Rating as Stars;
    let real = !measuring(ui);
    let mut stars = Stars::new(Bind::given(rating), STARS)
        .id_salt(("lc-rating", "filter"))
        .label(text.label("Rating").to_owned())
        .size(craft::theme::ControlSize::Sm);
    let ctx = ui.ctx().clone();
    let size = craft::ui::runtime::measure::run(&ctx, || stars.measure_in(ui, craft::behavior::Proposal::Ideal));
    let (_, room) = ui.allocate_space(size);
    let shown = stars.show_at(ui, room);
    if !real {
        return None;
    }
    let row = shown.response.rect;
    let cell = row.width() / f32::from(STARS);
    let rtl = ui.layout().prefer_right_to_left();
    for n in 1..=STARS {
        let at = f32::from(if rtl { STARS - n } else { n - 1 });
        let star = Rect::from_min_size(egui::pos2(row.left() + cell * at, row.top()), vec2(cell, row.height()));
        registry::register_response(format!("filter:star{n}"), star, &shown.response);
    }
    shown.events.committed().copied().filter(|_| ui.is_enabled())
}

fn bank_rating_row(ui: &mut Ui, rating: u8, t: &Tokens) -> Option<u8> {
    let cell = 23.0;
    let pal = palette(ui, t);
    let real = !measuring(ui);
    let mut cells = Vec::with_capacity(STARS as usize);
    for _ in 0..STARS {
        let (r, _) = ui.allocate_exact_size(vec2(cell, cell), Sense::hover());
        cells.push(r);
    }
    let hover_n = if real { ui.ctx().pointer_hover_pos().and_then(|p| cells.iter().position(|r| r.contains(p))).map(|i| i as u8 + 1) } else { None };
    let stop = rating.max(1) - 1;
    let mut pressed = None;
    let mut focused_at = None;
    for (i, r) in (0..STARS).zip(cells) {
        let n = i + 1;
        let label = format!("{} ★", n);
        let focusable = i == stop || ui.memory(|m| m.has_focus(ui.scope_id().with(("rating-star", "filter", i))));
        let out = HitArea::new(label, ui.scope_id().with(("rating-star", "filter", i)))
            .widget(format!("filter:star{n}"))
            .selected(i < rating)
            .focusable(focusable)
            .inline_arrows()
            .show_at(ui, r);
        if real {
            let at = material::bank_key(ui, &pal, &out.response, Join::at(usize::from(n), usize::from(STARS) + 1), i < rating);
            let filled = star_lit(i, rating, hover_n);
            let sized = Rect::from_center_size(at, vec2(14.0, 14.0));
            paint(ui.painter(), sized, if filled { Icon::StarFilled } else { Icon::Star }, if filled { t.star } else { t.icon });
            if out.response.has_focus() {
                focused_at = Some(i);
            }
            if out.clicked() {
                pressed = Some(clicked_rating(rating, n));
            }
            if let Some(movement) = out.inline_move {
                pressed = nudged_rating(rating, movement == InlineMove::Back, movement == InlineMove::Forward);
            }
            out.face_under_ring();
        } else {
            ui.painter().add(material::key_face(r, t.button, t.divider, false));
            let filled = star_lit(i, rating, None);
            paint(
                ui.painter(),
                Rect::from_center_size(r.center(), vec2(14.0, 14.0)),
                if filled { Icon::StarFilled } else { Icon::Star },
                if filled { t.star } else { t.icon },
            );
        }
    }
    if !real {
        return None;
    }
    if let Some(at) = focused_at
        && pressed.is_none()
        && at != stop
    {
        let target = ui.scope_id().with(("rating-star", "filter", stop));
        ui.memory_mut(|m| m.request_focus(target));
    }
    if let Some(next) = pressed {
        let target = ui.scope_id().with(("rating-star", "filter", next.max(1) - 1));
        ui.memory_mut(|m| m.request_focus(target));
    }
    pressed.filter(|_| ui.is_enabled())
}

fn flag_controls(ui: &mut Ui, snapshot: &Snapshot, t: &Tokens, workspace: bool, text: &dyn Text) -> Option<Intent> {
    caption(ui, text.label("Flag"), t, workspace);
    let order = if workspace { Flag::BANK } else { Flag::BAR };
    let mut intent = None;
    for flag in order {
        let on = snapshot.flags.contains(&flag);
        let icon = match flag {
            Flag::Pick if on => Icon::FlagPickFilled,
            Flag::Pick => Icon::FlagPick,
            Flag::Reject => Icon::FlagReject,
            Flag::None => Icon::Circle,
        };
        let tip = text.label(flag.label_key());
        let switched = if workspace {
            bank_toggle(ui, flag.id(), on, tip, BankGlyph::Icon(icon), t)
        } else {
            let tint = match flag {
                Flag::Pick if on => t.pick,
                Flag::Reject if on => t.reject,
                _ => Color32::TRANSPARENT,
            };
            toggle(ui, flag.id(), on, tip, FilterGlyph::Icon { icon, tint })
        };
        if switched {
            intent = Some(Intent::Filter(snapshot.toggle_flag(flag)));
        }
    }
    ui.add_space(14.0);
    intent
}

fn rating_controls(ui: &mut Ui, snapshot: &Snapshot, t: &Tokens, workspace: bool, text: &dyn Text) -> Option<Intent> {
    caption(ui, text.label("Rating"), t, workspace);
    let mut intent = rating_op_picker(ui, snapshot, text);
    if let Some(rating) = rating_row(ui, snapshot.rating, workspace, t, text) {
        intent = Some(Intent::Filter(FilterPatch::rating(rating)));
    }
    ui.add_space(14.0);
    intent
}

fn label_controls(ui: &mut Ui, snapshot: &Snapshot, t: &Tokens, workspace: bool, text: &dyn Text) -> Option<Intent> {
    caption(ui, text.label("Label"), t, workspace);
    let mut intent = None;
    for (index, label) in ColorLabel::ALL.into_iter().enumerate() {
        let on = snapshot.labels.contains(&label);
        let label_name = snapshot.label_names.get(index).cloned().unwrap_or_else(|| text.label(label.label_key()).to_owned());
        let tip = text.format("{} label (click more labels to show any of them)", &[("", FormatArg::Text(&label_name))]);
        let color = label_color(label);
        let id = format!("label-{}", label.id());
        let switched = if workspace {
            bank_toggle(ui, &id, on, &tip, BankGlyph::Swatch { color, tile: snapshot.presentation.page().is_some() }, t)
        } else {
            toggle(ui, &id, on, &tip, FilterGlyph::Swatch(color))
        };
        if switched {
            intent = Some(Intent::Filter(snapshot.toggle_label(label)));
        }
    }
    if !workspace {
        let tip = text.label("No label (click labels too to show any of them)");
        if toggle(ui, "label-none", snapshot.unlabeled, tip, FilterGlyph::Icon { icon: Icon::Circle, tint: Color32::TRANSPARENT }) {
            intent = Some(Intent::Filter(snapshot.toggle_unlabeled()));
        }
    }
    ui.add_space(14.0);
    intent
}

fn kind_controls(ui: &mut Ui, snapshot: &Snapshot, workspace: bool, text: &dyn Text) -> Option<Intent> {
    let mut intent = kind_picker(ui, snapshot, text);
    let edited = snapshot.edited_label_key();
    let edited_choices = [(None, "Edited or not"), (Some(true), "Edited"), (Some(false), "Unedited")]
        .into_iter()
        .map(|(value, label)| Choice {
            label: label.to_owned(),
            patch: snapshot.set_edited(value),
            selected: snapshot.edited == value,
            literal: false,
            widget: None,
        })
        .collect();
    if let Some(next) = picker(ui, snapshot, "edited", text.label(edited), snapshot.edited.is_some(), edited_choices, text) {
        intent = Some(next);
    }
    if !workspace {
        let copy = snapshot.virtual_copy_label_key();
        let copy_choices = [(None, "Originals and copies"), (Some(false), "Originals"), (Some(true), "Virtual copies")]
            .into_iter()
            .map(|(value, label)| Choice {
                label: label.to_owned(),
                patch: snapshot.set_virtual_copy(value),
                selected: snapshot.virtual_copy == value,
                literal: false,
                widget: None,
            })
            .collect();
        if let Some(next) = picker(ui, snapshot, "virtualCopy", text.label(copy), snapshot.virtual_copy.is_some(), copy_choices, text) {
            intent = Some(next);
        }
    }
    intent
}

fn named_and_action_controls(ui: &mut Ui, snapshot: &Snapshot, workspace: bool, text: &dyn Text) -> Option<Intent> {
    if workspace {
        ui.spacing_mut().item_spacing.x = 5.0;
    }
    let mut intent = None;
    for field in NamedField::ALL {
        if let Some(next) = named_picker(ui, snapshot, field, text) {
            intent = Some(next);
        }
    }
    ui.add_space(14.0);
    if filter_action(ui, "button:filterSave", "Save as Smart Album…", snapshot.filtering, text) {
        intent = Some(Intent::SaveSmartAlbum);
    }
    if filter_action(ui, "button:filterClear", "Clear", snapshot.filtering, text) {
        intent = Some(Intent::Clear);
    }
    if let Some(next) = presets_menu(ui, snapshot, text) {
        intent = Some(next);
    }
    intent
}

/// Draw the filter bar and return the intent activated in a live pass.
pub fn show(ui: &mut Ui, snapshot: &Snapshot, text: &dyn Text) -> Option<Intent> {
    let t = Tokens::get(ui.ctx());
    let presentation = snapshot.presentation;
    let workspace = presentation.workspace();
    let layout = snapshot.bar_layout(ui.available_width());
    let two_rows = layout.two_rows;
    let width = ui.available_width();
    let height = if two_rows { 2.0 * HEIGHT - 8.0 } else { HEIGHT };
    let (bar, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    ui.painter().rect_filled(bar, 0.0, t.chrome);
    ui.painter().line_segment([bar.left_bottom(), bar.right_bottom()], Stroke::new(1.0, t.divider));
    if !measuring(ui) {
        registry::register(ui, "filterbar", bar);
    }
    let spacing = if presentation.page().is_some() { 0.0 } else { 4.0 };
    let row = |ui: &mut Ui, i: f32| {
        let r = Rect::from_min_size(bar.min + vec2(16.0, 4.0 + i * (HEIGHT - 8.0)), vec2(bar.width() - 32.0, HEIGHT - 8.0));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
        c.spacing_mut().item_spacing.x = spacing;
        c
    };
    let mut row1 = row(ui, 0.0);
    let mut row2 = row(ui, 1.0);
    let mut intent = None;
    let is_metadata = presentation.page() == Some(Page::Metadata);
    let is_properties = presentation.page() == Some(Page::Properties);

    if !is_metadata {
        let row = &mut row1;
        intent = flag_controls(row, snapshot, &t, workspace, text).or(intent);
        intent = rating_controls(row, snapshot, &t, workspace, text).or(intent);
        intent = label_controls(row, snapshot, &t, workspace, text).or(intent);
        let target: &mut Ui = if layout.narrow { &mut row2 } else { row };
        if workspace && layout.narrow {
            target.spacing_mut().item_spacing.x = 6.0;
        }
        intent = kind_controls(target, snapshot, workspace, text).or(intent);
    }
    if is_properties {
        return intent;
    }

    let ui: &mut Ui = if two_rows { &mut row2 } else { &mut row1 };
    named_and_action_controls(ui, snapshot, workspace, text).or(intent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn star_cells_follow_the_rating_rules() {
        assert_eq!(clicked_rating(3, 3), 0);
        assert_eq!(clicked_rating(3, 4), 4);
        assert_eq!(nudged_rating(0, true, false), None);
        assert_eq!(nudged_rating(3, false, true), Some(4));
        assert!(star_lit(1, 2, None));
        assert!(!star_lit(2, 2, Some(2)));
    }
}
