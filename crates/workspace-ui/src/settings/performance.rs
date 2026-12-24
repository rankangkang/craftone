//! Settings › Performance: rendering, caches, smart previews, background preparation and AI masks.
//!
//! Every value is an engine-free snapshot; the view only lays out controls and returns typed
//! actions. Disk walks, GPU probing and folder pickers stay with the host.

use egui::{RichText, Ui};
use lightcraft_workspace_api::settings::{
    AiMaskRunOn, CACHE_SIZES, FORGET_LOCAL_DAYS, HOT_PIXEL_LIMIT_DEFAULT, HOT_PIXEL_LIMITS, MEMORY_LIMITS_MB, PREP_AHEAD_DEVELOP, PREP_AHEAD_LIBRARY,
    PREVIEW_LIMITS, PerformanceAction, PerformanceSettings, PrepChange, PrepMode, PrepScope, PreviewCacheSettings, SmartPreviewExisting,
    custom_cache_option,
};

use crate::labels::Labels;
use crate::registry;
use crate::theme::Tokens;

use super::PageChrome;
use super::controls::{self, button, check, choices, heading, hint, label_width, path_label, row};

pub const KEYS: &[&str] = &[
    "Rendering",
    "Prevent G-SYNC/FreeSync flicker (applies at next launch)",
    "Use the GPU for rendering",
    "GPU: starting…",
    "starting…",
    "No usable GPU found: rendering on the CPU",
    "Rendering on the CPU: {why}",
    "GPU: {name}",
    "Preview size",
    "Automatic",
    "{e} px",
    "Automatic ({} MB)",
    "512 MB",
    "1 GB",
    "2 GB",
    "4 GB",
    "Automatic renders the Detail view at the size it is shown, up to the photo's own pixels. Choose a size to cap it: smaller is faster.",
    "Memory for caches",
    "Hot pixel limit",
    "default",
    "Remove Hot Pixels (Detail) leaves a raw unchanged when more than this share of its photosites would be replaced: such a photo doesn't look like hot pixels on a sensor.",
    "Preview cache",
    "Size limit",
    "512 MB",
    "8 GB",
    "50 GB",
    "200 GB",
    "Grid thumbnails and the previews the loupe shows, kept on disk so photos open at once next time. Automatic makes room for every photo in this library (about 1.5 MB a photo). 50 GB: normal · 200 GB: better, for several weddings or large shoots.",
    "In use",
    "memory only",
    "Clear Cache",
    "Prepare photos in the background",
    "While you go through photos in the loupe, the next ones are made ready before you reach them, and when the computer is otherwise idle the previews of every photo in view are built. The photo on screen always comes first; the work shows in the activity list, where it can be stopped.",
    "Use different settings for this library",
    "For example, a timelapse library can prepare nothing while a wedding library prepares everything.",
    "Culling (a folder before import)",
    "Library",
    "Previews",
    "Build previews for every photo in view",
    "Starts once you step through a few photos. Uses about 1.5 MB of disk a photo, and the computer's spare time.",
    "Photos ahead",
    "Off",
    "3",
    "5",
    "10",
    "20",
    "1",
    "2",
    "Which photos",
    "Every photo",
    "Picks, rated and labelled",
    "Only the photo on screen",
    "Editing",
    "The next photos are opened and kept ready to edit, so the first slider move on them is quick. Uses memory: a few hundred MB a photo.",
    "Local folders",
    "Forget unchanged photos",
    "Never",
    "After 7 days",
    "After 30 days",
    "After 90 days",
    "After a year",
    "Photos seen in Local but never added or changed leave the catalog when their folder hasn't been browsed for this long (checked when the library opens). Files stay on disk; browsing the folder shows them again.",
    "Smart previews",
    "Folder",
    "(library default)",
    "This folder is not available (drive disconnected?). Smart previews are not built or used until it is back or you choose another folder.",
    "Existing previews",
    "Move them",
    "Leave them",
    "Delete them",
    "Choose Folder…",
    "Use Library Folder",
    "Keep it on a drive with room: smart previews are about 1 MB per photo. The thumbnail cache stays in the library.",
    "AI masks",
    "Run on",
    "Automatic (GPU when available)",
    "CPU",
    "Device",
    "Last photo",
    "Remote worker",
    "Not loaded yet",
    "Automatic runs the model on the Mac's graphics card. Choose CPU if AI masks fail there; on the processor they take much longer.",
    "Object and Describe masks analyze each photo once, on the graphics card unless CPU is chosen or “Use the GPU for rendering” is off. On the processor that takes much longer.",
];

