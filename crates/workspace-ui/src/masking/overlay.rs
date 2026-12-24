//! Mask overlay options and the compact workbench overlay strip.
use craft::behavior::{NumberCodec, Proposal, Reader};
use craft::ui::choice::{Checkbox, Swatch};
use craft::ui::contract::{Bind, Entry, Props as _, Show as _};
use craft::ui::pickers::Select;
use craft::ui::text::NumberField;
use craft::ui::value_drag::Slider;
use egui::{Align2, Rect, RichText, Sense, Stroke, Ui, vec2};

use lightcraft_workspace_api::masking::{OVERLAY_COLORS, OVERLAY_OPACITY_SPEC, Overlay, OverlayAction, OverlayMode};

use super::{Emitted, Owner, real, typed_value, words};
use crate::{
    form::measuring,
    icon_button,
    icons::Icon,
    labels::Labels,
    mask_hit::Hit,
    registry::{register_geometry, register_response},
    theme::Tokens,
};

fn register_check(ui: &Ui, id: &str, rect: Rect, response: &egui::Response) {
    if real(ui) {
        register_response(id, rect, response);
    }
}

fn overlay_options(ui: &mut Ui, model: &Overlay, text: &Labels, pins_extra: &mut dyn FnMut(&mut Ui), emitted: &mut Emitted<OverlayAction>) {
    ui.push_id(("mask-overlay-options", model.photo), |ui| overlay_options_inner(ui, model, text, pins_extra, emitted));
}

