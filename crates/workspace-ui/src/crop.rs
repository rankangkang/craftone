//! Crop and Geometry surfaces: aspect picker, straighten controls, composition overlays,
//! Upright and Geometry scalar rows.
use craft::behavior::{EditEvent, NumberCodec, Reader};
use craft::ui::buttons::Button;
use craft::ui::contract::overlay::{Dismiss, Outside};
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _};
use craft::ui::controls::disclosure::DisclosureGlyph;
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::popover::Popover;
use craft::ui::text::{NumberField, TextField};
use egui::{Id, RichText, Ui, vec2};
use lightcraft_workspace_api::crop::{
    self, ASPECT_PRESETS, Action, AspectValue, Crop, CropEdit, CropGeometry, CropOverlay, CropStyle, GeometryControl, Upright,
};

use crate::{
    checkbox, form,
    labels::Labels,
    panel,
    registry::{register, register_response, take_escape},
    slider::{self, Context, SliderOut},
    text_button,
    theme::Tokens,
    value_menu,
};

/// The strings painted by the Crop and Geometry surfaces.
pub const KEYS: &[&str] = &[
    "Crop",
    "Aspect Ratio",
    "Free",
    "Original",
    "1 × 1",
    "4 × 5 / 8 × 10",
    "8.5 × 11",
    "5 × 7",
    "2 × 3 / 4 × 6",
    "4 × 3",
    "16 × 9",
    "16 × 10",
    "Custom",
    "Width",
    "Height",
    "Apply",
    "Lock",
    "Locked",
    "Size",
    "Rotate Left",
    "Rotate Right",
    "Flip H",
    "Flip V",
    "Swap Aspect (X)",
    "Reset",
    "Angle",
    "Straighten Tool",
    "Drag along the horizon; double-click for Auto",
    "Auto",
    "Overlay",
    "Thirds",
    "Grid",
    "Golden Ratio",
    "Diagonal",
    "Triangle",
    "Spiral",
    "None",
    "Flip Overlay (⇧O)",
    "Style",
    "Rotate photo",
    "Rotate frame",
    "Geometry",
    "Perspective Correction",
    "Off",
    "Guided",
    "Level",
    "Vertical",
    "Horizontal",
    "Rotate",
    "Aspect",
    "Scale",
    "Offset X",
    "Offset Y",
    "Straighten",
    "Full",
    "Update",
    "Draw Guides",
    "Clear Guides",
    "{} of 4 guides — drag along lines that should be vertical or horizontal.",
    "Constrain Crop",
];

/// The angle drag state the host keeps across passes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Interaction {
    pub angle_owned: bool,
    /// Whether the Angle field (rather than the Straighten slider) began the drag.
    pub angle_field: bool,
    pub angle_from: Option<CropGeometry>,
}

/// Typed actions emitted by one pass of the Crop panel, plus slider focus roots.
#[derive(Default)]
pub struct Output {
    pub actions: Vec<Action>,
    pub focus: Vec<Id>,
    /// The angle drag state after this pass, for the host to keep for the next one.
    pub interaction: Interaction,
}

fn real(ui: &Ui) -> bool {
    !form::measuring(ui)
}

fn angle_value(spec: &lightcraft_workspace_api::edit::Slider, value: f64) -> f64 {
    (value.clamp(spec.parameter.min, spec.parameter.max) * 100.0).round() / 100.0
}

/// The aspect field keeps its public locator; the SDK owner is stable for this photo.
fn aspect_field(ui: &mut Ui, owner: u64, widget: &str, label: &str, value: &mut String) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(46.0, 24.0), egui::Sense::hover());
    let out =
        TextField::new(label.to_owned(), Bind::bound(value)).id_salt(("crop-custom-field", owner, widget)).limit(None).submits().show_at(ui, rect);
    if real(ui) {
        register_response(widget, out.response.rect, &out.response);
        if out.escaped {
            take_escape(ui.ctx());
        }
    }
    real(ui) && ui.is_enabled() && out.submitted
}

