//! Slideshow export conversion, validation, and request payloads.

use lightcraft_engine::slideshow_export as engine;
use lightcraft_workspace_api::dialogs::slideshow_export as api;
use serde_json::{Value, json};

pub fn settings_to_engine(value: &api::ExportSettings) -> engine::ExportSettings {
    engine::ExportSettings {
        format: match value.format {
            api::Format::Pdf => engine::Format::Pdf,
            api::Format::Jpeg => engine::Format::Jpeg,
            api::Format::Video => engine::Format::Video,
        },
        size: value.size,
        quality: value.quality,
        fps: value.fps,
        container: value.container.clone(),
        full_screen: value.full_screen,
        speed: value.speed,
    }
}

pub fn settings_from_engine(value: &engine::ExportSettings) -> api::ExportSettings {
    api::ExportSettings {
        format: match value.format {
            engine::Format::Pdf => api::Format::Pdf,
            engine::Format::Jpeg => api::Format::Jpeg,
            engine::Format::Video => api::Format::Video,
        },
        size: value.size,
        quality: value.quality,
        fps: value.fps,
        container: value.container.clone(),
        full_screen: value.full_screen,
        speed: value.speed,
    }
}

pub fn validate(value: &api::ExportSettings) -> Result<(), String> {
    let (lo, hi) = if value.format == api::Format::Video { (api::VIDEO_MIN, api::VIDEO_MAX) } else { (api::SIZE_MIN, api::SIZE_MAX) };
    if !(lo..=hi).contains(&value.size) {
        return Err(format!("`size` must be a whole number from {lo} to {hi}, not {}", value.size));
    }
    if !(1..=100).contains(&value.quality) {
        return Err(format!("`quality` must be a whole number from 1 to 100, not {}", value.quality));
    }
    if !api::FPS.contains(&value.fps) {
        return Err(format!("`fps` must be 24, 25, 30 or 60, not {}", value.fps));
    }
    if !matches!(value.container.as_str(), "mp4" | "webm") {
        return Err(format!("`container` must be \"mp4\" or \"webm\", not {:?}", value.container));
    }
    if !(1..=10).contains(&value.speed) {
        return Err(format!("`speed` must be a whole number from 1 to 10, not {}", value.speed));
    }
    Ok(())
}

pub fn payload(value: &api::ExportSettings) -> Value {
    json!({
        "format": value.format.id(),
        "size": value.size,
        "quality": value.quality,
        "fps": value.fps,
        "container": value.container,
        "fullScreen": value.full_screen,
        "speed": value.speed,
    })
}
