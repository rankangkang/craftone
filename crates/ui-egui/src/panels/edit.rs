//! The Edit panel: histogram, the camera, Auto/B&W, profile, and the Light / Color / Effects / Detail / Optics
//! sections, built from the engine's control specs.

use crate::workspace::editing::apply;
use craft::ui::contract::{Bind, Props as _, Show as _};
#[cfg(test)]
use egui::Pos2;
use egui::{Align2, Rect, RichText, Sense, pos2, vec2};
use lightcraft_catalog::PhotoId;
use lightcraft_develop::{ControlSpec, DevelopSettings, Section, Track, controls};
use lightcraft_raster::Histogram;
use lightcraft_workspace_api::edit::Adjustment;
use lightcraft_workspace_api::editor::Editor;
use lightcraft_workspace_ui::develop;
use serde_json::{Value, json};

use crate::LightcraftApp;
use crate::icons::Icon;
use crate::render::Slot;
use crate::state::RightPanel;
use crate::theme::Tokens;
use crate::widgets::{SliderOut, divider, flyout_row, panel_row, slider, text_button};

mod color_controls;
pub(crate) use color_controls::frame_begin as color_frame_begin;
mod basic;
pub(crate) use basic::{scalar_row, words};
mod channel_mixer;
mod color;
mod curve;
mod editors;
mod grading;
mod hdr_flow;
mod header;
mod histogram;
mod lens_blur;
mod lens_profile_picker;
mod light;
mod light_controls;
mod mixer;
mod sliders;
mod value_keys;
mod white_balance;
mod zones;
pub(crate) use value_keys::{slider_command, take_horizontal};

/// The Edit panel's key hooks over host input, in the order that keeps one arrow press from nudging twice: the
/// hovered value readout takes its keys first, then the Light and Color rows' hovered-or-focused ones.
pub(crate) fn prepare_keys(app: &LightcraftApp, ctx: &egui::Context, raw: &mut egui::RawInput) {
    value_keys::prepare_keys(app, ctx, raw);
    if !app.ui.presentation().workspace_controls {
        light_controls::prepare_keys(app, ctx, raw);
        color_controls::prepare_keys(app, ctx, raw);
    }
}

/// Drops a hovered-value nudge that has nothing to land on.
pub(crate) fn guard_value_nudge(app: &LightcraftApp, ctx: &egui::Context) {
    value_keys::guard(app, ctx);
}

use curve::curve_editor;
use grading::grading;
pub(crate) use grading::wheel_pointer_frame_end;
#[cfg(test)]
pub(crate) use grading::{WheelGrab, WheelLock, WheelMods, wheel_pick};
pub(crate) use histogram::histogram;
use histogram::soft_proofing;
use mixer::mixer;
pub(crate) use mixer::{MIXER_ADJUST, MIXER_GROUPS, MIXER_TABS, drop_hidden_mixer_tool};
pub use sliders::{apply_slider_out, sub_title};
pub(crate) use sliders::{control, reload_preview_only};
use sliders::{hdr_row, section};

#[cfg(test)]
fn optics_checkboxes(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId, d: &DevelopSettings) -> bool {
    use lightcraft_workspace_api::optics::Action;
    let photo = lightcraft_workspace_runtime::photos::key(&app.session, id);
    let text = super::optics::labels();
    let picked = lightcraft_workspace_ui::optics::checkboxes(ui, photo, d.optics.remove_ca, d.optics.lens_profile, &text);
    if let Some(ca) = picked.remove_ca
        && let Ok(Some((cmd, params))) = lightcraft_workspace_runtime::optics::command(&app.session, &Action::SetRemoveCa { photo, value: ca })
    {
        let _ = app.run(cmd, params);
    }
    let mut lp = d.optics.lens_profile;
    if let Some(on) = picked.lens_profile {
        lp = on;
        let ok = lightcraft_workspace_runtime::optics::command(&app.session, &Action::SetLensProfile { photo, value: on })
            .ok()
            .flatten()
            .is_some_and(|(cmd, params)| app.run(cmd, params).is_ok());
        // Only a successfully enabled target may enter the existing deferred lookup path.
        if ok && on {
            let ids = lightcraft_workspace_runtime::optics::look_up_ids(&app.session, id);
            app.ui.lens_lookup_ids.extend(ids);
        }
    }
    lp
}

