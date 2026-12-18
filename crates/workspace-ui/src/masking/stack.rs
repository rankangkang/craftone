//! Classic mask/component stack and the Craftone workbench browser.
use craft::ui::contract::{Props as _, Show as _, ShowContainer as _};
use craft::ui::display::Divider;
use craft::ui::menu::{Menu, MenuItem};
use egui::{Align, Color32, Layout, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};

use lightcraft_workspace_api::masking::{
    AdjustmentAction, Adjustments, Brush, BrushAction, ComponentRow, ComponentShape, CreateAction, CreationModel, DescribeDraft, MaskKind, MaskLayer,
    MaskOp, MaskStack, Overlay, OverlayAction, PersonPart, RangeUi, StackAction, Surface,
};

use super::{
    Emitted, HighlightView, brush,
    components::{
        ComponentContext, ComponentOut, MaskingHost, PopupOpener, announce_selected, classic_actions_row, classic_component_menu, component_bar,
        component_label, component_row_popup, intersect_mark, kind_icon, opener_menu,
    },
    creation, highlight_review, overlay, people_picker, range,
};
use crate::{
    form::measuring,
    icon_button,
    icons::{Icon, paint},
    labels::Labels,
    mask_hit::{Fill, Hit},
    one_line, panel,
    registry::{carrying, register_response},
    text_button, text_field,
    theme::Tokens,
    tools,
};

/// Everything the Classic mask list and component stack need to draw.
pub struct ClassicStack<'a> {
    pub stack: &'a MaskStack,
    pub creation: &'a CreationModel,
    pub adjustments: Option<&'a Adjustments>,
    pub overlay: Option<&'a Overlay>,
    pub brush: Option<&'a Brush>,
    pub parts: &'a [PersonPart],
    pub effects_shown: bool,
    pub effects_enabled: bool,
    pub overlay_shown: bool,
    pub overlay_all: bool,
    pub overlay_all_tip: &'a str,
    pub brush_active: bool,
    pub range: RangeUi,
    pub renaming_mask: &'a mut Option<(u32, String)>,
    pub renaming_component: &'a mut Option<(u32, usize, String)>,
    pub describe: &'a mut Option<DescribeDraft>,
    pub host: &'a mut dyn MaskingHost,
}

#[derive(Default)]
pub struct StackOut {
    pub stack: Vec<StackAction>,
    pub create: Vec<CreateAction>,
    pub overlay: Vec<OverlayAction>,
    pub adjustments: Vec<AdjustmentAction>,
    pub brush: Vec<BrushAction>,
    pub focus: Vec<egui::Id>,
    pub highlight: Option<(f64, f64)>,
}

/// The workbench browser's inputs: header/picker content, mask rows and selection controls.
pub struct WorkbenchBrowser<'a> {
    pub stack: &'a MaskStack,
    pub creation: &'a CreationModel,
    pub adjustments: Option<&'a Adjustments>,
    pub radial: Option<&'a Adjustments>,
    pub overlay: Option<&'a Overlay>,
    pub brush: Option<&'a Brush>,
    pub parts: &'a [PersonPart],
    pub side: bool,
    pub workspace: bool,
    pub range: RangeUi,
    pub focused: Option<usize>,
    pub brush_active: bool,
    pub renaming_mask: &'a mut Option<(u32, String)>,
    pub renaming_component: &'a mut Option<(u32, usize, String)>,
    pub describe: &'a mut Option<DescribeDraft>,
    pub people: Option<(&'a lightcraft_workspace_api::masking::PeoplePicker, &'a [egui::TextureId])>,
    pub highlight: Option<HighlightView<'a>>,
    pub host: &'a mut dyn MaskingHost,
}

