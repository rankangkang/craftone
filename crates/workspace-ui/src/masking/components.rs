//! Mask component rows, bars, context menus and component creation menus.
use craft::ui::contract::{Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::display::Divider;
use craft::ui::menu::{Menu, MenuItem};
use egui::{Rect, Response, RichText, Sense, Stroke, Ui, pos2, vec2};

use lightcraft_workspace_api::masking::{
    ComponentAction, ComponentRow, ComponentTarget, CreateAction, CreateKind, CreationModel, MaskKind, MaskLayer, MaskOp, MaskStack, StackAction,
    Surface,
};

use super::creation;
use crate::{
    form::measuring,
    icon_button,
    icons::{Icon, paint},
    labels::Labels,
    material::{self, Join},
    one_line,
    registry::register_response,
    text_button,
    text_field::{self, TextField},
    theme::Tokens,
    tools,
};

#[derive(Default)]
pub(crate) struct ComponentOut {
    pub stack: Vec<StackAction>,
    pub create: Vec<CreateAction>,
}

/// Host feedback raised by component rows. The host owns overlay visibility, hover preview and
/// any rendered matte textures.
pub trait ComponentHost {
    fn preview_component(&mut self, mask: u32, index: usize, name: &str);
    fn hover_mask(&mut self, mask: u32);
}

/// The wider host hook used by the stack and workbench browser.
pub trait MaskingHost: ComponentHost {
    fn matte_preview(&mut self, _ui: &mut Ui, _rect: Rect, _mask: u32) -> Option<(egui::TextureId, egui::Vec2)> {
        None
    }
    fn pins_extra(&mut self, _ui: &mut Ui) {}
}

#[derive(Clone)]
enum MenuPick {
    Action(ComponentAction),
    Rename,
    Create(Vec<CreateAction>),
}

#[derive(Clone, Copy)]
pub(crate) enum PopupOpener<'a> {
    Both(&'a Response, &'a Response),
    Row(&'a Response),
    Button(&'a Response),
}

pub(crate) struct ComponentContext<'a> {
    pub stack: &'a MaskStack,
    pub layer: &'a MaskLayer,
    pub creation: &'a CreationModel,
    pub surface: Surface,
    pub text: &'a Labels,
}

pub(crate) fn kind_icon(kind: MaskKind) -> Icon {
    match kind {
        MaskKind::Mask => Icon::Mask,
        MaskKind::Brush => Icon::Brush,
        MaskKind::Linear => Icon::Linear,
        MaskKind::Radial => Icon::Radial,
        MaskKind::ColorRange => Icon::Picker,
        MaskKind::LuminanceRange | MaskKind::DepthRange => Icon::Sliders,
        MaskKind::Subject => Icon::Subject,
        MaskKind::Sky | MaskKind::Landscape => Icon::Sky,
        MaskKind::Background => Icon::Invert,
        MaskKind::Object => Icon::Target,
        MaskKind::Prompt => Icon::Chat,
        MaskKind::People => Icon::Subject,
    }
}

/// The ∩ in front of an intersecting mask component: two legs joined by a half circle, as tall as
/// a lowercase letter.
pub fn intersect_mark(painter: &egui::Painter, rect: Rect, color: egui::Color32) {
    let (c, r) = (rect.center(), 3.0);
    let mut points = vec![pos2(c.x - r, c.y + 4.0)];
    points.extend((0..=8).map(|i| {
        let a = std::f32::consts::PI * (1.0 + i as f32 / 8.0);
        pos2(c.x + r * a.cos(), c.y - 0.5 + r * a.sin())
    }));
    points.push(pos2(c.x + r, c.y + 4.0));
    painter.add(egui::Shape::line(points, Stroke::new(1.2, color)));
}

pub(crate) fn component_label(row: &ComponentRow, text: &Labels) -> String {
    if let Some(name) = &row.name {
        return name.clone();
    }
    if let Some(prompt) = &row.prompt {
        return format!("“{prompt}”");
    }
    text.text(row.kind_label).to_owned()
}

fn compact_label(row: &ComponentRow, text: &Labels) -> String {
    match row.kind {
        MaskKind::Linear | MaskKind::Radial | MaskKind::ColorRange | MaskKind::LuminanceRange => text.text(row.kind.compact_label()).to_owned(),
        _ => text.text(row.kind_label).to_owned(),
    }
}

pub(crate) fn announce_selected(resp: &Response, name: impl Into<String>, selected: bool) {
    let name = name.into();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, resp.enabled(), selected, name.clone()));
}