/// The Preview cache subsection. Showing it alone does not probe GPU availability or local folders.
pub fn preview_cache_section(
    ui: &mut Ui,
    t: &Tokens,
    labels: &Labels,
    chrome: PageChrome,
    state: &mut PreviewCacheSettings,
) -> Vec<PerformanceAction> {
    let mut actions = Vec::new();
    heading(ui, t, "Preview cache", labels.text("Preview cache"));
    row(ui, t, labels.text("Size limit"), |ui| {
        let automatic = format!("{} ({} GB)", labels.text("Automatic"), state.automatic_gb);
        let custom = custom_cache_option(state.cache_mb);
        let mut options: Vec<(u32, String)> = vec![
            (512, labels.text("512 MB").to_owned()),
            (1024, labels.text("1 GB").to_owned()),
            (2048, labels.text("2 GB").to_owned()),
            (4096, labels.text("4 GB").to_owned()),
            (8192, labels.text("8 GB").to_owned()),
            (51_200, labels.text("50 GB").to_owned()),
            (204_800, labels.text("200 GB").to_owned()),
        ];
        if let Some((mb, label)) = custom {
            options.push((mb, label));
        }
        options.push((0, automatic));
        let shown: Vec<(u32, &str)> = options.iter().map(|(mb, label)| (*mb, label.as_str())).collect();
        let mut value = if CACHE_SIZES.contains(&state.cache_mb) || custom_cache_option(state.cache_mb).is_some() { state.cache_mb } else { 0 };
        if choices(ui, "settingsCache", &shown, &mut value, chrome.workspace) {
            state.cache_mb = value;
            actions.push(PerformanceAction::SetCacheMb(value));
        }
    });
    hint(
        ui,
        t,
        labels.text(
            "Grid thumbnails and the previews the loupe shows, kept on disk so photos open at once next time. Automatic makes room for every photo in this library (about 1.5 MB a photo). 50 GB: normal · 200 GB: better, for several weddings or large shoots.",
        ),
    );
    row(ui, t, labels.text("In use"), |ui| {
        let used = state.used_bytes.map_or_else(|| labels.text("memory only").to_owned(), |bytes| format!("{:.1} MB", bytes as f64 / 1_048_576.0));
        ui.label(RichText::new(used).color(t.text));
        if button(ui, "settingsClearCache", labels.text("Clear Cache"), true) {
            actions.push(PerformanceAction::ClearPreviewCache);
        }
    });
    actions
}

fn preview_cache_option_label(labels: &Labels, mb: u32) -> String {
    match mb {
        512 => labels.text("512 MB").to_owned(),
        1024 => labels.text("1 GB").to_owned(),
        2048 => labels.text("2 GB").to_owned(),
        4096 => labels.text("4 GB").to_owned(),
        8192 => labels.text("8 GB").to_owned(),
        51_200 => labels.text("50 GB").to_owned(),
        204_800 => labels.text("200 GB").to_owned(),
        _ => format!("{mb} MB"),
    }
}

