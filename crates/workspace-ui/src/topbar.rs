//! Standalone top bar controls: navigation, search, filters, action icons and appearance menu.

use craft::ui::buttons::IconButton;
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _};
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::primitives::{Glyph, IconSpec};
use egui::{Align2, Color32, Painter, Rect, Response, Ui, pos2, vec2};
use lightcraft_workspace_api::topbar::{Action, AppearanceMode, FilterModel, Layout, RightIcon, SearchModel, Snapshot, right_icon_visible};

use crate::{
    form::measuring,
    geometry::to_egui,
    icon_button,
    icons::{Icon, paint},
    panel, registry,
    text::Text,
    text_field,
    theme::{ThemeKind, Tokens},
};

pub use lightcraft_workspace_api::topbar::TITLEBAR_REGION;

const ICON_SIDE: f32 = 28.0;
const APPEARANCE_SIDE: u8 = 18;
const RIGHT_STEP: f32 = 40.0;

/// The appearance button's icon and the mode's name for its tooltip.
pub fn appearance_icon(mode: AppearanceMode) -> (Icon, &'static str) {
    let icon = match mode.icon() {
        lightcraft_workspace_api::topbar::AppearanceIcon::Monitor => Icon::Monitor,
        lightcraft_workspace_api::topbar::AppearanceIcon::Sun => Icon::Sun,
        lightcraft_workspace_api::topbar::AppearanceIcon::Moon => Icon::Moon,
    };
    (icon, mode.label_key())
}

struct BarIconSpec<'a> {
    key: (&'a str, &'a str),
    automation: &'a str,
    icon: Icon,
    side: u8,
    rest: Color32,
    hover: Color32,
    tip: &'a str,
}

fn bar_icon(ui: &mut Ui, rect: Rect, spec: BarIconSpec<'_>) -> (Option<Response>, bool) {
    let id = egui::Id::unique(spec.key);
    let (label, hint) = icon_button::split_key_hint(spec.tip);
    let hovered = ui.ctx().read_response(id).is_some_and(|r| r.hovered());
    let glyph = BarGlyph { icon: spec.icon, ink: if hovered { spec.hover } else { spec.rest }, side: spec.side };
    let mut button = IconButton::new(IconSpec::glyph(&glyph)).id(id).label(label.to_owned());
    if !spec.tip.is_empty() {
        button = button.tooltip(spec.tip.to_owned());
    }
    if let Some(hint) = hint {
        button = button.description(hint.to_owned());
    }
    let shown = button.show_at(ui, rect);
    if measuring(ui) {
        return (None, false);
    }
    registry::register_response(spec.automation, rect, &shown.response);
    (Some(shown.response), true)
}

#[derive(craft::ui::contract::MemoProps)]
struct BarGlyph {
    icon: Icon,
    ink: Color32,
    side: u8,
}

impl Glyph for BarGlyph {
    fn paint(&self, painter: &Painter, _: &craft::ui::style::UiTokens, rect: Rect, _: Color32, _: bool) {
        paint(painter, Rect::from_center_size(rect.center(), vec2(f32::from(self.side), f32::from(self.side))), self.icon, self.ink);
    }
}

/// Draw the in-bar controls and return the typed actions produced in this pass.
pub fn announce(ui: &Ui, text: &dyn Text) {
    panel::announce_region(ui, egui::accesskit::Role::Toolbar, text.label("Top bar"));
}

/// Draw the in-bar controls and return the typed actions produced in this pass.
pub fn show(ui: &mut Ui, model: &Snapshot, layout: &Layout, text: &dyn Text, in_window_menu: &mut dyn FnMut(&mut Ui, f32)) -> Vec<Action> {
    let t = Tokens::get(ui.ctx());
    let full = ui.max_rect();
    let search = to_egui(layout.search);
    let mut actions = Vec::new();
    nav_buttons(ui, model, search.left(), text, in_window_menu, &mut actions);
    if let Some(changed) = search_field(ui, &model.search, search, text) {
        actions.push(Action::Search { library: model.search.library, text: changed });
    }
    if filter_button(ui, &model.filters, search, text) {
        actions.push(Action::ToggleFilterBar);
    }
    let x = right_icons(ui, &t, full, model, text, &mut actions);
    actions.extend(appearance_button(ui, model, full, x, text));
    actions
}

fn nav_buttons(
    ui: &mut Ui,
    model: &Snapshot,
    search_left: f32,
    text: &dyn Text,
    in_window_menu: &mut dyn FnMut(&mut Ui, f32),
    actions: &mut Vec<Action>,
) {
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let sidebar =
            icon_button::show(ui, "sidebar", Icon::Sidebar, vec2(30.0, 30.0), model.left_panel, true, text.label("Show/hide My Photos panel"));
        if sidebar.clicked() {
            actions.push(Action::ToggleLeftPanel);
        }
        ui.add_space(8.0);
        if icon_button::show(ui, "back", Icon::Back, vec2(30.0, 30.0), false, true, text.label("Back")).clicked() {
            actions.push(Action::Back);
        }
        icon_button::show(ui, "forward", Icon::Forward, vec2(30.0, 30.0), false, false, text.label("Forward"));
        if !model.layout.native_menu && !measuring(ui) {
            ui.add_space(10.0);
            let room = search_left - ui.cursor().left() - 16.0;
            in_window_menu(ui, room);
        }
    });
}