fn photo_stack(ui: &mut Ui, view: ClassicStack<'_>, text: &Labels) -> StackOut {
    let t = Tokens::get(ui.ctx());
    let mut out = StackOut::default();
    let mut component_out = ComponentOut::default();
    let photo = view.stack.photo;
    let live = !measuring(ui);
    egui::Frame::NONE.inner_margin(egui::Margin { left: 16, right: 16, top: 8, bottom: 8 }).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(RichText::new(text.text("Masks")).font(t.semibold(13.0)).color(t.text_label)).selectable(false));
            let icon = if view.effects_shown { Icon::Eye } else { Icon::EyeOff };
            let effects = icon_button::show(
                ui,
                "maskEffects",
                icon,
                vec2(24.0, 24.0),
                view.effects_shown,
                view.effects_enabled,
                text.text("Show mask adjustments"),
            );
            if live && view.effects_enabled && effects.clicked() {
                out.stack.push(StackAction::ToggleMaskEffects { photo });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let on = view.overlay_shown;
                let overlay_eye = icon_button::show(ui, "maskOverlay", Icon::Eye, vec2(24.0, 24.0), on, true, text.text("Show overlay (O)"));
                if live && overlay_eye.clicked() {
                    out.stack.push(StackAction::ToggleOverlay { photo });
                }
                let all = icon_button::show(ui, "maskOverlayAll", Icon::Stack, vec2(24.0, 24.0), view.overlay_all, true, view.overlay_all_tip);
                if live && all.clicked() {
                    out.stack.push(StackAction::ToggleOverlayAll { photo });
                }
            });
        });
        if view.stack.masks.is_empty() {
            ui.label(RichText::new(text.text("No masks yet. Choose a mask type above.")).color(t.text_dim));
        }
        let count = view.stack.masks.len();
        for (index, layer) in view.stack.masks.iter().enumerate() {
            if let Some((rid, name)) = view.renaming_mask.as_mut().filter(|(rid, _)| *rid == layer.id) {
                let rid = *rid;
                let widget = format!("maskRename:{rid}");
                let r = text_field::TextField::singleline(&widget, name)
                    .width(f32::INFINITY)
                    .select_on_focus(true)
                    .show(ui, text_field::Options::default());
                if live && !r.editing && r.ending.is_none() {
                    text_field::focus_id(ui.ctx(), r.response.id);
                }
                if r.cancelled() {
                    *view.renaming_mask = None;
                } else if r.committed() {
                    let value = name.trim().to_owned();
                    *view.renaming_mask = None;
                    if !value.is_empty() && value != layer.name {
                        out.stack.push(StackAction::Rename { photo, mask: layer.id, name: value });
                    }
                }
                continue;
            }
            let (_, r) = ui.allocate_space(vec2(ui.available_width(), 30.0));
            let plate =
                if layer.selected { Fill::new(t.tool_active, t.tool_active, 4.0) } else { Fill::new(t.chrome, t.hover.gamma_multiply(0.7), 4.0) };
            let resp = Hit::new(&format!("mask:{}", layer.id), layer.name.clone()).fill(plate).selected(layer.selected).show_at(ui, r);
            let icon = layer.components.first().map_or(Icon::Mask, |component| kind_icon(component.kind));
            paint(ui.painter(), Rect::from_min_size(r.min + vec2(8.0, 7.0), vec2(16.0, 16.0)), icon, t.text_label);
            let color = if layer.visible { t.text } else { t.text_disabled };
            let g = one_line(ui.painter(), &layer.name, t.font(13.0), color, r.width() - 32.0 - 32.0);
            let elided = g.elided;
            let at = pos2(r.left() + 32.0, r.center().y - g.size().y / 2.0);
            if live {
                crate::form::register(ui, format!("maskName:{}", layer.id), Rect::from_min_size(at, g.size()));
            }
            ui.painter().galley(at, g, color);
            let resp = if elided { resp.on_hover_text(&layer.name) } else { resp };
            if ui.rect_contains_pointer(r) || !layer.visible {
                let er = Rect::from_center_size(pos2(r.right() - 16.0, r.center().y), vec2(22.0, 22.0));
                let eye = Hit::new(&format!("maskVisible:{}", layer.id), text.text("Show mask")).selected(layer.visible).show_at(ui, er);
                paint(
                    ui.painter(),
                    er.shrink(3.0),
                    if layer.visible { Icon::Eye } else { Icon::EyeOff },
                    if eye.hovered() { t.text } else { t.text_dim },
                );
                if live && eye.clicked() {
                    out.stack.push(StackAction::ToggleVisible { photo, mask: layer.id });
                }
            }
            if live && resp.clicked() {
                out.stack.push(StackAction::Select { photo, mask: layer.id });
            }
            if live && resp.double_clicked() {
                out.stack.push(StackAction::BeginRename { photo, mask: layer.id, name: layer.name.clone() });
            }
            if live && !carrying(ui.ctx()) {
                Menu::context(layer.name.clone(), &resp.response).id_salt(("mask-context-menu", layer.id)).show(ui, |ui, _| {
                    if let Some(action) = mask_menu(ui, view.stack, layer, index, count, text) {
                        out.stack.push(action);
                    }
                });
            }
            if layer.selected {
                ui.horizontal(|ui| {
                    ui.add_space(30.0);
                    let plus = text_button::show(ui, &format!("maskPlus:{}", layer.id), "+", false).on_hover_text(text.text("Add to this mask"));
                    opener_menu(ui, &plus, ("maskPlus", layer.id), text.text("Add to this mask"), |ui| {
                        component_out.create.extend(classic_component_menu(ui, view.creation, MaskOp::Add, ("maskPlus", layer.id), text));
                    });
                    let minus =
                        text_button::show(ui, &format!("maskMinus:{}", layer.id), "−", false).on_hover_text(text.text("Subtract from this mask"));
                    opener_menu(ui, &minus, ("maskMinus", layer.id), text.text("Subtract from this mask"), |ui| {
                        component_out.create.extend(classic_component_menu(ui, view.creation, MaskOp::Subtract, ("maskMinus", layer.id), text));
                    });
                });
                let described = creation::describe_field(ui, view.creation, view.describe, false, text);
                out.create.extend(described.actions);
                out.focus.extend(described.focus);
            }
        }
        if !view.stack.masks.is_empty() {
            ui.add_space(6.0);
            if let Some(overlay) = view.overlay {
                let mut pins = |ui: &mut Ui| view.host.pins_extra(ui);
                let shown = overlay::classic(ui, overlay, text, &mut pins);
                out.overlay.extend(shown.actions);
                out.focus.extend(shown.focus);
            }
        }
    });
    out.create.extend(component_out.create);
    out.stack.extend(component_out.stack);
    if let Some(layer) = view.stack.selected() {
        panel::divider(ui);
        classic_components(
            ui,
            ClassicComponents {
                stack: view.stack,
                layer,
                creation: view.creation,
                adjustments: view.adjustments,
                parts: view.parts,
                range_ui: view.range,
                text,
            },
            view.renaming_component,
            &mut out,
            view.host,
        );
        if view.brush_active {
            panel::divider(ui);
            if let Some(brush) = view.brush {
                let shown = brush::settings(ui, brush, text);
                out.brush.extend(shown.actions);
                out.focus.extend(shown.focus);
            }
        }
    }
    out
}

