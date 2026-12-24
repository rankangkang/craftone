//! Pure layout and policy models for the shared modal dialog shell.

/// Room kept free above and below a dialog (#781).
pub const DIALOG_SCREEN_MARGIN: f32 = 12.0;

/// A dialog's title bar, frame and button row before the first frame measures them.
pub const DIALOG_CHROME_GUESS: f32 = 100.0;

/// A dialog's options never get less room than this, however short the window.
pub const DIALOG_MIN_BODY: f32 = 80.0;

/// A list that scrolls on its own never gets shorter than this to make its dialog fit.
pub const DIALOG_MIN_LIST: f32 = 120.0;

/// The framework dialog's padding on both sides of its body, together.
pub const DIALOG_PADDING: f32 = 16.0;

/// The width a dialog starts at when it has no rule of its own.
pub const DIALOG_DEFAULT_WIDTH: f32 = 380.0;

pub const DIALOG_SMART_RULES_WIDTH: f32 = 680.0;
pub const DIALOG_ALL_METADATA_WIDTH: f32 = 620.0;
pub const DIALOG_PRINT_WIDTH: f32 = 1100.0;
pub const DIALOG_FACE_MODEL_WIDTH: f32 = 460.0;
pub const DIALOG_LIGHTROOM_CATALOG_WIDTH: f32 = 440.0;
pub const DIALOG_LIGHTROOM_DESTINATION_WIDTH: f32 = 480.0;
pub const DIALOG_WELCOME_WIDTH: f32 = 460.0;
pub const DIALOG_WHATS_NEW_WIDTH: f32 = 560.0;
pub const DIALOG_LENS_DATABASE_WIDTH: f32 = 440.0;
pub const DIALOG_MANAGE_EFFECTS_WIDTH: f32 = 560.0;
pub const DIALOG_EXPORT_WIDTH: f32 = 599.2;

/// The last frame a dialog was drawn and stayed open, for backdrop clicks.
pub const BACKDROP_SHOWN: &str = "dialog-backdrop-shown";

/// Where a backdrop press was remembered until its release.
pub const BACKDROP_PRESS: &str = "dialog-backdrop-press";

/// How a dialog's confirm button looks: accent-filled when it makes or brings in
/// something, plain when it deletes or removes (never the eye-catching default)
/// or when the dialog only shows something (its Close).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmStyle {
    Primary,
    Plain,
}

/// One button of a framework dialog footer: its shown label, its automation name,
/// whether it can be used and whether it has the accent fill.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FooterSpec {
    pub label: String,
    pub name: String,
    pub enabled: bool,
    pub primary: bool,
}

/// The vertical chrome of a dialog before its body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DialogChrome {
    pub screen_height: f32,
    pub settings: bool,
    pub measured: f32,
}

impl DialogChrome {
    /// The top of a centered dialog, clamped to the screen margin.
    pub fn top(&self) -> f32 {
        dialog_top(self.screen_height)
    }

    /// The greatest height of the dialog's body.
    pub fn body_max(&self) -> f32 {
        dialog_body_max(self.screen_height, self.settings, self.measured)
    }
}

/// The horizontal sizing model of a dialog.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DialogMetrics {
    pub screen_width: f32,
    pub screen_height: f32,
}

impl DialogMetrics {
    pub fn new(screen_width: f32, screen_height: f32) -> Self {
        Self { screen_width, screen_height }
    }

    /// Body width available after both screen margins and dialog padding.
    pub fn room(&self) -> f32 {
        dialog_room(self.screen_width)
    }

    /// The body width first shown (content may widen it later).
    pub fn width(&self, initial: f32, widest: f32) -> f32 {
        dialog_width(initial, widest, self.room())
    }

    /// The viewport share left after both screen margins.
    pub fn viewport_share(&self) -> (f32, f32) {
        viewport_share(self.screen_width, self.screen_height)
    }
}

/// The top edge shared by centered dialogs.
pub fn dialog_top(screen_height: f32) -> f32 {
    (screen_height * 0.08).clamp(DIALOG_SCREEN_MARGIN, 96.0)
}