/// The Custom row of the aspect menu: two number fields and an Apply button.
fn custom_aspect(ui: &mut Ui, owner: u64, text: &Labels) -> Option<AspectValue> {
    let key = Id::unique(("crop-custom-aspect", owner));
    let (mut width, mut height): (String, String) = ui.data(|data| data.get_temp(key)).unwrap_or_else(|| ("3".into(), "2".into()));
    let mut apply = false;
    ui.horizontal(|ui| {
        ui.label(text.text("Custom"));
        apply |= aspect_field(ui, owner, "field:cropCustomW", text.text("Width"), &mut width);
        ui.label("×");
        apply |= aspect_field(ui, owner, "field:cropCustomH", text.text("Height"), &mut height);
        let go = Button::new(text.text("Apply").to_owned()).id_salt(("crop-custom-apply", owner)).show(ui);
        if real(ui) {
            register_response("button:cropCustomApply", go.response.rect, &go.response);
            apply |= go.clicked();
        }
    });
    if !real(ui) || !ui.is_enabled() {
        return None;
    }
    ui.data_mut(|data| data.insert_temp(key, (width.clone(), height.clone())));
    if apply && let Some([width, height]) = crop::parse_custom_aspect(&width, &height) {
        return Some(AspectValue::Custom { width, height });
    }
    None
}

/// The aspect preset/custom popover. A valid pick closes it; an invalid custom value stays open.
pub fn aspect_picker(ui: &mut Ui, owner: u64, current: &str, enabled: bool, text: &Labels) -> Option<AspectValue> {
    let face = Button::new(text.text("Aspect Ratio").to_owned())
        .painted(text.text(current).to_owned())
        .trailing_icon(DisclosureGlyph::dropdown())
        .id_salt(("crop-aspect", owner))
        .enabled(enabled)
        .show(ui);
    if !real(ui) {
        return None;
    }
    register_response("dropdown:cropAspect", face.response.rect, &face.response);
    let pass = ui.ctx().cumulative_pass_nr();
    let slot = face.response.id.with("menu-open");
    let mut open = ui
        .data(|data| data.get_temp::<(u64, bool)>(slot))
        .filter(|(last, _)| *last == pass || last.checked_add(1) == Some(pass))
        .is_some_and(|(_, open)| open)
        && enabled
        && ui.is_enabled();
    if enabled && ui.is_enabled() && face.clicked() {
        open = !open;
    }
    let mut picked = None;
    let body_interactive = open;
    Popover::new(text.text("Aspect Ratio").to_owned(), Bind::bound(&mut open))
        .id_salt(("crop-aspect-menu", owner))
        .opened_by(&face.response)
        .dismiss(Dismiss::new().outside(Outside::Absorb))
        .overlay(|overlay| overlay.focus(craft::ui::runtime::focus::FocusPolicy::MENU))
        .show(ui, |ui, cx| {
            if !body_interactive {
                ui.disable();
            }
            Menu::inline(text.text("Aspect Ratio").to_owned()).id_salt(("crop-aspect-presets", owner)).values().show(ui, |ui, _| {
                for (label, value) in ASPECT_PRESETS {
                    let item = MenuItem::new(text.text(label).replace('&', "&&"))
                        .id_salt(("crop-aspect-preset", owner, value))
                        .entry_checked(current == label)
                        .keep_open(true)
                        .show(ui);
                    if real(ui) {
                        register_response(format!("button:cropAspect-{value}"), item.response.rect, &item.response);
                        if ui.is_enabled() && item.ran {
                            picked = Some(match value {
                                "free" => AspectValue::Free,
                                "original" => AspectValue::Original,
                                _ => AspectValue::Preset(value),
                            });
                        }
                    }
                }
            });
            ui.separator();
            if let Some(custom) = custom_aspect(ui, owner, text) {
                picked = Some(custom);
            }
            if picked.is_some() {
                cx.request_close();
            }
        });
    ui.data_mut(|data| data.insert_temp(slot, (pass, open)));
    if enabled && ui.is_enabled() { picked } else { None }
}

