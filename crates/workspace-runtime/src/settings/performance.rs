//! Performance settings snapshots, validation and registered-command adaptation.

use lightcraft_engine::Session;
use lightcraft_workspace_api::settings::{
    AiMaskRunOn, AiMasksSettings, ModePrep, PREVIEW_LIMITS, PerformanceAction, PerformanceSettings, PrepChange, PrepMode, PrepScope, PrepSettings,
    PreviewCacheSettings, SmartPreviewExisting, SmartPreviewLocation,
};
use serde_json::{Value, json};

use super::Command;

/// Host-owned Performance inputs that do not live in the engine Session.
#[derive(Clone, Debug)]
pub struct PerformanceHost {
    pub compose_window: Option<bool>,
    pub gpu_enabled: bool,
    pub gpu_starting: bool,
    pub gpu_status: String,
    pub preview_limit: u32,
    pub memory_mb: u32,
    pub hot_pixel_limit: f32,
    pub can_pick_folder: bool,
    pub smart_previews: Option<SmartPreviewLocation>,
    pub ai_masks: Option<AiMasksSettings>,
}

/// The preview cache subsection from the open session.
pub fn preview_cache_settings(session: &Session) -> PreviewCacheSettings {
    PreviewCacheSettings {
        cache_mb: session.cache_mb,
        automatic_gb: lightcraft_engine::media::default_disk_cache_bytes(session.catalog.len()).div_ceil(1 << 30),
        used_bytes: session.media.rendered.disk().map(|disk| disk.size()),
    }
}

/// Whether the GPU device is still starting, and the status line. `translate` resolves the fixed
/// messages and backend reasons; `cpu_status` formats the translated CPU-fallback message.
pub fn gpu_snapshot(translate: &dyn Fn(&str) -> String, cpu_status: &dyn Fn(&str) -> String) -> (bool, String) {
    use lightcraft_engine::gpu;
    let enabled = gpu::enabled();
    if enabled && !gpu::ready() {
        // The device is created on another thread, which does not wake the UI when done.
        gpu::warm_up();
        return (true, translate("GPU: starting…"));
    }
    if !gpu::available() {
        let status = match gpu::unavailable_reason() {
            Some(why) => cpu_status(&translate(&why)),
            None => translate("No usable GPU found: rendering on the CPU"),
        };
        return (false, status);
    }
    let status = match gpu::adapter_name() {
        Some(name) => translate(&format!("GPU: {name}")),
        None => translate("GPU: starting…"),
    };
    (false, status)
}

/// The raw AI-mask fields; the host resolves the translated device and timing lines.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AiMasksRaw {
    pub run_on: AiMaskRunOn,
    pub remote: bool,
    pub device: Option<String>,
    pub fallback: Option<String>,
    pub analyze_ms: Option<u64>,
    pub encode_ms: Option<u64>,
}

/// The AI-mask section, when this build has the model.
pub fn ai_masks_snapshot(session: &Session) -> Option<AiMasksRaw> {
    if !lightcraft_engine::segment::Segmenter::AVAILABLE {
        return None;
    }
    let segmenter = &session.segmenter;
    let backend = segmenter.backend();
    Some(AiMasksRaw {
        run_on: AiMaskRunOn::parse(segmenter.run_on().name()).unwrap_or_default(),
        remote: segmenter.remote_endpoint().is_some(),
        device: backend["device"].as_str().map(str::to_owned),
        fallback: backend["fallback"].as_str().map(str::to_owned),
        analyze_ms: backend["analyzeMs"].as_u64().or(backend["encodeMs"].as_u64()),
        encode_ms: backend["encodeMs"].as_u64(),
    })
}

fn scope_from_engine(scope: lightcraft_engine::prep::Scope) -> PrepScope {
    match scope {
        lightcraft_engine::prep::Scope::All => PrepScope::All,
        lightcraft_engine::prep::Scope::Marked => PrepScope::Marked,
        lightcraft_engine::prep::Scope::OnScreen => PrepScope::OnScreen,
    }
}

