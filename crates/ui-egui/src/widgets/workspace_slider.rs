//! Compact workspace sliders retain their inline readout, focus owner and range feedback.
use super::{
    Align2, ControlSpec, Rect, Response, Sense, SliderOut, Stroke, StrokeKind, Tokens, Track, Ui, accessibility_nudge, focused_slider_key,
    invalid_draft, lerp, nudged, one_line, pos2, register, register_response, shown_value, take_escape, track_stops, typed_value, vec2,
};
fn paint_track(ui: &Ui, rect: Rect, track: &Track, t: &Tokens, thumb_x: f32, ring: f32) {
    let p = ui.painter();
    let y = rect.center().y;
    let workspace = crate::workspace::in_workspace(ui.ctx());
    if workspace {
        let bed = Rect::from_center_size(rect.center(), vec2(rect.width() + 2., 4.));
        p.rect_filled(bed.translate(vec2(0., 1.)), 2., t.button);
        p.rect_filled(bed, 2., t.divider);
    }
    let h = if workspace { 0.65 } else { 1. };
    if let Some(stops) = track_stops(track) {
        // gradient: segments between stops
        let n = stops.len().max(2) - 1;
        let steps = 48;
        for i in 0..steps {
            let (a, b) = (i as f32 / steps as f32, (i + 1) as f32 / steps as f32);
            let seg = (a * n as f32).floor() as usize;
            let local = a * n as f32 - seg as f32;
            let c = lerp(stops[seg.min(n)], stops[(seg + 1).min(n)], local);
            let x0 = rect.left() + rect.width() * a;
            let x1 = rect.left() + rect.width() * b;
            p.rect_filled(Rect::from_min_max(pos2(x0, y - h - 0.5), pos2(x1 + 0.5, y + h + 0.5)), 0.0, c);
        }
    } else {
        p.rect_filled(Rect::from_min_max(pos2(rect.left(), y - h), pos2(rect.right(), y + h)), 1.0, t.track);
    }
    // gap around the hollow thumb
    if crate::workspace::in_workspace(ui.ctx()) {
        for index in 0..=4 {
            let x = rect.left() + rect.width() * index as f32 / 4.;
            let len = if index == 2 { 4. } else { 3. };
            p.vline(x, y + 2.0..=y + 2.0 + len, Stroke::new(0.9, t.text_dim.lerp_to_gamma(t.chrome, 0.20)));
        }
    } else {
        p.rect_filled(Rect::from_center_size(pos2(thumb_x, y), vec2(ring * 2.0 + 4.0, 6.0)), 0.0, t.chrome);
    }
}
/// Pointer travel (points, sideways from the press) that turns a press on a slider's value into a
/// scrub rather than a click that types a value.
const SCRUB_START: f32 = 3.0;

/// Which slider the vertical wheel edits: clicking or dragging a slider arms it (and disarms the others), leaving
/// its row or its focus disarms it. Returns whether this slider is armed, and whether the pointer is in its row.
fn update_wheel_arming(ui: &mut Ui, id: egui::Id, resp: &egui::Response, row: Rect, enabled: bool) -> (bool, bool) {
    // Keyboard focus survives leaving the row; vertical wheel edits need a fresh click or drag
    // in it (at most one slider is armed: `wheel_slider_key`).
    let wheel_id = id.with("wheel-rem");
    let mut wheel_armed = ui.data(|d| d.get_temp::<egui::Id>(wheel_slider_key())) == Some(id);
    let pointer_in_row = ui.rect_contains_pointer(row);
    // Every move this frame counts, not only where the pointer ended up: a slow frame (a slider
    // drag, soft proofing) can merge leaving the row and coming back into one.
    let left_row = wheel_armed
        && ui.input(|i| {
            i.events.iter().any(|e| match e {
                egui::Event::PointerMoved(p) => !row.contains(*p),
                egui::Event::PointerGone => true,
                _ => false,
            })
        });
    // Tab reaching the slider selects it for arrow keys, not vertical wheel edits.
    if enabled && resp.has_focus() {
        ui.data_mut(|d| d.insert_temp(focused_slider_key(), resp.id));
    }
    let selected = enabled && (resp.clicked() || resp.drag_started());
    if selected {
        resp.request_focus();
        ui.data_mut(|d| d.insert_temp(focused_slider_key(), id));
    }
    // A drag that leaves the row disarms too (it keeps dragging: that needs no wheel selection),
    // and one that only starts once the pointer is outside doesn't arm it again.
    if selected && pointer_in_row && !left_row {
        ui.data_mut(|d| {
            d.insert_temp(wheel_slider_key(), id);
            d.remove::<f32>(wheel_id);
        });
        wheel_armed = true;
    } else if wheel_armed && (!enabled || !resp.has_focus() || !pointer_in_row || left_row) {
        ui.data_mut(|d| {
            d.remove::<egui::Id>(wheel_slider_key());
            d.remove::<f32>(wheel_id);
        });
        wheel_armed = false;
    }
    (wheel_armed, pointer_in_row)
}