fn live_target(stack: &MaskStack, target: ComponentTarget) -> bool {
    stack.component_target(target.mask, target.component) == Some(target)
}

fn component_action(ui: &mut Ui, target: ComponentTarget, key: &str, text: &str, targets: &mut Vec<(String, Response)>) -> bool {
    let out = MenuItem::new(text.to_owned()).id_salt(("mask-component-action", target.key(), key)).enabled(ui.is_enabled()).show(ui);
    if measuring(ui) {
        return false;
    }
    let ran = ui.is_enabled() && out.ran;
    targets.push((format!("maskComponent:{}:{}:{key}", target.mask, target.component), out.response));
    ran
}

pub(crate) fn classic_component_menu(
    ui: &mut Ui,
    model: &CreationModel,
    op: MaskOp,
    scope: impl std::hash::Hash + std::fmt::Debug + Copy,
    text: &Labels,
) -> Vec<CreateAction> {
    let mut actions = Vec::new();
    for kind in CreateKind::COMPONENT_MENU {
        if matches!(kind, CreateKind::Object | CreateKind::Prompt) && !model.segmenter_available {
            continue;
        }
        if kind == CreateKind::Brush && op == MaskOp::Intersect {
            continue;
        }
        if let Some(action) = creation::classic_component_action(ui, model, op, kind, scope, text) {
            if matches!(kind, CreateKind::Linear | CreateKind::Radial) && matches!(action, CreateAction::AddComponent { .. }) {
                actions.push(CreateAction::ClearPickedGradient { photo: model.photo });
            }
            actions.push(action);
        }
    }
    actions
}

fn component_row_menu(
    ui: &mut Ui,
    target: ComponentTarget,
    label: &str,
    count: usize,
    context: &ComponentContext<'_>,
    targets: &mut Vec<(String, Response)>,
) -> Option<(MenuPick, egui::LayerId)> {
    let ComponentContext { creation, surface, text, .. } = *context;
    let mut pick = None;
    for (key, action) in [("invert", ComponentAction::Invert), ("duplicate", ComponentAction::Duplicate)] {
        let caption =
            if key == "invert" { text.text("Invert").to_owned() } else { text.format("Duplicate \"{label}\"", &[("label", label.to_owned())]) };
        if component_action(ui, target, key, &caption, targets) {
            pick = Some((MenuPick::Action(action), ui.layer_id()));
        }
    }
    if target.component > 0 {
        let mut mode_pick = None;
        let head = Menu::submenu_row_enabled(ui, text.text("Mode").to_owned(), ui.is_enabled(), |ui, _| {
            for op in MaskOp::ALL {
                if component_action(ui, target, op.key(), text.text(op.label()), targets) {
                    mode_pick = Some((MenuPick::Action(ComponentAction::Mode(op)), ui.layer_id()));
                }
            }
        });
        if let Some(found) = mode_pick {
            pick = Some(found);
        }
        if !measuring(ui) {
            targets.push((format!("maskComponent:{}:{}:mode", target.mask, target.component), head.response));
        }
    }
    for (caption, op) in [("Intersect with", MaskOp::Intersect), ("Subtract", MaskOp::Subtract)] {
        Menu::submenu_row_enabled(ui, text.text(caption).to_owned(), ui.is_enabled(), |ui, _| {
            let actions = match surface {
                Surface::Classic => classic_component_menu(ui, creation, op, ("mask-component-row", op.key(), target.key()), text),
                Surface::Workspace => creation::component_picker(ui, creation, op, text).actions,
            };
            if !actions.is_empty() {
                pick = Some((MenuPick::Create(actions), ui.layer_id()));
                ui.close();
            }
        });
    }
    Divider::horizontal().show(ui);
    if component_action(ui, target, "rename", text.text("Rename…"), targets) {
        pick = Some((MenuPick::Rename, ui.layer_id()));
    }
    let delete = if count == 1 {
        text.format("Delete \"{label}\" (and the mask)", &[("label", label.to_owned())])
    } else {
        text.format("Delete \"{label}\"", &[("label", label.to_owned())])
    };
    if component_action(ui, target, "delete", &delete, targets) {
        pick = Some((MenuPick::Action(ComponentAction::Delete), ui.layer_id()));
    }
    pick
}