/// Draw the Classic mask list, selected-mask creation controls, component rows and actions.
pub fn classic_stack(ui: &mut Ui, view: ClassicStack<'_>, text: &Labels) -> StackOut {
    photo_stack(ui, view, text)
}

/// The right-click menu of a mask. Returns the action chosen this pass.
fn mask_menu(
    ui: &mut Ui,
    stack: &MaskStack,
    layer: &lightcraft_workspace_api::masking::MaskLayer,
    index: usize,
    count: usize,
    text: &Labels,
) -> Option<StackAction> {
    let photo = stack.photo;
    let mut chosen = None;
    let mut run = |ui: &mut Ui, key: &str, label: &str, enabled: bool, action: StackAction| {
        let enabled = enabled && ui.is_enabled();
        let shown = MenuItem::new(text.text(label).to_owned()).id_salt(("mask-menu", layer.id, key)).enabled(enabled).show(ui);
        if measuring(ui) {
            return;
        }
        register_response(format!("maskMenu:{key}"), shown.response.rect, &shown.response);
        if enabled && shown.ran {
            chosen = Some(action);
        }
    };
    run(ui, "duplicate", "Duplicate Mask", true, StackAction::Duplicate { photo, mask: layer.id, invert: false });
    run(ui, "duplicateInvert", "Duplicate and Invert Mask", true, StackAction::Duplicate { photo, mask: layer.id, invert: true });
    run(ui, "invert", "Invert Mask", true, StackAction::Invert { photo, mask: layer.id });
    run(ui, "visible", if layer.visible { "Hide Mask" } else { "Show Mask" }, true, StackAction::ToggleVisible { photo, mask: layer.id });
    Divider::horizontal().show(ui);
    run(ui, "moveUp", "Move Up", index > 0, StackAction::Move { photo, mask: layer.id, delta: -1 });
    run(ui, "moveDown", "Move Down", index + 1 < count, StackAction::Move { photo, mask: layer.id, delta: 1 });
    Divider::horizontal().show(ui);
    run(ui, "rename", "Rename…", true, StackAction::BeginRename { photo, mask: layer.id, name: layer.name.clone() });
    run(ui, "delete", "Delete Mask", true, StackAction::Delete { photo, mask: layer.id });
    run(ui, "deleteAll", "Delete All Masks", true, StackAction::DeleteAll { photo });
    chosen
}

