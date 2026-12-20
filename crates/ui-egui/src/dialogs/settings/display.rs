use super::appearance::appearance;
use super::{LightcraftApp, Tokens, Value, json};
use lightcraft_workspace_api::settings::{
    DisplayAction, GridBadges as ApiGridBadges, InfoOverlay as ApiInfoOverlay, InterfaceAction, InterfaceSettings, KeywordChips as ApiKeywordChips,
    LoupeAction, LoupeInfo as ApiLoupeInfo, LoupeInfoField as ApiLoupeInfoField, LoupeSettings, TempScale as ApiTempScale,
};
use lightcraft_workspace_runtime::settings as runtime_settings;
use lightcraft_workspace_ui::settings::appearance as appearance_view;
use lightcraft_workspace_ui::settings::display as view;

// ---------------------------------------------------------------------------------- Interface

/// The monitor profile (`app.displayProfile`): previews are shown through the display's ICC
/// profile, so wide-gamut and calibrated displays show colours as they are.
pub(super) fn display_tab(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let labels = super::labels(ui.ctx());
    let current = app.renderer.display().cloned();
    let screen = current.as_ref().is_some_and(|d| d.path == crate::SCREEN_PROFILE);
    let mut describe = current.as_ref().map(|d| d.describe());
    if screen && let Some(describe) = &mut describe {
        describe["screen"] = json!(true);
    }
    let mut state = match runtime_settings::display_settings(
        describe.as_ref(),
        &app.ui.settings.display_profile,
        app.display_error.as_deref(),
        app.services.pick_display_profile.is_some(),
        app.services.screen_profile.is_some(),
        cfg!(target_os = "linux"),
    ) {
        Ok(state) => state,
        Err(error) => {
            log::warn!("settings: {error}");
            return;
        }
    };
    let actions = view::show(ui, t, &labels, &mut state);
    for action in actions {
        if let Err(error) = runtime_settings::validate_display_action(&state, &action) {
            log::warn!("settings: {error}");
            continue;
        }
        match action {
            DisplayAction::ChooseProfile => {
                if let Some(path) = app.services.pick_display_profile.as_mut().and_then(|pick| pick().into_iter().next()) {
                    app.ui.settings.display_profile = path;
                }
            }
            DisplayAction::ClearProfile => app.ui.settings.display_profile.clear(),
        }
    }
}

pub(super) fn interface_tab(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let system = app.system_theme(ui.ctx());
    appearance(ui, t, &mut app.ui.settings, system);
    let labels = super::labels(ui.ctx());
    let mut state = interface_snapshot(app);
    let actions = appearance_view::interface(ui, t, &labels, super::chrome(ui.ctx()), &mut state);
    for action in actions {
        if let Err(error) = runtime_settings::apply_interface_action(&mut state, &action) {
            log::warn!("settings: {error}");
            continue;
        }
        apply_interface_action(app, action);
    }
}

fn interface_snapshot(app: &LightcraftApp) -> InterfaceSettings {
    InterfaceSettings {
        reduce_motion: app.reduce_motion(),
        reduce_motion_override: app.ui.settings.reduce_motion.is_some(),
        reduce_motion_system_available: app.system_reduce_motion_available(),
        film_names: app.ui.settings.film_names,
        film_badges: app.ui.settings.film_badges,
        grid_badges: grid_to_api(app.ui.settings.grid_badges),
        show_filenames: app.ui.show_filenames,
        keyword_chips: keyword_to_api(app.ui.settings.keyword_chips),
        navigator: app.ui.navigator,
        info_overlay: overlay_to_api(app.ui.info_overlay),
        temp_scale: temp_to_api(app.ui.settings.temp_scale),
    }
}