/// The centred search field with its placeholder and focus ring. Returns the changed text once.
pub fn search_field(ui: &mut Ui, model: &SearchModel, rect: Rect, text: &dyn Text) -> Option<String> {
    let real = !measuring(ui);
    let before = model.text.clone();
    let mut value = before.clone();
    let menu = ["Cut", "Copy", "Paste", "Select All"].map(|key| text.label(key));
    text_field::search(ui, &mut value, rect, text.label("Search Photos"), real && model.focus, model.carrying, menu);
    (real && value != before).then_some(value)
}

/// The filter icon beside the search field, with the active-filter badge. True when activated.
pub fn filter_button(ui: &mut Ui, model: &FilterModel, search: Rect, text: &dyn Text) -> bool {
    let t = Tokens::get(ui.ctx());
    let rect = Rect::from_center_size(pos2(search.right() + 22.0, search.center().y), vec2(ICON_SIDE, ICON_SIDE));
    let filtering = model.filtering();
    let tip = if model.count > 0 {
        text.format(
            lightcraft_workspace_api::topbar::FILTER_TIP_KEY,
            &[("", crate::text::FormatArg::Text(if model.count == 1 { "" } else { "s" })), ("active", crate::text::FormatArg::Count(model.count))],
        )
    } else {
        text.label("Filter bar").to_owned()
    };
    let accent = if filtering { Some(t.accent) } else { None };
    let spec = BarIconSpec {
        key: ("top", "filter"),
        automation: "icon:filter",
        icon: Icon::Filter,
        side: 16,
        rest: accent.unwrap_or(t.icon),
        hover: accent.unwrap_or(t.text),
        tip: &tip,
    };
    let (response, live) = bar_icon(ui, rect, spec);
    if live && model.count > 0 {
        let c = rect.right_top() + vec2(-3.0, 8.0);
        ui.painter().circle_filled(c, 7.0, t.accent);
        ui.painter().text(c, Align2::CENTER_CENTER, model.count.to_string(), t.semibold(9.5), t.canvas);
    }
    response.is_some_and(|r| craft::ui::contract::clicked(&r))
}

fn right_icon(icon: RightIcon) -> Icon {
    match icon {
        RightIcon::Discord => Icon::Chat,
        RightIcon::Cloud => Icon::Cloud,
        RightIcon::Help => Icon::Help,
        RightIcon::Share => Icon::Share,
        RightIcon::Import => Icon::Plus,
        RightIcon::Bell => Icon::Bell,
    }
}

fn right_tip(icon: RightIcon, model: &Snapshot, text: &dyn Text) -> Option<String> {
    Some(match icon {
        RightIcon::Discord => text.label("View Craftone issues").to_owned(),
        RightIcon::Cloud => {
            let unsaved = model.unsaved.as_ref()?;
            let plural = if unsaved.count == 1 { "" } else { "s" };
            let it = if unsaved.count == 1 { "it" } else { "them" };
            text.format(
                lightcraft_workspace_api::topbar::UNSAVED_TIP_KEY,
                &[
                    ("", crate::text::FormatArg::Text(plural)),
                    ("", crate::text::FormatArg::Text(it)),
                    ("e", crate::text::FormatArg::Text(&unsaved.error)),
                    ("n", crate::text::FormatArg::Count(unsaved.count)),
                ],
            )
        }
        RightIcon::Help => text.label("Keyboard shortcuts").to_owned(),
        RightIcon::Share => text.label("Export").to_owned(),
        RightIcon::Import => match model.import_shortcut.as_deref() {
            Some(shortcut) => format!("{} ({shortcut})", text.label("Import Photos…")),
            None => text.label("Import Photos…").to_owned(),
        },
        RightIcon::Bell => text.label("Activity").to_owned(),
    })
}

fn right_action(icon: RightIcon) -> Option<Action> {
    Some(match icon {
        RightIcon::Discord => Action::Discord,
        RightIcon::Cloud => return None,
        RightIcon::Help => Action::KeyboardShortcuts,
        RightIcon::Share => Action::Export,
        RightIcon::Import => Action::ImportPhotos,
        RightIcon::Bell => Action::Activity,
    })
}

