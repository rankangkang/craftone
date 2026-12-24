//! Settings › Slideshow: the tab composition plus the Playback and Export sections, adapted to
//! the workspace views in `lightcraft_workspace_ui::settings::slideshow`.

use lightcraft_workspace_api::settings::{PlaybackAction, PlaybackKey, PlaybackSettings};
use lightcraft_workspace_runtime::settings as runtime_settings;
use lightcraft_workspace_ui::settings::controls as shared_controls;
use lightcraft_workspace_ui::settings::slideshow as view;

use crate::LightcraftApp;
use crate::theme::Tokens;

#[cfg(test)]
use serde_json::{Value, json};

/// The Slideshow tab: the slide preview, then the settings, in one column the width of the page
/// (the page scrolls; a column beside the preview would be wider than the window). Without
/// `with_preview` the preview is left out: [`window`] has pinned it above the page.
pub(super) fn slideshow_tab(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, with_preview: bool) {
    if with_preview {
        crate::panels::slide_layout::preview(app, ui, t, f32::INFINITY);
        ui.add_space(6.0);
    }
    crate::panels::slide_templates::section(app, ui, t);
    ui.add_space(6.0);
    playback_section(app, ui, t);
    ui.add_space(6.0);
    crate::panels::slide_layout::sections(app, ui, t);
    ui.add_space(6.0);
    crate::panels::slide_overlays::sections(app, ui, t);
    ui.add_space(6.0);
    crate::panels::slide_titles::sections(app, ui, t);
    ui.add_space(6.0);
    export_section(app, ui, t);
}

fn gesture_key(key: PlaybackKey) -> &'static str {
    match key {
        PlaybackKey::SlideDuration => "slideshowSlide",
        PlaybackKey::FadeDuration => "slideshowFade",
        PlaybackKey::PanAndZoomAmount => "slideshowPanAndZoom",
    }
}

/// Export: PDF, JPEG sequence or video of the slideshow (View ▸ Slideshow ▸ Export Slideshow…).
fn export_section(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let labels = super::labels(ui.ctx());
    let running = app.runtime().session().slideshow_export.as_ref().is_some_and(|run| run.running());
    #[cfg(test)]
    let mut controls = Vec::new();
    let formats = view::export_section(ui, t, &labels, super::chrome(ui.ctx()), running, |response, launch| {
        #[cfg(test)]
        controls.push(serde_json::json!({
            "alias": launch.alias,
            "format": launch.format.id(),
            "real": launch.real,
            "enabled": launch.enabled,
            "responseId": format!("{:?}", response.id),
            "rect": format!("{:?}", response.rect),
            "clicked": launch.clicked,
        }));
        #[cfg(not(test))]
        let _ = (response, launch);
    });
    #[cfg(test)]
    {
        let receipt = serde_json::json!({
            "frame": ui.ctx().cumulative_frame_nr(),
            "pass": ui.ctx().cumulative_pass_nr(),
            "controls": controls,
        });
        ui.ctx().data_mut(|data| data.insert_temp(egui::Id::unique("slideshow-launcher-current-controls"), receipt));
    }
    for format in formats {
        let (id, params) = runtime_settings::export_command(format);
        let _ = app.run(id, params);
    }
}

fn playback_section(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let labels = super::labels(ui.ctx());
    let mut state = runtime_settings::playback_from_engine(&app.runtime().session().slideshow);
    let actions = view::playback(ui, t, &labels, super::chrome(ui.ctx()), &mut state);
    for action in actions {
        match &action {
            PlaybackAction::Slider { key, step } => {
                let start_key = shared_controls::owner(gesture_key(*key)).with("gesture-start");
                let mut start: Option<PlaybackSettings> = ui.data(|data| data.get_temp::<PlaybackSettings>(start_key));
                match runtime_settings::apply_playback_step(app.runtime_mut().session_mut(), *key, *step, &mut start) {
                    Ok(Some((id, params))) => {
                        let needs_save = runtime_settings::playback_step_needs_save(*key, *step);
                        let result = app.run(id, params);
                        if needs_save
                            && result.is_ok()
                            && let Err(error) = app.runtime_mut().session_mut().save_prefs()
                        {
                            log::warn!("slideshow: {error}");
                        }
                    }
                    Ok(None) => {}
                    Err(error) => log::warn!("settings: {error}"),
                }
                if let Some(start) = start {
                    ui.data_mut(|data| data.insert_temp(start_key, start));
                } else {
                    ui.data_mut(|data| data.remove::<PlaybackSettings>(start_key));
                }
            }
            _ => match runtime_settings::playback_command(&state, &action) {
                Ok(Some((id, params))) => {
                    let _ = app.run(id, params);
                }
                Ok(None) => {}
                Err(error) => log::warn!("settings: {error}"),
            },
        }
    }
}

#[cfg(test)]
#[path = "slideshow_export_launcher_candidate_flow_tests.rs"]
mod slideshow_export_launcher_candidate_flow_tests;

#[cfg(test)]
#[path = "slideshow_duration_flow_tests.rs"]
mod slideshow_duration_flow_tests;
