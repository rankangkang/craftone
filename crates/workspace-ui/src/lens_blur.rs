//! Lens Blur controls: Apply, In Focus and shape presets, Find Subject and Brush Refinement.
use craft::behavior::Proposal;
use craft::theme::{Emphasis, Variant, variant::Tone};
use craft::ui::buttons::Button;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::menu::{Menu, MenuItem};
use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use lightcraft_workspace_api::{
    PhotoRef,
    lens_blur::{Action, FocusShape, LensBlur, Tool, Waiting},
};

use crate::{
    form::measuring,
    icons::{Icon, paint},
    labels::Labels,
    progress,
    registry::register_response,
    theme::Tokens,
};

/// User-facing strings owned by the Lens Blur view.
pub const KEYS: &[&str] = &[
    "Apply",
    "Blur what is out of focus, as a wide aperture would",
    "In Focus",
    "Subject",
    "What stays sharp: the photo's subject, or the selection of one of its masks",
    "Shape",
    "Auto",
    "Round",
    "Horizontal",
    "Vertical",
    "Auto: the photo's subject, estimated",
    "Horizontal oval",
    "Vertical oval",
    "Move & Resize",
    "Drag the shape on the photo to move it; drag its side or bottom handle to stretch it. A shape button puts it back in the middle.",
    "Find Subject",
    "Select the subject with AI (SAM 3), starting where the camera focused when the file records it, and keep it in focus",
    "Finding the subject… The first time on a photo takes a while.",
    "The subject wasn't selected. Try Find Subject again, or click it in Masking (M).",
    "Refine it in Masking (M): + → Object adds what was missed, − → Object leaves a part out.",
    "Brush Refinement",
    "Focus",
    "Blur",
    "Reset",
    "Paint what should stay sharp",
    "Paint what should be blurred",
    "Remove the strokes of both brushes",
    "Auto Mask",
    "Paint only areas like the one under the brush",
    "Amount",
    "Size",
    "Feather",
    "Flow",
];

fn shape_label(shape: FocusShape) -> &'static str {
    match shape {
        FocusShape::Auto => "Auto",
        FocusShape::Round => "Round",
        FocusShape::Wide => "Horizontal",
        FocusShape::Tall => "Vertical",
    }
}

fn shape_tooltip(shape: FocusShape) -> &'static str {
    match shape {
        FocusShape::Auto => "Auto: the photo's subject, estimated",
        FocusShape::Round => "Round",
        FocusShape::Wide => "Horizontal oval",
        FocusShape::Tall => "Vertical oval",
    }
}

fn tool_id(tool: Tool) -> &'static str {
    match tool {
        Tool::Shape => "lensBlurShape",
        Tool::FocusBrush => "lensBlurFocus",
        Tool::BlurBrush => "lensBlurBlur",
    }
}

fn button_owner(photo: PhotoRef) -> egui::Id {
    egui::Id::unique(("lens-blur", photo))
}

/// The Apply checkbox. A missing value means the press was speculative or a no-op.
pub fn apply(ui: &mut Ui, photo: PhotoRef, enabled: bool, text: &Labels) -> Option<bool> {
    let label = text.text("Apply").to_owned();
    let tooltip = text.text("Blur what is out of focus, as a wide aperture would").to_owned();
    let control = || Checkbox::new(Bind::given(enabled)).id_salt(("check:lensBlur.enabled", photo)).label(label.clone()).tooltip(tooltip.clone());
    if measuring(ui) {
        let size = control().measure_in(ui, Proposal::Ideal);
        ui.allocate_space(size);
        return None;
    }
    let out = control().show(ui);
    // The SDK puts the label under the same egui owner after measuring the check square.
    let response = ui.ctx().read_response(out.response.id).unwrap_or(out.response);
    register_response("check:lensBlur.enabled", response.rect, &response);
    out.events.committed().copied().filter(|on| ui.is_enabled() && *on != enabled)
}

/// A focus shape's picture in `r`: the oval in its proportions (the largest fills the height), or
/// the subject icon for Auto.
pub fn paint_focus_shape(p: &egui::Painter, r: Rect, shape: FocusShape, colour: Color32) {
    let Some((rx, ry)) = shape.radii() else {
        paint(p, r, Icon::Subject, colour);
        return;
    };
    let k = r.height() / 2.0 / 0.32;
    let (ax, ay) = (rx as f32 * k, ry as f32 * k);
    let c = r.center();
    let pts: Vec<Pos2> = (0..48)
        .map(|i| {
            let a = i as f32 / 48.0 * std::f32::consts::TAU;
            pos2(c.x + ax * a.cos(), c.y + ay * a.sin())
        })
        .collect();
    p.add(egui::Shape::convex_polygon(pts.clone(), colour.gamma_multiply(0.3), Stroke::NONE));
    p.add(egui::Shape::closed_line(pts, Stroke::new(1.5, colour)));
}

fn focus_item(ui: &mut Ui, id: &str, label: &str, selected: bool, enabled: bool, parent_measuring: bool) -> bool {
    let out = MenuItem::new(label.to_owned()).id_salt(id).entry_checked(selected).enabled(enabled && !parent_measuring).show(ui);
    if parent_measuring || measuring(ui) {
        return false;
    }
    register_response(id, out.response.rect, &out.response);
    enabled && ui.is_enabled() && out.ran
}

