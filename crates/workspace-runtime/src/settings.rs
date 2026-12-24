//! Settings read models, section search indexing and preference/command adaptation.
//!
//! The host owns real preferences, filesystem picks, catalog folders and agent files. This module
//! validates typed UI actions, maps command-backed actions to registered command ids, and
//! converts the engine-owned display and agent settings into engine-free workspace data.

use std::path::Path;
use std::sync::Arc;

#[cfg(not(target_arch = "wasm32"))]
use lightcraft_engine::agent_settings::AgentSettings as EngineAgentSettings;
use lightcraft_workspace_api::settings::{
    AgentAction, AgentSettings, AgentsSettings, AppearanceAction, AppearanceSettings, DisplayAction, DisplayKind, DisplayProfileInfo,
    DisplaySettings, DrawnPage, GeneralAction, GeneralSettings, InterfaceAction, InterfaceSettings, LaunchLibrary, LibraryAction, LoupeAction,
    LoupeSettings, Section, SwitchBlockers, ThemeId,
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

pub mod import;
pub mod map;
pub mod performance;
pub mod slideshow;

pub use import::*;
pub use map::*;
pub use performance::*;
pub use slideshow::*;

/// The cached sections of every Settings tab, rebuilt when the language, library or display
/// profile changes.
#[derive(Clone, Default)]
pub struct SectionIndex {
    key: String,
    sections: Arc<Vec<Section>>,
    ready: bool,
}

impl SectionIndex {
    pub fn new(sections: Vec<Section>) -> Self {
        Self { key: String::new(), sections: Arc::new(sections), ready: true }
    }

    /// The sections for `key`, rebuilding through `build` when the key changed or nothing has been
    /// indexed yet.
    pub fn refresh(&mut self, key: &str, build: impl FnOnce() -> Vec<Section>) -> Arc<Vec<Section>> {
        if !self.ready || self.key != key {
            self.sections = Arc::new(build());
            self.key = key.to_owned();
            self.ready = true;
        }
        Arc::clone(&self.sections)
    }

    pub fn clear(&mut self) {
        self.sections = Arc::new(Vec::new());
        self.key.clear();
        self.ready = false;
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// The sections that contain every word of `words` (case-insensitive), in page order.
    pub fn found(&self, words: &str) -> Vec<Section> {
        search(&self.sections, words)
    }
}

/// Turn positional page text and headings into Settings sections.
pub fn index_pages(pages: &[DrawnPage]) -> Vec<Section> {
    let mut all = Vec::new();
    for page in pages {
        let mut headings = page.headings.clone();
        headings.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut texts = page.texts.clone();
        texts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut of_tab: Vec<Section> = std::iter::once(String::new())
            .chain(headings.iter().map(|(_, name)| name.clone()))
            .map(|name| Section { tab: page.tab, tab_name: page.tab_name.clone(), name, texts: Vec::new() })
            .collect();
        for (y, text) in texts {
            if text.trim().is_empty() {
                continue;
            }
            let under = headings.iter().take_while(|(top, _)| *top <= y + 1.0).count();
            if let Some(section) = of_tab.get_mut(under) {
                section.texts.push(text);
            }
        }
        all.extend(of_tab.into_iter().filter(|section| !section.texts.is_empty()));
    }
    all
}

/// The sections that contain every word of `words` (case-insensitive), in section order.
pub fn search(sections: &[Section], words: &str) -> Vec<Section> {
    sections.iter().filter(|section| section.has(words)).cloned().collect()
}

fn validate_edit_file(file: &lightcraft_workspace_api::settings::EditFile) -> Result<(), String> {
    if matches!(file.bit_depth, 8 | 16) { Ok(()) } else { Err(format!("edit file bit depth must be 8 or 16, not {}", file.bit_depth)) }
}

/// Validate a General action before the host applies it.
pub fn validate_general_action(settings: &GeneralSettings, action: &GeneralAction) -> Result<(), String> {
    match action {
        GeneralAction::SetLanguage(code) => {
            if settings.languages.iter().any(|language| language.code == *code) {
                Ok(())
            } else {
                Err(format!("{code}: the language is not offered by the Settings picker"))
            }
        }
        GeneralAction::SetPhotocraftFile(file) | GeneralAction::SetExternalFile(file) => validate_edit_file(file),
        GeneralAction::SetLensOffer(_) => {
            if settings.lens_database.is_some() {
                Ok(())
            } else {
                Err("the lens database is not available on this platform".into())
            }
        }
        GeneralAction::DownloadLensDatabase => {
            if settings.lens_database.as_ref().is_some_and(|lens| lens.can_download) {
                Ok(())
            } else {
                Err("the lens database cannot be downloaded now".into())
            }
        }
        _ => Ok(()),
    }
}

/// Adapt a General action to a registered command when it has one.
pub fn general_command(settings: &GeneralSettings, action: &GeneralAction) -> Result<Option<Command>, String> {
    validate_general_action(settings, action)?;
    Ok(match action {
        GeneralAction::OpenLibrary => Some(("app.openLibrary", json!({}))),
        GeneralAction::NewLibrary => Some(("app.newLibrary", json!({}))),
        _ => None,
    })
}

/// Apply a General action to a snapshot; command/IO actions return `false` and stay for the host.
pub fn apply_general_action(settings: &mut GeneralSettings, action: &GeneralAction) -> Result<bool, String> {
    validate_general_action(settings, action)?;
    let before = settings.clone();
    let mut changed = true;
    match action {
        GeneralAction::SetLanguage(code) => settings.language.clone_from(code),
        GeneralAction::SetAtLaunch(at_launch) => settings.library.at_launch = *at_launch,
        GeneralAction::SetLightroomImport(mode) => settings.lightroom_import = *mode,
        GeneralAction::SetStartupView(view) => settings.startup_view = *view,
        GeneralAction::SetCheckForUpdatesAtStart(on) => settings.check_for_updates_at_start = *on,
        GeneralAction::SetAutoAdvance(on) => settings.auto_advance = *on,
        GeneralAction::SetConfirmDelete(on) => settings.confirm_delete = *on,
        GeneralAction::SetAskBeforeMove(on) => settings.ask_before_move = *on,
        GeneralAction::SetCloseDialogsOutside(on) => settings.close_dialogs_outside = *on,
        GeneralAction::SetPhotocraftPath(path) => settings.photocraft_path.clone_from(path),
        GeneralAction::SetPhotocraftFile(file) => settings.photocraft_file = *file,
        GeneralAction::SetExternalEditor(path) => settings.external_editor.clone_from(path),
        GeneralAction::SetExternalFile(file) => settings.external_file = *file,
        GeneralAction::SetLensOffer(on) => {
            if let Some(lens) = &mut settings.lens_database {
                lens.offer = *on;
            }
        }
        GeneralAction::OpenLibrary | GeneralAction::NewLibrary | GeneralAction::DownloadLensDatabase => changed = false,
    }
    Ok(changed && *settings != before)
}

/// Validate an Appearance action before the host applies it.
pub fn validate_appearance_action(_settings: &AppearanceSettings, action: &AppearanceAction) -> Result<(), String> {
    match action {
        AppearanceAction::SetLightTheme(theme) if theme.is_dark() => Err(format!("{} is a dark theme, not a light theme", theme.label())),
        AppearanceAction::SetDarkTheme(theme) if !theme.is_dark() => Err(format!("{} is a light theme, not a dark theme", theme.label())),
        AppearanceAction::ToggleFavorite(theme) if !ThemeId::ALL.contains(theme) => Err(format!("{} is not a theme", theme.label())),
        _ => Ok(()),
    }
}

/// Apply an Appearance action to the snapshot.
pub fn apply_appearance_action(settings: &mut AppearanceSettings, action: &AppearanceAction) -> Result<bool, String> {
    validate_appearance_action(settings, action)?;
    let before = settings.clone();
    match action {
        AppearanceAction::SetMode(mode) => settings.mode = *mode,
        AppearanceAction::SetLightTheme(theme) => settings.light_theme = *theme,
        AppearanceAction::SetDarkTheme(theme) => settings.dark_theme = *theme,
        AppearanceAction::ToggleFavorite(theme) => {
            if let Some(index) = settings.favorites.iter().position(|id| id == theme.id()) {
                settings.favorites.remove(index);
            } else {
                settings.favorites.push(theme.id().to_owned());
            }
        }
    }
    Ok(*settings != before)
}

/// Apply an Interface action to the snapshot.
pub fn apply_interface_action(settings: &mut InterfaceSettings, action: &InterfaceAction) -> Result<bool, String> {
    if matches!(action, InterfaceAction::FollowSystemReduceMotion) && !settings.reduce_motion_system_available {
        return Err("there is no Reduce Motion setting to follow".into());
    }
    let before = settings.clone();
    match action {
        InterfaceAction::SetReduceMotion(on) => {
            settings.reduce_motion = *on;
            settings.reduce_motion_override = true;
        }
        InterfaceAction::FollowSystemReduceMotion => settings.reduce_motion_override = false,
        InterfaceAction::SetFilmNames(on) => settings.film_names = *on,
        InterfaceAction::SetFilmBadges(on) => settings.film_badges = *on,
        InterfaceAction::SetGridBadges(badges) => settings.grid_badges = *badges,
        InterfaceAction::SetShowFilenames(on) => settings.show_filenames = *on,
        InterfaceAction::SetKeywordChips(chips) => settings.keyword_chips = *chips,
        InterfaceAction::SetNavigator(on) => settings.navigator = *on,
        InterfaceAction::SetInfoOverlay(overlay) => settings.info_overlay = *overlay,
        InterfaceAction::SetTempScale(scale) => settings.temp_scale = *scale,
    }
    Ok(*settings != before)
}

/// Parse one monitor profile description (`Display::describe()` JSON) into workspace data.
pub fn display_profile_info(describe: &Value, is_screen: bool) -> Result<DisplayProfileInfo, String> {
    let path = describe.get("path").and_then(Value::as_str).unwrap_or_default().to_owned();
    let description =
        describe.get("description").and_then(Value::as_str).ok_or_else(|| "display profile description is missing".to_string())?.to_owned();
    let kind = match describe.get("kind").and_then(Value::as_str) {
        Some("matrix") => DisplayKind::MatrixTrc,
        Some("lut") => DisplayKind::Lut,
        other => return Err(format!("unknown display profile kind: {other:?}")),
    };
    let primaries = describe.get("primaries").ok_or_else(|| "display profile primaries are missing".to_string())?;
    let mut xy = [[0.0; 2]; 3];
    for (index, name) in ["red", "green", "blue"].into_iter().enumerate() {
        let pair = primaries
            .get(name)
            .and_then(Value::as_array)
            .filter(|pair| pair.len() == 2)
            .ok_or_else(|| format!("display profile primary {name} is missing"))?;
        let mut values = [0.0; 2];
        for (slot, value) in values.iter_mut().zip(pair) {
            *slot = value.as_f64().filter(|v| v.is_finite()).ok_or_else(|| format!("display profile primary {name} is not finite"))?;
        }
        xy[index] = values;
    }
    Ok(DisplayProfileInfo { path, description, kind, primaries: xy, is_screen })
}

/// Build the Display tab snapshot from an optional profile description.
pub fn display_settings(
    describe: Option<&Value>,
    selected_profile: &str,
    error: Option<&str>,
    can_pick: bool,
    has_screen_profile: bool,
    linux_profile_hint: bool,
) -> Result<DisplaySettings, String> {
    let profile = describe.map(|value| display_profile_info(value, value.get("screen").and_then(Value::as_bool).unwrap_or(false))).transpose()?;
    Ok(DisplaySettings {
        profile,
        error: error.map(str::to_owned),
        selected_profile: selected_profile.to_owned(),
        can_pick,
        has_screen_profile,
        linux_profile_hint,
    })
}

/// A validated `app.displayProfile` request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DisplayProfileRequest {
    Query,
    Set(String),
}

/// Parse the parameters of `app.displayProfile`.
pub fn parse_display_profile_request(params: &Value) -> Result<DisplayProfileRequest, String> {
    match params.get("path") {
        None => Ok(DisplayProfileRequest::Query),
        Some(Value::Null) => Ok(DisplayProfileRequest::Set(String::new())),
        Some(Value::String(path)) => Ok(DisplayProfileRequest::Set(path.trim().to_owned())),
        Some(_) => Err("app.displayProfile: path must be a string or null".into()),
    }
}

/// The registered command for one typed Display profile action.
pub fn display_command(action: DisplayAction) -> Result<Option<Command>, String> {
    match action {
        DisplayAction::ChooseProfile | DisplayAction::ClearProfile => Ok(None),
    }
}

pub fn validate_display_action(settings: &DisplaySettings, action: &DisplayAction) -> Result<(), String> {
    match action {
        DisplayAction::ChooseProfile if !settings.can_pick => Err("no display profile picker is available".into()),
        DisplayAction::ClearProfile if settings.selected_profile.is_empty() => Err("no display profile is selected".into()),
        _ => Ok(()),
    }
}

pub fn apply_display_action(settings: &mut DisplaySettings, action: &DisplayAction) -> Result<bool, String> {
    validate_display_action(settings, action)?;
    let before = settings.clone();
    if matches!(action, DisplayAction::ClearProfile) {
        settings.selected_profile.clear();
    }
    Ok(*settings != before)
}

pub fn validate_loupe_action(_settings: &LoupeSettings, _action: &LoupeAction) -> Result<(), String> {
    Ok(())
}

pub fn apply_loupe_action(settings: &mut LoupeSettings, action: &LoupeAction) -> Result<bool, String> {
    validate_loupe_action(settings, action)?;
    let before = settings.clone();
    match action {
        LoupeAction::SetInfoOverlay(overlay) => settings.info_overlay = *overlay,
        LoupeAction::SetInfo1(lines) => settings.info.info1 = *lines,
        LoupeAction::SetInfo2(lines) => settings.info.info2 = *lines,
        LoupeAction::SetBriefly(overlay) => settings.info.briefly = *overlay,
        LoupeAction::SetMessages(on) => settings.messages = *on,
    }
    Ok(*settings != before)
}

/// How many recent libraries are remembered.
pub const RECENT_LIMIT: usize = 8;

/// A library's name as people see it: its folder's name.
pub fn library_name(dir: &Path) -> String {
    dir.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| dir.display().to_string())
}