/// The Classic component popup: context on the row and click on its options button share one
/// captured `(library, photo, revision, mask, component)` target.
pub(crate) fn component_row_popup(ui: &mut Ui, opener: PopupOpener<'_>, context: &ComponentContext<'_>, row: &ComponentRow, out: &mut ComponentOut) {
    let stack = context.stack;
    let layer = context.layer;
    let text = context.text;
    if ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx()) {
        return;
    }
    let Some(target) = stack.component_target(layer.id, row.index) else { return };
    if opener_includes_row_secondary(opener) && crate::registry::carrying(ui.ctx()) {
        return;
    }
    let (anchor, row_id, more_id) = match opener {
        PopupOpener::Both(row, more) => (row, row.id, more.id),
        PopupOpener::Row(row) => (row, row.id, row.id),
        PopupOpener::Button(button) => (button, button.id, button.id),
    };
    let owner_key = ui.scope_id().with(("mask-component-captured-owner", row_id, more_id));
    let mut captured = ui.data(|d| d.get_temp::<ComponentTarget>(owner_key)).unwrap_or(target);
    let interactive = captured == target && live_target(stack, captured);
    let mut pending = None;
    let mut targets = Vec::new();
    let mut body_layer = None;
    let menu = Menu::context(text.text("Component options").to_owned(), anchor);
    let menu = match opener {
        PopupOpener::Both(_, more) | PopupOpener::Button(more) => menu.opened_by(more, Trigger::Click),
        PopupOpener::Row(_) => menu,
    };
    let shown = menu.id_salt(("mask-component-menu", row_id, more_id)).show(ui, |ui, menu| {
        if !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx()) {
            body_layer = Some(ui.layer_id());
        }
        ui.add_enabled_ui(interactive, |ui| {
            pending = component_row_menu(ui, captured, &component_label(row, text), layer.components.len(), context, &mut targets);
        });
        if pending.is_some() {
            menu.request_close();
        }
    });
    let opening = craft::ui::runtime::overlay::opening(ui.ctx(), shown.output.response.id);
    let active = body_layer.and_then(|layer| egui::AreaState::load(ui.ctx(), layer.id)).is_some_and(|state| state.interactable);
    if opening && body_layer.is_some() {
        captured = target;
        ui.data_mut(|d| d.insert_temp(owner_key, captured));
    } else if !interactive && active {
        craft::ui::runtime::overlay::request_close(ui.ctx(), shown.output.response.id, craft::ui::runtime::overlay::CloseReason::Requested);
    }
    #[cfg(debug_assertions)]
    {
        let (more_down, more_clicked) = match opener {
            PopupOpener::Both(_, more) | PopupOpener::Button(more) => (more.is_pointer_button_down_on(), more.clicked()),
            PopupOpener::Row(row) => (row.is_pointer_button_down_on(), row.clicked()),
        };
        let receipt = format!(
            "pass={} options_pressed={more_down} options_clicked={more_clicked} body={body_layer:?} sdk_id={:?} opening={opening} active={active} interactive={interactive} captured={:?} target={:?}",
            ui.ctx().cumulative_pass_nr(),
            shown.output.response.id,
            captured.key(),
            target.key()
        );
        ui.data_mut(|d| d.insert_temp(egui::Id::unique(("mask-component-opener-diagnostic", layer.id, row.index)), receipt));
    }
    for (name, response) in targets {
        if interactive && egui::AreaState::load(ui.ctx(), response.layer_id.id).is_some_and(|state| state.interactable) {
            register_response(name, response.rect, &response);
        }
    }
    if let Some((pick, layer)) = pending
        && ui.is_enabled()
        && interactive
        && !opening
        && live_target(stack, captured)
        && egui::AreaState::load(ui.ctx(), layer.id).is_some_and(|state| state.interactable)
    {
        match pick {
            MenuPick::Action(action) => out.stack.push(StackAction::Component { target: captured, action }),
            MenuPick::Rename => out.stack.push(StackAction::BeginComponentRename { target: captured, label: component_label(row, text) }),
            MenuPick::Create(actions) => out.create.extend(actions),
        }
    }
}

