//! Keyboard navigation in the launch chooser. The dialog still owns Escape
//! and a focused button owns Enter.
pub fn chooser_keys(ctx: &egui::Context, n: usize, selected: Option<usize>) -> (Option<usize>, bool) {
    let focused = ctx.memory(|m| m.focused().is_some());
    use egui::{Key, Modifiers};
    let (up, down, enter) = ctx.input_mut(|i| {
        let up = i.consume_key(Modifiers::NONE, Key::ArrowUp);
        let down = i.consume_key(Modifiers::NONE, Key::ArrowDown);
        let enter = !focused && i.consume_key(Modifiers::NONE, Key::Enter);
        // (Escape is left for the framework dialog, which reads it during the pass)
        (up, down, enter)
    });
    let selection = if (up || down) && n > 0 {
        let at = match selected {
            Some(s) if up => s.saturating_sub(1),
            Some(s) => (s + 1).min(n - 1),
            None => 0,
        };
        Some(at)
    } else {
        None
    };
    (selection, enter)
}
