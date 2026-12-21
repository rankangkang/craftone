//! Settings › Performance: host adapter for the workspace view.
//!
//! GPU probing, local-folder listings, pickers and command dispatch stay here; the view in
//! `lightcraft_workspace_ui::settings::performance` owns the layout and returns typed actions.

use lightcraft_workspace_api::settings::PerformanceAction;
#[cfg(not(target_arch = "wasm32"))]
use lightcraft_workspace_api::settings::SmartPreviewExisting;
use lightcraft_workspace_runtime::settings as runtime_settings;
use lightcraft_workspace_ui::settings::performance as view;

use crate::LightcraftApp;
use crate::theme::Tokens;

#[cfg(any(test, not(target_arch = "wasm32")))]
use serde_json::Value;
#[cfg(test)]
use serde_json::json;

/// The cache size limit saved in the settings, as an option of its own when the list doesn't offer
/// it (set through `library.preferences`, or by an older version): its value and label.
#[cfg(test)]
fn custom_cache_option(cur: u32) -> Option<(u32, String)> {
    lightcraft_workspace_api::settings::custom_cache_option(cur)
}

#[cfg(not(target_arch = "wasm32"))]
fn smart_existing_key() -> egui::Id {
    egui::Id::unique("smart-existing")
}

#[cfg(not(target_arch = "wasm32"))]
fn existing_from_mode(mode: u8) -> SmartPreviewExisting {
    match mode {
        1 => SmartPreviewExisting::Leave,
        2 => SmartPreviewExisting::Discard,
        _ => SmartPreviewExisting::Move,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn mode_from_existing(existing: SmartPreviewExisting) -> u8 {
    match existing {
        SmartPreviewExisting::Move => 0,
        SmartPreviewExisting::Leave => 1,
        SmartPreviewExisting::Discard => 2,
    }
}

/// The cached `library.smartPreviewsLocation` answer (refreshed every 2 s and after a change); a
/// sizing or measuring pass reads the cache and never runs the walk.
#[cfg(not(target_arch = "wasm32"))]
fn smart_location_value(app: &mut LightcraftApp, ui: &egui::Ui) -> Value {
    let cache = egui::Id::unique("smart-location");
    let now = ui.input(|i| i.time);
    if let Some((at, v)) = ui.data(|d| d.get_temp::<(f64, Value)>(cache)) {
        if now - at < 2.0 || !super::controls::live(ui) {
            return v;
        }
    } else if !super::controls::live(ui) {
        return Value::Null;
    }
    let v = app.run("library.smartPreviewsLocation", serde_json::json!({})).unwrap_or(Value::Null);
    ui.data_mut(|d| d.insert_temp(cache, (now, v.clone())));
    v
}

#[cfg(not(target_arch = "wasm32"))]
fn run_smart_location(app: &mut LightcraftApp, ui: &egui::Ui, existing: SmartPreviewExisting, path: Option<&str>) {
    let (id, params) = runtime_settings::smart_previews_command(path, existing);
    let result = app.run(id, params);
    ui.data_mut(|d| d.remove::<(f64, Value)>(egui::Id::unique("smart-location")));
    match result {
        Ok(v) => {
            let failed = v["failed"].as_array().map_or(0, Vec::len);
            let handled = v["handled"].as_u64().unwrap_or(0);
            let msg = match (existing.id(), handled) {
                (_, 0) => "Smart previews folder changed".to_owned(),
                ("move", n) => format!("Smart previews folder changed; moved {n}"),
                ("discard", n) => format!("Smart previews folder changed; deleted {n}"),
                _ => "Smart previews folder changed".to_owned(),
            };
            app.toast(ui.ctx(), if failed > 0 { crate::i18n::tr_format!("{msg} ({failed} failed)", failed = failed, msg = msg) } else { msg });
        }
        Err(e) => app.toast(ui.ctx(), e),
    }
}

/// The AI-mask status lines (host-translated device and timing).
fn ai_masks_view(raw: runtime_settings::AiMasksRaw) -> lightcraft_workspace_api::settings::AiMasksSettings {
    let device = if raw.remote {
        crate::i18n::tr("Remote worker").to_owned()
    } else {
        raw.device.clone().unwrap_or_else(|| crate::i18n::tr("Not loaded yet").to_owned())
    };
    let device = match raw.fallback.as_deref() {
        Some(why) if !raw.remote => format!("{device} ({})", crate::i18n::tr(why)),
        _ => device,
    };
    let last_photo = match (raw.analyze_ms.or(raw.encode_ms), raw.encode_ms) {
        (Some(all), Some(encoder)) => {
            crate::i18n::tr_format!("{all:.1} s, image encoder {encoder:.1} s", all = all as f64 / 1000.0, encoder = encoder as f64 / 1000.0)
        }
        _ => "—".to_owned(),
    };
    lightcraft_workspace_api::settings::AiMasksSettings { run_on: raw.run_on, device, last_photo }
}

/// The Performance tab: rendering, caches, background preparation, smart previews and AI masks.
pub(super) fn performance_tab(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let labels = super::labels(ui.ctx());
    #[cfg(target_os = "windows")]
    let compose_window = Some(app.ui.settings.compose_window);
    #[cfg(not(target_os = "windows"))]
    let compose_window = None;
    let (gpu_starting, gpu_status) = runtime_settings::gpu_snapshot(&|key| crate::i18n::tr(key).to_owned(), &|why| {
        crate::i18n::tr_format!("Rendering on the CPU: {why}", why = why)
    });
    let can_pick_folder = app.services.pick_folder.is_some();
    #[cfg(not(target_arch = "wasm32"))]
    let smart_previews = {
        let value = smart_location_value(app, ui);
        let mode: u8 = ui.data(|d| d.get_temp(smart_existing_key())).unwrap_or(0);
        runtime_settings::smart_previews_snapshot(&value, existing_from_mode(mode), can_pick_folder).map(|mut location| {
            if location.available {
                location.summary = crate::i18n::tr_format!(
                    "{count} smart preview{} · {:.1} MB",
                    if location.count == 1 { "" } else { "s" },
                    location.bytes as f64 / 1_048_576.0,
                    count = location.count
                );
            }
            location
        })
    };
    #[cfg(target_arch = "wasm32")]
    let smart_previews: Option<lightcraft_workspace_api::settings::SmartPreviewLocation> = None;
    let ai_masks = runtime_settings::ai_masks_snapshot(app.runtime().session()).map(ai_masks_view);
    let host = runtime_settings::PerformanceHost {
        compose_window,
        gpu_enabled: app.ui.settings.gpu,
        gpu_starting,
        gpu_status,
        preview_limit: app.ui.settings.preview_limit,
        memory_mb: app.ui.settings.memory_mb,
        hot_pixel_limit: app.ui.settings.hot_pixel_limit,
        can_pick_folder,
        smart_previews,
        ai_masks,
    };
    let mut state = runtime_settings::performance_settings(app.runtime().session(), host);
    let actions = view::show(ui, t, &labels, super::chrome(ui.ctx()), &mut state);
    #[cfg(not(target_arch = "wasm32"))]
    let mut existing = state.smart_previews.as_ref().map_or(SmartPreviewExisting::Move, |location| location.existing);
    for action in actions {
        if let Err(error) = runtime_settings::validate_performance_action(&state, &action) {
            log::warn!("settings: {error}");
            continue;
        }
        match &action {
            PerformanceAction::SetComposeWindow(on) => app.ui.settings.compose_window = *on,
            PerformanceAction::SetGpu(on) => app.ui.settings.gpu = *on,
            PerformanceAction::SetPreviewLimit(limit) => app.ui.settings.preview_limit = *limit,
            PerformanceAction::SetMemoryMb(mb) => app.ui.settings.memory_mb = *mb,
            PerformanceAction::SetHotPixelLimit(percent) => app.ui.settings.hot_pixel_limit = *percent,
            PerformanceAction::SetSmartExisting(next) => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    existing = *next;
                    ui.data_mut(|d| d.insert_temp(smart_existing_key(), mode_from_existing(*next)));
                }
                #[cfg(target_arch = "wasm32")]
                let _ = next;
            }
            #[cfg(not(target_arch = "wasm32"))]
            PerformanceAction::ChooseSmartPreviewsFolder => {
                if let Some(dir) = app.services.pick_folder.as_mut().and_then(|pick| pick()) {
                    run_smart_location(app, ui, existing, Some(&dir));
                }
            }
            #[cfg(target_arch = "wasm32")]
            PerformanceAction::ChooseSmartPreviewsFolder => {}
            #[cfg(not(target_arch = "wasm32"))]
            PerformanceAction::ResetSmartPreviewsFolder => run_smart_location(app, ui, existing, None),
            #[cfg(target_arch = "wasm32")]
            PerformanceAction::ResetSmartPreviewsFolder => {}
            _ => match runtime_settings::performance_command(&state, &action) {
                Ok(Some((id, params))) => {
                    if let Err(error) = app.run(id, params) {
                        log::warn!("settings: {error}");
                    }
                }
                Ok(None) => {}
                Err(error) => log::warn!("settings: {error}"),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_saved_cache_size_the_list_does_not_offer_is_an_option() {
        assert_eq!(super::custom_cache_option(0), None, "Automatic");
        assert_eq!(super::custom_cache_option(51_200), None, "offered");
        assert_eq!(super::custom_cache_option(10_240), Some((10_240, "10 GB".to_string())));
        assert_eq!(super::custom_cache_option(3000), Some((3000, "3000 MB".to_string())));
    }
}

#[cfg(test)]
#[path = "clear_preview_cache_port_tests.rs"]
mod clear_preview_cache_port_tests;

/// The Preview cache subsection. Showing it alone does not probe GPU availability or local folders.
#[cfg(test)]
fn preview_cache_section(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let labels = super::labels(ui.ctx());
    let mut state = runtime_settings::preview_cache_settings(&app.session);
    let actions = view::preview_cache_section(ui, t, &labels, super::chrome(ui.ctx()), &mut state);
    for action in actions {
        match runtime_settings::preview_cache_command(&action) {
            Ok(Some((id, params))) => {
                let _ = app.run(id, params);
            }
            Ok(None) => {}
            Err(error) => log::warn!("settings: {error}"),
        }
    }
}