const RESERVED_NAME_CHARS: [char; 9] = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

/// Validate a new library folder name without touching the filesystem.
pub fn validate_library_name(name: &str) -> Result<&str, String> {
    let trimmed = name.trim();
    let bad = trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.ends_with(['.', ' '])
        || trimmed.contains(RESERVED_NAME_CHARS)
        || trimmed.chars().any(char::is_control);
    if bad {
        return Err(format!(
            "app.newLibrary: {name:?} can't be a library name (a folder name without < > : \" / \\ | ? * and not ending in a dot or space)"
        ));
    }
    Ok(trimmed)
}

/// Put `path` first in the recent list, without duplicates, capped at [`RECENT_LIMIT`].
pub fn remember_library(recent: &mut Vec<String>, path: &str) {
    recent.retain(|entry| entry != path);
    recent.insert(0, path.to_owned());
    recent.truncate(RECENT_LIMIT);
}

/// Forget one path from the recent list; false when it wasn't present.
pub fn forget_library(recent: &mut Vec<String>, path: &str) -> bool {
    let before = recent.len();
    recent.retain(|entry| entry != path);
    recent.len() != before
}

/// Refuse a library switch while work that belongs to the open library is still running.
pub fn can_switch_library(blockers: SwitchBlockers) -> Result<(), String> {
    if blockers.lightroom_import {
        return Err("wait for Lightroom catalog import to finish before switching libraries".into());
    }
    if blockers.import_or_scan {
        return Err("wait for the import to finish before switching libraries".into());
    }
    if blockers.moving_folder {
        return Err("wait for Move Folder To… to finish before switching libraries".into());
    }
    if blockers.waiting_import {
        return Err("wait for the photos waiting to be imported before switching libraries".into());
    }
    Ok(())
}