fn opener_includes_row_secondary(opener: PopupOpener<'_>) -> bool {
    match opener {
        PopupOpener::Both(row, _) | PopupOpener::Row(row) => row.secondary_clicked(),
        PopupOpener::Button(_) => false,
    }
}

fn rename_field(ui: &mut Ui, id: &str, name: &mut String, text: &Labels) -> Option<bool> {
    let out = TextField::singleline(id, name)
        .width(ui.available_width())
        .label(text.text("Rename…"))
        .select_on_focus(true)
        .show(ui, text_field::Options::default());
    if out.cancelled() {
        return Some(false);
    }
    if out.committed() {
        return Some(true);
    }
    if !measuring(ui) && !out.editing && out.ending.is_none() {
        text_field::focus_id(ui.ctx(), out.response.id);
    }
    None
}

fn workbench_component_details(row: &ComponentRow, layer: &MaskLayer, text: &Labels) -> (String, String, String) {
    let base = component_label(row, text);
    let compact = compact_label(row, text);
    let mut name = base.clone();
    let mut caption = if layer.components.len() == 1 || row.name.is_some() { base.clone() } else { compact };
    if row.name.is_none() {
        let count = layer.components.iter().filter(|item| item.kind_label == row.kind_label).count();
        if count > 1 {
            let ordinal = layer.components[..=row.index].iter().filter(|item| item.kind_label == row.kind_label).count();
            name = format!("{base} {ordinal}");
            caption = format!("{caption} {ordinal}");
        }
    }
    if row.index > 0 {
        name = format!("{name} · {}", text.text(row.op.label()));
    }
    let name = if row.invert { format!("{name}{}", text.text(" (inverted)")) } else { name };
    (base, name, caption)
}

pub(crate) struct ComponentBar<'a> {
    pub stack: &'a MaskStack,
    pub layer: &'a MaskLayer,
    pub creation: &'a CreationModel,
    pub renaming: &'a mut Option<(u32, usize, String)>,
    pub focused: Option<usize>,
    pub brush_active: bool,
    pub text: &'a Labels,
    pub host: &'a mut dyn ComponentHost,
    pub out: &'a mut ComponentOut,
}

struct RowState<'a> {
    stack: &'a MaskStack,
    layer: &'a MaskLayer,
    creation: &'a CreationModel,
    focused: Option<usize>,
    brush_active: bool,
    text: &'a Labels,
    host: &'a mut dyn ComponentHost,
    out: &'a mut ComponentOut,
}