fn compact_kind(row: &ComponentRow, text: &Labels) -> String {
    match row.kind {
        MaskKind::Linear | MaskKind::Radial | MaskKind::ColorRange | MaskKind::LuminanceRange => text.text(row.kind.compact_label()).to_owned(),
        _ => text.text(row.kind_label).to_owned(),
    }
}

fn row_kind(layer: &lightcraft_workspace_api::masking::MaskLayer, text: &Labels) -> Option<String> {
    layer.components.first().map(|row| compact_kind(row, text))
}

fn mask_title(layer: &lightcraft_workspace_api::masking::MaskLayer, text: &Labels) -> String {
    if layer.name == format!("Mask {}", layer.id) {
        let label = if text.text("Masking") == text.text("Masks") { text.text("Masks") } else { text.text("Mask") };
        format!("{label} {}", layer.id)
    } else {
        layer.name.clone()
    }
}

/// Render the "Intersect with part" menu for a people mask with no part yet.
fn person_part_menu(ui: &mut Ui, photo: lightcraft_workspace_api::PhotoRef, parts: &[PersonPart], text: &Labels, out: &mut Vec<CreateAction>) {
    let button = text_button::show(ui, "maskPeoplePart", text.text("Intersect with part"), false);
    if measuring(ui) {
        return;
    }
    Menu::new(text.text("Intersect with part").to_owned())
        .id_salt(("mask-people-part", photo))
        .opened_by(&button.response, craft::ui::contract::Trigger::Click)
        .show(ui, |ui, _| {
            for part in parts {
                let item =
                    MenuItem::new(text.text(part.label).to_owned()).id_salt(("mask-people-part-item", part.key)).enabled(ui.is_enabled()).show(ui);
                if !measuring(ui) && ui.is_enabled() && item.ran {
                    out.push(CreateAction::AddComponent {
                        photo,
                        op: MaskOp::Intersect,
                        kind: lightcraft_workspace_api::masking::CreateKind::People,
                        part: Some(part.key.to_owned()),
                        surface: Surface::Classic,
                    });
                }
            }
        });
}

struct ClassicComponents<'a> {
    stack: &'a MaskStack,
    layer: &'a MaskLayer,
    creation: &'a CreationModel,
    adjustments: Option<&'a Adjustments>,
    parts: &'a [PersonPart],
    range_ui: RangeUi,
    text: &'a Labels,
}