fn mode_from_engine(mode: &lightcraft_engine::prep::ModePrep) -> ModePrep {
    ModePrep { previews: mode.previews, ahead: mode.ahead, eye_ahead: mode.eye_ahead, scope: scope_from_engine(mode.scope) }
}

/// The effective background preparation settings and ownership state.
pub fn prep_snapshot(session: &Session) -> (PrepSettings, bool, bool) {
    let cur = session.prep_settings();
    let prep = PrepSettings {
        culling: mode_from_engine(&cur.culling),
        library: mode_from_engine(&cur.library),
        develop_ahead: cur.develop.ahead,
        develop_scope: scope_from_engine(cur.develop.scope),
    };
    (prep, session.prep.library.is_some(), session.library.is_some())
}

fn mode_json(mode: PrepMode, prep: &PrepSettings) -> Value {
    let m = match mode {
        PrepMode::Culling => prep.culling,
        PrepMode::Library => prep.library,
    };
    json!({"previews": m.previews, "ahead": m.ahead, "eyeAhead": m.eye_ahead, "scope": m.scope.id()})
}

fn prep_json(prep: &PrepSettings) -> Value {
    json!({
        "culling": mode_json(PrepMode::Culling, prep),
        "library": mode_json(PrepMode::Library, prep),
        "develop": {"ahead": prep.develop_ahead, "scope": prep.develop_scope.id()},
    })
}

fn prep_patch(change: PrepChange) -> Value {
    match change {
        PrepChange::Previews { mode, on } => json!({ mode.key(): {"previews": on} }),
        PrepChange::Ahead { mode, ahead } => json!({ mode.key(): {"ahead": ahead} }),
        PrepChange::Scope { mode, scope } => json!({ mode.key(): {"scope": scope.id()} }),
        PrepChange::DevelopAhead(ahead) => json!({"develop": {"ahead": ahead}}),
        PrepChange::DevelopScope(scope) => json!({"develop": {"scope": scope.id()}}),
    }
}

/// Build the smart previews location read model from `library.smartPreviewsLocation`.
pub fn smart_previews_snapshot(value: &Value, existing: SmartPreviewExisting, can_pick: bool) -> Option<SmartPreviewLocation> {
    if value.is_null() {
        return None;
    }
    Some(SmartPreviewLocation {
        path: value["path"].as_str().unwrap_or_default().to_owned(),
        available: value["available"].as_bool().unwrap_or(true),
        custom: value["custom"].as_bool().unwrap_or(false),
        count: value["count"].as_u64().unwrap_or(0),
        bytes: value["bytes"].as_u64().unwrap_or(0),
        summary: String::new(),
        existing,
        can_pick,
    })
}

/// The `library.smartPreviewsLocation` command for a chosen folder or a reset.
pub fn smart_previews_command(path: Option<&str>, existing: SmartPreviewExisting) -> Command {
    match path {
        Some(path) => ("library.smartPreviewsLocation", json!({"path": path, "existing": existing.id()})),
        None => ("library.smartPreviewsLocation", json!({"reset": true, "existing": existing.id()})),
    }
}

/// Compose the complete Performance snapshot.
pub fn performance_settings(session: &Session, host: PerformanceHost) -> PerformanceSettings {
    let (prep, prep_own, prep_library_open) = prep_snapshot(session);
    PerformanceSettings {
        compose_window: host.compose_window,
        gpu_enabled: host.gpu_enabled,
        gpu_starting: host.gpu_starting,
        gpu_status: host.gpu_status,
        preview_limit: host.preview_limit,
        memory_mb: host.memory_mb,
        automatic_memory_mb: (lightcraft_engine::memory::default_budget() >> 20) as u64,
        hot_pixel_limit: host.hot_pixel_limit,
        forget_local_days: session.forget_local_days,
        cache: preview_cache_settings(session),
        smart_previews: host.smart_previews,
        prep,
        prep_own,
        prep_library_open,
        ai_masks: host.ai_masks,
    }
}

