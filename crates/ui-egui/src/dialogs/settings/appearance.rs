use super::Tokens;
use lightcraft_workspace_api::settings::{AppearanceAction, AppearanceMode, AppearanceSettings, SystemTheme, ThemeId};
use lightcraft_workspace_runtime::settings as runtime_settings;
use lightcraft_workspace_ui::settings::appearance as view;

/// Appearance Mode (`button:settingsAppearance-{0,1,2}`: Auto, Dark, Light) above the light and
/// dark theme cards (`radio:theme-{id}`), each with a preview of the chosen theme. Applied on the
/// next frame ([`crate::LightcraftApp::sync_theme`]).
pub(super) fn appearance(ui: &mut egui::Ui, t: &Tokens, s: &mut crate::state::AppSettings, system: Option<egui::Theme>) {
    use crate::state::{AppearanceMode as HostMode, DarkTheme, LightTheme};
    let mut state = AppearanceSettings {
        mode: match s.appearance_mode {
            HostMode::Auto => AppearanceMode::Auto,
            HostMode::Dark => AppearanceMode::Dark,
            HostMode::Light => AppearanceMode::Light,
        },
        light_theme: match s.light_theme {
            LightTheme::Silver => ThemeId::Silver,
            LightTheme::Paper => ThemeId::Paper,
        },
        dark_theme: match s.dark_theme {
            DarkTheme::Charcoal => ThemeId::Charcoal,
            DarkTheme::Midnight => ThemeId::Midnight,
        },
        favorites: s.favorite_themes.clone(),
        system: match system {
            Some(egui::Theme::Light) => SystemTheme::Light,
            Some(egui::Theme::Dark) => SystemTheme::Dark,
            None => SystemTheme::Unknown,
        },
    };
    let labels = super::labels(ui.ctx());
    let actions = view::show(ui, t, &labels, super::chrome(ui.ctx()), &mut state);
    for action in actions {
        if let Err(error) = runtime_settings::validate_appearance_action(&state, &action) {
            log::warn!("settings: {error}");
            continue;
        }
        match action {
            AppearanceAction::SetMode(mode) => {
                s.appearance_mode = match mode {
                    AppearanceMode::Auto => HostMode::Auto,
                    AppearanceMode::Dark => HostMode::Dark,
                    AppearanceMode::Light => HostMode::Light,
                };
            }
            AppearanceAction::SetLightTheme(theme) => {
                s.light_theme = match theme {
                    ThemeId::Silver => LightTheme::Silver,
                    ThemeId::Paper => LightTheme::Paper,
                    ThemeId::Charcoal | ThemeId::Midnight => continue,
                };
            }
            AppearanceAction::SetDarkTheme(theme) => {
                s.dark_theme = match theme {
                    ThemeId::Charcoal => DarkTheme::Charcoal,
                    ThemeId::Midnight => DarkTheme::Midnight,
                    ThemeId::Silver | ThemeId::Paper => continue,
                };
            }
            AppearanceAction::ToggleFavorite(theme) => {
                if let Some(index) = s.favorite_themes.iter().position(|id| id == theme.id()) {
                    s.favorite_themes.remove(index);
                } else {
                    s.favorite_themes.push(theme.id().to_owned());
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "appearance_theme_cards_sdk_flow_tests.rs"]
mod theme_cards_sdk_flow_tests;