/// `app.recentLibraries` parameters: remove one path or clear the list.
pub fn recent_libraries_request(params: &Value) -> Result<(Option<String>, bool), String> {
    let remove = match params.get("remove") {
        None | Some(Value::Null) => None,
        Some(Value::String(path)) => Some(path.clone()),
        Some(_) => return Err("app.recentLibraries: remove must be a library path (a string)".into()),
    };
    let clear = params.get("clear").and_then(Value::as_bool) == Some(true);
    Ok((remove, clear))
}

/// One recent-library row from the host's last background availability check.
pub fn recent_library_row(
    path: &str,
    exists: Option<bool>,
    checking: bool,
    open: bool,
    last_opened: Option<String>,
) -> lightcraft_workspace_api::settings::RecentLibrary {
    lightcraft_workspace_api::settings::RecentLibrary {
        path: path.to_owned(),
        name: library_name(Path::new(path)),
        exists,
        checking,
        open,
        last_opened,
    }
}

/// Adapt a typed library action to its registered command, when it has one.
pub fn library_command(action: &LibraryAction) -> Result<Option<Command>, String> {
    Ok(match action {
        LibraryAction::Open => Some(("app.openLibrary", json!({}))),
        LibraryAction::OpenPath(path) => Some(("app.openLibrary", json!({"path": path}))),
        LibraryAction::New => Some(("app.newLibrary", json!({}))),
        LibraryAction::SetAtLaunch(_) | LibraryAction::Remember(_) => None,
        LibraryAction::Forget(path) => Some(("app.recentLibraries", json!({"remove": path}))),
        LibraryAction::ClearRecent => Some(("app.recentLibraries", json!({"clear": true}))),
        LibraryAction::Backup => Some(("file.backupLibrary", json!({}))),
        LibraryAction::Restore => Some(("file.restoreLibrary", json!({}))),
        LibraryAction::Archive => Some(("file.archiveLibrary", json!({}))),
    })
}