/// Validate a Performance action before the host applies or adapts it.
pub fn validate_performance_action(settings: &PerformanceSettings, action: &PerformanceAction) -> Result<(), String> {
    match action {
        PerformanceAction::SetComposeWindow(_) if settings.compose_window.is_none() => Err("window composition is only available on Windows".into()),
        PerformanceAction::SetPreviewLimit(limit) if !PREVIEW_LIMITS.contains(limit) => {
            Err(format!("preview size {limit} px is not offered by the Settings picker"))
        }
        PerformanceAction::SetMemoryMb(mb) if *mb != 0 && !(64..=1_048_576).contains(mb) => {
            Err(format!("memory budget {mb} MB must be automatic (0) or 64 to 1048576 MB"))
        }
        PerformanceAction::SetHotPixelLimit(percent) if !percent.is_finite() || !(0.001..=100.0).contains(percent) => {
            Err(format!("hot pixel limit {percent} is outside 0.001 to 100 percent"))
        }
        PerformanceAction::SetCacheMb(mb) if *mb > 1_048_576 => Err(format!("cache size {mb} MB is above 1048576 MB")),
        PerformanceAction::SetForgetLocalDays(days) if *days > 36_500 => Err(format!("forget-local days {days} is above 36500")),
        PerformanceAction::SetPrep(PrepChange::Ahead { ahead, .. }) | PerformanceAction::SetPrep(PrepChange::DevelopAhead(ahead))
            if *ahead > lightcraft_engine::prep::MAX_AHEAD =>
        {
            Err(format!("background preparation ahead {ahead} is above {}", lightcraft_engine::prep::MAX_AHEAD))
        }
        PerformanceAction::SetAiMasksRunOn(_) if settings.ai_masks.is_none() => Err("AI masks are not available in this build".into()),
        _ => Ok(()),
    }
}

fn apply_prep(settings: &mut PerformanceSettings, change: PrepChange) {
    match change {
        PrepChange::Previews { mode, on } => match mode {
            PrepMode::Culling => settings.prep.culling.previews = on,
            PrepMode::Library => settings.prep.library.previews = on,
        },
        PrepChange::Ahead { mode, ahead } => match mode {
            PrepMode::Culling => settings.prep.culling.ahead = ahead,
            PrepMode::Library => settings.prep.library.ahead = ahead,
        },
        PrepChange::Scope { mode, scope } => match mode {
            PrepMode::Culling => settings.prep.culling.scope = scope,
            PrepMode::Library => settings.prep.library.scope = scope,
        },
        PrepChange::DevelopAhead(ahead) => settings.prep.develop_ahead = ahead,
        PrepChange::DevelopScope(scope) => settings.prep.develop_scope = scope,
    }
}

/// Apply a Performance action to the snapshot. Command/IO actions return `false` and stay for the host.
pub fn apply_performance_action(settings: &mut PerformanceSettings, action: &PerformanceAction) -> Result<bool, String> {
    validate_performance_action(settings, action)?;
    let before = settings.clone();
    match action {
        PerformanceAction::SetComposeWindow(on) => {
            if let Some(v) = &mut settings.compose_window {
                *v = *on;
            }
        }
        PerformanceAction::SetGpu(on) => settings.gpu_enabled = *on,
        PerformanceAction::SetPreviewLimit(limit) => settings.preview_limit = *limit,
        PerformanceAction::SetMemoryMb(mb) => settings.memory_mb = *mb,
        PerformanceAction::SetHotPixelLimit(percent) => settings.hot_pixel_limit = *percent,
        PerformanceAction::SetCacheMb(mb) => settings.cache.cache_mb = *mb,
        PerformanceAction::SetForgetLocalDays(days) => settings.forget_local_days = *days,
        PerformanceAction::SetSmartExisting(existing) => {
            if let Some(location) = &mut settings.smart_previews {
                location.existing = *existing;
            }
        }
        PerformanceAction::SetPrepOwn(own) => settings.prep_own = *own,
        PerformanceAction::SetPrep(change) => apply_prep(settings, *change),
        PerformanceAction::SetAiMasksRunOn(run_on) => {
            if let Some(ai) = &mut settings.ai_masks {
                ai.run_on = *run_on;
            }
        }
        PerformanceAction::ClearPreviewCache | PerformanceAction::ChooseSmartPreviewsFolder | PerformanceAction::ResetSmartPreviewsFolder => {
            return Ok(false);
        }
    }
    Ok(*settings != before)
}