/// The In Focus value menu alone, as the focus controls' first row.
pub fn focus_menu(ui: &mut Ui, model: &LensBlur, text: &Labels) -> Vec<Action> {
    let t = Tokens::get(ui.ctx());
    let mut pick = None;
    // Key the opener and menu by photo so switching photos closes the menu instead of carrying a held press onto the new one.
    ui.push_id(("lensBlurFocus", model.photo), |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(text.text("In Focus")).font(t.font(13.0)).color(t.text_dim));
            let chosen = model.focus_mask.and_then(|id| model.masks.iter().find(|mask| mask.id == id));
            let auto = model.shape == FocusShape::Auto;
            let none = if auto { text.text("Subject") } else { text.text(shape_label(model.shape)) };
            let shown = chosen.map_or_else(|| none.to_owned(), |mask| mask.name.clone());
            let r = crate::value_menu::dropdown(ui, "lensBlurFocus", &shown, t.font(14.0), t.text_label)
                .on_hover_text(text.text("What stays sharp: the photo's subject, or the selection of one of its masks"));
            let enabled = ui.is_enabled();
            let parent_measuring = measuring(ui);
            if !parent_measuring {
                Menu::new(text.text("In Focus").to_owned())
                    .id_salt(("lensBlurFocus", model.photo))
                    .values()
                    .opened_by(&r.response, Trigger::Click)
                    .show(ui, |ui, _| {
                        if focus_item(ui, "lensBlurFocus:subject", text.text("Subject"), chosen.is_none() && auto, enabled, parent_measuring) {
                            pick = Some(None);
                        }
                        for mask in &model.masks {
                            let selected = chosen.is_some_and(|chosen| chosen.id == mask.id);
                            if focus_item(ui, &format!("lensBlurFocus:mask:{}", mask.id), &mask.name, selected, enabled, parent_measuring) {
                                pick = Some(Some(mask.id));
                            }
                        }
                    });
            }
        });
    });
    if !measuring(ui)
        && ui.is_enabled()
        && let Some(mask) = pick
    {
        vec![Action::SelectFocus { photo: model.photo, mask }]
    } else {
        Vec::new()
    }
}

fn shape_row(ui: &mut Ui, model: &LensBlur, text: &Labels) -> Option<Action> {
    let t = Tokens::get(ui.ctx());
    let real = !measuring(ui);
    let interactive = real && ui.is_enabled();
    let button = |index: usize, shape: FocusShape| {
        Button::new(text.text(shape_label(shape)).to_owned())
            .painted("")
            .id_salt(("lens-blur-shape", model.photo, index))
            .variant(if model.shape == shape { Variant::look(Emphasis::Soft, Tone::Accent) } else { Variant::SECONDARY })
            .enabled(interactive)
            .tooltip(text.text(shape_tooltip(shape)).to_owned())
    };
    ui.label(RichText::new(text.text("Shape")).font(t.font(13.0)).color(t.text_dim));
    let face = FocusShape::ALL
        .into_iter()
        .enumerate()
        .fold(vec2(36.0, 28.0), |size, (index, shape)| size.max(button(index, shape).measure_in(ui, Proposal::Ideal)));
    let width = ui.available_width().min((ui.clip_rect().right() - ui.cursor().left()).max(1.0));
    let columns = if 4.0 * face.x + 12.0 <= width {
        4
    } else if 2.0 * face.x + 4.0 <= width {
        2
    } else {
        1
    };
    let mut action = None;
    for (row, shapes) in FocusShape::ALL.chunks(columns).enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (column, shape) in shapes.iter().copied().enumerate() {
                let (rect, _) = ui.allocate_exact_size(face, Sense::hover());
                if !real {
                    continue;
                }
                let out = button(row * columns + column, shape).show_at(ui, rect);
                register_response(format!("lensBlurShape:{}", shape.key()), out.response.interact_rect, &out.response);
                let selected = model.shape == shape;
                let colour = match (interactive, selected) {
                    (false, _) => t.icon.gamma_multiply(0.4),
                    (true, true) => t.accent,
                    (true, false) => t.icon,
                };
                paint_focus_shape(ui.painter(), out.response.rect.shrink(5.0), shape, colour);
                if interactive && out.clicked() && (!selected || !model.centered) {
                    action = Some(Action::SetShape { photo: model.photo, shape });
                }
            }
        });
    }
    action
}