fn right_icons(ui: &mut Ui, t: &Tokens, full: Rect, model: &Snapshot, text: &dyn Text, actions: &mut Vec<Action>) -> f32 {
    let mut x = full.right() - 18.0;
    let requested_width = ui.ctx().content_rect().width();
    let unsaved = model.unsaved.is_some();
    for icon in RightIcon::ALL {
        if !right_icon_visible(icon, model.layout.workspace_controls, requested_width, unsaved) {
            continue;
        }
        let Some(tip) = right_tip(icon, model, text) else { continue };
        let warn = icon == RightIcon::Cloud;
        let rect = Rect::from_center_size(pos2(x, full.center().y), vec2(ICON_SIDE, ICON_SIDE));
        let (rest, hover) = if warn { (t.caution, t.caution) } else { (t.icon, t.text) };
        let automation = format!("icon:{}", icon.id());
        let spec = BarIconSpec { key: ("top", icon.id()), automation: &automation, icon: right_icon(icon), side: 18, rest, hover, tip: &tip };
        let (response, live) = bar_icon(ui, rect, spec);
        if live && warn {
            let c = rect.right_top() + vec2(-5.0, 6.0);
            ui.painter().circle_filled(c, 6.0, t.reject);
            ui.painter().text(c, Align2::CENTER_CENTER, "!", t.semibold(9.5), t.canvas);
            registry::register(ui, "indicator:unsaved", rect);
        }
        if response.is_some_and(|r| craft::ui::contract::clicked(&r))
            && let Some(action) = right_action(icon)
        {
            actions.push(action);
        }
        x -= RIGHT_STEP;
    }
    x
}

/// The appearance icon at `x`, with its theme-favourites menu.
pub fn appearance_button(ui: &mut Ui, model: &Snapshot, full: Rect, x: f32, text: &dyn Text) -> Vec<Action> {
    let (icon, mode) = appearance_icon(model.appearance);
    let rect = Rect::from_center_size(pos2(x, full.center().y), vec2(ICON_SIDE, ICON_SIDE));
    let id = egui::Id::unique(("top", "appearance"));
    let tip = format!("{}: {}", text.label("Appearance Mode"), text.label(mode));
    let t = Tokens::get(ui.ctx());
    let hovered = ui.ctx().read_response(id).is_some_and(|r| r.hovered());
    let glyph = BarGlyph { icon, ink: if hovered { t.text } else { t.icon }, side: APPEARANCE_SIDE };
    let anchor = IconButton::new(IconSpec::glyph(&glyph)).id(id).label(tip.clone()).tooltip(tip).show_at(ui, rect);
    if measuring(ui) {
        return Vec::new();
    }
    let mut actions = Vec::new();
    registry::register_response("icon:appearance", rect, &anchor.response);
    let secondary = ui.ctx().read_response(id).is_some_and(|raw| raw.enabled() && raw.secondary_clicked());
    let primary = anchor.clicked();
    if primary {
        actions.push(Action::CycleAppearance);
    }
    let enabled = ui.is_enabled();
    let key = anchor.response.id.with("appearance-menu-open");
    let mut open = ui.ctx().data(|data| data.get_temp::<bool>(key)).unwrap_or(false);
    if secondary && registry::carrying(ui.ctx()) {
        return actions;
    }
    if secondary && enabled {
        open = true;
    } else if primary {
        open = false;
    }
    let title = text.label("Appearance Mode").to_owned();
    let shown = Menu::context(title, &anchor.response).id_salt("appearance-context").open(Bind::bound(&mut open)).show(ui, |ui, _| {
        let live = !measuring(ui);
        let row = MenuItem::new(text.label("Appearance Settings…").to_owned()).id_salt("menu:appearanceSettings").enabled(enabled).show(ui);
        if live {
            registry::register_response("menu:appearanceSettings", row.response.rect, &row.response);
            if row.ran {
                actions.push(Action::OpenAppearanceSettings);
            }
        }
        theme_rows(ui, model, enabled, live, text, &mut actions);
    });
    ui.ctx().data_mut(|data| {
        if open && shown.output.closed.is_none() {
            data.insert_temp(key, true);
        } else {
            data.remove::<bool>(key);
        }
    });
    actions
}

fn theme_rows(ui: &mut Ui, model: &Snapshot, enabled: bool, live: bool, text: &dyn Text, actions: &mut Vec<Action>) {
    for dark in [false, true] {
        let favorites = ThemeKind::ALL.iter().filter(|kind| kind.is_dark() == dark && model.favorite_themes.iter().any(|id| id == kind.id()));
        let mut first = true;
        for kind in favorites {
            if first {
                craft::ui::display::Divider::horizontal().show(ui);
                first = false;
            }
            let automation = format!("menu:themeFavorite-{}", kind.id());
            let row = MenuItem::new(text.label(kind.label()).to_owned())
                .id_salt(kind.id())
                .check(model.selected_theme == kind.id())
                .enabled(enabled)
                .show(ui);
            if live {
                registry::register_response(automation, row.response.rect, &row.response);
                if row.ran {
                    actions.push(Action::SelectTheme { id: kind.id().to_owned() });
                }
            }
        }
    }
}