fn overlay_options_inner(ui: &mut Ui, model: &Overlay, text: &Labels, pins_extra: &mut dyn FnMut(&mut Ui), emitted: &mut Emitted<OverlayAction>) {
    let t = Tokens::get(ui.ctx());
    let real = real(ui);
    let interactive = real && ui.is_enabled();
    let owner = Owner::new(model.photo, 0);

    let shown = model.shown;
    let shown_check = || {
        Checkbox::new(Bind::given(shown))
            .id_salt(("mask-overlay-shown", model.photo))
            .label(text.text("Show Overlay").to_owned())
            .enabled(interactive)
    };
    if measuring(ui) {
        let size = shown_check().measure_in(ui, Proposal::Ideal);
        ui.allocate_space(size);
    } else {
        let out = shown_check().show(ui);
        register_check(ui, "check:maskOverlay", out.response.interact_rect, &out.response);
        if interactive
            && let Some(next) = out.events.committed().copied()
            && next != shown
        {
            emitted.actions.push(OverlayAction::SetShown { photo: model.photo, show: next });
        }
    }

    ui.horizontal(|ui| {
        ui.add(egui::Label::new(RichText::new(text.text("Overlay")).color(t.text_dim)));
        let g = crate::one_line(ui.painter(), text.text(model.mode.label()), t.font(12.5), t.text_label, f32::INFINITY);
        let (id, rect) = ui.allocate_space(vec2(g.size().x + 44.0, g.size().y.max(20.0)));
        let entries: Vec<_> =
            OverlayMode::ALL.into_iter().map(|mode| Entry::new(mode.name().to_owned(), text.text(mode.label()).to_owned())).collect();
        let out = Select::new(text.text("Overlay").to_owned(), Bind::given(model.mode.name().to_owned()), &entries)
            .id(id)
            .enabled(interactive)
            .show_at(ui, rect);
        if real {
            register_response("dropdown:maskOverlayMode", out.response.rect, &out.response);
            if interactive && let Some(mode) = out.events.committed().and_then(|name| OverlayMode::parse(name)) {
                emitted.actions.push(OverlayAction::SetMode { photo: model.photo, mode });
            }
        }
    });

    if model.mode.colored() {
        ui.horizontal(|ui| {
            for color in OVERLAY_COLORS {
                let name = format!("maskOverlayColor:{:02x}{:02x}{:02x}", color[0], color[1], color[2]);
                let label = format!("{} #{:02x}{:02x}{:02x}", text.text("Overlay color"), color[0], color[1], color[2]);
                let clicked = {
                    let (id, rect) = ui.allocate_space(vec2(18.0, 18.0));
                    let rgba = craft::theme::Srgba::rgb(color[0] as f32 / 255.0, color[1] as f32 / 255.0, color[2] as f32 / 255.0);
                    let out = Swatch::new(label, rgba).id(id).selected(model.color == color).enabled(interactive).show_at(ui, rect);
                    if real {
                        register_response(name, out.response.rect, &out.response);
                    }
                    out.clicked
                };
                if interactive && clicked {
                    emitted.actions.push(OverlayAction::SetColor { photo: model.photo, color });
                }
            }
        });
    }

    let spec = OVERLAY_OPACITY_SPEC;
    let enabled = model.mode.colored() && model.shown && ui.is_enabled();
    let w = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(w, t.slider_row_h), Sense::hover());
    let label_rect = Rect::from_min_size(egui::pos2(row.left() + 24.0, row.top() + 4.0), vec2((w - 46.0).max(1.0), 18.0));
    let track_rect = Rect::from_min_max(egui::pos2(row.left() + 24.0, row.top() + 22.0), egui::pos2(row.right() - 22.0, row.top() + 40.0));
    let value_rect = Rect::from_min_max(egui::pos2(label_rect.right() - 64.0, label_rect.top()), label_rect.max);
    let label_hit = Rect::from_min_max(label_rect.min, egui::pos2((value_rect.left() - 4.0).max(label_rect.left()), label_rect.bottom()));
    let id = ui.scope_id().with(spec.id);
    let mut value = model.opacity;
    let caption = text.text("Opacity");
    let reset_name = text.format("Reset {name}", &[("name", caption.to_owned())]);
    let reset_hint = text.format("{name} — double-click to reset it", &[("name", caption.to_owned())]);
    let label = Hit::new("maskOverlayOpacityLabel", reset_name).id(id.with("label")).enabled(real && enabled).show_at(ui, label_hit);
    let label = if enabled && real { label.on_hover_text(reset_hint) } else { label };
    ui.painter().text(label_rect.left_center(), Align2::LEFT_CENTER, caption, t.font(12.5), if enabled { t.text_label } else { t.text_disabled });
    let out = Slider::new(Bind::bound(&mut value).reset(spec.default), spec.min..=spec.max)
        .id(id)
        .label(caption.to_owned())
        .step(spec.step)
        .enabled(enabled && real)
        .show_at(ui, track_rect);
    if real
        && let Some(focus) = craft::ui::runtime::focus::focused_rec(ui.ctx())
        && focus.stop.id == out.response.id
        && !focus.stop.text
    {
        emitted.focus.push(focus.stop.root);
    }
    let number_spec = spec;
    let field = NumberField::new(words(text, "Opacity").value_name, Bind::given(Some(model.opacity)).reset(Some(spec.default)))
        .id(id.with("value"))
        .range(spec.min..=spec.max)
        .step(spec.step)
        .codec(NumberCodec::new(Reader::new(), usize::from(spec.decimals)).parse_with(move |text| typed_value(&number_spec, text)))
        .unit_kind(craft::ui::runtime::env::UnitKind::Percent)
        .unit("%")
        .snap_typed(true)
        .fixed_decimals(usize::from(spec.decimals))
        .commit_decimals(usize::from(spec.decimals))
        .enabled(enabled && real)
        .show_at(ui, value_rect);
    if real {
        register_response("sliderLabel:ui.maskOverlayOpacity", label.rect, &label);
        register_response("slider:ui.maskOverlayOpacity", out.response.rect, &out.response);
        register_response("sliderValue:ui.maskOverlayOpacity", field.response.rect, &field.response);
        register_response("sliderField:ui.maskOverlayOpacity", field.response.rect, &field.response);
        register_geometry(ui.ctx(), "sliderRow:ui.maskOverlayOpacity", row);
        if enabled {
            if label.double_clicked() {
                value = spec.default;
            } else if let Some(Some(next)) = field.events.committed() {
                value = *next;
            }
            if value.is_finite() && (value - model.opacity).abs() > 1e-12 {
                emitted.actions.push(OverlayAction::SetOpacity { photo: model.photo, value });
            }
        }
    }

    let pins = model.pins;
    let checkbox = || Checkbox::new(Bind::given(pins)).id_salt(("mask-pins", owner)).label(text.text("Show Pins").to_owned()).enabled(interactive);
    if measuring(ui) {
        let size = checkbox().measure_in(ui, Proposal::Ideal);
        ui.allocate_space(size);
    } else {
        let out = checkbox().show(ui);
        register_check(ui, "check:maskPins", out.response.interact_rect, &out.response);
        if interactive
            && let Some(next) = out.events.committed().copied()
            && next != pins
        {
            emitted.actions.push(OverlayAction::SetPins { photo: model.photo, show: next });
        }
    }
    if model.pins {
        pins_extra(ui);
    }
}

