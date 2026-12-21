//! Standalone bottom bar controls: view modes, sort, rating/flag pill, copy/paste,
//! zoom and right-hand view toggles.

use craft::ui::buttons::{Button, IconButton};
use craft::ui::choice::Rating as Stars;
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::controls::disclosure::DisclosureGlyph;
use craft::ui::display::Divider;
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::value_drag::Slider;
use egui::{Align, Color32, Layout, Painter, Rect, Response, Ui, pos2, vec2};
use lightcraft_workspace_api::bottombar::{
    Action, CLICK_ZOOMS, CentreLayout, Flag, GroupBy, LEFT_FULL_W, Snapshot, SortKey, SortState, THUMB_SIZE_MAX, THUMB_SIZE_MIN, THUMB_SIZE_STEP,
    VIEW_MODES, ViewIcon, ViewMode, ZOOM_MENU, centre_layout, compact_view_button, compact_zoom, copy_button_width, left_region, right_controls,
    right_region,
};

use crate::{
    form::measuring,
    geometry::{from_egui, to_egui},
    icon_button,
    icons::{Icon, paint},
    panel, registry,
    text::{FormatArg, Text},
    theme::Tokens,
};

fn view_icon(icon: ViewIcon) -> Icon {
    match icon {
        ViewIcon::GridPhoto => Icon::GridPhoto,
        ViewIcon::GridSquare => Icon::GridSquare,
        ViewIcon::Single => Icon::Single,
        ViewIcon::Compare => Icon::Compare,
        ViewIcon::Survey => Icon::Survey,
        ViewIcon::Subject => Icon::Subject,
        ViewIcon::MapPin => Icon::MapPin,
        ViewIcon::More => Icon::More,
    }
}

/// Draw the complete bottom bar and return its typed actions.
pub fn show(ui: &mut Ui, model: &Snapshot, text: &dyn Text) -> Vec<Action> {
    let t = Tokens::get(ui.ctx());
    let mut actions = Vec::new();
    egui::Panel::bottom("bottom_bar")
        .exact_size(t.bottom_bar_h)
        .frame(egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin { left: 12, right: 12, top: 0, bottom: 0 }))
        .show(ui, |ui| {
            panel::announce_region(ui, egui::accesskit::Role::Toolbar, text.label("Bottom bar"));
            let full = ui.max_rect();
            let compact = compact_zoom(full.width());
            let (right_start, right_actions) = right_side(ui, full, compact, model, text);
            actions.extend(right_actions);
            let left_rect = to_egui(left_region(from_egui(full), right_start));
            let mut left_ui = ui.new_child(egui::UiBuilder::new().max_rect(left_rect));
            let left_end = left_group(&mut left_ui, left_rect, model, compact, text, &mut actions);
            actions.extend(centre(ui, full, left_end + 12.0, right_start - 12.0, model, text));
        });
    actions
}

/// The right-hand group (zoom, view toggles or thumbnail size); returns its left edge and actions.
pub fn right_side(ui: &mut Ui, full: Rect, compact_zoom: bool, model: &Snapshot, text: &dyn Text) -> (f32, Vec<Action>) {
    let mut actions = Vec::new();
    let mut child =
        ui.new_child(egui::UiBuilder::new().max_rect(to_egui(right_region(from_egui(full)))).layout(Layout::right_to_left(Align::Center)));
    child.spacing_mut().item_spacing.x = 6.0;
    let controls = right_controls(model.view);
    if controls.auto_advance
        && icon_button::show(
            &mut child,
            "autoAdvance",
            Icon::ChevronRight,
            vec2(30.0, 30.0),
            model.auto_advance,
            true,
            text.label("Auto Advance after rating or flagging"),
        )
        .clicked()
    {
        actions.push(Action::AutoAdvance);
    }
    if controls.thumbnails {
        thumb_slider(&mut child, model, text, &mut actions);
    } else {
        if controls.before_after
            && icon_button::show(
                &mut child,
                "beforeAfter",
                Icon::BeforeAfter,
                vec2(30.0, 30.0),
                model.before_after,
                true,
                text.label("Before/After (Y)"),
            )
            .clicked()
        {
            actions.push(Action::BeforeAfter);
        }
        if controls.face_boxes
            && icon_button::show(&mut child, "faceBoxes", Icon::FaceBox, vec2(30.0, 30.0), model.face_boxes, true, text.label("Face boxes")).clicked()
        {
            actions.push(Action::FaceBoxes);
        }
        if controls.filmstrip
            && icon_button::show(&mut child, "filmstrip", Icon::Filmstrip, vec2(30.0, 30.0), model.filmstrip, true, text.label("Filmstrip (/)"))
                .clicked()
        {
            actions.push(Action::Filmstrip);
        }
        if controls.zoom {
            zoom_controls(&mut child, compact_zoom, model, text, &mut actions);
        }
    }
    let left = if child.min_rect().width() > 0.0 { child.min_rect().left() } else { full.right() };
    (left, actions)
}