/// The launch choice validated as a typed API preference.
pub fn set_at_launch(value: LaunchLibrary) -> LibraryAction {
    LibraryAction::SetAtLaunch(value)
}

/// Convert the engine-shaped AgentSettings into the engine-free workspace snapshot.
#[cfg(not(target_arch = "wasm32"))]
pub fn agent_settings_from_engine(settings: &EngineAgentSettings) -> AgentSettings {
    let when_app_closed = match settings.when_app_closed {
        lightcraft_engine::agent_settings::WhenAppClosed::Launch => lightcraft_workspace_api::settings::WhenAppClosed::Launch,
        lightcraft_engine::agent_settings::WhenAppClosed::Headless => lightcraft_workspace_api::settings::WhenAppClosed::Headless,
        lightcraft_engine::agent_settings::WhenAppClosed::Error => lightcraft_workspace_api::settings::WhenAppClosed::Error,
    };
    AgentSettings {
        allow_agent_control: settings.allow_agent_control,
        control_port: settings.control_port,
        read_root: settings.read_root.clone(),
        write_root: settings.write_root.clone(),
        when_app_closed,
    }
}

/// Validate agent settings, including the control port range.
pub fn validate_agent_settings(settings: &AgentSettings) -> Result<(), String> {
    if settings.control_port > u32::from(u16::MAX) {
        return Err(format!("agents: control port {} is outside 0 to 65535", settings.control_port));
    }
    if settings.read_root.contains('\0') || settings.write_root.contains('\0') {
        return Err("agents: a folder path contains a NUL character".into());
    }
    Ok(())
}

