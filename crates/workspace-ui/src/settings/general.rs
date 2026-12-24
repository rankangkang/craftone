//! Settings ▸ General: language, library launch, startup, culling, dialogs, external editing and
//! the native lens database offer.

use egui::{Response, RichText, Ui};
use lightcraft_workspace_api::settings::{
    EditFile, EditFormat, EditSpace, GeneralAction, GeneralSettings, LibraryAction, LibraryLaunch, LightroomImport, StartupView,
};

use crate::labels::Labels;
use crate::theme::Tokens;

use super::PageChrome;
use super::controls::{self, check, choices, field, heading, hint, row};
use super::libraries;

pub const KEYS: &[&str] = &[
    "Language",
    "When importing a Lightroom catalog",
    "Ask where to import it",
    "Always merge into the open library",
    "Startup",
    "Open in",
    "Last view",
    "Photo Grid",
    "Detail View",
    "Check for updates at start",
    "Culling",
    "Auto Advance: move to the next photo after rating or flagging",
    "Confirm before moving photos to Recently Deleted",
    "Confirm before moving photos to another folder on disk",
    "Dialogs",
    "Close a dialog by clicking outside it",
    "External Editing",
    "PhotoCraft",
    "Found automatically",
    "Photo → Edit In → Edit in PhotoCraft (⇧⌘E, or right-click a photo) renders a copy with your edits, stacks it with the original and opens it in PhotoCraft. Save there and the copy updates here. As PSD, PhotoCraft saves straight back to it. Leave the location empty unless you use a portable copy.",
    "Other editor",
    "System default",
    "Edit in Other Editor (⌥⌘E) opens the copy in this application (an app name on macOS, a program path elsewhere).",
    "To hand this editor the original file itself instead (the raw, without a copy: DxO PhotoLab, for example), right-click a photo → Edit In → Open Original in Other Editor (RAW, no copy).",
    "Lens profiles",
    "Lens database",
    "Download Lens Database",
    "Offer the lens database download when Craftone starts",
    "lensfun's open lens database (CC BY-SA 3.0) corrects distortion and vignetting for many lenses. It is only downloaded when you choose to.",
    "PSD",
    "TIFF",
    "16-bit",
    "8-bit",
    "Adobe RGB",
    "ProPhoto",
    "P3",
    "sRGB",
];