fn apply_interface_action(app: &mut LightcraftApp, action: InterfaceAction) {
    match action {
        InterfaceAction::SetReduceMotion(on) => app.ui.settings.reduce_motion = Some(on),
        InterfaceAction::FollowSystemReduceMotion => app.ui.settings.reduce_motion = None,
        InterfaceAction::SetFilmNames(on) => app.ui.settings.film_names = on,
        InterfaceAction::SetFilmBadges(on) => app.ui.settings.film_badges = on,
        InterfaceAction::SetGridBadges(badges) => app.ui.settings.grid_badges = grid_from_api(badges),
        InterfaceAction::SetShowFilenames(on) => app.ui.show_filenames = on,
        InterfaceAction::SetKeywordChips(chips) => app.ui.settings.keyword_chips = keyword_from_api(chips),
        InterfaceAction::SetNavigator(on) => app.ui.navigator = on,
        InterfaceAction::SetInfoOverlay(overlay) => app.ui.info_overlay = overlay_from_api(overlay),
        InterfaceAction::SetTempScale(scale) => app.ui.settings.temp_scale = temp_from_api(scale),
    }
}

fn overlay_to_api(overlay: crate::state::InfoOverlay) -> ApiInfoOverlay {
    match overlay {
        crate::state::InfoOverlay::Off => ApiInfoOverlay::Off,
        crate::state::InfoOverlay::Basic => ApiInfoOverlay::Basic,
        crate::state::InfoOverlay::Exposure => ApiInfoOverlay::Exposure,
    }
}

fn overlay_from_api(overlay: ApiInfoOverlay) -> crate::state::InfoOverlay {
    match overlay {
        ApiInfoOverlay::Off => crate::state::InfoOverlay::Off,
        ApiInfoOverlay::Basic => crate::state::InfoOverlay::Basic,
        ApiInfoOverlay::Exposure => crate::state::InfoOverlay::Exposure,
    }
}

fn field_to_api(field: crate::state::LoupeInfoField) -> ApiLoupeInfoField {
    match field {
        crate::state::LoupeInfoField::None => ApiLoupeInfoField::None,
        crate::state::LoupeInfoField::FileName => ApiLoupeInfoField::FileName,
        crate::state::LoupeInfoField::CaptureDate => ApiLoupeInfoField::CaptureDate,
        crate::state::LoupeInfoField::Dimensions => ApiLoupeInfoField::Dimensions,
        crate::state::LoupeInfoField::Exposure => ApiLoupeInfoField::Exposure,
        crate::state::LoupeInfoField::Camera => ApiLoupeInfoField::Camera,
        crate::state::LoupeInfoField::Lens => ApiLoupeInfoField::Lens,
        crate::state::LoupeInfoField::CameraAndLens => ApiLoupeInfoField::CameraAndLens,
    }
}

fn field_from_api(field: ApiLoupeInfoField) -> crate::state::LoupeInfoField {
    match field {
        ApiLoupeInfoField::None => crate::state::LoupeInfoField::None,
        ApiLoupeInfoField::FileName => crate::state::LoupeInfoField::FileName,
        ApiLoupeInfoField::CaptureDate => crate::state::LoupeInfoField::CaptureDate,
        ApiLoupeInfoField::Dimensions => crate::state::LoupeInfoField::Dimensions,
        ApiLoupeInfoField::Exposure => crate::state::LoupeInfoField::Exposure,
        ApiLoupeInfoField::Camera => crate::state::LoupeInfoField::Camera,
        ApiLoupeInfoField::Lens => crate::state::LoupeInfoField::Lens,
        ApiLoupeInfoField::CameraAndLens => crate::state::LoupeInfoField::CameraAndLens,
    }
}

fn grid_to_api(badges: crate::state::GridBadges) -> ApiGridBadges {
    match badges {
        crate::state::GridBadges::Auto => ApiGridBadges::Auto,
        crate::state::GridBadges::Always => ApiGridBadges::Always,
        crate::state::GridBadges::Never => ApiGridBadges::Never,
    }
}