/// Convert validated workspace agent settings to the engine/CLI file model.
#[cfg(not(target_arch = "wasm32"))]
pub fn agent_settings_to_engine(settings: &AgentSettings) -> Result<EngineAgentSettings, String> {
    validate_agent_settings(settings)?;
    let when_app_closed = match settings.when_app_closed {
        lightcraft_workspace_api::settings::WhenAppClosed::Launch => lightcraft_engine::agent_settings::WhenAppClosed::Launch,
        lightcraft_workspace_api::settings::WhenAppClosed::Headless => lightcraft_engine::agent_settings::WhenAppClosed::Headless,
        lightcraft_workspace_api::settings::WhenAppClosed::Error => lightcraft_engine::agent_settings::WhenAppClosed::Error,
    };
    let mut out = EngineAgentSettings::default();
    out.allow_agent_control = settings.allow_agent_control;
    out.control_port = settings.control_port;
    out.read_root.clone_from(&settings.read_root);
    out.write_root.clone_from(&settings.write_root);
    out.when_app_closed = when_app_closed;
    Ok(out)
}

/// Apply one agent preference action; invalid values leave the snapshot unchanged.
pub fn apply_agent_action(state: &mut AgentsSettings, action: &AgentAction) -> Result<bool, String> {
    let before = state.clone();
    match action {
        AgentAction::SetAllowAgentControl(on) => state.settings.allow_agent_control = *on,
        AgentAction::SetControlPort(port) => state.settings.control_port = *port,
        AgentAction::SetReadRoot(path) => state.settings.read_root.clone_from(path),
        AgentAction::SetWriteRoot(path) => state.settings.write_root.clone_from(path),
        AgentAction::SetWhenAppClosed(choice) => state.settings.when_app_closed = *choice,
    }
    if let Err(error) = validate_agent_settings(&state.settings) {
        *state = before;
        return Err(error);
    }
    Ok(*state != before)
}

/// Why a person's agent setting change must not be saved, if control input reached the page.
pub fn agent_save_refusal(synthetic_in_flight: bool, page_by_control: bool) -> Option<&'static str> {
    (synthetic_in_flight || page_by_control)
        .then_some("Only you can change Settings › AI Agents: a change made by an agent or a script was not saved.")
}