/// Draw the angle slider and map its interaction summary onto straighten actions.
fn angle_slider(ui: &mut Ui, model: &Crop, context: Context, text: &Labels, output: &mut Output) {
    let out = slider::row(ui, &model.angle, true, Id::NULL, None, context, text);
    if let Some(focus) = out.focus {
        output.focus.push(focus);
    }
    let current = model.geometry.angle;
    let owned = output.interaction.angle_owned && !output.interaction.angle_field;
    if out.cancel {
        if owned {
            output.actions.push(Action::Straighten(
                CropEdit::slider(model.photo, GeometryControl::Angle, lightcraft_workspace_api::edit::EditPhase::Cancel, current)
                    .from(output.interaction.angle_from),
            ));
            output.interaction.angle_owned = false;
            output.interaction.angle_from = None;
        }
        return;
    }
    let mut from = output.interaction.angle_from;
    if out.begin && out.end {
        if let Some(value) = out.value {
            output.actions.push(Action::Straighten(CropEdit::slider(
                model.photo,
                GeometryControl::Angle,
                lightcraft_workspace_api::edit::EditPhase::Set,
                value,
            )));
        } else {
            let begin = CropEdit::slider(model.photo, GeometryControl::Angle, lightcraft_workspace_api::edit::EditPhase::Begin, current);
            let end = CropEdit::slider(model.photo, GeometryControl::Angle, lightcraft_workspace_api::edit::EditPhase::End, current);
            output.actions.push(Action::Straighten(begin));
            output.actions.push(Action::Straighten(end));
        }
        output.interaction.angle_owned = false;
        output.interaction.angle_from = None;
        return;
    }
    if out.begin {
        output.actions.push(Action::Straighten(CropEdit::slider(
            model.photo,
            GeometryControl::Angle,
            lightcraft_workspace_api::edit::EditPhase::Begin,
            current,
        )));
        from = Some(model.geometry);
        output.interaction.angle_owned = true;
        output.interaction.angle_field = false;
        output.interaction.angle_from = from;
    }
    if let Some(value) = out.value {
        let phase = if out.end { lightcraft_workspace_api::edit::EditPhase::Commit } else { lightcraft_workspace_api::edit::EditPhase::Live };
        output.actions.push(Action::Straighten(CropEdit::slider(model.photo, GeometryControl::Angle, phase, value).from(from)));
    } else if out.end {
        output.actions.push(Action::Straighten(CropEdit::slider(
            model.photo,
            GeometryControl::Angle,
            lightcraft_workspace_api::edit::EditPhase::End,
            current,
        )));
    }
    if out.end {
        output.interaction.angle_owned = false;
        output.interaction.angle_from = None;
    }
}

