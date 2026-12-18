//! Remove-tool panel surface: mode, dust finder, brush rows, selected-spot actions,
//! Visualize Spots and the shared Tool Overlay menu.
use egui::{Id, RichText, Ui};
use lightcraft_workspace_api::{
    PhotoRef,
    edit::SpotField,
    remove::{self, Action, Mode, Remove, SpotEdit, SpotMode},
};

use crate::{
    checkbox, form,
    labels::Labels,
    panel,
    slider::{self, Context},
    text_button,
    theme::Tokens,
    tool_overlay, value_menu,
};

/// The strings painted by the Remove panel, excluding the shared slider and Tool Overlay rows.
pub const KEYS: &[&str] = &[
    "Remove",
    "Mode",
    "None",
    "Content-Aware",
    "Heal",
    "Clone",
    "{} spot(s) on this photo",
    "Find Dust Spots",
    "Heal the small, soft dark spots sensor dust leaves on smooth areas",
    "Paint over a distraction on the photo to remove it.",
    "{mode} spot {} of {}",
    "Refresh Source (/)",
    "Delete (⌫)",
    "Visualize Spots (A)",
    "Delete all spots",
    "Size",
    "Feather",
    "Opacity",
    "Threshold",
];

/// What the host needs to cancel before acting on this pass, and the typed edits it emitted.
#[derive(Default)]
pub struct Output {
    pub actions: Vec<Action>,
    pub focus: Vec<Id>,
    /// Brush controls whose host-owned interaction must be cancelled. The host cancels only the
    /// exact interaction it began, and only while this control owns the pointer gesture.
    pub cancel: Vec<String>,
}

fn gesture_key() -> Id {
    Id::unique("remove-brush-interaction-owner")
}

fn spot_slider(model: &Remove, field: SpotField) -> &lightcraft_workspace_api::edit::Slider {
    match field {
        SpotField::Size => &model.size,
        SpotField::Feather => &model.feather,
        SpotField::Opacity => &model.opacity,
    }
}

fn spot_mode_label(mode: SpotMode) -> &'static str {
    mode.label()
}