fn prep_changes(ui: &mut Ui, t: &Tokens, labels: &Labels, chrome: PageChrome, state: &mut PerformanceSettings, actions: &mut Vec<PerformanceAction>) {
    heading(ui, t, "Prepare photos in the background", labels.text("Prepare photos in the background"));
    hint(
        ui,
        t,
        labels.text(
            "While you go through photos in the loupe, the next ones are made ready before you reach them, and when the computer is otherwise idle the previews of every photo in view are built. The photo on screen always comes first; the work shows in the activity list, where it can be stopped.",
        ),
    );
    if state.prep_library_open {
        let mut own = state.prep_own;
        if check(ui, "settings.prepOwn", &mut own, labels.text("Use different settings for this library")) {
            state.prep_own = own;
            actions.push(PerformanceAction::SetPrepOwn(own));
        }
        hint(ui, t, labels.text("For example, a timelapse library can prepare nothing while a wedding library prepares everything."));
    }
    for (mode, key, title) in [(PrepMode::Culling, "culling", "Culling (a folder before import)"), (PrepMode::Library, "library", "Library")] {
        ui.add_space(4.0);
        ui.label(RichText::new(labels.text(title)).font(t.semibold(12.0)).color(t.text));
        let mut previews = match mode {
            PrepMode::Culling => state.prep.culling.previews,
            PrepMode::Library => state.prep.library.previews,
        };
        row(ui, t, labels.text("Previews"), |ui| {
            if check(ui, &format!("settings.prep.{key}.previews"), &mut previews, labels.text("Build previews for every photo in view")) {
                match mode {
                    PrepMode::Culling => state.prep.culling.previews = previews,
                    PrepMode::Library => state.prep.library.previews = previews,
                }
                actions.push(PerformanceAction::SetPrep(PrepChange::Previews { mode, on: previews }));
            }
        });
        hint(ui, t, labels.text("Starts once you step through a few photos. Uses about 1.5 MB of disk a photo, and the computer's spare time."));
        let mut ahead = match mode {
            PrepMode::Culling => state.prep.culling.ahead,
            PrepMode::Library => state.prep.library.ahead,
        };
        row(ui, t, labels.text("Photos ahead"), |ui| {
            let values: Vec<(u8, String)> = PREP_AHEAD_LIBRARY
                .iter()
                .map(|value| (*value, if *value == 0 { labels.text("Off").to_owned() } else { value.to_string() }))
                .collect();
            let shown: Vec<(u8, &str)> = values.iter().map(|(value, label)| (*value, label.as_str())).collect();
            if choices(ui, &format!("settingsPrepAhead-{key}"), &shown, &mut ahead, chrome.workspace) {
                match mode {
                    PrepMode::Culling => state.prep.culling.ahead = ahead,
                    PrepMode::Library => state.prep.library.ahead = ahead,
                }
                actions.push(PerformanceAction::SetPrep(PrepChange::Ahead { mode, ahead }));
            }
        });
        let mut scope = match mode {
            PrepMode::Culling => state.prep.culling.scope,
            PrepMode::Library => state.prep.library.scope,
        };
        row(ui, t, labels.text("Which photos"), |ui| {
            let options = [
                (PrepScope::All, labels.text("Every photo")),
                (PrepScope::Marked, labels.text("Picks, rated and labelled")),
                (PrepScope::OnScreen, labels.text("Only the photo on screen")),
            ];
            if choices(ui, &format!("settingsPrepScope-{key}"), &options, &mut scope, chrome.workspace) {
                match mode {
                    PrepMode::Culling => state.prep.culling.scope = scope,
                    PrepMode::Library => state.prep.library.scope = scope,
                }
                actions.push(PerformanceAction::SetPrep(PrepChange::Scope { mode, scope }));
            }
        });
    }
    ui.add_space(4.0);
    ui.label(RichText::new(labels.text("Editing")).font(t.semibold(12.0)).color(t.text));
    let mut ahead = state.prep.develop_ahead;
    row(ui, t, labels.text("Photos ahead"), |ui| {
        let values: Vec<(u8, String)> =
            PREP_AHEAD_DEVELOP.iter().map(|value| (*value, if *value == 0 { labels.text("Off").to_owned() } else { value.to_string() })).collect();
        let shown: Vec<(u8, &str)> = values.iter().map(|(value, label)| (*value, label.as_str())).collect();
        if choices(ui, "settingsPrepAhead-develop", &shown, &mut ahead, chrome.workspace) {
            state.prep.develop_ahead = ahead;
            actions.push(PerformanceAction::SetPrep(PrepChange::DevelopAhead(ahead)));
        }
    });
    hint(
        ui,
        t,
        labels.text(
            "The next photos are opened and kept ready to edit, so the first slider move on them is quick. Uses memory: a few hundred MB a photo.",
        ),
    );
    let mut scope = state.prep.develop_scope;
    row(ui, t, labels.text("Which photos"), |ui| {
        let options = [
            (PrepScope::All, labels.text("Every photo")),
            (PrepScope::Marked, labels.text("Picks, rated and labelled")),
            (PrepScope::OnScreen, labels.text("Only the photo on screen")),
        ];
        if choices(ui, "settingsPrepScope-develop", &options, &mut scope, chrome.workspace) {
            state.prep.develop_scope = scope;
            actions.push(PerformanceAction::SetPrep(PrepChange::DevelopScope(scope)));
        }
    });
}