/// The exact-angle field: a held scrub is one interaction; typing applies once on Return/blur.
fn angle_field(ui: &mut Ui, model: &Crop, context: Context, text: &Labels, output: &mut Output) {
    let spec = model.angle.parameter;
    let current = model.geometry.angle;
    let real_pass = real(ui);
    let number_spec = spec;
    let codec = NumberCodec::new(Reader::new(), 2)
        .fixed()
        .explicit_plus()
        .parse_with(move |text| slider::typed(number_spec, text.trim().trim_end_matches('°')));
    panel::padded(ui, context.workspace, |ui| {
        ui.horizontal(|ui| {
            ui.label(text.text("Angle"));
            let shown = NumberField::new(text.text("Angle").to_owned(), Bind::given(Some(current)).reset(Some(spec.default)))
                .id_salt(("cropAngleField", model.photo.id))
                .range(spec.min..=spec.max)
                .step(spec.step)
                .scrub_step(0.05)
                .commit_decimals(2)
                .fixed_decimals(2)
                .unit("°".to_owned())
                .codec(codec)
                .show(ui);
            if real_pass {
                register_response("cropAngleField", shown.response.rect, &shown.response);
            }
            if !real_pass || !ui.is_enabled() {
                return;
            }
            let held = ui.input(|input| input.pointer.primary_down());
            let mut owned = output.interaction.angle_owned && output.interaction.angle_field;
            let mut from = output.interaction.angle_from;
            for event in &shown.events {
                match event {
                    EditEvent::Begin { .. } if held => {
                        output.actions.push(Action::Straighten(CropEdit::field(
                            model.photo,
                            lightcraft_workspace_api::edit::EditPhase::Begin,
                            current,
                        )));
                        owned = true;
                        from = Some(model.geometry);
                        output.interaction.angle_owned = true;
                        output.interaction.angle_field = true;
                        output.interaction.angle_from = from;
                    }
                    EditEvent::Update { value: Some(value), .. } if value.is_finite() && owned => {
                        output.actions.push(Action::Straighten(
                            CropEdit::field(model.photo, lightcraft_workspace_api::edit::EditPhase::Live, angle_value(&model.angle, *value))
                                .from(from),
                        ));
                    }
                    EditEvent::Commit { after, .. } | EditEvent::Set { after, .. } => {
                        let next = after.filter(|value| value.is_finite()).map(|value| angle_value(&model.angle, value));
                        if let Some(next) = next.filter(|next| owned || *next != current) {
                            if owned {
                                output.actions.push(Action::Straighten(
                                    CropEdit::field(model.photo, lightcraft_workspace_api::edit::EditPhase::Commit, next).from(from),
                                ));
                            } else {
                                output.actions.push(Action::Straighten(CropEdit::field(
                                    model.photo,
                                    lightcraft_workspace_api::edit::EditPhase::Direct,
                                    next,
                                )));
                            }
                        } else if owned {
                            output.actions.push(Action::Straighten(CropEdit::field(
                                model.photo,
                                lightcraft_workspace_api::edit::EditPhase::End,
                                current,
                            )));
                        }
                        owned = false;
                        from = None;
                        output.interaction.angle_owned = false;
                        output.interaction.angle_from = None;
                    }
                    EditEvent::Cancel { .. } => {
                        if owned {
                            output.actions.push(Action::Straighten(
                                CropEdit::field(model.photo, lightcraft_workspace_api::edit::EditPhase::Cancel, current).from(from),
                            ));
                        }
                        owned = false;
                        from = None;
                        output.interaction.angle_owned = false;
                        output.interaction.angle_from = None;
                        take_escape(ui.ctx());
                        if let Some(rec) = craft::ui::runtime::focus::focused_rec(ui.ctx()).filter(|rec| rec.stop.id == shown.response.id) {
                            ui.ctx().memory_mut(|memory| memory.surrender_focus(rec.stop.root));
                        }
                    }
                    _ => {}
                }
            }
        });
    });
}

fn geometry_slider(
    ui: &mut Ui,
    photo: lightcraft_workspace_api::PhotoRef,
    slider: &lightcraft_workspace_api::edit::Slider,
    context: Context,
    text: &Labels,
    output: &mut Output,
) {
    let out: SliderOut = slider::row(ui, slider, true, Id::NULL, None, context, text);
    if let Some(focus) = out.focus {
        output.focus.push(focus);
    }
    let Some(control) = GeometryControl::from_key(slider.parameter.id) else { return };
    let current = slider.parameter.value;
    if out.cancel {
        output.actions.push(Action::Geometry(CropEdit::slider(photo, control, lightcraft_workspace_api::edit::EditPhase::Cancel, current)));
        return;
    }
    if out.begin && out.end {
        if let Some(value) = out.value {
            output.actions.push(Action::Geometry(CropEdit::slider(photo, control, lightcraft_workspace_api::edit::EditPhase::Set, value)));
        } else {
            output.actions.push(Action::Geometry(CropEdit::slider(photo, control, lightcraft_workspace_api::edit::EditPhase::Begin, current)));
            output.actions.push(Action::Geometry(CropEdit::slider(photo, control, lightcraft_workspace_api::edit::EditPhase::End, current)));
        }
        return;
    }
    if out.begin {
        output.actions.push(Action::Geometry(CropEdit::slider(photo, control, lightcraft_workspace_api::edit::EditPhase::Begin, current)));
    }
    if let Some(value) = out.value {
        let phase = if out.end { lightcraft_workspace_api::edit::EditPhase::Commit } else { lightcraft_workspace_api::edit::EditPhase::Live };
        output.actions.push(Action::Geometry(CropEdit::slider(photo, control, phase, value)));
    } else if out.end {
        output.actions.push(Action::Geometry(CropEdit::slider(photo, control, lightcraft_workspace_api::edit::EditPhase::End, current)));
    }
}