fn thumb_slider(child: &mut Ui, model: &Snapshot, text: &dyn Text, actions: &mut Vec<Action>) {
    let (rect, _) = child.allocate_exact_size(vec2(110.0, 20.0), egui::Sense::hover());
    let mut size = f64::from(model.thumb_size);
    let shown = Slider::new(Bind::bound(&mut size), f64::from(THUMB_SIZE_MIN)..=f64::from(THUMB_SIZE_MAX))
        .id_salt("thumb-size")
        .label(text.label("Thumbnail size").to_owned())
        .key_policy(craft::ui::runtime::keys::ScalarKeyPolicy::new(f64::from(THUMB_SIZE_STEP)))
        .wheel_step(f64::from(THUMB_SIZE_STEP))
        .show_at(child, rect);
    if !measuring(child) {
        registry::register_response("slider:thumbSize", rect, &shown.response);
        if child.is_enabled() && size as f32 != model.thumb_size {
            actions.push(Action::ThumbSize(size as f32));
        }
    }
}

fn zoom_controls(child: &mut Ui, compact_zoom: bool, model: &Snapshot, text: &dyn Text, actions: &mut Vec<Action>) {
    child.add_space(10.0);
    let zoom_label = model.zoom.label();
    let shown_label = text.label(&zoom_label).to_owned();
    let zoom_face = dropdown_face(child, "zoom", &shown_label);
    let mut picked = None;
    if !measuring(child) {
        Menu::new(text.label("Zoom").to_owned()).id_salt("zoom-menu").values().opened_by(&zoom_face, Trigger::Click).show(child, |ui, _| {
            for option in ZOOM_MENU {
                if value_row(ui, ("zoom", option.label), text.label(option.label), model.zoom == option.zoom) {
                    picked = Some(Action::Zoom(option.zoom));
                }
            }
        });
    }
    if let Some(action) = picked {
        actions.push(action);
    }
    if compact_zoom {
        return;
    }
    child.add_space(6.0);
    let click_label = click_zoom_label(model.click_zoom, text);
    let click_face = dropdown_face(child, "clickZoom", &click_label);
    let mut picked = None;
    if !measuring(child) {
        Menu::new(text.label("Click zoom").to_owned()).id_salt("click-zoom-menu").values().opened_by(&click_face, Trigger::Click).show(
            child,
            |ui, _| {
                picked = click_zoom_rows(model.click_zoom, ui);
            },
        );
    }
    if let Some(action) = picked {
        actions.push(action);
    }
}

fn click_zoom_label(current: u32, text: &dyn Text) -> String {
    text.format("Click {}:1", &[("", FormatArg::Count((current / 100) as usize))])
}

