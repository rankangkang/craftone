use super::{LightcraftApp, Tokens};
use lightcraft_workspace_api::settings::{
    EditFile as ApiEditFile, EditFormat as ApiEditFormat, EditSpace as ApiEditSpace, GeneralAction, GeneralSettings, LanguageOption,
    LaunchLibrary as ApiLaunchLibrary, LensDatabase, LibraryLaunch, LightroomImport as ApiLightroomImport, StartupView as ApiStartupView,
};
use lightcraft_workspace_runtime::settings as runtime_settings;
use lightcraft_workspace_ui::settings::general as view;
#[cfg(test)]
use serde_json::json;

// ------------------------------------------------------------------------------------- General

pub(super) fn general_tab(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let labels = super::labels(ui.ctx());
    let mut state = snapshot(app);
    let actions = view::show(ui, t, &labels, super::chrome(ui.ctx()), &mut state, observe_launch);
    apply_general_actions(app, ui, &state, actions);
}

fn snapshot(app: &LightcraftApp) -> GeneralSettings {
    use crate::state::{EditFile, EditFormat, EditSpace, LightroomImport, StartupView};
    let languages = crate::i18n::Locale::for_picker()
        .into_iter()
        .map(|language| LanguageOption { code: language.code().to_owned(), name: language.name().to_owned() })
        .collect();
    let location = match &app.session.library {
        Some(library) => library.dir.display().to_string(),
        None => crate::i18n::tr("In memory — nothing is saved").to_owned(),
    };
    let startup_view = match app.ui.settings.startup_view {
        StartupView::Last => ApiStartupView::Last,
        StartupView::Grid => ApiStartupView::Grid,
        StartupView::Detail => ApiStartupView::Detail,
    };
    let lightroom_import = match app.ui.settings.lightroom_import {
        LightroomImport::Ask => ApiLightroomImport::Ask,
        LightroomImport::AlwaysMerge => ApiLightroomImport::AlwaysMerge,
    };
    let edit_file = |file: EditFile| ApiEditFile {
        format: match file.format {
            EditFormat::Psd => ApiEditFormat::Psd,
            EditFormat::Tiff => ApiEditFormat::Tiff,
        },
        color_space: match file.color_space {
            EditSpace::AdobeRgb => ApiEditSpace::AdobeRgb,
            EditSpace::ProPhoto => ApiEditSpace::ProPhoto,
            EditSpace::DisplayP3 => ApiEditSpace::DisplayP3,
            EditSpace::Srgb => ApiEditSpace::Srgb,
        },
        bit_depth: file.bit_depth,
    };
    let show_update_check = {
        #[cfg(not(target_arch = "wasm32"))]
        {
            !crate::channel::is_nightly()
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    };
    GeneralSettings {
        languages,
        language: app.ui.language.code().to_owned(),
        library: LibraryLaunch { location, can_pick_folder: app.services.pick_folder.is_some(), at_launch: launch_to_api(app.ui.settings.at_launch) },
        lightroom_import,
        startup_view,
        show_update_check,
        check_for_updates_at_start: app.ui.settings.check_for_updates_at_start,
        auto_advance: app.ui.auto_advance,
        confirm_delete: app.ui.settings.confirm_delete,
        ask_before_move: app.ui.settings.ask_before_move,
        close_dialogs_outside: app.ui.settings.close_dialogs_outside,
        photocraft_path: app.ui.settings.photocraft_path.clone(),
        photocraft_file: edit_file(app.ui.settings.photocraft_file),
        external_editor: app.ui.settings.external_editor.clone(),
        external_file: edit_file(app.ui.settings.external_file),
        lens_database: lens_database(app),
    }
}

fn launch_to_api(choice: crate::state::LaunchLibrary) -> ApiLaunchLibrary {
    match choice {
        crate::state::LaunchLibrary::Last => ApiLaunchLibrary::Last,
        crate::state::LaunchLibrary::Ask => ApiLaunchLibrary::Ask,
    }
}

fn launch_from_api(choice: ApiLaunchLibrary) -> crate::state::LaunchLibrary {
    match choice {
        ApiLaunchLibrary::Last => crate::state::LaunchLibrary::Last,
        ApiLaunchLibrary::Ask => crate::state::LaunchLibrary::Ask,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn lens_database(app: &LightcraftApp) -> Option<LensDatabase> {
    use lightcraft_engine::lensfun_download::{self, Offer};
    let running = app.session.lensfun.running();
    let own = std::env::var_os(lightcraft_engine::lens_profiles::ENV).is_some_and(|value| !value.is_empty());
    let installed = lensfun_download::default_dir().is_some_and(|dir| lensfun_download::installed(&dir));
    let status = if own {
        crate::i18n::tr("Lens profiles are read from the folder LIGHTCRAFT_LENSFUN_DIR names.").to_owned()
    } else if running {
        crate::i18n::tr("Downloading the lens database…").to_owned()
    } else if installed {
        crate::i18n::tr("The lens database is installed.").to_owned()
    } else {
        crate::i18n::tr_format!("The lens database is not installed (about {size} MB).", size = lensfun_download::download_megabytes())
    };
    Some(LensDatabase { status, can_download: !own && !running && !installed, offer: app.ui.settings.lens_database != Offer::Declined })
}

#[cfg(target_arch = "wasm32")]
fn lens_database(_: &LightcraftApp) -> Option<LensDatabase> {
    None
}

fn apply_general_actions(app: &mut LightcraftApp, ui: &egui::Ui, state: &GeneralSettings, actions: Vec<GeneralAction>) {
    use crate::state::{EditFile, EditFormat, EditSpace, LightroomImport, StartupView};
    for action in actions {
        let command = match runtime_settings::general_command(state, &action) {
            Ok(command) => command,
            Err(error) => {
                log::warn!("settings: {error}");
                continue;
            }
        };
        if let Some((id, params)) = command {
            let _ = app.run(id, params);
            continue;
        }
        let edit_file = |file: ApiEditFile| EditFile {
            format: match file.format {
                ApiEditFormat::Psd => EditFormat::Psd,
                ApiEditFormat::Tiff => EditFormat::Tiff,
            },
            color_space: match file.color_space {
                ApiEditSpace::AdobeRgb => EditSpace::AdobeRgb,
                ApiEditSpace::ProPhoto => EditSpace::ProPhoto,
                ApiEditSpace::DisplayP3 => EditSpace::DisplayP3,
                ApiEditSpace::Srgb => EditSpace::Srgb,
            },
            bit_depth: file.bit_depth,
        };
        match action {
            GeneralAction::SetLanguage(code) => {
                if let Some(language) = crate::i18n::Locale::parse(&code) {
                    app.ui.language = language;
                    crate::i18n::set_language(language);
                }
            }
            GeneralAction::OpenLibrary | GeneralAction::NewLibrary => {}
            GeneralAction::SetAtLaunch(choice) => app.ui.settings.at_launch = launch_from_api(choice),
            GeneralAction::SetLightroomImport(mode) => {
                app.ui.settings.lightroom_import = match mode {
                    ApiLightroomImport::Ask => LightroomImport::Ask,
                    ApiLightroomImport::AlwaysMerge => LightroomImport::AlwaysMerge,
                };
            }
            GeneralAction::SetStartupView(mode) => {
                app.ui.settings.startup_view = match mode {
                    ApiStartupView::Last => StartupView::Last,
                    ApiStartupView::Grid => StartupView::Grid,
                    ApiStartupView::Detail => StartupView::Detail,
                };
            }
            GeneralAction::SetCheckForUpdatesAtStart(on) => app.ui.settings.check_for_updates_at_start = on,
            GeneralAction::SetAutoAdvance(on) => app.ui.auto_advance = on,
            GeneralAction::SetConfirmDelete(on) => app.ui.settings.confirm_delete = on,
            GeneralAction::SetAskBeforeMove(on) => app.ui.settings.ask_before_move = on,
            GeneralAction::SetCloseDialogsOutside(on) => app.ui.settings.close_dialogs_outside = on,
            GeneralAction::SetPhotocraftPath(path) => app.ui.settings.photocraft_path = path,
            GeneralAction::SetPhotocraftFile(file) => app.ui.settings.photocraft_file = edit_file(file),
            GeneralAction::SetExternalEditor(path) => app.ui.settings.external_editor = path,
            GeneralAction::SetExternalFile(file) => app.ui.settings.external_file = edit_file(file),
            GeneralAction::SetLensOffer(offer) => {
                use lightcraft_engine::lensfun_download::Offer;
                app.ui.settings.lens_database = if offer { Offer::Ask } else { Offer::Declined };
            }
            GeneralAction::DownloadLensDatabase => {
                #[cfg(not(target_arch = "wasm32"))]
                if let Err(error) = crate::lens_db::download_default(app) {
                    app.toast(ui.ctx(), error);
                }
                #[cfg(target_arch = "wasm32")]
                let _ = &ui;
            }
        }
    }
}

fn observe_launch(ui: &egui::Ui, alias: &str, response: &egui::Response, clicked: bool) {
    #[cfg(test)]
    general_library_launch_flow_tests::observe(ui, alias, response, false, clicked);
    #[cfg(not(test))]
    let _ = (ui, alias, response, clicked);
}

/// The live General Library/launch section. Host UI state still owns the launch preference.
#[cfg(test)]
fn library_launch_section(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let labels = super::labels(ui.ctx());
    let location = match &app.session.library {
        Some(library) => library.dir.display().to_string(),
        None => crate::i18n::tr("In memory — nothing is saved").to_owned(),
    };
    let mut state =
        LibraryLaunch { location, can_pick_folder: app.services.pick_folder.is_some(), at_launch: launch_to_api(app.ui.settings.at_launch) };
    let actions = view::library_launch_section(ui, t, &labels, super::chrome(ui.ctx()), &mut state, observe_launch);
    for action in actions {
        match action {
            GeneralAction::OpenLibrary => {
                let _ = app.run("app.openLibrary", serde_json::json!({}));
            }
            GeneralAction::NewLibrary => {
                let _ = app.run("app.newLibrary", serde_json::json!({}));
            }
            GeneralAction::SetAtLaunch(choice) => app.ui.settings.at_launch = launch_from_api(choice),
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "general_library_launch_flow_tests.rs"]
mod general_library_launch_flow_tests;

// -------------------------------------------------------------------------------------- Import

/// A preset picker: `None` = `none_label`. Returns the new choice when it changed.
pub(super) fn preset_combo(
    app: &LightcraftApp,
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    current: Option<&str>,
    none_label: &str,
) -> Option<Option<String>> {
    let name = |pid: &str| {
        app.session
            .presets
            .iter()
            .find(|p| p.id == pid)
            .map(|p| crate::i18n::builtin_label(&p.name, p.builtin).to_string())
            .unwrap_or_else(|| crate::i18n::tr_format!("{pid} (missing)", pid = pid))
    };
    let text = current.map(name).unwrap_or_else(|| crate::i18n::tr(none_label).to_string());

    use craft::ui::contract::{Bind, Entry, Props as _, Show as _};
    use craft::ui::pickers::Select;
    use std::sync::Arc;

    let (rect, _) = ui.allocate_exact_size(egui::vec2(240.0, 24.0), egui::Sense::hover());
    if ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx()) {
        return None;
    }
    // Preserve the virtualized picker's input order and headers at each group transition.
    // Imported collections can contain thousands of presets: cache captions by generation
    // and language, rather than allocating the entire entry list on every idle frame.
    type Cached = (u64, crate::i18n::Locale, String, Arc<Vec<Entry<Option<String>>>>);
    let generation = app.session.presets.generation();
    let language = crate::i18n::language();
    let none = crate::i18n::tr(none_label).to_owned();
    let cache = ui.scope_id().with(("settings-preset-entries", id));
    let entries = ui
        .data(|data| data.get_temp::<Cached>(cache))
        .filter(|(old, locale, caption, _)| *old == generation && *locale == language && *caption == none)
        .map(|(_, _, _, entries)| entries)
        .unwrap_or_else(|| {
            let mut entries = vec![Entry::new(None, none.clone())];
            let mut group = None;
            for preset in app.session.presets.iter() {
                if group != Some(preset.group.as_str()) {
                    group = Some(preset.group.as_str());
                    entries.push(Entry::heading(crate::i18n::builtin_label(&preset.group, preset.builtin).to_owned()));
                }
                entries.push(Entry::new(Some(preset.id.clone()), crate::i18n::builtin_label(&preset.name, preset.builtin).to_owned()));
            }
            let entries = Arc::new(entries);
            ui.data_mut(|data| data.insert_temp(cache, (generation, language, none, Arc::clone(&entries))));
            entries
        });
    // Option<String> is the actual value (including explicit None), not a mixed binding.
    // A missing id stays visible as the original "{id} (missing)" caption until chosen over.
    let shown = Select::new(label.to_owned(), Bind::given(current.map(str::to_owned)), entries.as_slice())
        .id_salt(("settings-preset", id))
        .placeholder(text)
        .show_at(ui, rect);
    crate::widgets::register_response(format!("combo:{id}"), rect, &shown.response);
    if ui.is_enabled() { shown.events.committed().cloned().filter(|next| next.as_deref() != current) } else { None }
}

#[cfg(test)]
#[path = "import_default_preset_flow_tests.rs"]
mod import_default_preset_flow_tests;

/// Cameras of the raws in the library plus those with a stored default, sorted.
pub(super) fn cameras(app: &LightcraftApp) -> Vec<String> {
    let mut v: Vec<String> = app
        .session
        .catalog
        .photos()
        .filter(|p| p.kind == lightcraft_catalog::MediaKind::Raw && !p.meta.camera.is_empty())
        .map(|p| p.meta.camera.clone())
        .chain(app.session.import_defaults.cameras.iter().map(|c| c.camera.clone()))
        .collect();
    v.sort_by_key(|c| c.to_lowercase());
    v.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    v
}
