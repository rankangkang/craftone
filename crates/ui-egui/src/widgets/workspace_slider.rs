//! Bridge the independent compact row to Craft text entry, translations and automation.
use super::{
    ControlSpec, Response, SliderOut, Stroke, StrokeKind, Tokens, Ui, invalid_draft, one_line, register_response, shown_value, take_escape,
    track_stops, typed_value,
};
use egui::Rect;
use lightcraft_workspace_runtime::edit;
use lightcraft_workspace_ui::parameter::{self, Labels, Style};

pub(super) fn show(ui: &mut Ui, row: &super::slider::Row<'_>, spoken: Option<&str>) -> SliderOut {
    let spec = row.spec;
    let value = row.value;
    let t = Tokens::get(ui.ctx());
    let label = crate::i18n::tr(row.label.unwrap_or(spec.label));
    let name = spoken.unwrap_or(label);

    let reset_hint = crate::i18n::tr_format!("{name} — double-click to reset it", name = name);
    let shown = shown_value(spec, value);
    let palette = crate::workspace::sheet::palette(ui, &t);
    let stops = track_stops(&spec.track);
    let style = Style { palette: &palette, height: t.slider_row_h, plain: t.track, stops: stops.as_deref() };
    let labels = Labels {
        reset_name: &crate::i18n::tr_format!("Reset {name}", name = name),
        value_name: &crate::i18n::tr_format!("{name} value", name = name),
        caption: label,
        spoken: name,
        shown: &shown,
        reset: &reset_hint,
        value_hint: crate::i18n::tr(super::slider::VALUE_HINT),
    };
    let id = crate::workspace::parameter_id(ui, spec.id, row.salt);
    let model = edit::parameter(spec, value, row.enabled);
    let r = parameter::row(ui, &style, id, model, labels);
    if super::measuring(ui) {
        r.paint(ui, &style, label, &shown, model, parameter::Readout::Value);
        return SliderOut::default();
    }
    let parts = r.parts();
    if let Some(key) = row.record {
        ui.data_mut(|d| d.insert_temp(key, parts));
    }
    register_response(format!("sliderLabel:{}", spec.id), parts.label, &r.label);
    register_response(format!("slider:{}", spec.id), parts.track, &r.track);
    register_response(format!("sliderValue:{}", spec.id), parts.value, &r.value_response);
    let g = SliderLayout { spec, value, enabled: row.enabled && ui.is_enabled(), id, track_rect: parts.track, value_rect: parts.value };
    let mut typing = ui.data(|d| d.get_temp::<Draft>(r.typing_id()));
    update_typing_gesture(ui, &g, &r.value_response, &mut typing);
    let input = r.input(ui, typing.is_some());
    if r.track.has_focus() || r.track.clicked() || r.track.drag_started() {
        super::note_slider_focus(ui.ctx(), id);
    }
    let mut out = SliderOut { drag_started: input.begin, drag_stopped: input.end, cancelled: input.cancel, value: None };
    if input.cancel || input.motion.is_some() && r.value_response.dragged() {
        typing = None;
        ui.data_mut(|d| d.remove::<Draft>(r.typing_id()));
        crate::text_field::blur_id(ui.ctx(), g.field_id());
    }
    if let Some(motion) = input.motion {
        let next = edit::resolve(spec, value, motion);
        if g.differs(next) || matches!(motion, lightcraft_workspace_api::edit::Motion::Reset) {
            out.value = Some(next);
        } else if input.begin && input.end {
            out = SliderOut::default();
        }
    } else if let Some(draft) = typing.take() {
        typing = edit_value(ui, &g, draft, &mut out);
    }
    let invalid = typing.as_ref().is_some_and(|(text, _, _)| invalid_draft(spec, text));
    let next = out.value.map(|v| shown_value(spec, v));
    r.paint(
        ui,
        &style,
        label,
        next.as_deref().unwrap_or(&shown),
        edit::parameter(spec, out.value.unwrap_or(value), row.enabled),
        if invalid {
            parameter::Readout::Invalid
        } else if typing.is_some() {
            parameter::Readout::Typing
        } else {
            parameter::Readout::Value
        },
    );
    if invalid {
        show_input_range(ui, &t, &g);
    }
    out
}