/// The greatest body height, keeping at least [`DIALOG_MIN_BODY`] outside Settings.
pub fn dialog_body_max(screen_height: f32, settings: bool, chrome: f32) -> f32 {
    let chrome = chrome.max(DIALOG_CHROME_GUESS);
    if settings {
        screen_height - dialog_top(screen_height) - DIALOG_SCREEN_MARGIN - chrome
    } else {
        (screen_height - 2.0 * DIALOG_SCREEN_MARGIN - chrome).max(DIALOG_MIN_BODY)
    }
}

/// The body width available after both screen margins and dialog padding.
pub fn dialog_room(screen_width: f32) -> f32 {
    screen_width - 2.0 * DIALOG_SCREEN_MARGIN - DIALOG_PADDING
}

/// The initial width of a dialog, capped to the room and widened to remembered content.
pub fn dialog_width(initial: f32, widest: f32, room: f32) -> f32 {
    initial.min(room).max(widest).max(1.0)
}

/// The viewport share left after both screen margins.
pub fn viewport_share(screen_width: f32, screen_height: f32) -> (f32, f32) {
    (
        (1.0 - 2.0 * DIALOG_SCREEN_MARGIN / screen_width.max(1.0)).clamp(0.5, 1.0),
        (1.0 - 2.0 * DIALOG_SCREEN_MARGIN / screen_height.max(1.0)).clamp(0.5, 1.0),
    )
}

/// A self-scrolling list's height: `preferred`, less what the dialog needs to fit.
pub fn list_height(preferred: f32, shrink: f32) -> f32 {
    (preferred - shrink).max(preferred.min(DIALOG_MIN_LIST))
}

/// How much a self-scrolling list should give up next frame so the dialog fits.
pub fn list_shrink(content_height: f32, applied: f32, max_height: f32) -> f32 {
    (content_height + applied - max_height).max(0.0)
}

/// The dialog chrome measured around a body shown whole, when the measurement is plausible.
pub fn measured_chrome(window_height: f32, content_height: f32, body_max: f32, current_chrome: f32, screen_height: f32) -> Option<f32> {
    let measured = window_height - content_height;
    let current = current_chrome.max(DIALOG_CHROME_GUESS);
    (content_height > 0.0 && content_height <= body_max && measured > current + 0.5 && measured < screen_height / 2.0).then_some(measured)
}

/// Content wider than the current dialog grows it once, never every frame.
pub fn grown_width(content_width: f32, max_width: f32, already_grown: bool, room: f32) -> Option<f32> {
    (content_width > max_width + 0.5 && !already_grown).then_some(content_width.min(room))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_stay_inside_the_room_and_lists_shrink_only_when_short() {
        let metrics = DialogMetrics::new(800.0, 600.0);
        let room = metrics.room();
        assert!(room < metrics.screen_width);
        assert!(metrics.width(DIALOG_DEFAULT_WIDTH, 0.0) <= room);
        assert!(metrics.width(DIALOG_DEFAULT_WIDTH, room - 1.0) <= room);

        assert_eq!(list_height(440.0, 0.0), 440.0);
        assert_eq!(list_height(440.0, 40.0), 400.0);
        assert_eq!(list_height(100.0, 80.0), 100.0, "short lists keep their preferred size");
        assert_eq!(list_shrink(500.0, 24.0, 440.0), 84.0);
        assert_eq!(list_shrink(300.0, 24.0, 440.0), 0.0);
    }

    #[test]
    fn body_room_respects_settings_and_the_minimum() {
        let chrome = DialogChrome { screen_height: 180.0, settings: false, measured: 0.0 };
        assert_eq!(chrome.body_max(), DIALOG_MIN_BODY);
        let settings = DialogChrome { screen_height: 700.0, settings: true, measured: 0.0 };
        assert_eq!(settings.body_max(), 700.0 - settings.top() - DIALOG_SCREEN_MARGIN - DIALOG_CHROME_GUESS);
        assert!(measured_chrome(500.0, 380.0, 400.0, DIALOG_CHROME_GUESS, 900.0).is_some());
    }
}