/// Draw the Remove panel for `model`, returning typed actions and cancellation requests.
pub fn panel_view(ui: &mut Ui, model: &Remove, context: Context, text: &Labels) -> Output {
    let t = Tokens::get(ui.ctx());
    let real = !form::measuring(ui);
    let interactive = real && ui.is_enabled() && model.active;
    let selected = model.selected.as_ref().map(|spot| spot.index);
    let mut output = Output::default();

    // Do not let an old captured brush gesture become a live edit of a new photo, spot or
    // disabled panel. The host cancels only the exact interaction the brush began.
    if real
        && let Some((owner, spot, control)) = ui.data(|data| data.get_temp::<(PhotoRef, usize, String)>(gesture_key()))
        && (!interactive || owner != model.photo || selected != Some(spot))
    {
        output.cancel.push(control);
        ui.data_mut(|data| data.remove::<(PhotoRef, usize, String)>(gesture_key()));
    }
    if !interactive {
        ui.disable();
    }

    panel::header(ui, text.text("Remove"));
    panel::padded(ui, context.workspace, |ui| {
        ui.push_id(("remove-header", model.photo.library, model.photo.id), |ui| {
            let modes = [
                (Mode::None, text.text("None"), "none"),
                (Mode::Remove, text.text("Remove"), "remove"),
                (Mode::Fill, text.text("Content-Aware"), "fill"),
                (Mode::Heal, text.text("Heal"), "heal"),
                (Mode::Clone, text.text("Clone"), "clone"),
            ];
            let picked = ui
                .horizontal(|ui| {
                    ui.label(RichText::new(text.text("Mode")).color(t.text_dim));
                    value_menu::value_menu(ui, "removeMode", text.text("Mode"), "", &modes, model.mode, None)
                })
                .inner;
            if let Some(mode) = picked
                && interactive
            {
                output.actions.push(Action::SetMode { photo: model.photo, mode });
            }
            ui.add_space(8.0);
            ui.label(text.format("{} spot(s) on this photo", &[("", model.spots.to_string())]));
            ui.add_space(4.0);
            if text_button::show(ui, "findDust", text.text("Find Dust Spots"), false)
                .on_hover_text(text.text("Heal the small, soft dark spots sensor dust leaves on smooth areas"))
                .clicked()
                && interactive
            {
                output.actions.push(Action::FindDust { photo: model.photo });
            }
            ui.add_space(4.0);
            ui.label(RichText::new(text.text("Paint over a distraction on the photo to remove it.")).color(t.text_dim));
        });
    });

    if let Some(spot) = &model.selected {
        panel::divider(ui);
        let title = text.format(
            "{mode} spot {} of {}",
            &[("mode", text.text(spot_mode_label(spot.mode)).to_owned()), ("", (spot.index + 1).to_string()), ("", spot.count.to_string())],
        );
        crate::basic::subtitle(ui, &title);
    }

    for field in [SpotField::Size, SpotField::Feather, SpotField::Opacity] {
        let spec = spot_slider(model, field);
        let control = remove::field_slider_id(field);
        let salt = Id::unique(("remove-field", model.photo.library, model.photo.id, selected));
        let out = slider::row(ui, spec, interactive, salt, None, context, text);
        if let Some(focus) = out.focus {
            output.focus.push(focus);
        }
        if interactive && let Some(value) = out.value {
            output.actions.push(Action::SetBrush { photo: model.photo, field, value });
        }
        if out.cancel {
            let matches = ui
                .data(|data| data.get_temp::<(PhotoRef, usize, String)>(gesture_key()))
                .is_some_and(|(owner, spot, gesture)| owner == model.photo && Some(spot) == selected && gesture == control);
            if matches {
                output.cancel.push(control.to_owned());
                ui.data_mut(|data| data.remove::<(PhotoRef, usize, String)>(gesture_key()));
            }
            continue;
        }
        let Some(index) = selected else { continue };
        if !interactive {
            continue;
        }
        if out.begin && !out.end {
            ui.data_mut(|data| data.insert_temp(gesture_key(), (model.photo, index, control.to_owned())));
        }
        let edit = |phase, value| SpotEdit { photo: model.photo, spot: index, field, phase, value, interaction: None };
        let current = spec.parameter.value;
        if out.begin && out.end {
            if let Some(value) = out.value {
                output.actions.push(Action::Edit(edit(lightcraft_workspace_api::edit::EditPhase::Set, value)));
            } else {
                output.actions.push(Action::Edit(edit(lightcraft_workspace_api::edit::EditPhase::Begin, current)));
                output.actions.push(Action::Edit(edit(lightcraft_workspace_api::edit::EditPhase::End, current)));
            }
        } else {
            if out.begin {
                output.actions.push(Action::Edit(edit(lightcraft_workspace_api::edit::EditPhase::Begin, current)));
            }
            if let Some(value) = out.value {
                let phase = if out.end { lightcraft_workspace_api::edit::EditPhase::Commit } else { lightcraft_workspace_api::edit::EditPhase::Live };
                output.actions.push(Action::Edit(edit(phase, value)));
            } else if out.end {
                output.actions.push(Action::Edit(edit(lightcraft_workspace_api::edit::EditPhase::End, current)));
            }
        }
        if out.end {
            ui.data_mut(|data| data.remove::<(PhotoRef, usize, String)>(gesture_key()));
        }
    }

    if let Some(spot) = &model.selected {
        panel::padded(ui, context.workspace, |ui| {
            ui.push_id(("remove-selected-actions", model.photo.library, model.photo.id, selected), |ui| {
                ui.horizontal(|ui| {
                    if text_button::show(ui, "spotRefresh", text.text("Refresh Source (/)"), false).clicked() && interactive {
                        output.actions.push(Action::RefreshSource { photo: model.photo, index: spot.index });
                    }
                    if text_button::show(ui, "spotDelete", text.text("Delete (⌫)"), false).clicked() && interactive {
                        output.actions.push(Action::DeleteSpot { photo: model.photo, index: spot.index });
                    }
                });
            });
        });
    }

    panel::padded(ui, context.workspace, |ui| {
        let mut visualize = model.visualize_spots;
        if checkbox::labelled(ui, "check:remove.visualizeSpots", text.text("Visualize Spots (A)"), &mut visualize) && interactive {
            output.actions.push(Action::SetVisualizeSpots { photo: model.photo, on: visualize });
        }
    });

    let threshold_salt = Id::unique(("remove-field", model.photo.library, model.photo.id, selected));
    let threshold = slider::row(ui, &model.threshold, interactive && model.threshold.parameter.enabled, threshold_salt, None, context, text);
    if let Some(focus) = threshold.focus {
        output.focus.push(focus);
    }
    if interactive
        && model.visualize_spots
        && let Some(value) = threshold.value
    {
        output.actions.push(Action::SetThreshold { photo: model.photo, value });
    }

    panel::padded(ui, context.workspace, |ui| {
        if let Some(action) = tool_overlay::options(ui, &model.overlay, model.overlay.owner.map(|owner| owner.id), text) {
            output.actions.push(Action::ToolOverlay(action));
        }
        ui.add_space(4.0);
        if model.spots > 0 {
            ui.push_id(("remove-clear", model.photo.library, model.photo.id), |ui| {
                if text_button::show(ui, "removeClear", text.text("Delete all spots"), false).clicked() && interactive {
                    output.actions.push(Action::DeleteAll { photo: model.photo });
                }
            });
        }
    });
    output
}
