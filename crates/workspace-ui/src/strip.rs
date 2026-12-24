//! Standalone right tool strip: tool panels, docking context menus and focus reveal.

use craft::ui::menu::Menu;
use egui::{Rect, Ui, vec2};
use lightcraft_workspace_api::strip::{
    Action, BOTTOM_H, BUTTON_H, ButtonTarget, DockAction, DockOperation, DockPanel, GAP, SEPARATOR_H, StripIcon, centered_reservation as reserve,
    presentation_rect as footprint, scrolls as needs_scroll,
};

use crate::{
    form::measuring,
    geometry::{from_egui, to_egui},
    icon_button,
    icons::Icon,
    panel, registry,
    text::Text,
    theme::Tokens,
};

fn strip_icon(icon: StripIcon) -> Icon {
    match icon {
        StripIcon::Presets => Icon::Presets,
        StripIcon::Sliders => Icon::Sliders,
        StripIcon::Crop => Icon::Crop,
        StripIcon::Eraser => Icon::Eraser,
        StripIcon::Mask => Icon::Mask,
        StripIcon::Eye => Icon::Eye,
        StripIcon::Versions => Icon::Versions,
        StripIcon::Activity => Icon::Activity,
        StripIcon::More => Icon::More,
        StripIcon::Tag => Icon::Tag,
        StripIcon::Info => Icon::Info,
    }
}

/// Keep one definition of the actual Panel frame for drawing and intrinsic reservation.
pub fn panel_frame(t: &Tokens) -> egui::Frame {
    egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin { left: 0, right: 0, top: 8, bottom: 8 }).stroke(egui::Stroke::new(1.0, t.divider))
}

/// Panel's documented separator is outside the frame, in its inner-facing outer margin.
pub fn frame_with_separator(mut frame: egui::Frame, style: &egui::Style) -> egui::Frame {
    let separator = style.visuals.widgets.noninteractive.bg_stroke.width.round() as i8;
    frame.outer_margin.left = frame.outer_margin.left.saturating_add(separator);
    frame
}

/// Room consumed from the shell by the fixed-width centered-content Panel.
pub fn shell_extent(ctx: &egui::Context) -> f32 {
    let t = Tokens::get(ctx);
    let frame = frame_with_separator(panel_frame(&t), &ctx.global_style());
    reserve(t.strip_w, t.strip_w, frame.total_margin().sum().x)
}

/// The room the existing fixed-width, centered-content Panel leaves unavailable to its neighbour.
pub fn centered_reservation(outer_width: f32, child_width: f32, frame: egui::Frame) -> f32 {
    reserve(outer_width, child_width, frame.total_margin().sum().x)
}

/// The original presentation footprint, fixed to the outside edge.
pub fn presentation_rect(slot: Rect, width: f32, rtl: bool) -> Rect {
    to_egui(footprint(from_egui(slot), width, rtl))
}

/// Draw exactly once in the original presentation footprint, independently of the consumed extent.
pub fn show_in_shell(ui: &mut Ui, rtl: bool, model: &lightcraft_workspace_api::strip::Snapshot, text: &dyn Text) -> Vec<Action> {
    let width = Tokens::get(ui.ctx()).strip_w;
    let rect = presentation_rect(ui.max_rect(), width, rtl);
    let mut clip = ui.clip_rect();
    if rtl {
        clip.max.x = clip.max.x.max(rect.max.x);
    } else {
        clip.min.x = clip.min.x.min(rect.min.x);
    }
    let clip = clip.intersect(rect).intersect(ui.ctx().content_rect());
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt("legacy-tool-strip-frame").max_rect(rect));
    child.set_clip_rect(clip);
    show(&mut child, model, text)
}

/// Draw the complete right tool strip and return its typed actions.
pub fn show(ui: &mut Ui, model: &lightcraft_workspace_api::strip::Snapshot, text: &dyn Text) -> Vec<Action> {
    let t = Tokens::get(ui.ctx());
    let mut actions = Vec::new();
    egui::Panel::right("tool_strip").exact_size(t.strip_w).resizable(false).frame(panel_frame(&t)).show(ui, |ui| {
        panel::announce_region(ui, egui::accesskit::Role::Toolbar, text.label("Tool strip"));
        let real = !measuring(ui);
        let scrolled_id = ui.scope_id().with("tool-strip-scrolls");
        let was_scrolling = ui.data(|data| data.get_temp::<bool>(scrolled_id)).unwrap_or(false);
        let scrolls = needs_scroll(ui.available_height());
        if real {
            ui.data_mut(|data| data.insert_temp(scrolled_id, scrolls));
        }
        if !scrolls {
            top_group(ui, &t, model, text, &mut actions);
            let bottom = ui.max_rect().bottom();
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(Rect::from_min_max(egui::pos2(ui.max_rect().left(), bottom - BOTTOM_H), ui.max_rect().right_bottom())),
            );
            bottom_group(&mut child, &t, model, text, &mut actions);
        } else {
            let mut area = egui::ScrollArea::vertical()
                .id_salt("tool-strip")
                .auto_shrink([false, false])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
            if !was_scrolling {
                area = area.vertical_scroll_offset(0.0);
            }
            area.show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = GAP;
                top_group(ui, &t, model, text, &mut actions);
                bottom_group(ui, &t, model, text, &mut actions);
                reveal_focused_button(ui);
            });
        }
    });
    actions
}