pub fn show(
    ui: &mut Ui,
    t: &Tokens,
    labels: &Labels,
    chrome: PageChrome,
    state: &mut GeneralSettings,
    observe: impl FnMut(&Ui, &str, &Response, bool),
) -> Vec<GeneralAction> {
    let mut actions = Vec::new();
    row(ui, t, labels.text("Language"), |ui| {
        let current = state.languages.iter().position(|language| language.code == state.language).unwrap_or(0);
        let items: Vec<(usize, &str, &str)> =
            state.languages.iter().enumerate().map(|(index, language)| (index, language.name.as_str(), language.code.as_str())).collect();
        if let Some(next) = crate::value_menu::value_menu(ui, "settingsLanguage", labels.text("Language"), "", &items, current, Some(150.0))
            && controls::live(ui)
            && ui.is_enabled()
            && let Some(language) = state.languages.get(next)
            && language.code != state.language
        {
            let code = language.code.clone();
            state.language = code.clone();
            actions.push(GeneralAction::SetLanguage(code));
        }
    });
    actions.extend(library_launch_section(ui, t, labels, chrome, &mut state.library, observe));

    let policy_label = "When importing a Lightroom catalog";
    ui.label(RichText::new(labels.text(policy_label)).color(t.text_label));
    row(ui, t, "", |ui| {
        use LightroomImport::{AlwaysMerge, Ask};
        let options =
            [(Ask, labels.text("Ask where to import it"), "ask"), (AlwaysMerge, labels.text("Always merge into the open library"), "alwaysMerge")];
        let mut mode = state.lightroom_import;
        if let Some(next) = crate::value_menu::value_menu(ui, "settingsLightroomImport", labels.text(policy_label), "", &options, mode, None)
            && controls::live(ui)
            && ui.is_enabled()
            && next != mode
        {
            mode = next;
            state.lightroom_import = mode;
            actions.push(GeneralAction::SetLightroomImport(mode));
        }
    });

    heading(ui, t, "Startup", labels.text("Startup"));
    row(ui, t, labels.text("Open in"), |ui| {
        use StartupView::{Detail, Grid, Last};
        let before = state.startup_view;
        let mut view = before;
        let options = [(Last, labels.text("Last view")), (Grid, labels.text("Photo Grid")), (Detail, labels.text("Detail View"))];
        if choices(ui, "settingsStartup", &options, &mut view, chrome.workspace) && view != before {
            state.startup_view = view;
            actions.push(GeneralAction::SetStartupView(view));
        }
    });
    if state.show_update_check {
        let mut on = state.check_for_updates_at_start;
        if check(ui, "settings.checkForUpdatesAtStart", &mut on, labels.text("Check for updates at start")) {
            state.check_for_updates_at_start = on;
            actions.push(GeneralAction::SetCheckForUpdatesAtStart(on));
        }
    }

    heading(ui, t, "Culling", labels.text("Culling"));
    let mut auto_advance = state.auto_advance;
    if check(ui, "settings.autoAdvance", &mut auto_advance, labels.text("Auto Advance: move to the next photo after rating or flagging")) {
        state.auto_advance = auto_advance;
        actions.push(GeneralAction::SetAutoAdvance(auto_advance));
    }
    let mut confirm_delete = state.confirm_delete;
    if check(ui, "settings.confirmDelete", &mut confirm_delete, labels.text("Confirm before moving photos to Recently Deleted")) {
        state.confirm_delete = confirm_delete;
        actions.push(GeneralAction::SetConfirmDelete(confirm_delete));
    }
    let mut ask_before_move = state.ask_before_move;
    if check(ui, "settings.askBeforeMove", &mut ask_before_move, labels.text("Confirm before moving photos to another folder on disk")) {
        state.ask_before_move = ask_before_move;
        actions.push(GeneralAction::SetAskBeforeMove(ask_before_move));
    }

    heading(ui, t, "Dialogs", labels.text("Dialogs"));
    let mut close_outside = state.close_dialogs_outside;
    if check(ui, "settings.closeDialogsOutside", &mut close_outside, labels.text("Close a dialog by clicking outside it")) {
        state.close_dialogs_outside = close_outside;
        actions.push(GeneralAction::SetCloseDialogsOutside(close_outside));
    }

    heading(ui, t, "External Editing", labels.text("External Editing"));
    row(ui, t, labels.text("PhotoCraft"), |ui| {
        if let Some(path) = text_input(ui, labels, chrome, "field:photocraftPath", &state.photocraft_path, labels.text("Found automatically"), 220.0)
        {
            state.photocraft_path.clone_from(&path);
            actions.push(GeneralAction::SetPhotocraftPath(path));
        }
    });
    if edit_file_rows(ui, t, labels, chrome, "photocraftFile", &mut state.photocraft_file) {
        actions.push(GeneralAction::SetPhotocraftFile(state.photocraft_file));
    }
    hint(
        ui,
        t,
        labels.text(
            "Photo → Edit In → Edit in PhotoCraft (⇧⌘E, or right-click a photo) renders a copy with your edits, stacks it with the original and opens it in PhotoCraft. Save there and the copy updates here. As PSD, PhotoCraft saves straight back to it. Leave the location empty unless you use a portable copy.",
        ),
    );
    row(ui, t, labels.text("Other editor"), |ui| {
        if let Some(path) = text_input(ui, labels, chrome, "field:externalEditor", &state.external_editor, labels.text("System default"), 220.0) {
            state.external_editor.clone_from(&path);
            actions.push(GeneralAction::SetExternalEditor(path));
        }
    });
    if edit_file_rows(ui, t, labels, chrome, "externalFile", &mut state.external_file) {
        actions.push(GeneralAction::SetExternalFile(state.external_file));
    }
    hint(ui, t, labels.text("Edit in Other Editor (⌥⌘E) opens the copy in this application (an app name on macOS, a program path elsewhere)."));
    hint(
        ui,
        t,
        labels.text(
            "To hand this editor the original file itself instead (the raw, without a copy: DxO PhotoLab, for example), right-click a photo → Edit In → Open Original in Other Editor (RAW, no copy).",
        ),
    );
    if let Some(lens) = &mut state.lens_database {
        heading(ui, t, "Lens profiles", labels.text("Lens profiles"));
        row(ui, t, labels.text("Lens database"), |ui| {
            ui.label(RichText::new(&lens.status).color(t.text));
            if controls::button(ui, "settingsLensDatabase", labels.text("Download Lens Database"), lens.can_download) {
                actions.push(GeneralAction::DownloadLensDatabase);
            }
        });
        let mut offer = lens.offer;
        if check(ui, "settings.lensDatabaseOffer", &mut offer, labels.text("Offer the lens database download when Craftone starts")) {
            lens.offer = offer;
            actions.push(GeneralAction::SetLensOffer(offer));
        }
        hint(
            ui,
            t,
            labels.text(
                "lensfun's open lens database (CC BY-SA 3.0) corrects distortion and vignetting for many lenses. It is only downloaded when you choose to.",
            ),
        );
    }
    actions
}