/// In Focus, the manual shape row and Move & Resize, Find Subject and the waiting notes.
pub fn focus_controls(ui: &mut Ui, model: &LensBlur, text: &Labels) -> Vec<Action> {
    let t = Tokens::get(ui.ctx());
    let mut actions = Vec::new();
    if !measuring(ui) && model.tool == Some(Tool::Shape) && (!model.enabled || model.has_mask || model.shape == FocusShape::Auto) {
        actions.push(Action::SetTool { photo: model.photo, tool: None });
    }
    egui::Frame::NONE.inner_margin(egui::Margin { left: 24, right: 22, top: 6, bottom: 4 }).show(ui, |ui| {
        ui.add_enabled_ui(model.enabled, |ui| {
            actions.extend(focus_menu(ui, model, text));
            if !model.has_mask {
                ui.add_space(4.0);
                if let Some(action) = shape_row(ui, model, text) {
                    actions.push(action);
                }
                if model.shape != FocusShape::Auto {
                    let active = model.tool == Some(Tool::Shape);
                    let r = crate::text_button::show_owned(
                        ui,
                        "lensBlurEditShape",
                        text.text("Move & Resize"),
                        active,
                        button_owner(model.photo),
                    )
                    .on_hover_text(
                        text.text("Drag the shape on the photo to move it; drag its side or bottom handle to stretch it. A shape button puts it back in the middle."),
                    );
                    if !measuring(ui) && ui.is_enabled() && r.clicked() {
                        actions.push(Action::SetTool { photo: model.photo, tool: if active { None } else { Some(Tool::Shape) } });
                    }
                }
            }
            ui.add_space(4.0);
            let find = crate::text_button::show_owned(
                ui,
                "lensBlurFindSubject",
                text.text("Find Subject"),
                false,
                button_owner(model.photo),
            )
            .on_hover_text(text.text(
                "Select the subject with AI (SAM 3), starting where the camera focused when the file records it, and keep it in focus",
            ));
            if !measuring(ui) && ui.is_enabled() && find.clicked() {
                actions.push(Action::FindSubject { photo: model.photo });
            }
            match model.waiting {
                Waiting::Finding => {
                    ui.horizontal(|ui| {
                        progress::spinner(ui, 14.0);
                        ui.label(
                            RichText::new(text.text("Finding the subject… The first time on a photo takes a while.")).size(11.0).color(t.text),
                        );
                    });
                    if !measuring(ui) {
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
                    }
                }
                Waiting::NotSelected => {
                    ui.label(
                        RichText::new(text.text("The subject wasn't selected. Try Find Subject again, or click it in Masking (M)."))
                            .size(11.0)
                            .color(t.text),
                    );
                }
                Waiting::None => {}
            }
            ui.label(
                RichText::new(text.text("Refine it in Masking (M): + → Object adds what was missed, − → Object leaves a part out."))
                    .size(11.0)
                    .color(t.text_dim),
            );
        });
    });
    actions
}

/// Brush Refinement heading and controls: Focus, Blur, Reset and Auto Mask. The four brush value
/// rows stay with the host, which owns the shared brush preferences.
pub fn brush(ui: &mut Ui, model: &LensBlur, text: &Labels) -> Vec<Action> {
    let mut actions = Vec::new();
    crate::basic::subtitle(ui, text.text("Brush Refinement"));
    egui::Frame::NONE.inner_margin(egui::Margin { left: 24, right: 22, top: 0, bottom: 4 }).show(ui, |ui| {
        ui.add_enabled_ui(model.enabled, |ui| {
            ui.horizontal(|ui| {
                for (tool, label, tip) in
                    [(Tool::FocusBrush, "Focus", "Paint what should stay sharp"), (Tool::BlurBrush, "Blur", "Paint what should be blurred")]
                {
                    let active = model.tool == Some(tool);
                    let r = crate::text_button::show_owned(ui, tool_id(tool), text.text(label), active, button_owner(model.photo))
                        .on_hover_text(text.text(tip));
                    if !measuring(ui) && ui.is_enabled() && r.clicked() {
                        actions.push(Action::SetTool { photo: model.photo, tool: if active { None } else { Some(tool) } });
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let r = crate::text_button::show_owned_face(
                        ui,
                        "lensBlurBrushReset",
                        text.text("Reset"),
                        false,
                        crate::text_button::Face::Quiet,
                        button_owner(model.photo),
                    )
                    .on_hover_text(text.text("Remove the strokes of both brushes"));
                    if !measuring(ui) && ui.is_enabled() && r.clicked() && model.painted {
                        actions.push(Action::ResetBrush { photo: model.photo });
                    }
                });
            });
            let label = text.text("Auto Mask").to_owned();
            let tooltip = text.text("Paint only areas like the one under the brush").to_owned();
            let control = || {
                Checkbox::new(Bind::given(model.brush.auto_mask))
                    .id_salt(("lensBlur:autoMask", model.photo))
                    .label(label.clone())
                    .tooltip(tooltip.clone())
            };
            if measuring(ui) {
                let size = control().measure_in(ui, Proposal::Ideal);
                ui.allocate_space(size);
                return;
            }
            let shown = control().show(ui);
            if let Some(on) = shown.events.committed().copied().filter(|on| ui.is_enabled() && *on != model.brush.auto_mask) {
                actions.push(Action::SetAutoMask { photo: model.photo, on });
            }
        });
    });
    // The brushes paint only while the blur is on.
    if !measuring(ui) && !model.enabled && matches!(model.tool, Some(Tool::FocusBrush | Tool::BlurBrush)) {
        actions.push(Action::SetTool { photo: model.photo, tool: None });
    }
    actions
}