/// The radius of a slider's hollow ring thumb.
const THUMB_RING: f32 = 7.0;

/// [`slider`] that a screen reader calls `spoken` (already translated) rather than by its short drawn label: the
/// Color Mixer's All view draws "Red" three times, once per group, and says "Red (Hue)", "Red (Saturation)"…
pub(super) fn slider_named(
    ui: &mut Ui,
    spec: &ControlSpec,
    value: f64,
    enabled: bool,
    label_override: Option<&str>,
    spoken: Option<&str>,
) -> SliderOut {
    let t = Tokens::get(ui.ctx());
    let label = crate::i18n::tr(label_override.unwrap_or(spec.label));
    let (row, label_rect, track_rect, value_rect, id) = crate::workspace::parameter_row(ui, &t, label, spec.id);
    let g = SliderLayout { spec, value, enabled, id, track_rect, value_rect };
    let resp = ui.interact(track_rect.expand2(vec2(8.0, 2.0)), id, if enabled { Sense::click_and_drag() } else { Sense::hover() });
    let (wheel_armed, pointer_in_row) = update_wheel_arming(ui, id, &resp, row, enabled);
    // screen readers: a slider named after its control, with its value
    let label_text = spoken.map_or_else(|| crate::i18n::tr(label_override.unwrap_or(spec.label)).to_string(), str::to_string);
    resp.widget_info(|| egui::WidgetInfo::slider(enabled, value, label_text.clone()));
    describe_slider(ui, &g, &resp);
    // the name: double-click it to reset, as the thumb (a disabled slider's name is only text)
    let label_resp = ui.interact(label_rect, id.with("label"), if enabled { Sense::click() } else { Sense::hover() });
    // say how to reset (issue #1436: the double-click was hard to discover), as the curve channels do
    let reset_hint = crate::i18n::tr_format!("{name} — double-click to reset it", name = label_text);
    let label_resp = if enabled { label_resp.on_hover_text(reset_hint.as_str()) } else { label_resp };
    crate::widgets::announce(&label_resp, crate::i18n::tr_format!("Reset {name}", name = label_text.clone()));
    register(ui, format!("sliderLabel:{}", spec.id), label_rect);
    register(ui, format!("slider:{}", spec.id), track_rect);
    // the value: click it to type an exact one, drag it sideways to scrub (over the label, so it
    // takes the click)
    let value_resp = ui.interact(value_rect, id.with("value"), if enabled { Sense::click_and_drag() } else { Sense::hover() });
    // the name is short ("Exposure value"); how to use it is the description the hover text below gives
    crate::widgets::announce(&value_resp, crate::i18n::tr_format!("{name} value", name = label_text.clone()));
    register(ui, format!("sliderValue:{}", spec.id), value_rect);
    // say that an exact value can be typed here (issue #534: an exact crop angle was hard to find)
    let value_resp = if enabled { value_resp.on_hover_text(crate::i18n::tr("Click to type a value, drag to change it")) } else { value_resp };
    // Keep the short focus-acquisition guard, but let an explicit Return/Escape end the edit.
    let mut typing: Option<Draft> = ui.data(|m| m.get_temp(g.typing_id()));
    // A scrub: the unrounded track position (0..1) it has reached, so a slow drag adds up instead
    // of rounding back to the same step every frame.
    let mut scrub: Option<f64> = if value_resp.dragged() || value_resp.drag_stopped() { ui.data(|m| m.get_temp(g.scrub_id())) } else { None };
    let scrub_started = begin_scrub(ui, &g, &value_resp, &mut scrub, &mut typing);
    if scrub.is_none() {
        ui.data_mut(|m| m.remove::<f64>(g.scrub_id()));
    }
    update_typing_gesture(ui, &g, &value_resp, &mut typing);
    let mut out = SliderOut::default();
    // the thumb: a click there doesn't move the value, and resting on it says how to reset (the rest
    // of the track, which is clicked and dragged, gets no tooltip)
    if enabled && !resp.dragged() && resp.hover_pos().is_some_and(|p| g.on_thumb(p)) {
        resp.clone().on_hover_text(reset_hint.as_str());
    }
    if let Some(pos) = scrub {
        scrub_value(ui, &g, &value_resp, pos, scrub_started, &mut out);
    } else if let Some(draft) = typing.take() {
        typing = edit_value(ui, &g, draft, &mut out);
    } else if resp.double_clicked() || label_resp.double_clicked() {
        out.drag_started = true;
        out.drag_stopped = true;
        out.value = Some(spec.default);
    } else {
        pointer_edit(ui, &g, &resp, &mut out);
        nudge_edit(ui, &g, &resp, pointer_in_row, &mut out);
        if !crate::workspace::in_workspace(ui.ctx()) {
            side_scroll_edit(ui, &g, pointer_in_row, &mut out);
            wheel_edit(ui, &g, wheel_armed, pointer_in_row, &mut out);
        }
    }
    let v = out.value.unwrap_or(value);
    // paint
    let hovered = resp.hovered() || resp.dragged();
    let text_c = if enabled { t.text_label } else { t.text_disabled };
    let p = ui.painter();
    let workspace = crate::workspace::in_workspace(ui.ctx());
    if workspace && pointer_in_row && enabled && typing.is_none() {
        p.rect_filled(row, 0., t.text.gamma_multiply(0.035));
    }
    let label_p = if workspace { p.with_clip_rect(label_rect) } else { p.clone() };
    let label_bounds = label_p.text(label_rect.left_center(), Align2::LEFT_CENTER, label, t.font(12.5), text_c);
    if workspace && enabled && g.differs(spec.default) && label_bounds.right() + 9. < track_rect.left() {
        p.circle_filled(label_bounds.right_center() + vec2(6., 0.), 1.8, t.accent);
    }
    if typing.is_none() {
        slider_readout(ui, &t, &g, &value_resp, row, v);
        // the scrub pointer, as over Lightroom's values: a drag here changes the value
        if enabled && (value_resp.hovered() || scrub.is_some()) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
    }
    if workspace
        && let Some((text, _, _)) = &typing
        && invalid_draft(spec, text)
    {
        show_input_range(ui, &t, &g);
        return out;
    }
    let ring = THUMB_RING;
    let tx = g.to_x(v);
    paint_track(ui, track_rect, &spec.track, &t, tx, ring);
    let p = ui.painter();
    let ring_c = if !enabled {
        t.text_disabled
    } else if hovered {
        t.thumb_hover
    } else {
        t.thumb
    };
    if crate::workspace::in_workspace(ui.ctx()) {
        crate::workspace::material::fader(ui, pos2(tx, track_rect.center().y), &t, resp.has_focus() || hovered, g.differs(spec.default), enabled);
    } else {
        p.circle_filled(pos2(tx, track_rect.center().y), ring, t.chrome);
        p.circle_stroke(pos2(tx, track_rect.center().y), ring, Stroke::new(2.0, ring_c));
    }
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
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

    fn scrub_id(&self) -> egui::Id {
        self.id.with("scrub-pos")
    }

    /// The text field a value is typed in.
    fn field_id(&self) -> egui::Id {
        crate::text_field::id(&format!("sliderField:{}", self.spec.id))
    }

    fn step(&self) -> f64 {
        self.spec.step.max(1e-9)
    }

    /// `v` on the control's steps and within its range.
    fn snap(&self, v: f64) -> f64 {
        ((v / self.step()).round() * self.step()).clamp(self.spec.min, self.spec.max)
    }

    /// Whether `nv` is a different value from the one shown.
    fn differs(&self, nv: f64) -> bool {
        (nv - self.value).abs() > 1e-12
    }

    /// value ↔ track position: linear, except for the Kelvin temperature (`ControlSpec::position`)
    fn to_x(&self, v: f64) -> f32 {
        self.track_rect.left() + self.spec.position(v) as f32 * self.track_rect.width()
    }

    fn value_at_x(&self, x: f32) -> f64 {
        self.spec.value_at(f64::from((x - self.track_rect.left()) / self.track_rect.width()))
    }

    /// Whether `p` is on the thumb.
    fn on_thumb(&self, p: egui::Pos2) -> bool {
        (p.x - self.to_x(self.value)).abs() <= THUMB_RING + 1.0
    }

    /// A change made in one go (a click, a key, a wheel step): it starts and stops the drag at once.
    fn set_whole(&self, out: &mut SliderOut, nv: f64) {
        out.value = Some(nv);
        out.drag_started = true;
        out.drag_stopped = true;
    }

    /// Move to `nv` as a whole change, when it is a different value.
    fn set_whole_if_changed(&self, out: &mut SliderOut, nv: f64) {
        if self.differs(nv) {
            self.set_whole(out, nv);
        }
    }
}