/// A value being typed into a slider: the text, the frames it has been open, and whether the press that opened it is
/// still down.
type Draft = (String, u8, bool);

/// What a slider is, as its interaction code needs it.
struct SliderLayout<'a> {
    spec: &'a ControlSpec,
    value: f64,
    enabled: bool,
    id: egui::Id,
    /// where the thumb moves
    track_rect: Rect,
    /// the readout, where a value is typed or scrubbed
    value_rect: Rect,
}

impl SliderLayout<'_> {
    fn typing_id(&self) -> egui::Id {
        self.id.with("typing")
    }

    /// The text field a value is typed in.
    fn field_id(&self) -> egui::Id {
        crate::text_field::id(&format!("sliderField:{}", self.spec.id))
    }

    /// Whether `nv` is a different value from the one shown.
    fn differs(&self, nv: f64) -> bool {
        (nv - self.value).abs() > 1e-12
    }
    fn set_whole(&self, out: &mut SliderOut, nv: f64) {
        out.value = Some(nv);
        out.drag_started = true;
        out.drag_stopped = true;
    }
}

/// Open the typed edit on a press or click of the readout; drop it when the press ends elsewhere.
fn update_typing_gesture(ui: &mut Ui, g: &SliderLayout, value_resp: &Response, typing: &mut Option<Draft>) {
    let value_pressed = value_resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary));
    // Focus on the owned primary press before fast typing; retain the readout's click activation.
    if g.enabled && typing.is_none() && (value_resp.clicked() || value_pressed) {
        *typing = Some((shown_value(g.spec, g.value).trim_start_matches('+').to_string(), 0, value_pressed));
    }
    let value_released = ui.input(|i| i.pointer.button_released(egui::PointerButton::Primary));
    // A release over the value keeps the field the press opened, however long the button was held
    // (a press held past egui's click time ends without a click). A release elsewhere cancels the
    // gesture, and a press that scrubs already dropped the field above.
    let released_over_value = ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| g.value_rect.contains(p));
    if value_released && !released_over_value && typing.as_ref().is_some_and(|(_, _, pressed)| *pressed) && !value_resp.clicked() {
        *typing = None;
        ui.data_mut(|m| m.remove::<Draft>(g.typing_id()));
        ui.memory_mut(|m| m.surrender_focus(g.field_id()));
    }
}
/// Put the correction in the track slot so an error never moves adjacent sliders.
fn show_input_range(ui: &mut Ui, t: &Tokens, g: &SliderLayout) {
    let range = format!("{} … {}", g.spec.min, g.spec.max);
    let hint = crate::i18n::tr_format!("Enter a number from {min} to {max}. Esc cancels.", min = g.spec.min, max = g.spec.max);
    let r = g.track_rect;
    ui.painter().rect_stroke(g.value_rect.expand(1.), 2., Stroke::new(1., t.caution), StrokeKind::Inside);
    let text = format!("!  {range}  ·  Esc");
    let galley = one_line(ui.painter(), &text, t.semibold(11.), t.text, r.width());
    ui.painter().galley(r.center() - galley.size() / 2., galley, t.text);
    let response = ui.interact(r, g.id.with("range-error"), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &hint));
    register_response(format!("sliderError:{}", g.spec.id), r, &response);
    ui.ctx().accesskit_node_builder(response.id, |node| node.set_live(egui::accesskit::Live::Polite));
    ui.ctx().accesskit_node_builder(g.field_id(), |node| node.set_description(hint.clone()));
    response.on_hover_text(hint);
}

