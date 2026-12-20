//! Settings › Slideshow: Playback and the Export launcher.
//!
//! The view lays out the playback settings and returns typed actions; duration gestures are
//! applied by the runtime/host so the starting settings are restored on cancel. Export only
//! returns the chosen format: the host opens the export dialog.

use craft::ui::buttons::Button;
use craft::ui::contract::{Props as _, Show as _};
use egui::Ui;
use lightcraft_workspace_api::settings::{FADE_MAX, PlaybackAction, PlaybackKey, PlaybackSettings, SLIDE_MAX, SLIDE_MIN, SlideshowExportFormat};

use crate::labels::Labels;
use crate::registry;
use crate::theme::Tokens;

use super::PageChrome;
use super::controls::{self, check, choices, heading, hint, row};

pub const KEYS: &[&str] = &[
    "Playback",
    "Manual slideshow",
    "A manual slideshow shows each slide until → or ← changes it. Exports still use the slide duration.",
    "Slide duration",
    "Fade duration",
    "A slide stays up for its duration, its fade in included. A fade of 0 cuts.",
    "Fade",
    "Crossfade",
    "Through black",
    "Through white",
    "Through a colour",
    "Fade colour",
    "Pan and zoom",
    "Amount",
    "Low",
    "High",
    "Each photo moves and zooms slowly while it is up, on a path of its own. Exports show the photos still.",
    "Random order",
    "Repeat (off: the slideshow ends after the last photo)",
    "Prepare previews in advance",
    "Renders the next slides while the current one is up, so fades never wait. Off: each slide renders when it is due (less memory and work).",
    "Slideshow in the View menu plays the photos in view from the selected one. These settings are saved with the library.",
    "Export",
    "Export PDF…",
    "Export JPEG…",
    "Export Video…",
    "The photos in view as slides, with the settings above. Progress shows in the activity stack.",
    "Red",
    "Green",
    "Blue",
    "Hex",
];

fn duration_slider(
    ui: &mut Ui,
    labels: &Labels,
    id: &str,
    label: &str,
    value: f64,
    range: std::ops::RangeInclusive<f64>,
    log: bool,
) -> Vec<controls::Step> {
    let shape = controls::Shape { label: labels.text(label), lo: *range.start(), hi: *range.end(), unit: "s", step: 0.1, log };
    controls::slider(ui, controls::owner(id), id, &shape, value)
}

