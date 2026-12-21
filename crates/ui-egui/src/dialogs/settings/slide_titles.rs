//! Settings ▸ Slideshow ▸ Titles: host adapter for the workspace view.
//!
//! The intro/ending screen controls live in `lightcraft_workspace_ui::settings::slide_titles`;
//! this adapter keeps the engine-facing API and applies typed title actions immediately.

use lightcraft_engine::slideshow::Title;
use lightcraft_workspace_api::settings::TitleAction;
use lightcraft_workspace_runtime::settings as runtime_settings;
use lightcraft_workspace_ui::settings::slide_titles as view;

use crate::LightcraftApp;
use crate::theme::Tokens;

#[cfg(test)]
use serde_json::{Value, json};

/// What the Settings preview shows: a title screen, or (`None`) the active photo's slide.
pub fn preview_shows(ctx: &egui::Context) -> Option<Title> {
    view::preview_shows(ctx).map(runtime_settings::title_from_api)
}

pub fn set_preview_shows(ctx: &egui::Context, title: Option<Title>) {
    view::set_preview_shows(ctx, title.map(runtime_settings::title_to_api));
}

/// The Photo / Intro / Ending buttons over the preview
/// (`button:settingsSlideshowPreviewShows-{0,1,2}`).
pub fn preview_choice(ui: &mut egui::Ui) {
    let labels = super::labels(ui.ctx());
    view::preview_choice_in(ui, &labels, super::chrome(ui.ctx()));
}

fn apply_title_actions(app: &mut LightcraftApp, actions: Vec<TitleAction>) {
    for action in actions {
        if matches!(action, TitleAction::SetScale { preview: true, .. } | TitleAction::SetDuration { preview: true, .. }) {
            if let Err(error) = runtime_settings::apply_titles_preview(app.runtime_mut().session_mut(), &action) {
                log::warn!("settings: {error}");
            }
            continue;
        }
        match runtime_settings::titles_command(&action) {
            Ok(Some((id, params))) => {
                let _ = app.run(id, params);
            }
            Ok(None) => {}
            Err(error) => log::warn!("settings: {error}"),
        }
    }
}

/// Enable is independent for each title screen; disabled controls never commit.
#[cfg(test)]
fn screen_enable(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    title: Title,
    s: &lightcraft_engine::slide_title::TitleScreen,
    name: &str,
    label: &str,
) -> bool {
    let labels = super::labels(ui.ctx());
    let mut state = runtime_settings::title_screen_from_engine(s);
    let (on, actions) = view::screen_enable(ui, &labels, runtime_settings::title_to_api(title), &mut state, name, label);
    apply_title_actions(app, actions);
    on
}

/// Content and its optional editor are one workflow. Colour/scale/duration stay with `sections`.
#[cfg(test)]
fn screen_content(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    t: &Tokens,
    title: Title,
    s: &lightcraft_engine::slide_title::TitleScreen,
    name: &str,
    content_id: &str,
) {
    let labels = super::labels(ui.ctx());
    let mut state = runtime_settings::title_screen_from_engine(s);
    let spec = view::ScreenRef { title: runtime_settings::title_to_api(title), name, content_id };
    let actions = view::screen_content(ui, t, &labels, super::chrome(ui.ctx()), &mut state, &spec);
    apply_title_actions(app, actions);
}

/// The Titles section.
pub fn sections(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let labels = super::labels(ui.ctx());
    let mut state = runtime_settings::titles_from_engine(&app.runtime().session().slide_titles);
    let slide_duration = app.runtime().session().slideshow.slide_duration;
    let warnings = runtime_settings::title_warnings(app.runtime().session());
    let actions = view::sections(ui, t, &labels, super::chrome(ui.ctx()), &mut state, slide_duration, &warnings);
    apply_title_actions(app, actions);
}

#[cfg(test)]
#[path = "slide_title_screen_flow_tests.rs"]
mod slide_title_screen_flow_tests;
