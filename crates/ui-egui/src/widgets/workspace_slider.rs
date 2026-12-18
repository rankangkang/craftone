//! Bridge the independent compact row to Craft text entry, translations and automation.
use super::{SliderOut, Tokens, Ui, register_response, shown_value, track_stops};
use lightcraft_develop::KelvinScale;
use lightcraft_workspace_runtime::edit;
use lightcraft_workspace_ui::parameter::{self, Labels, Style};

pub(super) fn show(ui: &mut Ui, row: &super::slider::Row<'_>, spoken: Option<&str>, kelvin: KelvinScale) -> SliderOut {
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
    let model = edit::parameter_on(spec, value, row.enabled, kelvin);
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
    let ctx = ui.ctx().clone();
    let text = lightcraft_workspace_ui::number::Text {
        value_name: &crate::i18n::tr_format!("{name} value", name = crate::i18n::tr(spec.label)),
        range_hint: &crate::i18n::tr_format!("Enter a number from {min} to {max}. Esc cancels.", min = spec.min, max = spec.max),
    };
    let e = lightcraft_workspace_ui::number::edit(ui, &r, &shown, &text, crate::widgets::text_field::options(&ctx));
    if e.focused {
        super::note_slider_focus(ui.ctx(), id);
    }
    let input = e.input;
    let mut out = SliderOut { drag_started: input.begin, drag_stopped: input.end, cancelled: input.cancel, value: None };
    if let Some(motion) = input.motion {
        let next = edit::resolve_on(spec, value, motion, kelvin);
        if (next - value).abs() > 1e-12 || matches!(motion, lightcraft_workspace_api::edit::Motion::Reset) {
            out.value = Some(next);
        } else if input.begin && input.end {
            out = SliderOut::default();
        }
    }
    let next = out.value.map(|v| shown_value(spec, v));
    r.paint(
        ui,
        &style,
        label,
        next.as_deref().unwrap_or(&shown),
        edit::parameter_on(spec, out.value.unwrap_or(value), row.enabled, kelvin),
        if e.invalid {
            parameter::Readout::Invalid
        } else if e.typing {
            parameter::Readout::Typing
        } else {
            parameter::Readout::Value
        },
    );
    if e.invalid {
        lightcraft_workspace_ui::number::error(ui, &r, &shown, &text);
    }
    out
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