fn grid_from_api(badges: ApiGridBadges) -> crate::state::GridBadges {
    match badges {
        ApiGridBadges::Auto => crate::state::GridBadges::Auto,
        ApiGridBadges::Always => crate::state::GridBadges::Always,
        ApiGridBadges::Never => crate::state::GridBadges::Never,
    }
}

fn keyword_to_api(chips: crate::state::KeywordChips) -> ApiKeywordChips {
    match chips {
        crate::state::KeywordChips::Paths => ApiKeywordChips::Paths,
        crate::state::KeywordChips::Grouped => ApiKeywordChips::Grouped,
    }
}

fn keyword_from_api(chips: ApiKeywordChips) -> crate::state::KeywordChips {
    match chips {
        ApiKeywordChips::Paths => crate::state::KeywordChips::Paths,
        ApiKeywordChips::Grouped => crate::state::KeywordChips::Grouped,
    }
}

fn temp_to_api(scale: lightcraft_develop::KelvinScale) -> ApiTempScale {
    match scale {
        lightcraft_develop::KelvinScale::Lightroom => ApiTempScale::Standard,
        lightcraft_develop::KelvinScale::Logarithmic => ApiTempScale::Logarithmic,
        lightcraft_develop::KelvinScale::Mired => ApiTempScale::Mired,
    }
}

fn temp_from_api(scale: ApiTempScale) -> lightcraft_develop::KelvinScale {
    match scale {
        ApiTempScale::Standard => lightcraft_develop::KelvinScale::Lightroom,
        ApiTempScale::Logarithmic => lightcraft_develop::KelvinScale::Logarithmic,
        ApiTempScale::Mired => lightcraft_develop::KelvinScale::Mired,
    }
}

/// View ▸ Loupe Overlay ▸ View Options… (⌘J), Lightroom Classic's Loupe View tab: whether the info overlay shows and
/// which, the three lines each of Info 1 and Info 2 shows, which of them shows briefly when the
/// photo changes, and whether the loupe shows its loading and rendering message
/// (`view.viewOptions`). Changes apply as they are made.
pub(in super::super) fn view_options(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let labels = super::labels(ui.ctx());
    let mut state = LoupeSettings {
        info_overlay: overlay_to_api(app.ui.info_overlay),
        info: ApiLoupeInfo {
            info1: app.ui.settings.loupe_info.info1.map(field_to_api),
            info2: app.ui.settings.loupe_info.info2.map(field_to_api),
            briefly: overlay_to_api(app.ui.settings.loupe_info.briefly),
        },
        messages: app.ui.settings.loupe_messages,
    };
    let actions = view::view_options(ui, t, &labels, super::chrome(ui.ctx()), &mut state);
    for action in actions {
        if let Err(error) = runtime_settings::apply_loupe_action(&mut state, &action) {
            log::warn!("settings: {error}");
            continue;
        }
        match action {
            LoupeAction::SetInfoOverlay(overlay) => app.ui.info_overlay = overlay_from_api(overlay),
            LoupeAction::SetInfo1(lines) => app.ui.settings.loupe_info.info1 = lines.map(field_from_api),
            LoupeAction::SetInfo2(lines) => app.ui.settings.loupe_info.info2 = lines.map(field_from_api),
            LoupeAction::SetBriefly(overlay) => app.ui.settings.loupe_info.briefly = overlay_from_api(overlay),
            LoupeAction::SetMessages(on) => app.ui.settings.loupe_messages = on,
        }
    }
}

#[cfg(test)]
#[path = "loupe_view_options_flow_tests.rs"]
mod loupe_view_options_flow_tests;

// ----------------------------------------------------------------------------------- Slideshow