fn smart_previews(
    ui: &mut Ui,
    t: &Tokens,
    labels: &Labels,
    chrome: PageChrome,
    state: &mut PerformanceSettings,
    actions: &mut Vec<PerformanceAction>,
) {
    let Some(location) = &mut state.smart_previews else { return };
    heading(ui, t, "Smart previews", labels.text("Smart previews"));
    row(ui, t, labels.text("Folder"), |ui| {
        let after = if location.custom { 0.0 } else { label_width(ui, labels.text("(library default)"), egui::TextStyle::Body) };
        path_label(
            ui,
            "settingsSmartFolder",
            &location.path,
            egui::TextStyle::Body.resolve(ui.style()),
            if location.available { t.text } else { t.reject },
            after,
        );
        if !location.custom {
            let response = ui.label(RichText::new(labels.text("(library default)")).color(t.text));
            if controls::live(ui) {
                registry::register(ui, "text:settingsSmartDefault", response.rect);
            }
        }
    });
    if location.available {
        hint(ui, t, &location.summary);
    } else {
        hint(
            ui,
            t,
            labels.text(
                "This folder is not available (drive disconnected?). Smart previews are not built or used until it is back or you choose another folder.",
            ),
        );
    }
    if location.count > 0 {
        let mut existing = location.existing;
        row(ui, t, labels.text("Existing previews"), |ui| {
            let options = [
                (SmartPreviewExisting::Move, labels.text("Move them")),
                (SmartPreviewExisting::Leave, labels.text("Leave them")),
                (SmartPreviewExisting::Discard, labels.text("Delete them")),
            ];
            if choices(ui, "settingsSmartExisting", &options, &mut existing, chrome.workspace) {
                location.existing = existing;
                actions.push(PerformanceAction::SetSmartExisting(existing));
            }
        });
    }
    ui.horizontal(|ui| {
        ui.add_space(controls::LABEL_W);
        if location.can_pick && button(ui, "settingsSmartChoose", labels.text("Choose Folder…"), true) {
            actions.push(PerformanceAction::ChooseSmartPreviewsFolder);
        }
        if button(ui, "settingsSmartReset", labels.text("Use Library Folder"), location.custom) {
            actions.push(PerformanceAction::ResetSmartPreviewsFolder);
        }
    });
    hint(ui, t, labels.text("Keep it on a drive with room: smart previews are about 1 MB per photo. The thumbnail cache stays in the library."));
}

fn ai_masks(ui: &mut Ui, t: &Tokens, labels: &Labels, chrome: PageChrome, state: &mut PerformanceSettings, actions: &mut Vec<PerformanceAction>) {
    let Some(ai) = &mut state.ai_masks else { return };
    heading(ui, t, "AI masks", labels.text("AI masks"));
    let mut run_on = ai.run_on;
    row(ui, t, labels.text("Run on"), |ui| {
        let options = [(AiMaskRunOn::Auto, labels.text("Automatic (GPU when available)")), (AiMaskRunOn::Cpu, labels.text("CPU"))];
        if choices(ui, "settingsAiMasksRunOn", &options, &mut run_on, chrome.workspace) {
            ai.run_on = run_on;
            actions.push(PerformanceAction::SetAiMasksRunOn(run_on));
        }
    });
    row(ui, t, labels.text("Device"), |ui| {
        let shown = ai.device.clone();
        let response = ui.add(egui::Label::new(RichText::new(&shown).color(t.text)).truncate()).on_hover_text(shown);
        if controls::live(ui) {
            registry::register(ui, "settings:aiMasksDevice", response.rect);
        }
    });
    row(ui, t, labels.text("Last photo"), |ui| {
        let response = ui.label(RichText::new(&ai.last_photo).color(t.text));
        if controls::live(ui) {
            registry::register(ui, "settings:aiMasksTime", response.rect);
        }
    });
    let hint_key = if cfg!(target_os = "macos") {
        "Automatic runs the model on the Mac's graphics card. Choose CPU if AI masks fail there; on the processor they take much longer."
    } else {
        "Object and Describe masks analyze each photo once, on the graphics card unless CPU is chosen or “Use the GPU for rendering” is off. On the processor that takes much longer."
    };
    hint(ui, t, labels.text(hint_key));
}

