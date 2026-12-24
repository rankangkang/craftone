//! Red Eye / Pet Eye panel surface: mode buttons, indexed numeric rows, catchlight and deletion.
use egui::{Id, RichText, Ui};
use lightcraft_workspace_api::{
    edit::EditPhase,
    red_eye::{self, Action, Edit, Field, Owner, RedEye},
};

use crate::{
    checkbox, form,
    labels::Labels,
    panel,
    slider::{self, Context},
    text_button,
    theme::Tokens,
};

/// The strings painted by the Red Eye panel.
pub const KEYS: &[&str] = &[
    "Red Eye",
    "Pet Eye",
    "Drag over an eye on the photo; the pupil inside is found automatically.",
    "{label} {index} of {n}",
    "Add Catchlight",
    "Delete",
    "Delete all",
    "Pupil Size",
    "Darken",
];

/// The engine interaction a Red Eye numeric row began, so only that drag's own interaction is
/// cancelled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gesture {
    pub owner: Owner,
    pub control: String,
    pub serial: u64,
}

/// What the host knows about the live interaction on this pass.
#[derive(Clone, Copy, Debug, Default)]
pub struct Host {
    /// Whether the stored gesture is still the engine interaction it began.
    pub owns: bool,
    /// Whether the session currently holds any engine interaction.
    pub interaction_open: bool,
    /// Whether the host's `dragging_control` names the stored gesture's control.
    pub dragging_matches: bool,
}

/// The owning gesture a pass asks the host to cancel or release.
#[derive(Default)]
pub struct Output {
    pub actions: Vec<Action>,
    pub focus: Vec<Id>,
    /// The epoch of the numeric ownership for this pass.
    pub epoch: u64,
    /// Only the exact interaction this panel began is cancelled.
    pub cancel: Option<Gesture>,
    /// A stale interaction with no live session interaction: the host drops its pointer owner.
    pub clear_dragging: Option<Gesture>,
    /// The row whose drag began this pass; the host records the session serial after it starts.
    pub gesture_start: Option<(Owner, String)>,
}

fn gesture_key() -> Id {
    Id::unique("red-eye-numeric-interaction-owner")
}

fn previous_key() -> Id {
    Id::unique("red-eye-numeric-parent-pass")
}

/// The gesture the previous real pass recorded, if any.
pub fn pending(ctx: &egui::Context) -> Option<Gesture> {
    ctx.data(|data| data.get_temp::<Gesture>(gesture_key()))
}

/// Record the session serial of a drag the host just began.
pub fn record(ui: &Ui, gesture: Gesture) {
    ui.data_mut(|data| data.insert_temp(gesture_key(), gesture));
}

/// Advance the ownership epoch and decide whether an earlier drag must be cancelled.
///
/// A gesture that no longer belongs to the pass's owner is cancelled here, before the rows draw.
fn prepare(ui: &mut Ui, selected: Option<Owner>, real: bool, interactive: bool, host: Host) -> (u64, Option<Gesture>, Option<Gesture>) {
    let gesture = pending(ui.ctx());
    let pass = ui.ctx().cumulative_pass_nr();
    let previous = ui.data(|data| data.get_temp::<(Option<Owner>, bool, u64, u64)>(previous_key()));
    let gap = previous.is_some_and(|(_, _, seen, _)| seen.saturating_add(1) < pass);
    let rebound = previous.is_some_and(|(owner, enabled, _, _)| owner != selected || enabled != interactive);
    let lost = gesture.is_some() && !host.owns;
    let epoch = previous.map_or(0, |(_, _, _, epoch)| epoch.saturating_add(u64::from(gap || rebound || lost)));
    let mut cancel = None;
    let mut clear_dragging = None;
    if real {
        let stale = gap || rebound || lost || !interactive || gesture.as_ref().is_some_and(|g| Some(g.owner) != selected);
        if stale && let Some(current) = &gesture {
            if host.owns {
                cancel = Some(current.clone());
            } else if !host.interaction_open && host.dragging_matches {
                clear_dragging = Some(current.clone());
            }
            ui.data_mut(|data| data.remove::<Gesture>(gesture_key()));
        }
        ui.data_mut(|data| data.insert_temp(previous_key(), (selected, interactive, pass, epoch)));
    }
    (epoch, cancel, clear_dragging)
}

fn field_slider(model: &red_eye::Selected, field: Field) -> &lightcraft_workspace_api::edit::Slider {
    match field {
        Field::PupilSize => &model.pupil,
        Field::Darken => &model.darken,
    }
}