fn component_row(ui: &mut Ui, state: &mut RowState<'_>, row: &ComponentRow, width: f32) {
    let RowState { stack, layer, creation, focused, brush_active, text, host, out } = state;
    let stack: &MaskStack = stack;
    let layer: &MaskLayer = layer;
    let creation: &CreationModel = creation;
    let text: &Labels = text;
    let t = Tokens::get(ui.ctx());
    let live = !measuring(ui);
    let (base, name, caption) = workbench_component_details(row, layer, text);
    let selected = (*focused).map_or_else(
        || *brush_active && layer.components.iter().rposition(|item| item.kind == MaskKind::Brush) == Some(row.index),
        |index| index == row.index,
    );
    let spoken = if name.starts_with(&caption) { name.clone() } else { format!("{caption} · {name}") };
    let (r, resp) = ui.allocate_exact_size(vec2(width, 27.0), Sense::click());
    if live {
        register_response(format!("component:{}", row.index), r, &resp);
    }
    announce_selected(&resp, spoken, selected);
    let palette = crate::theme::palette(ui, &t);
    let center = material::bank_key(ui, &palette, &resp, Join::at(0, 1), selected);
    let ink = if selected { t.text } else { t.text_label };
    if row.index != 0 {
        let mark = Rect::from_center_size(pos2(r.left() + 8.0, center.y), vec2(9.0, 14.0));
        match row.op {
            MaskOp::Add => paint(ui.painter(), mark, Icon::Plus, ink),
            MaskOp::Subtract => {
                ui.painter().line_segment([mark.left_center(), mark.right_center()], Stroke::new(1.3, ink));
            }
            MaskOp::Intersect => intersect_mark(ui.painter(), mark, ink),
        }
    }
    let (icon_at, previewing) = tools::component(
        ui,
        &palette,
        &resp,
        tools::Component { rect: r, center, caption: &caption, selected, index: row.index, multiple: layer.components.len() > 1 },
    );
    if let Some(at) = icon_at {
        paint(ui.painter(), Rect::from_center_size(at, vec2(16.0, 16.0)), kind_icon(row.kind), ink);
    }
    if live && previewing {
        if layer.components.len() > 1 {
            (**host).preview_component(layer.id, row.index, &name);
        }
        (**host).hover_mask(layer.id);
    }
    if live && ui.is_enabled() {
        if resp.clicked() {
            if selected {
                out.stack.push(StackAction::ClearFocus { photo: stack.photo });
            } else {
                out.stack.push(StackAction::FocusComponent { photo: stack.photo, mask: layer.id, component: row.index, kind: row.kind });
            }
        }
        if resp.double_clicked()
            && let Some(target) = stack.component_target(layer.id, row.index)
        {
            out.stack.push(StackAction::BeginComponentRename { target, label: base });
        }
    }
    component_row_popup(ui, PopupOpener::Row(&resp), &ComponentContext { stack, layer, creation, surface: Surface::Workspace, text }, row, out);
    resp.on_hover_text(name);
}