/// Draw the complete Crop and Geometry panel.
pub fn panel_view(ui: &mut Ui, model: &Crop, interaction: Interaction, context: Context, text: &Labels) -> Output {
    let t = Tokens::get(ui.ctx());
    let mut output = Output { interaction, ..Output::default() };
    let photo = model.photo;
    let enabled = model.active;
    panel::header(ui, text.text("Crop"));
    panel::padded(ui, context.workspace, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(text.text("Aspect Ratio"));
            if let Some(aspect) = aspect_picker(ui, model.photo.id, &model.aspect_label, enabled, text) {
                output.actions.push(Action::Aspect { photo, aspect });
            }
            let locked = model.aspect.is_some();
            let lock_label = text.text(if locked { "Locked" } else { "Lock" });
            if text_button::show_face(ui, "cropLock", lock_label, locked, text_button::Face::Quiet).clicked() && real(ui) && ui.is_enabled() {
                output.actions.push(Action::Aspect { photo, aspect: AspectValue::Toggle });
            }
        });
        if let Some(size) = &model.size {
            ui.horizontal(|ui| {
                ui.label(text.text("Size"));
                let r = ui.label(RichText::new(size).color(t.text_dim));
                if !form::measuring(ui) {
                    register(ui, "cropSize", r.rect);
                }
            });
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if text_button::show(ui, "cropRotateLeft", text.text("Rotate Left"), false).clicked() && real(ui) && ui.is_enabled() {
                output.actions.push(Action::RotateLeft { photo });
            }
            if text_button::show(ui, "cropRotateRight", text.text("Rotate Right"), false).clicked() && real(ui) && ui.is_enabled() {
                output.actions.push(Action::RotateRight { photo });
            }
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if text_button::show(ui, "cropFlipH", text.text("Flip H"), model.flip_h).clicked() && real(ui) && ui.is_enabled() {
                output.actions.push(Action::FlipHorizontal { photo });
            }
            if text_button::show(ui, "cropFlipV", text.text("Flip V"), model.flip_v).clicked() && real(ui) && ui.is_enabled() {
                output.actions.push(Action::FlipVertical { photo });
            }
            if text_button::show(ui, "cropSwapAspect", text.text("Swap Aspect (X)"), false).clicked() && real(ui) && ui.is_enabled() {
                output.actions.push(Action::SwapAspect { photo });
            }
            if text_button::show_face(ui, "cropReset", text.text("Reset"), false, text_button::Face::Quiet).clicked() && real(ui) && ui.is_enabled() {
                output.actions.push(Action::Reset { photo });
            }
        });
    });
    angle_slider(ui, model, context, text, &mut output);
    angle_field(ui, model, context, text, &mut output);
    panel::padded(ui, context.workspace, |ui| {
        ui.horizontal(|ui| {
            let on = model.straighten_active;
            if text_button::show(ui, "straightenTool", text.text("Straighten Tool"), on)
                .on_hover_text(text.text("Drag along the horizon; double-click for Auto"))
                .clicked()
                && real(ui)
                && ui.is_enabled()
            {
                output.actions.push(Action::ToggleStraightenTool { photo, active: !on });
            }
            if text_button::show(ui, "straightenAuto", text.text("Auto"), false).clicked() && real(ui) && ui.is_enabled() {
                output.actions.push(Action::AutoStraighten { photo });
            }
        });
    });
    let interactive = real(ui) && ui.is_enabled() && model.active;
    panel::padded(ui, context.workspace, |ui| {
        if !interactive {
            ui.disable();
        }
        let overlays = [
            (CropOverlay::Thirds, text.text("Thirds"), "thirds"),
            (CropOverlay::Grid, text.text("Grid"), "grid"),
            (CropOverlay::Golden, text.text("Golden Ratio"), "golden"),
            (CropOverlay::Diagonal, text.text("Diagonal"), "diagonal"),
            (CropOverlay::Triangle, text.text("Triangle"), "triangle"),
            (CropOverlay::Spiral, text.text("Spiral"), "spiral"),
            (CropOverlay::None, text.text("None"), "none"),
        ];
        let picked = ui
            .push_id(("crop-overlay", model.photo.id), |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(text.text("Overlay")).color(t.text_dim));
                    value_menu::value_menu(ui, "cropOverlay", text.text("Overlay"), "", &overlays, model.overlay, None)
                })
                .inner
            })
            .inner;
        if let Some(overlay) = picked
            && interactive
        {
            output.actions.push(Action::SetOverlay { photo, overlay });
        }
        if model.overlay.flips() && text_button::show(ui, "cropOverlayOrient", text.text("Flip Overlay (⇧O)"), false).clicked() && interactive {
            output.actions.push(Action::FlipOverlay { photo });
        }
    });
    panel::padded(ui, context.workspace, |ui| {
        ui.label(text.text("Style"));
        let items: [(&str, &str); 2] = [(text.text("Rotate photo"), "lightroom"), (text.text("Rotate frame"), "photoshop")];
        let active = Some(usize::from(model.style == CropStyle::Photoshop));
        if let Some(index) = panel::segmented(ui, "cropStyle", &items, active, items.len(), context.workspace)
            && real(ui)
            && ui.is_enabled()
            && let Some((_, key)) = items.get(index)
        {
            let style = if *key == "lightroom" { CropStyle::Lightroom } else { CropStyle::Photoshop };
            output.actions.push(Action::SetStyle { photo, style });
        }
    });
    panel::divider(ui);
    panel::header(ui, text.text("Geometry"));
    let real_pass = real(ui);
    panel::padded(ui, context.workspace, |ui| {
        let modes = [
            (Upright::Off, text.text("Off"), "off"),
            (Upright::Auto, text.text("Auto"), "auto"),
            (Upright::Guided, text.text("Guided"), "guided"),
            (Upright::Level, text.text("Level"), "level"),
            (Upright::Vertical, text.text("Vertical"), "vertical"),
            (Upright::Full, text.text("Full"), "full"),
        ];
        let picked = ui
            .horizontal(|ui| {
                ui.label(RichText::new(text.text("Perspective Correction")).color(t.text_dim));
                value_menu::value_menu(ui, "upright", text.text("Perspective Correction"), "", &modes, model.upright, None)
            })
            .inner;
        if let Some(mode) = picked
            && real_pass
            && ui.is_enabled()
        {
            output.actions.push(Action::SetUpright { photo, mode });
        }
        let guided = model.upright == Upright::Guided;
        ui.horizontal_wrapped(|ui| {
            if !guided
                && model.upright != Upright::Off
                && text_button::show(ui, "uprightUpdate", text.text("Update"), false).clicked()
                && real_pass
                && ui.is_enabled()
            {
                output.actions.push(Action::UpdateUpright { photo });
            }
            if guided {
                let drawing = model.drawing_guides;
                if text_button::show(ui, "uprightDraw", text.text("Draw Guides"), drawing).clicked() && real_pass && ui.is_enabled() {
                    output.actions.push(Action::ToggleGuides { photo, drawing: !drawing });
                }
                if model.guides > 0
                    && text_button::show_face(ui, "uprightClear", text.text("Clear Guides"), false, text_button::Face::Quiet).clicked()
                    && real_pass
                    && ui.is_enabled()
                {
                    output.actions.push(Action::ClearGuides { photo });
                }
            }
        });
        if guided {
            let note = text.format("{} of 4 guides — drag along lines that should be vertical or horizontal.", &[("", model.guides.to_string())]);
            ui.label(RichText::new(note).size(11.0).color(t.text_dim));
        }
        ui.add_space(4.0);
        let mut constrain = model.constrain_crop;
        if checkbox::labelled(ui, "check:crop.constrain", text.text("Constrain Crop"), &mut constrain) && real_pass && ui.is_enabled() {
            output.actions.push(Action::SetConstrainCrop { photo, on: constrain });
        }
    });
    for row in &model.geometry_rows {
        geometry_slider(ui, photo, row, context, text, &mut output);
    }
    output
}