/// Draw the Red Eye / Pet Eye panel and return typed actions plus gesture-ownership results.
pub fn panel_view(ui: &mut Ui, model: &RedEye, host: Host, context: Context, text: &Labels) -> Output {
    let t = Tokens::get(ui.ctx());
    let real = !form::measuring(ui);
    let interactive = real && ui.is_enabled() && model.active;
    let selected_owner = model.selected.as_ref().map(|selected| selected.owner);
    let (epoch, cancel, clear_dragging) = prepare(ui, selected_owner, real, interactive, host);
    let mut output = Output { epoch, cancel, clear_dragging, ..Output::default() };

    panel::header(ui, text.text("Red Eye"));
    panel::padded(ui, context.workspace, |ui| {
        ui.horizontal_wrapped(|ui| {
            for (label, pet) in [("Red Eye", false), ("Pet Eye", true)] {
                let id = if pet { "eyeMode-pet" } else { "eyeMode-red" };
                if text_button::show(ui, id, text.text(label), model.pet_mode == pet).clicked() && interactive {
                    output.actions.push(Action::SetPet { photo: model.photo, pet });
                }
            }
        });
        ui.add_space(8.0);
        ui.label(RichText::new(text.text("Drag over an eye on the photo; the pupil inside is found automatically.")).color(t.text_dim));
    });

    let Some(selected) = &model.selected else { return output };
    let index = selected.owner.index;
    let count = selected.owner.count;
    panel::divider(ui);
    let title = text.format(
        "{label} {index} of {n}",
        &[
            ("label", text.text(if selected.owner.pet { "Pet Eye" } else { "Red Eye" }).to_owned()),
            ("index", (index + 1).to_string()),
            ("n", count.to_string()),
        ],
    );
    crate::basic::subtitle(ui, &title);

    for field in Field::ALL {
        let spec = field_slider(selected, field);
        let control = field.template_id();
        // find(indexed id) yields the template spec: retain the unindexed aliases; only the
        // command payload is indexed.
        let salt = Id::unique(("red-eye-field", selected_owner, epoch));
        let record = Id::unique(("red-eye-field-record", model.photo.id, index, spec.parameter.id));
        let out = slider::row(ui, spec, interactive, salt, Some(record), context, text);
        if let Some(focus) = out.focus {
            output.focus.push(focus);
        }
        if out.cancel {
            if let Some(gesture) = pending(ui.ctx())
                && gesture.control == control
                && Some(gesture.owner) == selected_owner
            {
                if host.owns {
                    output.cancel = Some(gesture);
                }
                ui.data_mut(|data| data.remove::<Gesture>(gesture_key()));
            }
            continue;
        }
        if !interactive {
            continue;
        }
        let current = spec.parameter.value;
        let edit = |phase, value| Edit { photo: model.photo, owner: selected.owner, field, phase, value, interaction: None };
        if out.begin && out.end {
            if let Some(value) = out.value {
                output.actions.push(Action::Edit(edit(EditPhase::Set, value)));
            } else {
                output.actions.push(Action::Edit(edit(EditPhase::Begin, current)));
                output.actions.push(Action::Edit(edit(EditPhase::End, current)));
            }
        } else {
            if out.begin {
                output.actions.push(Action::Edit(edit(EditPhase::Begin, current)));
                output.gesture_start = Some((selected.owner, control.to_owned()));
            }
            if let Some(value) = out.value {
                let phase = if out.end { EditPhase::Commit } else { EditPhase::Live };
                output.actions.push(Action::Edit(edit(phase, value)));
            } else if out.end {
                output.actions.push(Action::Edit(edit(EditPhase::End, current)));
            }
        }
        if out.end {
            ui.data_mut(|data| data.remove::<Gesture>(gesture_key()));
        }
    }

    panel::padded(ui, context.workspace, |ui| {
        if selected.owner.pet {
            let mut on = selected.catchlight;
            if checkbox::labelled(ui, "check:redeye.catchlight", text.text("Add Catchlight"), &mut on) {
                output.actions.push(Action::SetCatchlight { photo: model.photo, index, pet: true, on });
            }
            ui.add_space(4.0);
        }
        ui.horizontal(|ui| {
            if text_button::show(ui, "eyeDelete", text.text("Delete"), false).clicked() && interactive {
                output.actions.push(Action::Delete { photo: model.photo, index });
            }
            if count > 1 && text_button::show(ui, "eyeDeleteAll", text.text("Delete all"), false).clicked() && interactive {
                output.actions.push(Action::DeleteAll { photo: model.photo });
            }
        });
    });
    output
}