/// A dropdown face with the framework push button and chevron, registered as `dropdown:<id>`.
fn dropdown_face(ui: &mut Ui, id: &str, text: &str) -> Response {
    let mut button = Button::new(text.to_owned())
        .id_salt(("bottom-dropdown", id))
        .variant(craft::theme::Variant::GHOST)
        .size(craft::theme::ControlSize::Sm)
        .trailing_icon(DisclosureGlyph::dropdown());
    let ctx = ui.ctx().clone();
    let size = craft::ui::runtime::measure::run(&ctx, || button.measure_in(ui, craft::behavior::Proposal::Ideal));
    let (_, room) = ui.allocate_space(size);
    let shown = button.show_at(ui, room);
    if !measuring(ui) {
        registry::register_response(format!("dropdown:{id}"), shown.response.rect, &shown.response);
    }
    shown.response
}

fn value_row(ui: &mut Ui, salt: impl egui::AsIdSalt, caption: &str, checked: bool) -> bool {
    let row = MenuItem::new(caption.replace('&', "&&")).id_salt(salt).entry_checked(checked);
    let row = if checked { row.default_stop() } else { row };
    let out = row.show(ui);
    !measuring(ui) && out.ran
}

fn click_zoom_rows(current: u32, ui: &mut Ui) -> Option<Action> {
    let mut ran = None;
    for &percent in &CLICK_ZOOMS {
        if value_row(ui, ("click-zoom", percent), &format!("{}:1", percent / 100), current == percent) {
            ran = Some(Action::ClickZoom(percent));
        }
    }
    ran
}

fn left_group(ui: &mut Ui, left_rect: Rect, model: &Snapshot, compact_zoom: bool, text: &dyn Text, actions: &mut Vec<Action>) -> f32 {
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if left_rect.width() >= LEFT_FULL_W {
            for button in VIEW_MODES {
                if icon_button::show(
                    ui,
                    button.id,
                    view_icon(button.icon),
                    vec2(32.0, 32.0),
                    model.view == button.mode,
                    true,
                    text.label(button.label),
                )
                .clicked()
                {
                    actions.push(Action::View(button.mode));
                }
            }
            ui.add_space(10.0);
            let (rule, _) = ui.allocate_exact_size(vec2(1.0, 22.0), egui::Sense::hover());
            Divider::vertical().id_salt("view-sort-rule").show_at(ui, rule);
            ui.add_space(10.0);
            let sort = icon_button::show(ui, "sort", Icon::Sort, vec2(30.0, 30.0), false, true, text.label("Sort"));
            let sort_enabled = ui.is_enabled();
            actions.extend(sort_menu(ui, &sort.response, model, sort_enabled, text));
        } else {
            let current_icon = view_icon(compact_view_button(model.view));
            let more = icon_button::show(ui, "viewOptions", current_icon, vec2(40.0, 32.0), true, true, text.label("View"));
            let t = Tokens::get(ui.ctx());
            paint(ui.painter(), Rect::from_center_size(more.rect.right_bottom() - vec2(5.0, 5.0), vec2(7.0, 7.0)), Icon::ChevronDown, t.text);
            let sort_enabled = ui.is_enabled();
            actions.extend(view_menu(ui, &more.response, model, compact_zoom, sort_enabled, text));
        }
    })
    .response
    .rect
    .right()
}

fn sort_choice(ui: &mut Ui, id: &str, label: &str, checked: bool, enabled: bool, text: &dyn Text) -> bool {
    let measuring = measuring(ui);
    let row = MenuItem::new(text.label(label).replace('&', "&&")).id_salt(id).entry_checked(checked).enabled(enabled && !measuring).show(ui);
    if measuring {
        return false;
    }
    registry::register_response(id, row.response.rect, &row.response);
    enabled && row.ran
}