fn slider_readout(ui: &Ui, t: &Tokens, g: &SliderLayout, value_resp: &Response, row: Rect, v: f64) {
    let spec = g.spec;
    let value_rect = g.value_rect;
    let enabled = g.enabled;
    let workspace = crate::workspace::in_workspace(ui.ctx());
    let text_c = if enabled { t.text_label } else { t.text_disabled };
    let p = ui.painter();
    let pad = if workspace {
        let active = value_resp.has_focus() || value_resp.hovered();
        if active {
            p.rect_filled(value_rect, 2., t.field);
            p.rect_stroke(value_rect, 2., Stroke::new(1., t.text_dim), egui::StrokeKind::Inside);
        }
        if value_rect.right() < row.right() - 22. {
            let unit = match spec.id {
                "light.exposure" => "EV",
                "wb.temp" if spec.max > 1000. => "K",
                _ => "",
            };
            p.text(value_rect.right_center(), Align2::LEFT_CENTER, unit, t.font(10.5), t.text_dim);
        }
        5.
    } else {
        0.
    };
    let color = if workspace && enabled && g.differs(spec.default) { t.accent } else { text_c };
    let font = if workspace { t.semibold(12.) } else { t.font(12.5) };
    p.text(value_rect.right_center() - vec2(pad, 0.), Align2::RIGHT_CENTER, shown_value(spec, v), font, color);
}