fn classic_components(
    ui: &mut Ui,
    view: ClassicComponents<'_>,
    renaming_component: &mut Option<(u32, usize, String)>,
    out: &mut StackOut,
    host: &mut dyn MaskingHost,
) {
    let ClassicComponents { stack, layer, creation, adjustments, parts, range_ui, text } = view;
    let t = Tokens::get(ui.ctx());
    let live = !measuring(ui);
    let mut component_out = ComponentOut::default();
    egui::Frame::NONE.inner_margin(egui::Margin { left: 24, right: 22, top: 8, bottom: 8 }).show(ui, |ui| {
        for (i, component) in layer.components.iter().enumerate() {
            let row = ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                paint(ui.painter(), r, kind_icon(component.kind), t.text_label);
                let op = match component.op {
                    MaskOp::Add => "",
                    MaskOp::Subtract => "− ",
                    MaskOp::Intersect => {
                        let (r, _) = ui.allocate_exact_size(vec2(8.0, 16.0), Sense::hover());
                        intersect_mark(ui.painter(), r, ui.visuals().text_color());
                        ""
                    }
                };
                if let Some((_, _, name)) = renaming_component.as_mut().filter(|(mid, k, _)| *mid == layer.id && *k == i) {
                    let widget = format!("componentRename:{i}");
                    let r = text_field::TextField::singleline(&widget, name)
                        .width((ui.available_width() - 30.0).max(1.0))
                        .select_on_focus(true)
                        .show(ui, text_field::Options::default());
                    if live && !r.editing && r.ending.is_none() {
                        text_field::focus_id(ui.ctx(), r.response.id);
                    }
                    if r.cancelled() {
                        *renaming_component = None;
                    } else if r.committed() {
                        let value = name.trim().to_owned();
                        *renaming_component = None;
                        if Some(&value) != component.name.as_ref()
                            && let Some(target) = stack.component_target(layer.id, i)
                        {
                            out.stack.push(StackAction::RenameComponent { target, name: value });
                        }
                    }
                    return;
                }
                let label = component_label(component, text);
                let inverted = if component.invert { text.text(" (inverted)") } else { "" };
                let display = format!("{op}{label}{inverted}");
                let room = (ui.available_width() - text_button::size(ui, "…") - ui.spacing().item_spacing.x).max(0.0);
                let ink = ui.visuals().text_color();
                let galley = one_line(ui.painter(), &display, egui::TextStyle::Body.resolve(ui.style()), ink, room);
                let (_, name_rect) = ui.allocate_space(galley.size());
                let resp = Hit::new(&format!("component:{i}"), display.clone()).show_at(ui, name_rect);
                ui.painter().galley(name_rect.min, galley, ink);
                if live
                    && resp.double_clicked()
                    && let Some(target) = stack.component_target(layer.id, i)
                {
                    out.stack.push(StackAction::BeginComponentRename { target, label: label.clone() });
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let more = text_button::show_face(ui, &format!("componentMenu{i}"), "…", false, text_button::Face::Quiet)
                        .on_hover_text(text.text("Component options"));
                    component_row_popup(
                        ui,
                        PopupOpener::Both(&resp.response, &more.response),
                        &ComponentContext { stack, layer, creation, surface: Surface::Classic, text },
                        component,
                        &mut component_out,
                    );
                });
            });
            if live && ui.rect_contains_pointer(row.response.rect) {
                host.hover_mask(layer.id);
            }
            if let Some(model) = adjustments
                && let Some(component_model) = model.components.get(i)
            {
                if let ComponentShape::People { parts: component_parts, has_seg: true } = &component_model.shape
                    && component_parts.is_empty()
                {
                    person_part_menu(ui, model.header.photo, parts, text, &mut out.create);
                } else {
                    let shown = range::range_controls(ui, model, i, range_ui, text);
                    out.adjustments.extend(shown.actions);
                    out.focus.extend(shown.focus);
                }
            }
        }
        ui.add_space(6.0);
        classic_actions_row(ui, stack, layer, creation, text, &mut component_out);
    });
    out.stack.extend(component_out.stack);
    out.create.extend(component_out.create);
}

struct LayerRow<'a> {
    stack: &'a MaskStack,
    layer: &'a MaskLayer,
    index: usize,
    count: usize,
    text: &'a Labels,
}