/// One real radio arena owns the complete localized style labels; the engine still owns every edit.
fn vignette_style(
    app: &LightcraftApp,
    ui: &mut egui::Ui,
    owner: PhotoId,
    current: lightcraft_develop::VignetteStyle,
) -> Option<lightcraft_develop::VignetteStyle> {
    use craft::behavior::{NavShape, Proposal};
    use craft::ui::choice::{Radio, RadioGroup};
    use craft::ui::contract::ShowContainer as _;
    use lightcraft_develop::VignetteStyle as V;

    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;

    let styles = [
        (V::HighlightPriority, "Highlight", "highlightPriority"),
        (V::ColorPriority, "Color", "colorPriority"),
        (V::PaintOverlay, "Paint", "paintOverlay"),
    ];
    let active = styles.iter().position(|(style, _, _)| *style == current);
    let real = !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx());
    let interactive = real && ui.is_enabled() && app.runtime().active_photo_id() == Some(owner);
    let picked = egui::Frame::NONE
        .inner_margin(panel_row(ui))
        .show(ui, |ui| {
            if !interactive {
                ui.disable();
            }
            let width = ui.available_width().min((ui.clip_rect().right() - ui.cursor().left()).max(1.0)).max(1.0);
            let cell_width = ((width - 2.0 * gap.inline) / 3.0).max(1.0);
            let mut activated = None;
            let mut body = |ui: &mut egui::Ui, _: &mut craft::ui::contract::BodyCx<'_>| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap.inline;
                    for (index, (_, label, key)) in styles.iter().enumerate() {
                        ui.allocate_ui_with_layout(egui::vec2(cell_width, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.set_min_width(cell_width);
                            ui.set_max_width(cell_width);
                            let response = Radio::new(index as u8)
                                .id_salt(("vignette-style-choice", owner, key))
                                .label(crate::i18n::tr(label).to_owned())
                                .show(ui);
                            if !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx()) {
                                // rect is the mark; the actual SDK interaction rectangle includes its whole label.
                                crate::widgets::register_response(format!("button:vignetteStyle-{key}"), response.interact_rect, &response);
                                // The original action also runs when its current style is genuinely reactivated.
                                // Read that real response, never infer activation from a changed binding or focus.
                                if interactive && response.enabled() && response.clicked() {
                                    activated = Some(index);
                                }
                            }
                        });
                    }
                });
            };
            let selected = active.unwrap_or_default() as u8;
            let child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(ui.cursor().min, egui::vec2(width, f32::INFINITY)))
                    .sizing_pass()
                    .invisible(),
            );
            let size = RadioGroup::new(crate::i18n::tr("Vignette").to_owned(), Bind::given(selected))
                .id_salt(("vignette-style", owner))
                .nav(NavShape::Flat)
                .enabled(interactive)
                .measure_in(&child, Proposal::Ideal, &mut body);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(width, size.y.max(24.0)), egui::Sense::hover());
            if !real {
                // External SDK measurement can use a non-sizing egui Ui. Allocate, but never mount members.
                return None;
            }
            let shown = RadioGroup::new(crate::i18n::tr("Vignette").to_owned(), Bind::given(selected))
                .id_salt(("vignette-style", owner))
                .nav(NavShape::Flat)
                .enabled(interactive)
                .show_at(ui, rect, &mut body);
            shown.output.events.committed().copied().map(usize::from).or(activated)
        })
        .inner;
    if interactive && app.runtime().active_photo_id() == Some(owner) {
        picked.and_then(|index| styles.get(index).map(|(style, _, _)| *style))
    } else {
        None
    }
}