/// Tell screen readers the slider's range, step and the value as shown ("+0.50", "5600").
fn describe_slider(ui: &Ui, g: &SliderLayout, resp: &Response) {
    let shown = shown_value(g.spec, g.value);
    ui.ctx().accesskit_node_builder(resp.id, |node| {
        node.set_min_numeric_value(g.spec.min);
        node.set_max_numeric_value(g.spec.max);
        node.set_numeric_value_step(g.spec.step);
        node.set_value(shown);
        if g.enabled {
            node.add_action(egui::accesskit::Action::Increment);
            node.add_action(egui::accesskit::Action::Decrement);
        }
    });
}

/// A press on the readout that moves sideways starts a scrub: the edit the press opened is dropped. Returns whether
/// a scrub started this frame (`scrub` then holds its first position).
fn begin_scrub(ui: &mut Ui, g: &SliderLayout, value_resp: &Response, scrub: &mut Option<f64>, typing: &mut Option<Draft>) -> bool {
    if !g.enabled || scrub.is_some() || !value_resp.dragged() {
        return false;
    }
    let (Some(origin), Some(p)) = ui.input(|i| (i.pointer.press_origin(), i.pointer.interact_pos())) else { return false };
    if (p.x - origin.x).abs() < SCRUB_START {
        return false;
    }
    *typing = None;
    ui.data_mut(|m| m.remove::<Draft>(g.typing_id()));
    ui.memory_mut(|m| m.surrender_focus(g.field_id()));
    // the travel so far counts, so the value doesn't lag the pointer by the start distance
    let fine = if ui.input(|i| i.modifiers.shift) { 0.1 } else { 1.0 };
    *scrub = Some((g.spec.position(g.value) + f64::from((p.x - origin.x) / g.track_rect.width()) * fine).clamp(0.0, 1.0));
    true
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

/// Scrubbing the value moves it as dragging the thumb would: the pointer's sideways travel over the track's width (a
/// tenth with Shift), on the control's steps. `pos` is the unrounded track position reached so far.
fn scrub_value(ui: &mut Ui, g: &SliderLayout, value_resp: &Response, mut pos: f64, started: bool, out: &mut SliderOut) {
    if !started && value_resp.dragged() {
        let fine = if ui.input(|i| i.modifiers.shift) { 0.1 } else { 1.0 };
        let dx = ui.input(|i| i.pointer.delta().x);
        pos = (pos + f64::from(dx / g.track_rect.width()) * fine).clamp(0.0, 1.0);
    }
    let nv = g.snap(g.spec.value_at(pos));
    if g.differs(nv) {
        out.value = Some(nv);
    }
    out.drag_started = started;
    if value_resp.drag_stopped() {
        out.drag_stopped = true;
        ui.data_mut(|m| m.remove::<f64>(g.scrub_id()));
    } else {
        ui.data_mut(|m| m.insert_temp(g.scrub_id(), pos));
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
    let response = ui.interact(r, g.id.with("range-error"), Sense::hover());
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
    let invalid = crate::workspace::in_workspace(ui.ctx()) && g.enabled && invalid_draft(g.spec, &text);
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
        if crate::workspace::in_workspace(ui.ctx())
            && matches!(field.ending, Some(crate::text_field::Ending::Return | crate::text_field::Ending::Escape))
        {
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

/// Dragging the thumb or the track, or clicking the track.
fn pointer_edit(ui: &mut Ui, g: &SliderLayout, resp: &Response, out: &mut SliderOut) {
    if resp.drag_started() {
        out.drag_started = true;
    }
    if (resp.dragged() || resp.drag_started())
        && let Some(p) = resp.interact_pointer_pos()
    {
        let raw = if crate::workspace::in_workspace(ui.ctx()) {
            let anchor = g.id.with("drag-origin");
            let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
            let shift = ui.input(|i| i.modifiers.shift);
            let (x, pos) = if resp.drag_started() {
                let pos = if g.on_thumb(origin) || shift { g.spec.position(g.value) } else { g.spec.position(g.value_at_x(origin.x)) };
                (origin.x, pos)
            } else {
                ui.data(|d| d.get_temp::<(f32, f64)>(anchor)).unwrap_or((origin.x, g.spec.position(g.value)))
            };
            let factor = if shift { 0.1 } else { 1.0 };
            let next = (pos + factor * f64::from((p.x - x) / g.track_rect.width().max(1.))).clamp(0., 1.);
            ui.data_mut(|d| d.insert_temp(anchor, (p.x, next)));
            g.spec.value_at(next)
        } else if ui.input(|i| i.modifiers.shift) {
            fine_drag_value(ui, g)
        } else {
            g.value_at_x(p.x)
        };
        let nv = g.snap(raw);
        if g.differs(nv) {
            out.value = Some(nv);
        }
    } else if resp.clicked()
        && let Some(p) = resp.interact_pointer_pos()
        // a click on the thumb leaves it there, so the first click of a double-click on it isn't a
        // history step of its own before the reset
        && !g.on_thumb(p)
    {
        g.set_whole(out, g.snap(g.value_at_x(p.x)));
    }
    if resp.drag_stopped() {
        out.drag_stopped = true;
    }
}

/// A tenth of the pointer's movement along the track; the unrounded position is kept, so a slow drag adds up instead
/// of rounding back to the same step every frame.
fn fine_drag_value(ui: &mut Ui, g: &SliderLayout) -> f64 {
    let step = g.step();
    let fine_id = g.id.with("fine-pos");
    let dx = ui.input(|i| i.pointer.delta().x);
    let kept = ui.data(|m| m.get_temp::<f64>(fine_id)).filter(|&p| ((g.spec.value_at(p) / step).round() * step - g.value).abs() < step / 2.0);
    let pos = (kept.unwrap_or_else(|| g.spec.position(g.value)) + f64::from(dx / g.track_rect.width()) * 0.1).clamp(0.0, 1.0);
    ui.data_mut(|m| m.insert_temp(fine_id, pos));
    g.spec.value_at(pos)
}

/// The arrow keys (with either a hovered or a focused slider; Shift: five steps) and a screen reader's actions.
fn nudge_edit(ui: &mut Ui, g: &SliderLayout, resp: &Response, pointer_in_row: bool, out: &mut SliderOut) {
    let (inc, dec) = accessibility_nudge(ui, resp);
    if !g.enabled || out.value.is_some() || !(pointer_in_row || resp.has_focus() || inc || dec) {
        return;
    }
    let (up, down, shift) = ui.input_mut(|i| {
        let shift = i.modifiers.shift;
        let m = if shift { egui::Modifiers::SHIFT } else { egui::Modifiers::NONE };
        (i.consume_key(m, egui::Key::ArrowUp), i.consume_key(m, egui::Key::ArrowDown), shift)
    });
    let (up, down) = (up || inc, down || dec);
    if up || down {
        let nv = nudged(g.spec, g.value, if up { 1.0 } else { -1.0 } * if shift { 5.0 } else { 1.0 });
        g.set_whole_if_changed(out, nv);
    }
}

/// Sideways scrolling (a trackpad swipe, a tilting wheel, Shift+wheel) adjusts the slider under
/// the pointer, selected or not: the panel only scrolls vertically, so nothing else wants it.
/// Only a mostly sideways movement counts, so a slightly diagonal swipe that scrolls the panel
/// leaves the sliders it passes alone. Right raises the value, as dragging the thumb right does.
fn side_scroll_edit(ui: &mut Ui, g: &SliderLayout, pointer_in_row: bool, out: &mut SliderOut) {
    let side_id = g.id.with("side-rem");
    let (dx, dy) = ui.input(|i| (i.smooth_scroll_delta.x, i.smooth_scroll_delta.y));
    if !g.enabled || out.value.is_some() || !pointer_in_row || dx.abs() <= dy.abs() {
        ui.data_mut(|m| m.remove::<f32>(side_id));
        return;
    }
    // the vertical part would scroll the panel and move the slider out from under the pointer
    ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
    let mut remainder = ui.data(|m| m.get_temp::<f32>(side_id)).unwrap_or(0.0);
    let steps = wheel_nudges(&mut remainder, dx);
    ui.data_mut(|m| m.insert_temp(side_id, remainder));
    if steps != 0.0 {
        g.set_whole_if_changed(out, nudged(g.spec, g.value, steps));
    }
}

/// Wheel nudges require an explicitly selected (armed) slider, unlike regular panel scrolling.
/// Consume only the vertical component so a trackpad's horizontal scroll still works.
fn wheel_edit(ui: &mut Ui, g: &SliderLayout, armed: bool, pointer_in_row: bool, out: &mut SliderOut) {
    if !armed || !g.enabled || out.value.is_some() || !pointer_in_row {
        return;
    }
    let delta = ui.input_mut(|i| {
        let dy = i.smooth_scroll_delta.y;
        if dy != 0.0 {
            i.smooth_scroll_delta.y = 0.0;
        }
        dy
    });
    if delta == 0.0 {
        return;
    }
    let wheel_id = g.id.with("wheel-rem");
    let mut remainder = ui.data(|m| m.get_temp::<f32>(wheel_id)).unwrap_or(0.0);
    let steps = wheel_nudges(&mut remainder, delta);
    ui.data_mut(|m| m.insert_temp(wheel_id, remainder));
    if steps != 0.0 {
        g.set_whole_if_changed(out, nudged(g.spec, g.value, steps));
    }
}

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
fn wheel_slider_key() -> egui::Id {
    egui::Id::unique("lightcraft-wheel-slider")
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