fn workbench_layer(
    ui: &mut Ui,
    row: LayerRow<'_>,
    renaming_mask: &mut Option<(u32, String)>,
    host: &mut dyn MaskingHost,
    out: &mut StackOut,
) -> Rect {
    let LayerRow { stack, layer, index, count, text } = row;
    let t = Tokens::get(ui.ctx());
    let live = !measuring(ui);
    let palette = crate::theme::palette(ui, &t);
    let tool_layer = lightcraft_workspace_api::tools::Layer {
        id: layer.id,
        name: &layer.name,
        visible: layer.visible,
        inverted: layer.inverted,
        selected: layer.selected,
        count: layer.components.len(),
    };
    if let Some((_, name)) = renaming_mask.as_mut().filter(|(id, _)| *id == layer.id) {
        let r = ui.available_rect_before_wrap();
        let widget = format!("maskRename:{}", layer.id);
        let shown = text_field::TextField::singleline(&widget, name)
            .width(ui.available_width())
            .label(text.text("Rename…"))
            .select_on_focus(true)
            .show(ui, text_field::Options::default());
        if live && !shown.editing && shown.ending.is_none() {
            text_field::focus_id(ui.ctx(), shown.response.id);
        }
        if let Some(ending) = shown.ending {
            let value = name.trim().to_owned();
            *renaming_mask = None;
            if ending != text_field::Ending::Escape && !value.is_empty() && value != layer.name {
                out.stack.push(StackAction::Rename { photo: stack.photo, mask: layer.id, name: value });
            }
        }
        return Rect::from_min_size(r.min, vec2(r.width(), 24.0));
    }
    let full = tools::layer_background(ui, &palette, tool_layer);
    let width = full.width();
    let title = mask_title(layer, text);
    let kind = row_kind(layer, text);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (r, resp) = ui.allocate_exact_size(vec2(width - 56.0, 42.0), Sense::click());
        announce_selected(&resp, title.clone(), layer.selected);
        if live {
            register_response(format!("mask:{}", layer.id), r, &resp);
        }
        let well = Rect::from_center_size(pos2(r.left() + 30.0, r.center().y), vec2(44.0, 31.0));
        ui.painter().rect_filled(well, 2.0, Color32::BLACK);
        if ui.is_rect_visible(well) {
            if let Some((texture, size)) = live.then(|| host.matte_preview(ui, well, layer.id)).flatten() {
                let dest = Rect::from_center_size(well.center(), size * (well.width() / size.x.max(1.0)).min(well.height() / size.y.max(1.0)));
                ui.painter().image(texture, dest, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            } else {
                let icon = layer.components.first().map_or(Icon::Mask, |component| kind_icon(component.kind));
                paint(ui.painter(), Rect::from_center_size(well.center(), vec2(18.0, 18.0)), icon, Color32::LIGHT_GRAY);
            }
        }
        let (name_rect, ink) = tools::layer_caption(ui, &palette, r, tool_layer, &title, kind.as_deref());
        if live {
            crate::form::register(ui, format!("maskName:{}", layer.id), name_rect);
        }
        if layer.inverted {
            paint(ui.painter(), Rect::from_center_size(pos2(r.right() - 12.0, r.center().y), vec2(14.0, 14.0)), Icon::Invert, ink);
        }
        if resp.has_focus() {
            ui.painter().rect_stroke(r, egui::CornerRadius::same(4), Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
        }
        if live && resp.clicked() {
            if !layer.selected {
                out.stack.push(StackAction::Select { photo: stack.photo, mask: layer.id });
            }
            out.stack.push(StackAction::ClearFocus { photo: stack.photo });
        }
        if live && resp.double_clicked() {
            out.stack.push(StackAction::BeginRename { photo: stack.photo, mask: layer.id, name: layer.name.clone() });
        }
        if live && !carrying(ui.ctx()) {
            Menu::context(title.clone(), &resp).id_salt(("mask-context-menu", layer.id)).show(ui, |ui, _| {
                if let Some(action) = mask_menu(ui, stack, layer, index, count, text) {
                    out.stack.push(action);
                }
            });
        }
        let _ = resp.on_hover_text(&title);
        let eye = icon_button::show(
            ui,
            &format!("layerEye:{}", layer.id),
            if layer.visible { Icon::Eye } else { Icon::EyeOff },
            vec2(27.0, 26.0),
            false,
            true,
            if layer.visible { text.text("Hide mask") } else { text.text("Show mask") },
        );
        if live {
            register_response(format!("maskVisible:{}", layer.id), eye.response.rect, &eye.response);
        }
        if live && eye.clicked() {
            out.stack.push(StackAction::ToggleVisible { photo: stack.photo, mask: layer.id });
        }
        let more = icon_button::show(ui, &format!("maskMenu:{}", layer.id), Icon::More, vec2(27.0, 26.0), false, true, text.text("Mask options"));
        egui::Popup::menu(&more.response).show(|ui| {
            if let Some(action) = mask_menu(ui, stack, layer, index, count, text) {
                out.stack.push(action);
            }
        });
    });
    full
}

