//! Numeric draft and text-field interaction over presentation values only.
//! The runtime resolves typed values and pointer motions before the host paints the row.
use crate::{one_line, registry::register_response, theme::Tokens};
use egui::{Rect, Response, Stroke, StrokeKind, Ui};
use lightcraft_workspace_api::edit::{Input, Motion, Parameter};
pub struct Text<'a> {
    pub value_name: &'a str,
    pub range_hint: &'a str,
    pub control_id: &'a str,
}
pub struct Editing {
    pub input: Input,
    pub invalid: bool,
    pub typing: bool,
    pub focused: bool,
}
pub fn numeric_input(text: &str) -> Option<f64> {
    let text = text.trim().replace(',', ".");
    text.trim_end_matches(|c: char| c == '%' || c == 'K' || c == 'k' || c.is_whitespace()).parse().ok().filter(|v: &f64| v.is_finite())
}
fn invalid_draft(spec: Parameter, text: &str) -> bool {
    numeric_input(text).is_none_or(|v| !(spec.min..=spec.max).contains(&v))
}
pub fn edit(ui: &mut Ui, r: &crate::parameter::Row, shown: &str, text: &Text<'_>, options: crate::text_field::Options<'_>) -> Editing {
    let spec = r.spec;
    let parts = r.parts();
    let g = SliderLayout {
        spec,
        value: spec.value,
        shown,
        text,
        control_id: text.control_id,
        enabled: spec.enabled && ui.is_enabled(),
        id: r.id,
        track_rect: parts.track,
        value_rect: parts.value,
    };
    if crate::form::measuring(ui) {
        return Editing { input: Input::default(), typing: false, invalid: false, focused: false };
    }
    let mut typing = ui.data(|d| d.get_temp::<Draft>(r.typing_id()));
    update_typing_gesture(ui, &g, &r.value_response, &mut typing);
    let mut input = r.input(ui, typing.is_some());
    let focused = r.track.has_focus() || r.track.clicked() || r.track.drag_started();
    if input.cancel || input.motion.is_some() && r.value_response.dragged() {
        typing = None;
        ui.data_mut(|d| d.remove::<Draft>(r.typing_id()));
        crate::text_field::blur_id(ui.ctx(), g.field_id());
    }
    if input.motion.is_none()
        && let Some(draft) = typing.take()
    {
        typing = edit_value(ui, &g, draft, &mut input, options);
    }
    let invalid = typing.as_ref().is_some_and(|(text, _, _)| invalid_draft(spec, text));
    Editing { input, invalid, typing: typing.is_some(), focused }
}
pub fn error(ui: &mut Ui, r: &crate::parameter::Row, shown: &str, text: &Text<'_>) {
    let g = SliderLayout {
        spec: r.spec,
        value: r.spec.value,
        shown,
        text,
        control_id: text.control_id,
        enabled: r.spec.enabled,
        id: r.id,
        track_rect: r.parts().track,
        value_rect: r.parts().value,
    };
    show_input_range(ui, &Tokens::get(ui.ctx()), &g);
}
fn take_cancel(ctx: &egui::Context, id: egui::Id) -> bool {
    use craft::ui::runtime::keys::{Intent, intents_of, settle};
    if craft::ui::runtime::measure::active(ctx) {
        return false;
    }
    let Some(rec) = craft::ui::runtime::focus::focused_rec(ctx).filter(|r| r.stop.id == id || r.stop.root == id) else { return false };
    let mut intents = intents_of(ctx, Some(rec.stop.id), false);
    let took = intents.take(Intent::Cancel);
    if took {
        settle(ctx, Some(rec.stop.id), &intents);
    }
    took
}
/// A value being typed into a slider: the text, the frames it has been open, and whether the press that opened it is
/// still down.
type Draft = (String, u8, bool);

/// What a slider is, as its interaction code needs it.
struct SliderLayout<'a> {
    spec: Parameter,
    shown: &'a str,
    text: &'a Text<'a>,
    control_id: &'a str,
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
        crate::text_field::id(&format!("sliderField:{}", self.control_id))
    }

    /// Whether `nv` is a different value from the one shown.
    fn differs(&self, nv: f64) -> bool {
        (nv - self.value).abs() > 1e-12
    }
    fn set_whole(&self, out: &mut Input, nv: f64) {
        out.motion = Some(Motion::Typed(nv));
        out.begin = true;
        out.end = true;
    }
}