fn sort_rows(ui: &mut Ui, sort: &SortState, enabled: bool, text: &dyn Text) -> Option<Action> {
    let mut pick = None;
    MenuItem::heading(text.label("Sort by").to_owned()).show(ui);
    for key in SortKey::CLASSIC {
        if sort_choice(ui, &format!("sort:key:{}", key.id()), key.label(), sort.key == key, enabled, text) {
            pick = Some(Action::SortKey(key));
        }
    }
    if sort.key == SortKey::Random {
        let row = MenuItem::new(text.label("Reshuffle").to_owned()).id_salt("sort-reshuffle").enabled(enabled).show(ui);
        if !measuring(ui) && enabled && row.ran {
            pick = Some(Action::Reshuffle);
        }
    }
    if sort.hold_view {
        let row = MenuItem::new(text.label("Refresh View").to_owned()).id_salt("sort-refresh-view").enabled(enabled).show(ui);
        if !measuring(ui) {
            registry::register_response("button:refreshView", row.response.rect, &row.response);
            if enabled && row.ran {
                pick = Some(Action::Refresh);
            }
        }
    }
    Divider::horizontal().show(ui);
    let directional = sort.direction_enabled();
    if sort_choice(ui, "sort:ascending", "Ascending", directional && sort.ascending, enabled && directional, text) {
        pick = Some(Action::SortDirection(true));
    }
    if sort_choice(ui, "sort:descending", "Descending", directional && !sort.ascending, enabled && directional, text) {
        pick = Some(Action::SortDirection(false));
    }
    Divider::horizontal().show(ui);
    MenuItem::heading(text.label("Group by date").to_owned()).show(ui);
    for group in GroupBy::MENU {
        if sort_choice(ui, &format!("sort:group:{}", group.id()), group.label(), sort.group == group, enabled, text) {
            pick = Some(Action::SortGroup(group));
        }
    }
    pick
}

fn sort_menu(ui: &mut Ui, opener: &Response, model: &Snapshot, enabled: bool, text: &dyn Text) -> Option<Action> {
    if measuring(ui) {
        return None;
    }
    let mut pick = None;
    Menu::new(text.label("Sort").to_owned()).id_salt("sort-menu").opened_by(opener, Trigger::Click).show(ui, |ui, _| {
        pick = sort_rows(ui, &model.sort, enabled, text);
    });
    pick
}

fn view_menu(ui: &mut Ui, opener: &Response, model: &Snapshot, compact_zoom: bool, enabled: bool, text: &dyn Text) -> Vec<Action> {
    if measuring(ui) {
        return Vec::new();
    }
    let mut actions = Vec::new();
    let mut view = None;
    let mut pick = None;
    Menu::new(text.label("View").to_owned()).id_salt("view-options-menu").opened_by(opener, Trigger::Click).show(ui, |ui, _| {
        for button in VIEW_MODES {
            let row = MenuItem::new(text.label(button.label).replace('&', "&&"))
                .id_salt(("view-mode", button.id))
                .check(model.view == button.mode)
                .enabled(enabled);
            let out = row.show(ui);
            if !measuring(ui) && enabled && out.ran {
                view = Some(button.mode);
            }
        }
        Divider::horizontal().show(ui);
        Menu::submenu_row_enabled(ui, text.label("Sort").to_owned(), enabled, |ui, _| {
            pick = sort_rows(ui, &model.sort, enabled, text);
        });
        if compact_zoom && matches!(model.view, ViewMode::Detail | ViewMode::Compare) {
            let label = click_zoom_label(model.click_zoom, text);
            Menu::submenu_row_enabled(ui, label, enabled, |ui, _| {
                pick = click_zoom_rows(model.click_zoom, ui);
            });
        }
    });
    if let Some(view) = view {
        actions.push(Action::View(view));
    }
    if let Some(pick) = pick {
        actions.push(pick);
    }
    actions
}