/// Draw the Performance tab and return its typed actions.
pub fn show(ui: &mut Ui, t: &Tokens, labels: &Labels, chrome: PageChrome, state: &mut PerformanceSettings) -> Vec<PerformanceAction> {
    let mut actions = Vec::new();
    heading(ui, t, "Rendering", labels.text("Rendering"));
    if let Some(mut compose) = state.compose_window
        && check(ui, "settings.composeWindow", &mut compose, labels.text("Prevent G-SYNC/FreeSync flicker (applies at next launch)"))
    {
        state.compose_window = Some(compose);
        actions.push(PerformanceAction::SetComposeWindow(compose));
    }
    let mut gpu = state.gpu_enabled;
    if check(ui, "settings.gpu", &mut gpu, labels.text("Use the GPU for rendering")) {
        state.gpu_enabled = gpu;
        actions.push(PerformanceAction::SetGpu(gpu));
    }
    if state.gpu_starting && controls::live(ui) {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
    let status = state.gpu_status.clone();
    ui.add(egui::Label::new(RichText::new(&status).size(11.0).color(t.text_dim)).truncate()).on_hover_text(status);
    row(ui, t, labels.text("Preview size"), |ui| {
        let values: Vec<(u32, String)> =
            PREVIEW_LIMITS.iter().map(|edge| (*edge, if *edge == 0 { labels.text("Automatic").to_owned() } else { format!("{edge} px") })).collect();
        let shown: Vec<(u32, &str)> = values.iter().map(|(edge, label)| (*edge, label.as_str())).collect();
        let mut value = state.preview_limit;
        if choices(ui, "settingsPreview", &shown, &mut value, chrome.workspace) {
            state.preview_limit = value;
            actions.push(PerformanceAction::SetPreviewLimit(value));
        }
    });
    hint(
        ui,
        t,
        labels.text(
            "Automatic renders the Detail view at the size it is shown, up to the photo's own pixels. Choose a size to cap it: smaller is faster.",
        ),
    );
    row(ui, t, labels.text("Memory for caches"), |ui| {
        let automatic = labels.format("Automatic ({} MB)", &[("", state.automatic_memory_mb.to_string())]);
        let values: Vec<(u32, String)> =
            MEMORY_LIMITS_MB.iter().map(|mb| (*mb, if *mb == 0 { automatic.clone() } else { preview_cache_option_label(labels, *mb) })).collect();
        let shown: Vec<(u32, &str)> = values.iter().map(|(mb, label)| (*mb, label.as_str())).collect();
        let mut value = state.memory_mb;
        if choices(ui, "settingsMemory", &shown, &mut value, chrome.workspace) {
            state.memory_mb = value;
            actions.push(PerformanceAction::SetMemoryMb(value));
        }
    });
    row(ui, t, labels.text("Hot pixel limit"), |ui| {
        let values: Vec<(f32, String)> = HOT_PIXEL_LIMITS
            .iter()
            .map(|limit| {
                let label = if *limit == HOT_PIXEL_LIMIT_DEFAULT { format!("{limit} % ({})", labels.text("default")) } else { format!("{limit} %") };
                (*limit, label)
            })
            .collect();
        let shown: Vec<(f32, &str)> = values.iter().map(|(limit, label)| (*limit, label.as_str())).collect();
        let mut value = state.hot_pixel_limit;
        if choices(ui, "settingsHotPixels", &shown, &mut value, chrome.workspace) {
            state.hot_pixel_limit = value;
            actions.push(PerformanceAction::SetHotPixelLimit(value));
        }
    });
    hint(
        ui,
        t,
        labels.text(
            "Remove Hot Pixels (Detail) leaves a raw unchanged when more than this share of its photosites would be replaced: such a photo doesn't look like hot pixels on a sensor.",
        ),
    );
    actions.extend(preview_cache_section(ui, t, labels, chrome, &mut state.cache));
    prep_changes(ui, t, labels, chrome, state, &mut actions);
    heading(ui, t, "Local folders", labels.text("Local folders"));
    row(ui, t, labels.text("Forget unchanged photos"), |ui| {
        let values: Vec<(u32, String)> = FORGET_LOCAL_DAYS
            .iter()
            .map(|days| {
                let label = match *days {
                    0 => labels.text("Never").to_owned(),
                    7 => labels.text("After 7 days").to_owned(),
                    30 => labels.text("After 30 days").to_owned(),
                    90 => labels.text("After 90 days").to_owned(),
                    _ => labels.text("After a year").to_owned(),
                };
                (*days, label)
            })
            .collect();
        let shown: Vec<(u32, &str)> = values.iter().map(|(days, label)| (*days, label.as_str())).collect();
        let mut value = state.forget_local_days;
        if choices(ui, "settingsForgetLocal", &shown, &mut value, chrome.workspace) {
            state.forget_local_days = value;
            actions.push(PerformanceAction::SetForgetLocalDays(value));
        }
    });
    hint(
        ui,
        t,
        labels.text(
            "Photos seen in Local but never added or changed leave the catalog when their folder hasn't been browsed for this long (checked when the library opens). Files stay on disk; browsing the folder shows them again.",
        ),
    );
    smart_previews(ui, t, labels, chrome, state, &mut actions);
    ai_masks(ui, t, labels, chrome, state, &mut actions);
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_cover_the_sections() {
        for key in ["Rendering", "Preview cache", "Prepare photos in the background", "Smart previews", "AI masks"] {
            assert!(KEYS.contains(&key), "{key}");
        }
    }
}