pub fn show(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    value_keys::guard(app, ui.ctx());
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    let workspace = app.ui.presentation().workspace_controls;
    if !workspace {
        light_controls::apply_pending(app, ui);
        color_controls::apply_pending(app, ui.ctx());
    }
    let (d, raw) = if workspace {
        (app.runtime().session().develop_of(id).unwrap_or_default(), false)
    } else {
        lightcraft_workspace_runtime::edit::display_settings(app.runtime_mut().session_mut(), id)
    };

    if app.ui.soft_proof {
        soft_proofing(app, ui, id);
    }
    let reset = header::head(app, ui, id);

    if workspace {
        section(app, ui, &d, "wb", "White Balance", |app, ui, _d| white_balance::panel(app, ui, id));
    }
    section(app, ui, &d, "light", "Light", |app, ui, d| {
        if workspace {
            light::panel(app, ui, id);
            if editors::row(app, ui, id, Editor::Curve) {
                editor(app, ui, id, "curve");
            }
            zones::global(app, ui, id);
            ui.add_space(8.0);
            return;
        }
        hdr_row(app, ui, d, id);
        for &c in develop::LIGHT {
            light_controls::control(app, ui, d, c, true);
        }
        ui.add_space(gap.stack);
        if d.hdr.enabled {
            let open = app.ui.flyout_open("sdrRendition");
            if flyout_row(ui, "sdrRendition", "SDR Rendition", Icon::Sliders, open).clicked() {
                app.ui.toggle_flyout("sdrRendition");
            }
            if open {
                for &c in develop::SDR {
                    control(app, ui, d, c, true);
                }
                ui.add_space(gap.stack);
            }
        }
        if editors::row(app, ui, id, Editor::Curve) {
            editor(app, ui, id, "curve");
        }
        zone_panel(app, ui, d, None);
        ui.add_space(8.0);
    });
    let bw = crate::is_bw(&d);
    section(app, ui, &d, "color", if bw { "Black & White" } else { "Color" }, |app, ui, d| {
        if workspace {
            color::panel(app, ui, id);
            ui.add_space(6.0);
            if editors::row(app, ui, id, Editor::Mixer) {
                editor(app, ui, id, "mixer");
            }
            if editors::row(app, ui, id, Editor::Grading) {
                editor(app, ui, id, "grading");
            }
            ui.add_space(8.0);
            return;
        }
        // White balance row
        let t = crate::theme::Tokens::get(ui.ctx());
        egui::Frame::NONE.inner_margin(egui::Margin { left: 24, right: 22, top: 2, bottom: 2 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(crate::i18n::tr("White Balance")).font(t.font(13.0)).color(t.text_dim));
                color_controls::preset(app, ui, d.wb.mode);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let active = app.ui.tool == "wbPicker";
                    if crate::widgets::icon_button(
                        ui,
                        "wbPicker",
                        Icon::Picker,
                        vec2(28.0, 28.0),
                        active,
                        true,
                        crate::i18n::tr("White Balance Selector (W)"),
                    )
                    .clicked()
                    {
                        if active {
                            app.ui.tool.clear();
                        } else if let Err(e) = app.run("tool.wbPicker", json!({})) {
                            // the same as W: from Compare, Survey or the grid it opens the photo in Detail
                            app.toast(ui.ctx(), e);
                        }
                    }
                });
            });
        });
        color_controls::values(app, ui, d, raw);
        let strength = |app: &mut LightcraftApp, ui: &mut egui::Ui| {
            color_controls::adjustment(app, ui, d, "color.vibrance");
            color_controls::adjustment(app, ui, d, "color.saturation");
        };
        if !bw {
            strength(app, ui);
        }
        ui.add_space(6.0);
        if editors::row(app, ui, id, Editor::Mixer) {
            editor(app, ui, id, "mixer");
        }
        if bw {
            let open = app.ui.flyout_open("bwConversion");
            if flyout_row(ui, "bwConversion", "Advanced Mix", Icon::Sliders, open).clicked() {
                app.ui.toggle_flyout("bwConversion");
            }
            if open {
                egui::Frame::NONE.inner_margin(egui::Margin { left: 24, right: 22, top: 2, bottom: 2 }).show(ui, |ui| {
                    ui.label(crate::i18n::tr("Vibrance and Saturation can change the strength of the B&W mix."));
                });
                strength(app, ui);
            }
        }
        if editors::row(app, ui, id, Editor::Grading) {
            editor(app, ui, id, "grading");
        }
        ui.add_space(8.0);
    });
    section(app, ui, &d, "effects", "Effects", |app, ui, d| {
        if app.ui.presentation().workspace_controls {
            basic::show(app, ui, id, lightcraft_workspace_api::edit::BasicSection::Effects);
            return;
        }
        for &c in develop::EFFECTS {
            control(app, ui, d, c, true);
        }
        sub_title(ui, crate::i18n::tr("Vignette"));
        if let Some(style) = vignette_style(app, ui, id, d.vignette.style) {
            let _ =
                app.run("develop.merge", serde_json::json!({"settings": {"vignette": {"style": serde_json::to_value(style).unwrap_or_default()}}}));
        }
        for &c in develop::VIGNETTE {
            let enabled = c == "vignette.amount" || d.vignette.amount != 0.0;
            control(app, ui, d, c, enabled);
        }
        sub_title(ui, crate::i18n::tr("Grain"));
        for &c in develop::GRAIN {
            control(app, ui, d, c, c == "grain.amount" || d.grain.amount != 0.0);
        }
        ui.add_space(gap.section);
    });
    section(app, ui, &d, "detail", "Detail", |app, ui, _d| {
        super::denoise::detail_section(app, ui, id);
    });
    section(app, ui, &d, "optics", "Optics", |app, ui, _d| {
        super::optics::section(app, ui, id);
    });
    section(app, ui, &d, "lensBlur", "Lens Blur", |app, ui, _d| {
        lens_blur::panel(app, ui, lightcraft_workspace_runtime::photos::key(app.runtime().session(), id));
        ui.add_space(8.0);
    });
    // A mixer Lightroom hasn't got, mainly for infrared: swap red and blue, or pull down a channel
    // white balance can't reach (issue #2158).
    section(app, ui, &d, "channelMixer", "Channel Mixer", |app, ui, _d| {
        channel_mixer::panel(app, ui, id);
    });
    // Lightroom Classic's Calibration panel (the cloud app hides it): last, like there.
    section(app, ui, &d, "calibration", "Calibration", |app, ui, d| {
        if app.ui.presentation().workspace_controls {
            basic::show(app, ui, id, lightcraft_workspace_api::edit::BasicSection::Calibration);
            return;
        }
        sub_title(ui, crate::i18n::tr("Shadows"));
        control(app, ui, d, "calibration.shadowsTint", true);
        for (title, k) in [("Red Primary", "red"), ("Green Primary", "green"), ("Blue Primary", "blue")] {
            sub_title(ui, title);
            control(app, ui, d, &format!("calibration.{k}Hue"), true);
            control(app, ui, d, &format!("calibration.{k}Sat"), true);
        }
        ui.add_space(gap.section);
    });
    // room to scroll the last section clear of the panel's end
    ui.add_space(craft::theme::Space::S32.px());
    // A pending numeric edit commits on blur before the explicit Reset takes precedence.
    if let Some(photo) = reset {
        header::reset(app, ui, photo);
    }
}