/// Craftone's component bar with whole-mask selection, inline rename and its options menu.
pub(crate) fn component_bar(ui: &mut Ui, state: ComponentBar<'_>) {
    let ComponentBar { stack, layer, creation, renaming, focused, brush_active, text, host, out } = state;
    if let Some((_, index, name)) = renaming.as_mut().filter(|(mask, index, _)| *mask == layer.id && *index < layer.components.len()) {
        let index = *index;
        if let Some(save) = rename_field(ui, &format!("componentRename:{index}"), name, text) {
            let value = name.trim().to_owned();
            let unchanged = layer.components.get(index).and_then(|component| component.name.as_deref()) == Some(value.as_str());
            *renaming = None;
            if save
                && !unchanged
                && let Some(target) = stack.component_target(layer.id, index)
            {
                out.stack.push(StackAction::RenameComponent { target, name: value });
            }
        }
        return;
    }
    let active =
        focused.or_else(|| if brush_active { layer.components.iter().rposition(|component| component.kind == MaskKind::Brush) } else { None });
    let n = layer.components.len();
    let wide = n > 2 || (n == 2 && ui.available_width() < 204.0);
    let mut rows = RowState { stack, layer, creation, focused, brush_active, text, host, out };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
        ui.spacing_mut().interact_size.y = 27.0;
        if n > 1 {
            let all = text_button::show(ui, "maskWhole", text.text("All"), active.is_none());
            if !measuring(ui) && ui.is_enabled() && all.clicked() {
                rows.out.stack.push(StackAction::ClearFocus { photo: stack.photo });
            }
        }
        if wide {
            let t = Tokens::get(ui.ctx());
            let room = (ui.available_width() - 32.0).max(1.0);
            let name = active.and_then(|index| layer.components.get(index)).map_or_else(
                || text.format("{n} components", &[("n", n.to_string())]),
                |component| component.name.clone().unwrap_or_else(|| text.text(component.kind_label).to_owned()),
            );
            ui.add_sized(vec2(room, 27.0), egui::Label::new(RichText::new(&name).font(t.font(11.5)).color(t.text_label)).truncate())
                .on_hover_text(name);
        } else {
            let remaining = ui.available_width() - 30.0;
            let width = if n == 2 { ((remaining - 3.0) / 2.0).floor() } else { remaining.max(39.0) };
            for index in 0..n {
                if let Some(row) = layer.components.get(index) {
                    ui.push_id((layer.id, index), |ui| {
                        component_row(ui, &mut rows, row, width);
                    });
                }
            }
        }
        if let Some(index) = active.or_else(|| (n == 1).then_some(0))
            && let Some(row) = layer.components.get(index)
        {
            let more = icon_button::show(ui, "componentOpts", Icon::More, vec2(26.0, 24.0), false, true, text.text("Component options"));
            if !measuring(ui) {
                register_response(format!("button:componentMenu{index}"), more.response.rect, &more.response);
            }
            component_row_popup(
                ui,
                PopupOpener::Button(&more.response),
                &ComponentContext { stack, layer, creation, surface: Surface::Workspace, text },
                row,
                &mut *rows.out,
            );
        }
    });
    if wide {
        let columns = if ui.available_width() < 162.0 { 1 } else { 2 };
        let width = ((ui.available_width() + 3.0) / columns as f32).floor() - 3.0;
        for start in (0..n).step_by(columns) {
            ui.add_space(3.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for index in start..(start + columns).min(n) {
                    if let Some(row) = layer.components.get(index) {
                        ui.push_id((layer.id, index), |ui| {
                            component_row(ui, &mut rows, row, width);
                        });
                    }
                }
            });
        }
    }
}

/// Craftone's Add / Subtract / Intersect bar, each arm opening its choice picker.
pub(crate) fn actions_bar(ui: &mut Ui, layer: &MaskLayer, creation: &CreationModel, text: &Labels, out: &mut ComponentOut) {
    let t = Tokens::get(ui.ctx());
    let live = !measuring(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let width = (ui.available_width() / 3.0).floor();
        for (i, (op, key, label)) in
            [(MaskOp::Add, "maskAddComp", "Add"), (MaskOp::Subtract, "maskSubComp", "Subtract"), (MaskOp::Intersect, "maskIntComp", "Intersect")]
                .into_iter()
                .enumerate()
        {
            let (rect, resp) = ui.allocate_exact_size(vec2(width, 26.0), Sense::click());
            let caption = text.text(label);
            if live {
                announce_selected(&resp, caption, false);
                register_response(format!("button:{key}"), rect, &resp);
                if i < 2 {
                    let alias = if i == 0 { format!("button:maskPlus:{}", layer.id) } else { format!("button:maskMinus:{}", layer.id) };
                    register_response(alias, rect, &resp);
                }
            }
            let palette = crate::theme::palette(ui, &t);
            let center = material::bank_key(ui, &palette, &resp, Join::at(i, 3), false);
            let g = one_line(ui.painter(), caption, t.font(12.0), t.text_label, width - 5.0);
            ui.painter().galley(center - g.size() / 2.0, g, t.text_label);
            let resp = resp.on_hover_text(caption);
            if live {
                egui::Popup::menu(&resp).show(|ui| {
                    let shown = creation::component_picker(ui, creation, op, text);
                    out.create.extend(shown.actions);
                });
            }
        }
    });
}

