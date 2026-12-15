//! Window input. The host resolves widget geometry and the UI emits one bounded sequence.
/// Parse a control-protocol key name into an egui key. `egui::Key::from_name` is tried first;
/// then lowercase aliases cover `return`/`enter`, `esc`/`escape`, `delete`/`backspace` (both
/// Backspace), arrow names, space/tab, and backslash, slash and square brackets.
pub fn key_from(name: &str) -> Option<egui::Key> {
    egui::Key::from_name(name).or(match name.to_ascii_lowercase().as_str() {
        "enter" | "return" => Some(egui::Key::Enter),
        "esc" | "escape" => Some(egui::Key::Escape),
        "delete" | "backspace" => Some(egui::Key::Backspace),
        "left" => Some(egui::Key::ArrowLeft),
        "right" => Some(egui::Key::ArrowRight),
        "up" => Some(egui::Key::ArrowUp),
        "down" => Some(egui::Key::ArrowDown),
        "space" => Some(egui::Key::Space),
        "tab" => Some(egui::Key::Tab),
        "\\" | "backslash" => Some(egui::Key::Backslash),
        "/" | "slash" => Some(egui::Key::Slash),
        "[" => Some(egui::Key::OpenBracket),
        "]" => Some(egui::Key::CloseBracket),
        _ => None,
    })
}

/// Most clicks one `ui.click`/`ui.clickWidget` request may inject. The control server is a
/// local automation surface, but a request must not be able to fill memory with synthetic events.
pub const MAX_CLICKS: u64 = 16;
/// Most pointer-move steps one `ui.drag`/`ui.dragWidget` request may inject.
pub const MAX_DRAG_STEPS: u64 = 1000;

pub fn drag(events: &mut Vec<egui::Event>, a: egui::Pos2, b: egui::Pos2, steps: u64, m: egui::Modifiers) {
    let steps = steps.clamp(1, MAX_DRAG_STEPS);
    events.push(egui::Event::PointerMoved(a));
    events.push(egui::Event::PointerButton { pos: a, button: egui::PointerButton::Primary, pressed: true, modifiers: m });
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        events.push(egui::Event::PointerMoved(a + (b - a) * t));
    }
    events.push(egui::Event::PointerButton { pos: b, button: egui::PointerButton::Primary, pressed: false, modifiers: m });
}

pub fn click(events: &mut Vec<egui::Event>, at: egui::Pos2, button: egui::PointerButton, count: u64, modifiers: egui::Modifiers) {
    events.push(egui::Event::PointerMoved(at));
    for _ in 0..count.min(MAX_CLICKS) {
        for pressed in [true, false] {
            events.push(egui::Event::PointerButton { pos: at, button, pressed, modifiers });
        }
    }
}

/// Surrender egui's current keyboard focus before a chosen prompt button disappears.
pub fn clear_prompt_focus(ctx: &egui::Context) {
    ctx.memory_mut(|memory| {
        if let Some(id) = memory.focused() {
            memory.surrender_focus(id);
        }
    });
}

/// Whether a key press belongs to the prompt: Tab (optionally with Shift) or unmodified Enter,
/// Space or Escape.
fn prompt_key_allowed(key: egui::Key, modifiers: egui::Modifiers) -> bool {
    match key {
        egui::Key::Tab => modifiers.is_none() || modifiers.shift_only(),
        egui::Key::Enter | egui::Key::Space | egui::Key::Escape => modifiers.is_none(),
        _ => false,
    }
}

/// Whether an AccessKit action targets a prompt button on the root tree and is a Focus or Click
/// request.
fn prompt_accesskit_allowed(request: &egui::accesskit::ActionRequest, ids: &[(String, egui::Id)]) -> bool {
    request.target_tree == egui::accesskit::TreeId::ROOT
        && ids.iter().any(|(_, id)| id.accesskit_id() == request.target_node)
        && matches!(request.action, egui::accesskit::Action::Focus | egui::accesskit::Action::Click)
}

/// Whether `event` is the release half of a touch gesture. Its state lives in egui's private
/// `touch_states`, outside the `PointerState` that the prompt's cleanup resets, so it must survive
/// even before the prompt's first layout has settled.
pub fn touch_release(event: &egui::Event) -> bool {
    matches!(event, egui::Event::Touch { phase: egui::TouchPhase::End | egui::TouchPhase::Cancel, .. })
}

/// Applied equally to automation and native input. No event can address
/// a background node while the closing prompt owns the frame.
pub fn prompt_allows_event(event: &egui::Event, laid_out: bool, ids: &[(String, egui::Id)]) -> bool {
    match event {
        // Key releases and modifier/window-focus changes always survive: egui updates `keys_down`
        // from them in `begin_pass`, so dropping a release would leave a key held afterwards.
        egui::Event::Key { pressed: false, .. } | egui::Event::ModifiersChanged(_) | egui::Event::WindowFocused(_) => true,
        egui::Event::Key { key, pressed: true, modifiers, .. } => laid_out && prompt_key_allowed(*key, *modifiers),
        egui::Event::AccessKitActionRequest(request) => laid_out && prompt_accesskit_allowed(request, ids),
        egui::Event::Text(_)
        | egui::Event::Ime(_)
        | egui::Event::Cut
        | egui::Event::Copy
        | egui::Event::Paste(_)
        | egui::Event::PasteImage(_)
        | egui::Event::MiddleClickPaste { .. }
        | egui::Event::MouseWheel { .. }
        | egui::Event::Zoom(_)
        | egui::Event::Rotate(_) => false,
        // Pointer input at a settled prompt belongs to its backdrop or buttons. A new touch
        // gesture does not, but its End/Cancel must still clear egui's private touch state even
        // in the prompt's creation/transition frames.
        egui::Event::PointerMoved(_) | egui::Event::PointerButton { .. } | egui::Event::PointerGone => laid_out,
        touch @ egui::Event::Touch { .. } if touch_release(touch) => true,
        egui::Event::Touch { .. } => false,
        _ => true,
    }
}

/// Whether `event` is one the prompt's framework dialog reads while it draws: a key, a pointer
/// event or an AccessKit action (the host barrier already let only the prompt's own through).
pub fn prompt_event(event: &egui::Event) -> bool {
    matches!(
        event,
        egui::Event::Key { .. }
            | egui::Event::PointerMoved(_)
            | egui::Event::PointerButton { .. }
            | egui::Event::PointerGone
            | egui::Event::AccessKitActionRequest(_)
    )
}