/// The live General Library/launch section, shared with its direct host flow tests.
pub fn library_launch_section(
    ui: &mut Ui,
    t: &Tokens,
    labels: &Labels,
    chrome: PageChrome,
    state: &mut LibraryLaunch,
    observe: impl FnMut(&Ui, &str, &Response, bool),
) -> Vec<GeneralAction> {
    libraries::launch_section(ui, t, labels, chrome, state, observe)
        .into_iter()
        .filter_map(|action| match action {
            LibraryAction::Open => Some(GeneralAction::OpenLibrary),
            LibraryAction::New => Some(GeneralAction::NewLibrary),
            LibraryAction::SetAtLaunch(choice) => Some(GeneralAction::SetAtLaunch(choice)),
            _ => None,
        })
        .collect()
}

fn text_input(ui: &mut Ui, labels: &Labels, chrome: PageChrome, id: &str, value: &str, hint: &str, width: f32) -> Option<String> {
    let draft_key = ui.make_persistent_id(("settings-text-draft", id));
    let mut draft = ui.data(|data| data.get_temp::<String>(draft_key)).unwrap_or_else(|| value.to_owned());
    let options = controls::text_options(ui, labels, chrome.workspace);
    let shown = field(ui, crate::text_field::TextField::singleline(id, &mut draft).hint(hint).width(width), options);
    if !controls::live(ui) || !ui.is_enabled() {
        return None;
    }
    if shown.cancelled() {
        ui.data_mut(|data| data.remove::<String>(draft_key));
        return None;
    }
    if shown.ending.is_some() {
        ui.data_mut(|data| data.remove::<String>(draft_key));
        return (draft != value).then_some(draft);
    }
    if shown.editing {
        ui.data_mut(|data| data.insert_temp(draft_key, draft));
    } else {
        ui.data_mut(|data| data.remove::<String>(draft_key));
    }
    None
}

fn edit_file_rows(ui: &mut Ui, t: &Tokens, labels: &Labels, chrome: PageChrome, id: &str, file: &mut EditFile) -> bool {
    let before = *file;
    row(ui, t, "", |ui| {
        use EditFormat::{Psd, Tiff};
        let formats = [(Psd, labels.text("PSD")), (Tiff, labels.text("TIFF"))];
        choices(ui, &format!("{id}Format"), &formats, &mut file.format, chrome.workspace);
        ui.separator();
        let depths = [(16u8, labels.text("16-bit")), (8, labels.text("8-bit"))];
        choices(ui, &format!("{id}Depth"), &depths, &mut file.bit_depth, chrome.workspace);
    });
    row(ui, t, "", |ui| {
        use EditSpace::{AdobeRgb, DisplayP3, ProPhoto, Srgb};
        let spaces =
            [(AdobeRgb, labels.text("Adobe RGB")), (ProPhoto, labels.text("ProPhoto")), (DisplayP3, labels.text("P3")), (Srgb, labels.text("sRGB"))];
        choices(ui, &format!("{id}Space"), &spaces, &mut file.color_space, chrome.workspace);
    });
    *file != before
}