/// Classic's component list heading actions: Add, Subtract, Intersect, Invert and Delete.
pub(crate) fn classic_actions_row(
    ui: &mut Ui,
    stack: &MaskStack,
    layer: &MaskLayer,
    creation: &CreationModel,
    text: &Labels,
    out: &mut ComponentOut,
) {
    let live = !measuring(ui);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        let add = text_button::show(ui, "maskAddComp", text.text("Add"), false);
        opener_menu(ui, &add, "maskAddComp", text.text("Add"), |ui| {
            out.create.extend(classic_component_menu(ui, creation, MaskOp::Add, "maskAddComp", text));
        });
        let sub = text_button::show(ui, "maskSubComp", text.text("Subtract"), false);
        opener_menu(ui, &sub, "maskSubComp", text.text("Subtract"), |ui| {
            out.create.extend(classic_component_menu(ui, creation, MaskOp::Subtract, "maskSubComp", text));
        });
        let int = text_button::show(ui, "maskIntComp", text.text("Intersect"), false);
        opener_menu(ui, &int, "maskIntComp", text.text("Intersect"), |ui| {
            out.create.extend(classic_component_menu(ui, creation, MaskOp::Intersect, "maskIntComp", text));
        });
        let invert = text_button::show(ui, "maskInvert", text.text("Invert"), layer.inverted);
        if live && ui.is_enabled() && invert.clicked() {
            out.stack.push(StackAction::Invert { photo: stack.photo, mask: layer.id });
        }
        let delete = icon_button::show(ui, "maskDelete", Icon::Trash, vec2(26.0, 24.0), false, true, text.text("Delete mask"));
        if live && ui.is_enabled() && delete.clicked() {
            out.stack.push(StackAction::Delete { photo: stack.photo, mask: layer.id });
        }
    });
}

fn opener_menu_escape(ctx: &egui::Context, opener: egui::Id, menu_layer: Option<egui::LayerId>) -> bool {
    use craft::ui::runtime::keys::{Intent, intents_of, settle};
    if craft::ui::runtime::measure::active(ctx) {
        return false;
    }
    let in_menu = |id: egui::Id| menu_layer.is_some_and(|layer| ctx.read_response(id).is_some_and(|response| response.layer_id == layer));
    let owned = craft::ui::runtime::focus::focused_rec(ctx).filter(|rec| rec.stop.id == opener || rec.stop.root == opener || in_menu(rec.stop.id));
    if let Some(rec) = owned {
        let mut intents = intents_of(ctx, Some(rec.stop.id), false);
        if intents.take(Intent::Cancel) {
            settle(ctx, Some(rec.stop.id), &intents);
            return true;
        }
    }
    craft::ui::runtime::focus::focused_rec(ctx).is_none() && ctx.input(|i| i.key_pressed(egui::Key::Escape))
}

pub(crate) fn opener_menu(
    ui: &mut Ui,
    opener: &crate::text_button::TextButtonOutput,
    key: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    mut body: impl FnMut(&mut Ui),
) {
    use craft::ui::contract::{Bind, Trigger};
    if measuring(ui) {
        return;
    }
    let pass = ui.ctx().cumulative_pass_nr();
    let open_id = opener.response.id.with("mask-opener-menu-open");
    let mut open = ui
        .data(|d| d.get_temp::<(u64, bool)>(open_id))
        .filter(|(last, _)| *last == pass || last.saturating_add(1) == pass)
        .is_some_and(|(_, open)| open);
    let opener_id = opener.response.id;
    if opener.clicked() {
        open = !open;
    }
    let layer_id = open_id.with("layer");
    let menu_layer = ui.data(|d| d.get_temp::<egui::LayerId>(layer_id));
    Menu::new(label.to_owned()).id_salt(("mask-opener-menu", key)).opened_by(&opener.response, Trigger::Manual).open(Bind::bound(&mut open)).show(
        ui,
        |ui, _| {
            if !measuring(ui) {
                ui.data_mut(|d| d.insert_temp(layer_id, ui.layer_id()));
            }
            body(ui);
        },
    );
    if open && opener_menu_escape(ui.ctx(), opener_id, menu_layer) {
        open = false;
    }
    ui.data_mut(|d| {
        if open {
            d.insert_temp(open_id, (pass, true));
        } else {
            d.remove::<(u64, bool)>(open_id);
        }
    });
}