fn selection_controls(ui: &mut Ui, view: &mut WorkbenchBrowser<'_>, text: &Labels, out: &mut StackOut) {
    let Some(layer) = view.stack.selected() else { return };
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(9, 8)).show(ui, |ui| {
        let mut component_out = ComponentOut::default();
        super::components::actions_bar(ui, layer, view.creation, text, &mut component_out);
        let described = creation::describe_field(ui, view.creation, &mut *view.describe, false, text);
        out.create.extend(described.actions);
        out.create.append(&mut component_out.create);
        ui.add_space(6.0);
        component_bar(
            ui,
            super::components::ComponentBar {
                stack: view.stack,
                layer,
                creation: view.creation,
                renaming: &mut *view.renaming_component,
                focused: view.focused,
                brush_active: view.brush_active,
                text,
                host: &mut *view.host,
                out: &mut component_out,
            },
        );
        out.stack.extend(component_out.stack);
        out.create.extend(component_out.create);
        for (i, _component) in layer.components.iter().enumerate() {
            if view.focused.map_or(layer.components.len() == 1, |index| index == i) {
                ui.push_id(("range", layer.id, i), |ui| {
                    if let Some(model) = view.adjustments
                        && let Some(component_model) = model.components.get(i)
                    {
                        if let ComponentShape::People { parts: component_parts, has_seg: true } = &component_model.shape
                            && component_parts.is_empty()
                        {
                            person_part_menu(ui, model.header.photo, view.parts, text, &mut out.create);
                        } else {
                            let shown = range::range_controls(ui, model, i, view.range, text);
                            out.adjustments.extend(shown.actions);
                            out.focus.extend(shown.focus);
                        }
                    }
                });
            }
        }
    });
    if view.brush_active {
        panel::divider(ui);
        if let Some(brush) = view.brush {
            let shown = brush::settings(ui, brush, text);
            out.brush.extend(shown.actions);
            out.focus.extend(shown.focus);
        }
    }
    let index = view.focused.or_else(|| (layer.components.len() == 1).then_some(0));
    if let Some(i) = index
        && layer.components.get(i).is_some_and(|component| component.kind == MaskKind::Radial)
        && let Some(model) = view.radial
    {
        let shown = range::radial_feather(ui, model, i, text);
        out.adjustments.extend(shown.actions);
        out.focus.extend(shown.focus);
    }
}

fn compact_overlay(ui: &mut Ui, overlay: &Overlay, active: bool, text: &Labels, host: &mut dyn MaskingHost, out: &mut StackOut) {
    let mut pins = |ui: &mut Ui| host.pins_extra(ui);
    let shown = overlay::compact(ui, overlay, active, text, &mut pins);
    out.overlay.extend(shown.actions);
    out.focus.extend(shown.focus);
}