/// The rating/flag pill and copy/paste settings, between `from` and `to` (the side groups).
pub fn centre(ui: &mut Ui, full: Rect, from: f32, to: f32, model: &Snapshot, text: &dyn Text) -> Vec<Action> {
    let t = Tokens::get(ui.ctx());
    let copy_label = if model.has_clipboard { "Paste Edit Settings" } else { "Copy Edit Settings" };
    let copy_label = text.label(copy_label);
    let copy_width = copy_button_width(ui.painter().layout_no_wrap(copy_label.to_owned(), t.font(13.0), t.text_label).size().x);
    let Some(plan) = centre_layout(from_egui(full), from, to, copy_width) else {
        return Vec::new();
    };
    let mut actions = Vec::new();
    let pill = to_egui(plan.pill);
    ui.painter().rect_filled(pill, 15.0, t.canvas);
    let mut pill_ui = ui.new_child(egui::UiBuilder::new().max_rect(pill.shrink2(vec2(10.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
    pill_ui.spacing_mut().item_spacing.x = 3.0;
    let rating = model.active.map_or(0, |marks| marks.rating);
    if let Some(rating) = rating_row(&mut pill_ui, rating, text) {
        actions.push(Action::Rate(rating));
    }
    pill_ui.add_space(6.0);
    flag_buttons(&mut pill_ui, model, &t, text, &mut actions);
    if plan.with_copy {
        settings_transfer(ui, model, &plan, copy_label, text, &mut actions);
    }
    actions
}

fn rating_row(ui: &mut Ui, rating: u8, text: &dyn Text) -> Option<u8> {
    let real = !measuring(ui);
    let mut stars = Stars::new(Bind::given(rating), 5)
        .id_salt(("lc-rating", "bottom"))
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
    let cell = row.width() / 5.0;
    let rtl = ui.layout().prefer_right_to_left();
    for n in 1..=5u8 {
        let at = f32::from(if rtl { 5 - n } else { n - 1 });
        let star = Rect::from_min_size(pos2(row.left() + cell * at, row.top()), vec2(cell, row.height()));
        registry::register_response(format!("star:bottom:{n}"), star, &shown.response);
    }
    shown.events.committed().copied().filter(|_| ui.is_enabled())
}

#[derive(craft::ui::contract::MemoProps)]
struct FlagGlyph {
    icon: Icon,
    ink: Color32,
}

impl craft::ui::primitives::Glyph for FlagGlyph {
    fn paint(&self, painter: &Painter, _: &craft::ui::style::UiTokens, rect: Rect, _: Color32, _: bool) {
        paint(painter, Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), self.icon, self.ink);
    }
}

#[derive(craft::ui::contract::MemoProps)]
struct SettingsGearGlyph {
    ink: Color32,
}

impl craft::ui::primitives::Glyph for SettingsGearGlyph {
    fn paint(&self, painter: &Painter, _: &craft::ui::style::UiTokens, rect: Rect, _: Color32, _: bool) {
        paint(painter, Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), Icon::Gear, self.ink);
    }
}

fn flag_buttons(ui: &mut Ui, model: &Snapshot, t: &Tokens, text: &dyn Text, actions: &mut Vec<Action>) {
    let flag = model.active.map_or(Flag::None, |marks| marks.flag);
    for (id, icon, target) in [("unflag", Icon::Circle, Flag::None), ("pick", Icon::FlagPick, Flag::Pick), ("reject", Icon::FlagReject, Flag::Reject)]
    {
        let owner = egui::Id::unique(("lc-bottom-flag", id, model.flag_owner));
        let (_, rect) = ui.allocate_space(vec2(22.0, 22.0));
        let real = !measuring(ui);
        let enabled = ui.is_enabled();
        let hovered = ui.ctx().read_response(owner).is_some_and(|response| response.hovered());
        let on = flag == target && target != Flag::None;
        let glyph = FlagGlyph {
            icon: if on && target == Flag::Pick { Icon::FlagPickFilled } else { icon },
            ink: if on {
                if target == Flag::Reject { t.reject } else { t.pick }
            } else if hovered {
                t.text
            } else {
                t.icon
            },
        };
        let shown = IconButton::new(craft::ui::primitives::IconSpec::glyph(&glyph))
            .id(owner)
            .label(text.label(target.label()).to_owned())
            .selected(on)
            .enabled(real && enabled)
            .show_at(ui, rect);
        if real {
            registry::register_response(format!("flag:{id}"), shown.response.rect, &shown.response);
        }
        if real && enabled && ui.is_visible() && ui.clip_rect().intersects(shown.response.rect) && shown.clicked() {
            actions.push(Action::Flag(target));
        }
    }
}

fn settings_transfer(ui: &mut Ui, model: &Snapshot, plan: &CentreLayout, label: &str, text: &dyn Text, actions: &mut Vec<Action>) {
    let t = Tokens::get(ui.ctx());
    let Some((copy_rect, gear_rect)) = plan.copy.zip(plan.gear) else { return };
    let (copy_rect, gear_rect) = (to_egui(copy_rect), to_egui(gear_rect));
    let can_copy = model.active.is_some();
    let real = !measuring(ui);
    let enabled = ui.is_enabled();
    let context = egui::Id::unique(("lc-bottom-settings-transfer", model.transfer_owner));
    let primary = Button::new(label.to_owned())
        .id(context.with("primary"))
        .variant(craft::theme::Variant::GHOST)
        .enabled(real && enabled && can_copy)
        .show_at(ui, copy_rect);
    registry::register_response("button:copySettings", primary.response.rect, &primary.response);
    if real && enabled && can_copy && ui.is_visible() && ui.clip_rect().intersects(primary.response.rect) && primary.clicked() {
        actions.push(Action::Transfer);
    }
    let glyph = SettingsGearGlyph { ink: t.icon };
    let gear = IconButton::new(craft::ui::primitives::IconSpec::glyph(&glyph))
        .id(context.with("gear"))
        .label(text.label("Copy Settings…").to_owned())
        .enabled(real && enabled)
        .show_at(ui, gear_rect);
    registry::register_response("icon:copyGear", gear.response.rect, &gear.response);
    if real && enabled && ui.is_visible() && ui.clip_rect().intersects(gear.response.rect) && gear.clicked() {
        actions.push(Action::CopySettings);
    }
}

/// The workspace console's compact sort popup, kept as the same plain list of selectable rows.
pub fn workspace_sort_menu(ui: &mut Ui, model: &Snapshot, text: &dyn Text) -> Vec<Action> {
    let mut actions = Vec::new();
    ui.label(egui::RichText::new(text.label("Sort by").to_owned()).weak());
    for key in SortKey::ALL {
        if ui.selectable_label(model.sort.key == key, text.label(key.label()).to_owned()).clicked() && !measuring(ui) {
            actions.push(Action::SortKey(key));
        }
    }
    if model.sort.key == SortKey::Random && ui.button(text.label("Reshuffle").to_owned()).clicked() && !measuring(ui) {
        actions.push(Action::Reshuffle);
    }
    if model.sort.hold_view {
        let response = ui.button(text.label("Refresh View").to_owned());
        if !measuring(ui) {
            registry::register(ui, "button:refreshView", response.rect);
            if response.clicked() {
                actions.push(Action::Refresh);
            }
        }
    }
    ui.separator();
    ui.add_enabled_ui(model.sort.direction_enabled(), |ui| {
        if ui.selectable_label(model.sort.direction_enabled() && model.sort.ascending, text.label("Ascending").to_owned()).clicked() && !measuring(ui)
        {
            actions.push(Action::SortDirection(true));
        }
        if ui.selectable_label(model.sort.direction_enabled() && !model.sort.ascending, text.label("Descending").to_owned()).clicked()
            && !measuring(ui)
        {
            actions.push(Action::SortDirection(false));
        }
    });
    ui.separator();
    ui.label(egui::RichText::new(text.label("Group by date").to_owned()).weak());
    for group in GroupBy::MENU {
        if ui.selectable_label(model.sort.group == group, text.label(group.label()).to_owned()).clicked() && !measuring(ui) {
            actions.push(Action::SortGroup(group));
        }
    }
    actions
}