/// The text field over the readout while a value is typed. Returns the draft to keep, if the edit goes on.
fn edit_value(ui: &mut Ui, g: &SliderLayout, draft: Draft, out: &mut SliderOut) -> Option<Draft> {
    let (mut text, frames, pressed) = draft;
    // Keep the owned opening release focused without restarting its draft or selection.
    // egui gives that release's click to the readout, so the field under it gives up the focus
    // whatever frame it lands on (issue #1362): the field takes it back after drawing too.
    let released = ui.input(|i| i.pointer.button_released(egui::PointerButton::Primary));
    let opening_release = pressed && released;
    if opening_release {
        ui.memory_mut(|m| m.request_focus(g.field_id()));
    }
    let pressed = pressed && !released;
    // a child over the value, so the field never moves the rows around it
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(g.value_rect).layout(egui::Layout::right_to_left(egui::Align::Center)));
    // the old value is selected when the field takes the focus, so typing replaces it
    let mut field = crate::text_field::TextField::singleline(&format!("sliderField:{}", g.spec.id), &mut text)
        .label(crate::i18n::tr_format!("{name} value", name = crate::i18n::tr(g.spec.label)))
        .width(g.value_rect.width())
        .select_on_focus(true)
        .begin_edit(frames == 0)
        .show(&mut child);
    // After a rejected Return the draft is unchanged from the framework's
    // perspective. It leaves Escape to the owner of the numeric edit.
    if field.ending.is_none() && crate::shortcuts::take_focused_cancel(ui.ctx(), |rec| rec.stop.id == g.field_id() || rec.stop.root == g.field_id()) {
        crate::text_field::blur_id(ui.ctx(), g.field_id());
        field.ending = Some(crate::text_field::Ending::Escape);
    }
    let invalid = g.enabled && invalid_draft(g.spec, &text);
    let retry = invalid && field.ending == Some(crate::text_field::Ending::Return);
    if retry
        || ((frames < 2 || opening_release) && !matches!(field.ending, Some(crate::text_field::Ending::Return | crate::text_field::Ending::Escape)))
    {
        crate::text_field::focus_id(ui.ctx(), g.field_id());
        ui.memory_mut(|m| m.request_focus(crate::text_field::text_id(g.field_id())));
        let draft = (text, frames.saturating_add(1), pressed);
        ui.data_mut(|m| m.insert_temp(g.typing_id(), draft.clone()));
        return Some(draft);
    }
    if field.ending.is_some() || !field.editing || !g.enabled {
        // Esc (or the slider turning off) keeps the old value; Return or clicking away applies
        let cancelled = !g.enabled || field.cancelled() || invalid;
        if matches!(field.ending, Some(crate::text_field::Ending::Return | crate::text_field::Ending::Escape)) {
            ui.memory_mut(|m| m.request_focus(g.id));
        }
        if field.cancelled() {
            take_escape(ui.ctx());
        }
        if let Some(nv) = typed_value(g.spec, &text).filter(|nv| !cancelled && g.differs(*nv)) {
            g.set_whole(out, nv);
        }
        ui.data_mut(|m| m.remove::<Draft>(g.typing_id()));
        return None;
    }
    let draft = (text, frames, pressed);
    ui.data_mut(|m| m.insert_temp(g.typing_id(), draft.clone()));
    Some(draft)
}

#[cfg(test)]
/// Convert vertical wheel movement to bounded slider steps, keeping sub-notch
/// trackpad movement between frames without amplifying a single large event. One mouse-wheel
/// notch ([`crate::theme::WHEEL_LINE_POINTS`]) is one step.
fn wheel_nudges(remainder: &mut f32, delta: f32) -> f64 {
    const POINTS_PER_STEP: f32 = crate::theme::WHEEL_LINE_POINTS;
    let total = (*remainder + delta).clamp(-10.0 * POINTS_PER_STEP, 10.0 * POINTS_PER_STEP);
    let steps = (total / POINTS_PER_STEP).trunc();
    *remainder = total - steps * POINTS_PER_STEP;
    f64::from(steps)
}
#[test]
fn wheel_steps_accumulate_small_movements_and_preserve_direction() {
    // one mouse-wheel notch is one step, whatever a notch scrolls
    let notch = crate::theme::WHEEL_LINE_POINTS;
    let mut remainder = 0.0;
    assert_eq!(wheel_nudges(&mut remainder, notch * 0.375), 0.0);
    assert_eq!(wheel_nudges(&mut remainder, notch * 0.625), 1.0);
    assert_eq!(remainder, 0.0);
    assert_eq!(wheel_nudges(&mut remainder, -notch * 2.5), -2.0);
    assert_eq!(wheel_nudges(&mut remainder, -notch * 0.5), -1.0);
    assert_eq!(remainder, 0.0);
    assert_eq!(wheel_nudges(&mut remainder, notch), 1.0, "a single notch is a single nudge");
    assert_eq!(remainder, 0.0);
    assert_eq!(wheel_nudges(&mut remainder, notch * 50.0), 10.0, "a single huge event is capped");
}