fn browser_contents(ui: &mut Ui, view: &mut WorkbenchBrowser<'_>, text: &Labels, out: &mut StackOut) {
    let count = view.stack.masks.len();
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(9, 8)).show(ui, |ui| {
        let people_present = view.people.is_some();
        let creation_model = view.creation;
        let describe = &mut *view.describe;
        let people = view.people;
        let mut highlight = view.highlight.take();
        if people_present {
            let mut values: Option<(f64, f64)> = None;
            let mut extra = |ui: &mut Ui, emitted: &mut Emitted<CreateAction>| {
                if let Some((model, textures)) = people {
                    emitted.actions.extend(people_picker(ui, model, textures, text).actions);
                }
                if let Some(highlight) = highlight.take() {
                    let shown = highlight_review(ui, highlight, text);
                    emitted.actions.extend(shown.actions);
                    if let Some(pair) = shown.values {
                        values = Some(pair);
                    }
                }
            };
            let status = creation::creation_status(ui, creation_model, describe, text, &mut extra);
            out.create.extend(status.actions);
            out.highlight = values;
        } else if let Some(highlight) = highlight.take() {
            let shown = highlight_review(ui, highlight, text);
            out.create.extend(shown.actions);
            out.highlight = shown.values;
        } else {
            let restore = ui.ctx().data_mut(|data| data.remove_temp::<bool>(egui::Id::unique("mask-highlight-return-to-picker"))).unwrap_or(false);
            let picker = creation::workbench_picker(ui, count, creation_model, text, restore);
            out.create.extend(picker.actions);
            let status = creation::creation_status(ui, creation_model, describe, text, &mut |_, _| {});
            out.create.extend(status.actions);
        }
    });
    if view.stack.masks.is_empty() {
        return;
    }
    panel::divider(ui);
    let prev = ui.make_persistent_id("mask-selection");
    let selected = (view.stack.photo, view.stack.active_mask);
    let reveal = ui.data_mut(|data| {
        let old = data.get_temp::<(lightcraft_workspace_api::PhotoRef, Option<u32>)>(prev);
        data.insert_temp(prev, selected);
        old != Some(selected)
    });
    let height = if view.side { (ui.ctx().content_rect().height() * 0.32).clamp(129.0, 430.0) } else { 145.0 };
    egui::ScrollArea::vertical().id_salt(("masks", view.stack.photo)).auto_shrink([false, true]).max_height(height.max(45.0)).show(ui, |ui| {
        for (index, layer) in view.stack.masks.iter().enumerate() {
            ui.push_id(("mask", layer.id), |ui| {
                let r = workbench_layer(
                    ui,
                    LayerRow { stack: view.stack, layer, index, count: view.stack.masks.len(), text },
                    &mut *view.renaming_mask,
                    &mut *view.host,
                    out,
                );
                if reveal && Some(layer.id) == selected.1 {
                    ui.scroll_to_rect(r, None);
                }
                panel::divider(ui);
            });
        }
    });
    selection_controls(ui, view, text, out);
    if !view.side {
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(12, 5)).show(ui, |ui| {
            if let Some(overlay) = view.overlay {
                let selected = view.stack.selected().is_some();
                compact_overlay(ui, overlay, selected, text, view.host, out);
            }
        });
    }
}

/// Draw the Craftone workbench browser (side pane or the full panel's stack block).
pub fn workbench_browser(ui: &mut Ui, mut view: WorkbenchBrowser<'_>, text: &Labels) -> StackOut {
    let t = Tokens::get(ui.ctx());
    let mut out = StackOut::default();
    ui.spacing_mut().item_spacing.y = 0.0;
    if view.side && !view.stack.masks.is_empty() {
        egui::Panel::bottom("mask-view").exact_size(46.0).frame(egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin::symmetric(9, 9))).show(
            ui,
            |ui| {
                if let Some(overlay) = view.overlay {
                    let selected = view.stack.selected().is_some();
                    compact_overlay(ui, overlay, selected, text, view.host, &mut out);
                }
            },
        );
    }
    if view.side {
        egui::ScrollArea::vertical().id_salt(("mask-tools", view.stack.photo)).auto_shrink([false, false]).show(ui, |ui| {
            browser_contents(ui, &mut view, text, &mut out);
        });
    } else {
        browser_contents(ui, &mut view, text, &mut out);
    }
    out
}