/// Adapt a Performance action to a registered command when it has one.
pub fn performance_command(settings: &PerformanceSettings, action: &PerformanceAction) -> Result<Option<Command>, String> {
    validate_performance_action(settings, action)?;
    Ok(match action {
        PerformanceAction::SetCacheMb(mb) => Some(("library.preferences", json!({"cacheMb": mb}))),
        PerformanceAction::ClearPreviewCache => Some(("library.clearPreviews", json!({}))),
        PerformanceAction::SetForgetLocalDays(days) => Some(("library.preferences", json!({"forgetLocalDays": days}))),
        PerformanceAction::SetPrepOwn(true) => Some(("prefs.setBackgroundPrep", json!({"library": true, "settings": prep_json(&settings.prep)}))),
        PerformanceAction::SetPrepOwn(false) => Some(("prefs.setBackgroundPrep", json!({"reset": true}))),
        PerformanceAction::SetPrep(change) => {
            Some(("prefs.setBackgroundPrep", json!({"library": settings.prep_own, "settings": prep_patch(*change)})))
        }
        PerformanceAction::SetAiMasksRunOn(run_on) => Some(("segment.settings", json!({"runOn": run_on.id()}))),
        PerformanceAction::ResetSmartPreviewsFolder => {
            let existing = settings.smart_previews.as_ref().map_or(SmartPreviewExisting::Move, |location| location.existing);
            Some(smart_previews_command(None, existing))
        }
        PerformanceAction::SetComposeWindow(_)
        | PerformanceAction::SetGpu(_)
        | PerformanceAction::SetPreviewLimit(_)
        | PerformanceAction::SetMemoryMb(_)
        | PerformanceAction::SetHotPixelLimit(_)
        | PerformanceAction::SetSmartExisting(_)
        | PerformanceAction::ChooseSmartPreviewsFolder => None,
    })
}

/// Adapt the Preview cache subsection's actions without needing the rest of the Performance
/// snapshot (used by the host's isolated cache section and direct flow tests).
pub fn preview_cache_command(action: &PerformanceAction) -> Result<Option<Command>, String> {
    match action {
        PerformanceAction::SetCacheMb(mb) if *mb > 1_048_576 => Err(format!("cache size {mb} MB is above 1048576 MB")),
        PerformanceAction::SetCacheMb(mb) => Ok(Some(("library.preferences", json!({"cacheMb": mb})))),
        PerformanceAction::ClearPreviewCache => Ok(Some(("library.clearPreviews", json!({})))),
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_workspace_api::settings::{CACHE_SIZES, FORGET_LOCAL_DAYS, HOT_PIXEL_LIMIT_DEFAULT, HOT_PIXEL_LIMITS, MEMORY_LIMITS_MB};

    #[test]
    fn constants_match_the_host_offer_lists() {
        assert_eq!(CACHE_SIZES.len(), 8);
        assert_eq!(PREVIEW_LIMITS[0], 0);
        assert_eq!(MEMORY_LIMITS_MB[2], 1024);
        assert_eq!(HOT_PIXEL_LIMITS[2], HOT_PIXEL_LIMIT_DEFAULT);
        assert_eq!(FORGET_LOCAL_DAYS[1], 7);
    }
}