fn reveal_focused_button(ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    if measuring(ui) {
        return;
    }
    let key = egui::Id::unique("tool-strip-focus");
    let now = craft::ui::runtime::focus::focused_rec(&ctx).map(|rec| rec.stop.id);
    let before = ui.data(|data| data.get_temp::<Option<egui::Id>>(key)).flatten();
    ui.data_mut(|data| data.insert_temp(key, now));
    let Some(id) = now else { return };
    if before == Some(id) || ui.input(|input| input.pointer.any_down()) {
        return;
    }
    let Some(response) = ctx.read_response(id) else { return };
    let rect = response.rect;
    if response.layer_id != ui.layer_id() || !rect.is_finite() || !ui.min_rect().expand(1.0).contains_rect(rect) || ui.clip_rect().contains_rect(rect)
    {
        return;
    }
    ui.scroll_to_rect(rect, None);
    ctx.request_discard("the keyboard focus moved to a tool-strip button out of view");
}

fn top_group(ui: &mut Ui, t: &Tokens, model: &lightcraft_workspace_api::strip::Snapshot, text: &dyn Text, actions: &mut Vec<Action>) {
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = GAP;
        let size = vec2(t.strip_w, BUTTON_H);
        for button in model.top_buttons() {
            let shown = icon_button::show(ui, button.id, strip_icon(button.icon), size, button.active, button.enabled, text.label(button.tip));
            if let Some(panel) = button.menu {
                panel_menu(ui, &shown.response, panel, model, text, actions);
            }
            if shown.clicked() {
                push_target(actions, button.target);
            }
            if button.separator_after {
                separator(ui, t);
            }
        }
    });
}

fn bottom_group(ui: &mut Ui, t: &Tokens, model: &lightcraft_workspace_api::strip::Snapshot, text: &dyn Text, actions: &mut Vec<Action>) {
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = GAP;
        let size = vec2(t.strip_w, BUTTON_H);
        for button in model.bottom_buttons() {
            let shown = icon_button::show(ui, button.id, strip_icon(button.icon), size, button.active, button.enabled, text.label(button.tip));
            if let Some(panel) = button.menu {
                panel_menu(ui, &shown.response, panel, model, text, actions);
            }
            if shown.clicked() {
                push_target(actions, button.target);
            }
        }
    });
}

fn push_target(actions: &mut Vec<Action>, target: ButtonTarget) {
    match target {
        ButtonTarget::Panel(target) => actions.push(Action::Open(target)),
        ButtonTarget::About => actions.push(Action::About),
    }
}

fn panel_menu(
    ui: &mut Ui,
    response: &egui::Response,
    panel: DockPanel,
    model: &lightcraft_workspace_api::strip::Snapshot,
    text: &dyn Text,
    actions: &mut Vec<Action>,
) {
    let menu = model.dock_menu(panel);
    let label = text.label(panel.label()).to_owned();
    let mut action = None;
    crate::target::context_menu(ui, response, &label, |ui| {
        let close_name = format!("menu:panel-close-{}", panel.id());
        if crate::menus::menu_row(ui, &close_name, Some(&close_name), text.label("Close panel"), None, false, menu.can_close) {
            action = Some(Action::Dock(DockAction { panel, operation: DockOperation::Close, target: None }));
        }
        let group = Menu::submenu_row_enabled(ui, text.label("Move to group").to_owned(), menu.can_close && menu.target_open, |ui, _| {
            let target_name = format!("menu:panel-target-{}", menu.target.id());
            if crate::menus::menu_row(
                ui,
                &target_name,
                Some(&target_name),
                text.label(menu.target.label()),
                None,
                false,
                menu.can_close && menu.target_open,
            ) {
                action = Some(Action::Dock(DockAction { panel, operation: DockOperation::Move, target: Some(menu.target) }));
            }
        });
        if crate::target::live(ui) {
            registry::register_response(format!("menu:panel-group-{}", panel.id()), group.response.rect, &group.response);
        }
    });
    actions.extend(action);
}

fn separator(ui: &mut Ui, t: &Tokens) {
    let (rect, _) = ui.allocate_exact_size(vec2(t.strip_w - 16.0, SEPARATOR_H), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, t.button_border.gamma_multiply(0.7));
}