/// Classic full-width overlay options: mode, preset colors, opacity and pins.
pub fn classic(ui: &mut Ui, model: &Overlay, text: &Labels, pins_extra: &mut dyn FnMut(&mut Ui)) -> Emitted<OverlayAction> {
    let mut emitted = Emitted::default();
    overlay_options(ui, model, text, pins_extra, &mut emitted);
    if measuring(ui) {
        emitted.actions.clear();
        emitted.focus.clear();
    }
    emitted
}

fn popup_options(
    ui: &mut Ui,
    response: &egui::Response,
    model: &Overlay,
    text: &Labels,
    pins_extra: &mut dyn FnMut(&mut Ui),
    emitted: &mut Emitted<OverlayAction>,
) {
    if measuring(ui) {
        return;
    }
    egui::Popup::from_toggle_button_response(response).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(290.0);
        ui.spacing_mut().item_spacing.y = 4.0;
        overlay_options(ui, model, text, pins_extra, emitted);
    });
}

/// Compact workbench overlay strip. `active` selects the selected mask's effective visibility.
pub fn compact(ui: &mut Ui, model: &Overlay, active: bool, text: &Labels, pins_extra: &mut dyn FnMut(&mut Ui)) -> Emitted<OverlayAction> {
    let mut emitted = Emitted::default();
    let t = Tokens::get(ui.ctx());
    let live = real(ui);
    let interactive = live && ui.is_enabled();
    let on = if active { model.active_shown } else { model.shown };
    ui.push_id(("mask-overlay-compact", model.photo), |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let mut checked = on;
            let overlay = ui.checkbox(&mut checked, text.text("Overlay")).on_hover_text(text.text("Show overlay (O)"));
            if live {
                register_response("icon:maskOverlay", overlay.rect, &overlay);
            }
            if interactive && overlay.changed() {
                emitted.actions.push(OverlayAction::SetShown { photo: model.photo, show: checked });
            }

            let [r, g, b] = model.color;
            let (rect, chip) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
            let chip = chip.on_hover_text(text.text("Overlay color"));
            ui.painter().rect_filled(rect.shrink(3.0), 2.0, egui::Color32::from_rgb(r, g, b));
            ui.painter().rect_stroke(rect.shrink(2.0), 2.0, Stroke::new(1.0, t.text_dim), egui::StrokeKind::Inside);
            if live {
                register_response("button:maskOverlayColor", rect, &chip);
                popup_options(ui, &chip, model, text, pins_extra, &mut emitted);
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let settings = icon_button::show(ui, "overlaySettings", Icon::Sliders, vec2(28.0, 23.0), false, interactive, text.text("Overlay"));
                if live {
                    popup_options(ui, &settings.response, model, text, pins_extra, &mut emitted);
                }
                let all = icon_button::show(
                    ui,
                    "maskOverlayAll",
                    Icon::Stack,
                    vec2(26.0, 23.0),
                    model.overlay_all,
                    interactive,
                    text.text("Show all overlays"),
                );
                if interactive && all.clicked() {
                    emitted.actions.push(OverlayAction::ToggleAll { photo: model.photo });
                }
                let mut pins = model.pins;
                if ui.available_width() > 86.0 {
                    let pin = ui.checkbox(&mut pins, text.text("Show Pins"));
                    if live {
                        register_response("check:maskPins", pin.rect, &pin);
                    }
                    if interactive && pin.changed() {
                        emitted.actions.push(OverlayAction::SetPins { photo: model.photo, show: pins });
                    }
                }
            });
        });
    });
    if measuring(ui) {
        emitted.actions.clear();
        emitted.focus.clear();
    }
    emitted
}