/// Draw the Playback section and return its typed actions.
pub fn playback(ui: &mut Ui, t: &Tokens, labels: &Labels, chrome: PageChrome, state: &mut PlaybackSettings) -> Vec<PlaybackAction> {
    let mut actions = Vec::new();
    heading(ui, t, "Playback", labels.text("Playback"));

    let mut manual = state.manual;
    if check(ui, "settings.slideshowManual", &mut manual, labels.text("Manual slideshow")) {
        state.manual = manual;
        actions.push(PlaybackAction::SetManual(manual));
    }
    hint(ui, t, labels.text("A manual slideshow shows each slide until → or ← changes it. Exports still use the slide duration."));

    row(ui, t, labels.text("Slide duration"), |ui| {
        for step in duration_slider(ui, labels, "slideshowSlide", "Slide duration", state.slide_duration, SLIDE_MIN..=SLIDE_MAX, true) {
            actions.push(PlaybackAction::Slider { key: PlaybackKey::SlideDuration, step: controls::value_step(step) });
        }
    });
    row(ui, t, labels.text("Fade duration"), |ui| {
        for step in
            duration_slider(ui, labels, "slideshowFade", "Fade duration", state.fade_duration, 0.0..=FADE_MAX.min(state.slide_duration), false)
        {
            actions.push(PlaybackAction::Slider { key: PlaybackKey::FadeDuration, step: controls::value_step(step) });
        }
    });
    hint(ui, t, labels.text("A slide stays up for its duration, its fade in included. A fade of 0 cuts."));

    row(ui, t, labels.text("Fade"), |ui| {
        #[derive(Clone, Copy, PartialEq)]
        enum Fade {
            Cross,
            Black,
            White,
            Color,
        }
        let current = match state.fade_color {
            None => Fade::Cross,
            Some([0, 0, 0]) => Fade::Black,
            Some([255, 255, 255]) => Fade::White,
            Some(_) => Fade::Color,
        };
        let mut chosen = current;
        let options = [
            (Fade::Cross, labels.text("Crossfade")),
            (Fade::Black, labels.text("Through black")),
            (Fade::White, labels.text("Through white")),
            (Fade::Color, labels.text("Through a colour")),
        ];
        if choices(ui, "settingsSlideshowFade", &options, &mut chosen, chrome.workspace) {
            let color = match chosen {
                Fade::Cross => None,
                Fade::Black => Some([0, 0, 0]),
                Fade::White => Some([255, 255, 255]),
                Fade::Color => Some([64, 64, 64]),
            };
            state.fade_color = color;
            actions.push(PlaybackAction::SetFadeColor(color));
        }
        if chosen == Fade::Color {
            let color = state.fade_color.unwrap_or([64, 64, 64]);
            let channels = ["Red", "Green", "Blue"].map(|key| labels.text(key));
            if let Some(next) = controls::colour(
                ui,
                controls::owner("slideshowFadeColor"),
                "slideshowFadeColor",
                labels.text("Fade colour"),
                channels,
                labels.text("Hex"),
                color,
            ) {
                state.fade_color = Some(next);
                actions.push(PlaybackAction::SetFadeColor(Some(next)));
            }
        }
    });

    let mut pan = state.pan_and_zoom;
    if check(ui, "settings.slideshowPanAndZoom", &mut pan, labels.text("Pan and zoom")) {
        state.pan_and_zoom = pan;
        actions.push(PlaybackAction::SetPanAndZoom(pan));
    }
    row(ui, t, labels.text("Amount"), |ui| {
        ui.add_enabled_ui(state.pan_and_zoom, |ui| {
            ui.label(labels.text("Low"));
            let shape = controls::Shape { label: labels.text("Amount"), lo: 0.0, hi: 1.0, unit: "", step: 0.01, log: false };
            for step in controls::slider(ui, controls::owner("slideshowPanAndZoom"), "slideshowPanAndZoom", &shape, state.pan_and_zoom_amount) {
                actions.push(PlaybackAction::Slider { key: PlaybackKey::PanAndZoomAmount, step: controls::value_step(step) });
            }
            ui.label(labels.text("High"));
        });
    });
    hint(ui, t, labels.text("Each photo moves and zooms slowly while it is up, on a path of its own. Exports show the photos still."));

    let mut random = state.random_order;
    if check(ui, "settings.slideshowRandom", &mut random, labels.text("Random order")) {
        state.random_order = random;
        actions.push(PlaybackAction::SetRandomOrder(random));
    }
    let mut repeat = state.repeat;
    if check(ui, "settings.slideshowRepeat", &mut repeat, labels.text("Repeat (off: the slideshow ends after the last photo)")) {
        state.repeat = repeat;
        actions.push(PlaybackAction::SetRepeat(repeat));
    }
    let mut prepare = state.prepare_previews;
    if check(ui, "settings.slideshowPrepare", &mut prepare, labels.text("Prepare previews in advance")) {
        state.prepare_previews = prepare;
        actions.push(PlaybackAction::SetPreparePreviews(prepare));
    }
    hint(
        ui,
        t,
        labels.text(
            "Renders the next slides while the current one is up, so fades never wait. Off: each slide renders when it is due (less memory and work).",
        ),
    );
    hint(ui, t, labels.text("Slideshow in the View menu plays the photos in view from the selected one. These settings are saved with the library."));
    actions
}

/// What a launcher button did this pass, for the host's diagnostics and action dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExportLaunch {
    pub alias: &'static str,
    pub format: SlideshowExportFormat,
    pub real: bool,
    pub enabled: bool,
    pub clicked: bool,
}

/// Draw the Export section. `running` disables every format while an export runs.
pub fn export_section(
    ui: &mut Ui,
    t: &Tokens,
    labels: &Labels,
    _chrome: PageChrome,
    running: bool,
    mut observe: impl FnMut(&egui::Response, ExportLaunch),
) -> Vec<SlideshowExportFormat> {
    let mut formats = Vec::new();
    heading(ui, t, "Export", labels.text("Export"));
    let real = controls::live(ui);
    let enabled = real && ui.is_enabled() && !running;
    ui.horizontal_wrapped(|ui| {
        for (id, alias, label, format) in [
            ("slideshowExportPdf", "button:slideshowExportPdf", "Export PDF…", SlideshowExportFormat::Pdf),
            ("slideshowExportJpeg", "button:slideshowExportJpeg", "Export JPEG…", SlideshowExportFormat::Jpeg),
            ("slideshowExportVideo", "button:slideshowExportVideo", "Export Video…", SlideshowExportFormat::Video),
        ] {
            let shown = Button::new(labels.text(label).to_owned()).id_salt(("slideshow-export-launcher", id)).enabled(enabled).show(ui);
            let clicked = shown.clicked();
            if real {
                registry::register_response(alias, shown.response.rect, &shown.response);
            }
            observe(&shown.response, ExportLaunch { alias, format, real, enabled, clicked });
            if enabled && ui.is_enabled() && clicked {
                formats.push(format);
            }
        }
    });
    hint(ui, t, labels.text("The photos in view as slides, with the settings above. Progress shows in the activity stack."));
    formats
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_cover_the_playback_and_export_sections() {
        for key in ["Playback", "Slide duration", "Fade", "Export", "Export PDF…"] {
            assert!(KEYS.contains(&key), "{key}");
        }
    }
}