pub(crate) fn editor(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId, key: &str) {
    match key {
        "curve" => curve_editor(app, ui, id),
        "mixer" => mixer(app, ui, id),
        "grading" => grading(app, ui, id),
        _ => {}
    }
}

pub(super) fn mask_light(app: &mut LightcraftApp, ui: &mut egui::Ui, m: &lightcraft_develop::Mask) {
    let open = app.ui.flyout_open("maskCurve");
    if flyout_row(ui, "maskCurve", "Mask Curve", Icon::Curve, open).clicked() {
        app.ui.toggle_flyout("maskCurve");
    }
    if open {
        curve::mask_curve(app, ui, m.id);
    }
    if let Some(d) = app.runtime().active_photo_id().and_then(|id| app.runtime().session().develop_of(id)) {
        zone_panel(app, ui, &d, Some(m));
    }
}

fn zone_panel(app: &mut LightcraftApp, ui: &mut egui::Ui, d: &DevelopSettings, mask: Option<&lightcraft_develop::Mask>) {
    use lightcraft_develop::{ZONE_CONTROLS, ZONE_FIELDS};
    let key = if mask.is_some() { "maskZones" } else { "lightZones" };
    let open = app.ui.flyout_open(key);
    if flyout_row(ui, key, "Exposure Zones", Icon::Sliders, open).clicked() {
        app.ui.toggle_flyout(key);
    }
    if !open {
        return;
    }
    for (id, field) in ZONE_CONTROLS.into_iter().zip(ZONE_FIELDS).rev() {
        if let Some(m) = mask {
            let Some(spec) = controls::find(id) else { continue };
            let spec = ControlSpec { id: field, ..*spec };
            let value = super::masking::local_get(&m.adjust, field);
            let out = slider(ui, &spec, value, true, None);
            apply(app, &spec, out, Adjustment::Mask(m.id, field));
        } else {
            control(app, ui, d, id, true);
        }
    }
    // Possible maximum over all visible selections. Exact limiting is per pixel.
    let global = d.light.zones();
    if (0..4).any(|i| {
        let mut fall = global[i] - global[i + 1];
        for m in d.masks.iter().filter(|m| m.visible && !m.components.is_empty()) {
            let z = m.adjust.zones();
            fall += (z[i] - z[i + 1]).max(0.) * m.adjust.amount / 100.;
        }
        fall > 1.875
    }) {
        ui.label(crate::i18n::tr("Strong adjustments may be limited to preserve tonal order."));
    }
    if text_button(ui, if mask.is_some() { "resetMaskZones" } else { "resetLightZones" }, "Reset Zones", false).clicked() {
        let reset = |keys: [&str; 5]| keys.into_iter().map(|k| (k.to_owned(), json!(0.))).collect::<serde_json::Map<_, _>>();
        let result = match mask {
            Some(m) => app.run("mask.adjust", json!({"id":m.id,"values":reset(ZONE_FIELDS)})),
            None => app.run("develop.set", json!({"values":reset(ZONE_CONTROLS)})),
        };
        if let Err(e) = result {
            app.toast_error(ui.ctx(), e);
        }
    }
}

#[cfg(test)]
#[path = "optics_checkbox_port_tests.rs"]
mod optics_checkbox_port_tests;

#[cfg(test)]
mod vignette_style_flow_tests;

#[cfg(test)]
#[path = "edit/camera_local_tone_flow_tests.rs"]
mod camera_local_tone_flow_tests;
