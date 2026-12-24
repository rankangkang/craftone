//! Slideshow export settings view (PDF, JPEG sequence, or video).

use craft::ui::contract::{Bind, Props as _, Show as _};
use craft::ui::text::NumberField;
use craft::ui::value_drag::Slider;
use egui::{RichText, Sense, Ui, vec2};
use lightcraft_workspace_api::dialogs::slideshow_export::{self as api, ExportSettings, Format};

use crate::form::measuring;
use crate::labels::Labels;
use crate::theme::Tokens;

use super::controls;

pub const KEYS: &[&str] = &[
    "Format",
    "PDF",
    "JPEG",
    "Video",
    "Size",
    "720p",
    "1080p",
    "Frame rate",
    "24 fps",
    "30 fps",
    "Container",
    "MP4",
    "WebM",
    "1024 px",
    "1920 px",
    "3840 px",
    "Quality",
    "Automatically show full screen",
    "One page per slide (the long side in pixels = points), with the slide duration and fade for the viewer's presentation mode.",
    "Numbered JPEG files (name-001.jpg…) in a new folder named in the next step.",
    "AV1 video, each slide held for its duration with its fades. No sound: music is not exported yet.",
    "Slides use the slideshow's layout, overlays and intro and ending screens, in view order.",
];

/// Slideshow export body. `summary` is the host's translated N photos · M slides · time line.
pub fn body(ui: &mut Ui, labels: &Labels, settings: &mut ExportSettings, summary: &str) {
    let t = Tokens::get(ui.ctx());
    ui.label(RichText::new(summary).color(t.text_dim));
    let before = settings.format;
    controls::choices_fill(
        ui,
        labels,
        "Format",
        "slideshowExportFormat",
        &[(Format::Pdf, "PDF"), (Format::Jpeg, "JPEG"), (Format::Video, "Video")],
        &mut settings.format,
    );
    if !measuring(ui) && settings.format != before {
        let full_screen = settings.full_screen;
        *settings = ExportSettings { full_screen, ..ExportSettings::for_format(settings.format) };
    }
    slideshow_size_rows(ui, labels, settings);
    quality_row(ui, labels, &mut settings.quality);
    let note = match settings.format {
        Format::Pdf => {
            controls::check_as(
                ui,
                "slideshowExportFullScreen",
                "check:slideshowExportFullScreen",
                labels.text("Automatically show full screen"),
                &mut settings.full_screen,
            );
            "One page per slide (the long side in pixels = points), with the slide duration and fade for the viewer's presentation mode."
        }
        Format::Jpeg => "Numbered JPEG files (name-001.jpg…) in a new folder named in the next step.",
        Format::Video => "AV1 video, each slide held for its duration with its fades. No sound: music is not exported yet.",
    };
    ui.label(RichText::new(labels.text(note)).color(t.text_dim));
    ui.label(
        RichText::new(labels.text("Slides use the slideshow's layout, overlays and intro and ending screens, in view order.")).color(t.text_dim),
    );
}

fn slideshow_size_rows(ui: &mut Ui, labels: &Labels, settings: &mut ExportSettings) {
    match settings.format {
        Format::Video => {
            controls::choices_fill(ui, labels, "Size", "slideshowExportSize", &api::VIDEO_SIZES, &mut settings.size);
            controls::choices_fill(ui, labels, "Frame rate", "slideshowExportFps", &api::FRAME_RATES, &mut settings.fps);
            let mut webm = settings.container == "webm";
            controls::choices_fill(ui, labels, "Container", "slideshowExportContainer", &api::CONTAINERS, &mut webm);
            if !measuring(ui) {
                settings.container = if webm { "webm".into() } else { "mp4".into() };
            }
        }
        _ => {
            controls::choices_fill(ui, labels, "Size", "slideshowExportSize", &api::IMAGE_SIZES, &mut settings.size);
        }
    }
}

/// Preserve the integer 1-100 slider and exact numeric entry of the native quality control.
fn quality_row(ui: &mut Ui, labels: &Labels, value: &mut u8) {
    let mut quality = f64::from(*value);
    controls::field(ui, labels.text("Quality"), |ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(140.0, 24.0), Sense::hover());
        let shown = Slider::new(Bind::bound(&mut quality), 1.0..=100.0)
            .id_salt("slideshowExportQuality")
            .label(labels.text("Quality").to_owned())
            .step(1.0)
            .show_at(ui, rect);
        controls::register(ui, "slider:slideshowExportQuality", &shown.response);
        let mut typed = Some(quality);
        let (rect, _) = ui.allocate_exact_size(vec2(64.0, 24.0), Sense::hover());
        let shown = NumberField::new(labels.text("Quality").to_owned(), Bind::bound(&mut typed))
            .id_salt("slideshowExportQualityValue")
            .range(1.0..=100.0)
            .step(1.0)
            .snap_typed(true)
            .commit_decimals(0)
            .fixed_decimals(0)
            .show_at(ui, rect);
        controls::register(ui, "sliderValue:slideshowExportQuality", &shown.response);
        if let Some(number) = typed.filter(|number| number.is_finite()) {
            quality = number;
        }
    });
    if !measuring(ui) {
        *value = quality.round().clamp(1.0, 100.0) as u8;
    }
}