/// A playback duration slider (`slider:{id}`). While it is dragged the value changes in memory
/// (the slideshow reads it); letting go saves it through `slideshow.playback`.
///
/// A preview is worked out from the settings the gesture began with, not from the last preview:
/// a slide shorter than the fade clamps the fade, and playing that back onto the clamped settings
/// would keep the fade short for good, even when Escape gives the slide back or the gesture is let
/// go at a slide that allows the longer fade again.
pub(super) fn duration_slider(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    key: &str,
    value: f64,
    range: std::ops::RangeInclusive<f64>,
) {
    use super::controls::{self, Shape, Step};
    let shape = Shape { label, lo: *range.start(), hi: *range.end(), unit: "s", step: 0.1, log: key == "slideDuration" };
    // the settings the gesture began with, kept for its previews and its save
    let start_key = controls::owner(id).with("gesture-start");
    let held = |ui: &egui::Ui| ui.data(|d| d.get_temp::<lightcraft_engine::slideshow::PlaybackSettings>(start_key));
    for step in controls::slider(ui, controls::owner(id), id, &shape, value) {
        match step {
            Step::Begin(_) => {
                let start = app.session.slideshow.clone();
                ui.data_mut(|d| d.insert_temp(start_key, start));
            }
            Step::Preview(v) => {
                let start = held(ui).unwrap_or_else(|| {
                    // a gesture whose Begin this pass did not see: the settings as they are now
                    let start = app.session.slideshow.clone();
                    ui.data_mut(|d| d.insert_temp(start_key, start.clone()));
                    start
                });
                if let Ok(next) = start.merged(&json!({ key: v })) {
                    app.session.slideshow = next;
                }
            }
            Step::Save(v) => {
                // The command merges into the settings in memory: give it the settings the gesture
                // began with, so only the duration let go of changes, and the other one is clamped
                // by that final value alone (the command merges, saves and records).
                let start = held(ui).unwrap_or_else(|| app.session.slideshow.clone());
                app.session.slideshow = start;
                let _ = app.run("slideshow.playback", json!({ key: v }));
            }
            // The gesture is over, saved or given back: nothing of it waits for the next change, so
            // a later one-pass change can't write its old settings back over what was changed since.
            Step::End => ui.data_mut(|d| d.remove::<lightcraft_engine::slideshow::PlaybackSettings>(start_key)),
        }
    }
}

// ---------------------------------------------------------------------------- Display profile

/// `app.displayProfile {path?: string | null}`: show previews through this monitor ICC profile
/// (`""` or `null`: none, the profile of the screen showing the window where the host knows it
/// (macOS), else the display is treated as sRGB) and keep it as the setting; no `path`: report
/// only. A file that can't be used is an error and changes nothing. Returns the profile in use:
/// `{path, description, kind (matrix|lut), primaries {red, green, blue: [x, y]}}`, with
/// `path: null, screen: true` for the screen's profile.
pub fn display_profile(app: &mut LightcraftApp, p: &Value) -> Result<Value, String> {
    use lightcraft_workspace_runtime::settings::DisplayProfileRequest;
    let path = match runtime_settings::parse_display_profile_request(p)? {
        DisplayProfileRequest::Query => None,
        DisplayProfileRequest::Set(path) => Some(path),
    };
    if let Some(path) = path {
        let d = lightcraft_engine::display::Display::load_opt(&path).map_err(|e| format!("app.displayProfile: {e}"))?;
        app.renderer.set_display(d);
        app.ui.settings.display_profile = path.clone();
        app.display_applied = Some(path);
        app.display_error = None;
        app.screen_profile = None;
        app.screen_profile_read = None;
        if app.ui.settings.display_profile.is_empty() {
            app.apply_screen_profile();
        }
    }
    Ok(match app.renderer.display() {
        Some(d) if d.path == crate::SCREEN_PROFILE => {
            let mut v = d.describe();
            v["path"] = Value::Null;
            v["screen"] = json!(true);
            v
        }
        Some(d) => d.describe(),
        None => json!({"path": null, "description": "sRGB (no display profile)"}),
    })
}

#[cfg(test)]
#[path = "display_profile_flow_tests.rs"]
mod display_profile_flow_tests;