/// Open the typed edit on a press or click of the readout; drop it when the press ends elsewhere.
fn update_typing_gesture(ui: &mut Ui, g: &SliderLayout, value_resp: &Response, typing: &mut Option<Draft>) {
    let value_pressed = value_resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary));
    // Focus on the owned primary press before fast typing; retain the readout's click activation.
    if g.enabled && typing.is_none() && (value_resp.clicked() || value_pressed) {
        *typing = Some((g.shown.trim_start_matches('+').to_string(), 0, value_pressed));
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
    let hint = g.text.range_hint.to_owned();
    let r = g.track_rect;
    ui.painter().rect_stroke(g.value_rect.expand(1.), 2., Stroke::new(1., t.caution), StrokeKind::Inside);
    let text = format!("!  {range}  ·  Esc");
    let galley = one_line(ui.painter(), &text, t.semibold(11.), t.text, r.width());
    ui.painter().galley(r.center() - galley.size() / 2., galley, t.text);
    let response = ui.interact(r, g.id.with("range-error"), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &hint));
    register_response(format!("sliderError:{}", g.control_id), r, &response);
    ui.ctx().accesskit_node_builder(response.id, |node| node.set_live(egui::accesskit::Live::Polite));
    ui.ctx().accesskit_node_builder(g.field_id(), |node| node.set_description(hint.clone()));
    response.on_hover_text(hint);
}

/// The text field over the readout while a value is typed. Returns the draft to keep, if the edit goes on.
fn edit_value(ui: &mut Ui, g: &SliderLayout, draft: Draft, out: &mut Input, options: crate::text_field::Options<'_>) -> Option<Draft> {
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
    let mut field = crate::text_field::TextField::singleline(&format!("sliderField:{}", g.control_id), &mut text)
        .label(g.text.value_name)
        .width(g.value_rect.width())
        .select_on_focus(true)
        .begin_edit(frames == 0)
        .hit_owner(crate::text_field::HitOwner::Stop)
        .show(&mut child, options);
    // After a rejected Return the draft is unchanged from the framework's
    // perspective. It leaves Escape to the owner of the numeric edit.
    if field.ending.is_none() && take_cancel(ui.ctx(), g.field_id()) {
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
            crate::registry::take_escape(ui.ctx());
        }
        if let Some(nv) = numeric_input(&text).filter(|nv| !cancelled && g.differs(*nv)) {
            g.set_whole(out, nv);
        }
        ui.data_mut(|m| m.remove::<Draft>(g.typing_id()));
        return None;
    }
    let draft = (text, frames, pressed);
    ui.data_mut(|m| m.insert_temp(g.typing_id(), draft.clone()));
    Some(draft)
}

fn hex(s: &str) -> egui::Color32 {
    let v = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0x808080);
    egui::Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
fn lerp(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0., 1.);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    egui::Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}
pub const BAND_COLORS: [&str; 8] = ["#aa0000", "#bb6600", "#aaaa00", "#009900", "#00aaaa", "#0044cc", "#7722aa", "#aa0077"];
use egui::Color32;
pub fn track_stops(track: &lightcraft_workspace_api::edit::Ramp) -> Option<Vec<Color32>> {
    use lightcraft_workspace_api::edit::Ramp as Track;
    Some(match track {
        Track::Plain => return None,
        Track::Temp => ["#193961", "#47566a", "#60666d", "#70705b", "#737339", "#75742a"].iter().map(|h| hex(h)).collect(),
        Track::Tint => ["#246123", "#2c552c", "#394739", "#4a3d4c", "#6b336b", "#872c87"].iter().map(|h| hex(h)).collect(),
        Track::Gradient { from, to } => vec![hex(from), hex(to)],
        Track::Hue { band } => {
            let i = *band as usize;
            let prev = hex(BAND_COLORS[(i + 7) % 8]);
            let next = hex(BAND_COLORS[(i + 1) % 8]);
            let me = hex(BAND_COLORS[i]);
            vec![
                prev.gamma_multiply(0.7),
                lerp(prev, me, 0.5).gamma_multiply(0.7),
                me.gamma_multiply(0.7),
                lerp(me, next, 0.5).gamma_multiply(0.7),
                next.gamma_multiply(0.7),
            ]
        }
        Track::Sat { band } => vec![hex("#454343"), lerp(hex("#454343"), hex(BAND_COLORS[*band as usize]), 0.6), hex(BAND_COLORS[*band as usize])],
        Track::Lum { band } => {
            let c = hex(BAND_COLORS[*band as usize]);
            vec![c.gamma_multiply(0.2), c.gamma_multiply(0.55), lerp(c, Color32::WHITE, 0.35), lerp(c, Color32::WHITE, 0.6)]
        }
        Track::Rainbow => ["#aa0000", "#aaaa00", "#009900", "#00aaaa", "#0044cc", "#aa0077", "#aa0000"].iter().map(|h| hex(h)).collect(),
    })
}
