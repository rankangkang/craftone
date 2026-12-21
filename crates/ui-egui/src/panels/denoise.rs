//! Thin assembly of the independent AI Denoise views, typed requests and the background pump.
use std::{
    ops::{Deref, DerefMut},
    sync::Arc,
};

#[cfg(test)]
use egui::Response;
use lightcraft_catalog::PhotoId;
use lightcraft_develop::controls;
use lightcraft_workspace_api::{
    PhotoRef,
    denoise::{Detail, DetailAction, DetailStatus, Model, Pace, Settings as DenoiseSettings, SettingsAction, SettingsRequest},
    edit::{Adjustment, Object, Scalar},
};
use lightcraft_workspace_runtime::{denoise as runtime, edit as edit_runtime};
use lightcraft_workspace_ui::{
    basic::{self, Scope},
    denoise as view,
    labels::Labels,
};
use serde_json::{Value, json};

use crate::LightcraftApp;
use crate::i18n::tr;

#[cfg(test)]
const CACHE_LIMITS: [u32; 6] = lightcraft_workspace_api::denoise::CACHE_LIMITS;
const DETAIL_CONTROLS: [&str; 11] = [
    "detail.sharpenAmount",
    "detail.sharpenRadius",
    "detail.sharpenDetail",
    "detail.sharpenMasking",
    "enhance.denoise",
    "detail.nrLuminance",
    "detail.nrDetail",
    "detail.nrContrast",
    "detail.nrColor",
    "detail.nrColorDetail",
    "detail.nrColorSmoothness",
];

/// Compatibility wrapper around the runtime cache; the host keeps only one presentation error.
#[derive(Default)]
pub struct Ui {
    cache: runtime::Cache,
    /// Why the last file picked with Install from file… was refused, shown under the button.
    rejected: Option<String>,
}

impl Deref for Ui {
    type Target = runtime::Cache;
    fn deref(&self) -> &Self::Target {
        &self.cache
    }
}

impl DerefMut for Ui {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.cache
    }
}

/// `pump_background` plus the UI-input half, for hosts/tests that have no phase split.
pub fn pump(app: &mut LightcraftApp, ctx: &egui::Context) {
    let now = app.tick_now();
    pump_ui_input(app, ctx, now);
    pump_background(app, ctx, now);
}

/// The input-reading half: fresh pointer/key activity and its timestamp. UI phase only.
pub fn pump_ui_input(app: &mut LightcraftApp, ctx: &egui::Context, now: f64) {
    let (working, moving) = ctx.input(|i| {
        let keys = i.events.iter().any(|e| matches!(e, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::MouseWheel { .. }));
        (i.pointer.any_down() || keys, i.pointer.is_moving())
    });
    if working {
        app.caches.last_input = now;
    }
    if moving || working {
        app.caches.last_move = now;
    }
}

/// Worker results and pacing on monotonic deadlines; safe in `logic`, including while hidden.
pub fn pump_background(app: &mut LightcraftApp, ctx: &egui::Context, now: f64) {
    let watching = matches!(&app.ui.dialog, Some(crate::state::Dialog::Settings { tab }) if tab == "denoise");
    let pace = window_pace(app, ctx, now, watching);
    let (runtime, caches) = app.split_runtime_caches();
    let outcome = caches.denoise.cache.pump(runtime.session_mut(), now, pace);
    if outcome.changed {
        ctx.request_repaint();
    }
    for notice in outcome.notices {
        match notice {
            runtime::PumpNotice::ModelInstalled => {
                let text = tr("The denoise model is installed. Choose a method for an individual photo under Detail.");
                app.ui.status = text.into();
                app.toast(ctx, text);
            }
        }
    }
    if outcome.repaint_120 {
        ctx.request_repaint_after(std::time::Duration::from_millis(120));
    }
    if outcome.repaint_100 {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
}

/// How long until the next pump is due, kept within the pump's own paces.
pub(crate) fn next_pump_in(app: &LightcraftApp, now: f64) -> std::time::Duration {
    app.caches.denoise.next_pump_in(now)
}

fn words(ctx: &egui::Context) -> Arc<Labels> {
    type Cached = (crate::i18n::Locale, Arc<Labels>);
    let language = crate::i18n::language();
    let id = egui::Id::unique("workspace-denoise-text");
    if let Some((_, text)) = ctx.data(|d| d.get_temp::<Cached>(id)).filter(|(old, _)| *old == language) {
        return text;
    }
    let mut keys: Vec<&'static str> = view::KEYS.iter().copied().chain(basic::KEYS.iter().copied()).collect();
    keys.extend(DETAIL_CONTROLS.iter().filter_map(|id| controls::find(id).map(|spec| spec.label)));
    let text = Arc::new(Labels::new(keys.into_iter().map(|key| {
        let value = match key {
            "{name} value" => crate::i18n::tr_format!("{name} value", name = "{name}"),
            "{name} — double-click to reset it" => {
                crate::i18n::tr_format!("{name} — double-click to reset it", name = "{name}")
            }
            "Reset {name}" => crate::i18n::tr_format!("Reset {name}", name = "{name}"),
            "Enter a number from {min} to {max}. Esc cancels." => {
                crate::i18n::tr_format!("Enter a number from {min} to {max}. Esc cancels.", min = "{min}", max = "{max}")
            }
            "{name} ({version})" => crate::i18n::tr_format!("{name} ({version})", name = "{name}", version = "{version}"),
            "{name} (unavailable)" => crate::i18n::tr_format!("{name} (unavailable)", name = "{name}"),
            "Making the denoised picture… {}%" => crate::i18n::tr_format!("Making the denoised picture… {}%", "{0}"),
            "In line for AI Denoise ({ahead} ahead)…" => {
                crate::i18n::tr_format!("In line for AI Denoise ({ahead} ahead)…", ahead = "{ahead}")
            }
            "Denoising {name}: {done} of {total} tiles{}" => {
                crate::i18n::tr_format!("Denoising {name}: {done} of {total} tiles{}", "{0}", name = "{name}", done = "{done}", total = "{total}")
            }
            " · {queued} waiting" => crate::i18n::tr_format!(" · {queued} waiting", queued = "{queued}"),
            "{n} {noun}" => crate::i18n::tr_format!("{n} {noun}", n = "{n}", noun = "{noun}"),
            "{size} GB" => crate::i18n::tr_format!("{size} GB", size = "{size}"),
            "{} MB" => crate::i18n::tr_format!("{} MB", "{0}"),
            "{:.1} MB" => crate::i18n::tr_format!("{:.1} MB", 0.0).replace("0.0", "{:.1}"),
            "{} KB" => crate::i18n::tr_format!("{} KB", "{0}"),
            "Running on {}." => crate::i18n::tr_format!("Running on {}.", "{0}"),
            "Running on the processor: {}." => crate::i18n::tr_format!("Running on the processor: {}.", "{0}"),
            "{} · {}. Kept in the library's “denoise” folder; the oldest ones that no photo uses go first when the limit is reached." => {
                crate::i18n::tr_format!(
                    "{} · {}. Kept in the library's “denoise” folder; the oldest ones that no photo uses go first when the limit is reached.",
                    "{0}",
                    "{1}"
                )
            }
            "{} of {} from {host}" => crate::i18n::tr_format!("{} of {} from {host}", "{0}", "{1}", host = "{host}"),
            "Shows the model's terms, then downloads {} from {host}, installs it and sets it as the default. Nothing else is sent." => {
                crate::i18n::tr_format!(
                    "Shows the model's terms, then downloads {} from {host}, installs it and sets it as the default. Nothing else is sent.",
                    "{0}",
                    host = "{host}"
                )
            }
            "{name} · {terms}" => crate::i18n::tr_format!("{name} · {terms}", name = "{name}", terms = "{terms}"),
            "{file} · {size}" => crate::i18n::tr_format!("{file} · {size}", file = "{file}", size = "{size}"),
            "Downloads from {host}. Once it has arrived and checked out, Craftone installs it, {after}." => crate::i18n::tr_format!(
                "Downloads from {host}. Once it has arrived and checked out, Craftone installs it, {after}.",
                host = "{host}",
                after = "{after}"
            ),
            "Trained on: {provenance}" => crate::i18n::tr_format!("Trained on: {provenance}", provenance = "{provenance}"),
            "•  {assumption}" => crate::i18n::tr_format!("•  {assumption}", assumption = "{assumption}"),
            _ => tr(key).to_owned(),
        };
        (key, value)
    })));
    ctx.data_mut(|d| d.insert_temp(id, (language, text.clone())));
    text
}

fn window_pace(app: &LightcraftApp, ctx: &egui::Context, now: f64, watching: bool) -> Pace {
    let (focused, minimized) = ctx.input(|i| (i.raw.focused, i.viewport().minimized.unwrap_or(false)));
    pace_for(focused, minimized, now - app.caches.last_input, now - app.caches.last_move, watching)
}

fn pace_for(focused: bool, minimized: bool, worked: f64, moved: f64, watching: bool) -> Pace {
    if minimized {
        Pace::Light
    } else if !focused {
        Pace::Normal
    } else if worked < 0.4 {
        Pace::Pause
    } else if moved < 3.0 {
        Pace::Light
    } else if watching {
        Pace::Full
    } else {
        Pace::Normal
    }
}

fn run_detail_action(app: &mut LightcraftApp, ui: &egui::Ui, action: DetailAction, report_error: bool) {
    let command = app.caches.denoise.cache.detail_command(app.runtime().session(), &action);
    let result = command.and_then(|(id, params)| app.run(id, params));
    match result {
        Ok(_) => {
            app.caches.denoise.invalidate_photo();
            ui.ctx().request_repaint();
        }
        Err(e) if report_error && e != "The editing target has changed" => {
            app.toast_error(ui.ctx(), view::sentence(&e));
            ui.ctx().request_repaint();
        }
        Err(_) => {}
    }
}

fn scalar_row(app: &mut LightcraftApp, ui: &mut egui::Ui, photo: PhotoRef, s: &Scalar, index: usize, scope: Scope, text: &Labels) {
    let ctx = ui.ctx().clone();
    let placed = basic::scalar(ui, s, index, scope, text, crate::widgets::text_field::options(&ctx));
    let Some(spec) = controls::find(s.parameter.id) else { return };
    if placed.entry.focused {
        crate::widgets::note_slider_focus(ui.ctx(), placed.row.id);
    }
    let mut input = placed.entry.input;
    crate::widgets::take_workspace_nudge(ui, spec.id, placed.row.track.enabled(), &mut input);
    let mut out = crate::widgets::SliderOut { drag_started: input.begin, drag_stopped: input.end, cancelled: input.cancel, value: None };
    if let Some(motion) = input.motion {
        let v = edit_runtime::resolve(spec, s.parameter.value, motion);
        if (v - s.parameter.value).abs() > 1e-12 || matches!(motion, lightcraft_workspace_api::edit::Motion::Reset) {
            out.value = Some(v);
        } else if input.begin && input.end {
            out = crate::widgets::SliderOut::default();
        }
    }
    let value = out.value.unwrap_or(s.parameter.value);
    let display = out.value.map(|v| edit_runtime::shown_value(spec, v));
    basic::paint(ui, &placed, s, edit_runtime::parameter(spec, value, s.parameter.enabled), display.as_deref().unwrap_or(&s.shown), text);
    if !lightcraft_workspace_ui::form::measuring(ui)
        && edit_runtime::target(app.runtime().session(), Object::Global).is_some_and(|target| target.photo == photo)
    {
        crate::workspace::editing::apply(app, spec, out, Adjustment::Global(spec.id));
    }
}

/// Complete Detail group: sharpening, AI Denoise switch/method/amount/status, manual noise and hot pixels.
pub fn detail_section(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let now = app.tick_now();
    let detail = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.denoise.cache.detail(runtime.session_mut(), id, now)
    };
    let Some(detail) = detail else { return };
    let text = words(ui.ctx());
    let scope = crate::workspace::parameter_scope(ui, egui::Id::unique(detail.photo));
    for (index, s) in detail.sharpening.iter().enumerate() {
        scalar_row(app, ui, detail.photo, s, index, scope, &text);
    }
    basic::subtitle(ui, text.text("AI Denoise"));
    detail_toggle(app, ui, &detail);
    let method_available = detail.applicable && detail_model(app, ui, &detail);
    scalar_row(app, ui, detail.photo, &detail.denoise_amount, 0, scope, &text);
    if method_available {
        let status = runtime::Cache::detail_status(app.runtime().session(), detail.photo);
        detail_status(app, ui, &detail, &status);
    }
    basic::subtitle(ui, text.text("Noise Reduction"));
    for (index, s) in detail.noise.iter().enumerate() {
        scalar_row(app, ui, detail.photo, s, index, scope, &text);
    }
    if let Some(on) = view::hot_pixels(ui, &detail, &text)
        && edit_runtime::target(app.runtime().session(), Object::Global).is_some_and(|target| target.photo == detail.photo)
    {
        let _ = app.run("develop.merge", json!({"settings": {"detail": {"nr_outliers": on}}, "label": "Remove Hot Pixels"}));
    }
    ui.add_space(8.0);
}

pub fn detail_toggle(app: &mut LightcraftApp, ui: &mut egui::Ui, detail: &Detail) {
    let text = words(ui.ctx());
    if let Some(action) = view::detail_toggle(ui, detail, &text) {
        run_detail_action(app, ui, action, false);
    }
}

pub fn detail_model(app: &mut LightcraftApp, ui: &mut egui::Ui, detail: &Detail) -> bool {
    let text = words(ui.ctx());
    let out = view::detail_method(ui, detail, &text);
    if let Some(action) = out.action {
        run_detail_action(app, ui, action, true);
    }
    out.available
}

pub fn detail_status(app: &mut LightcraftApp, ui: &mut egui::Ui, detail: &Detail, status: &DetailStatus) {
    let text = words(ui.ctx());
    let out = view::detail_status(ui, detail, status, &text);
    if out.expedite_pump {
        let now = app.tick_now();
        app.caches.denoise.expedite_pump(now);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
    }
    if let Some(action) = out.action {
        run_detail_action(app, ui, action, false);
    }
}

fn model_json(model: &Model) -> Value {
    json!({
        "id": &model.id,
        "name": &model.name,
        "version": &model.version,
        "provenance": &model.provenance,
        "source": &model.source,
        "sizeBytes": model.size_bytes,
        "downloadHost": &model.download_host,
        "installed": model.installed,
        "selected": model.selected,
        "licence": {
            "name": &model.licence.name,
            "commercial": &model.licence.commercial,
            "url": &model.licence.url,
            "notice": &model.licence.notice,
        },
    })
}

fn download_info(model: &Model) -> Value {
    json!({
        "kind": "known",
        "domain": "denoise",
        "fileName": &model.id,
        "sizeBytes": model.size_bytes,
        "model": model_json(model),
        "alreadyInstalled": false,
        "download": &model.id,
        "host": &model.download_host,
        "assumptions": [],
        "reason": null,
    })
}

fn open_page(app: &mut LightcraftApp, url: &str) {
    if let Some(open) = app.services.open_url.as_mut() {
        let _ = open(url);
    }
}

fn invalidates_model_list(action: &SettingsAction) -> bool {
    matches!(
        action,
        SettingsAction::SetRunOn(_)
            | SettingsAction::RetryGpu(_)
            | SettingsAction::SetAuto(_)
            | SettingsAction::SetCacheGb(_)
            | SettingsAction::SelectDefault(_)
            | SettingsAction::RemoveModel(_)
    )
}

fn handle_settings(app: &mut LightcraftApp, ctx: &egui::Context, settings: &DenoiseSettings, request: SettingsRequest) {
    let owns = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.denoise.owns(runtime.session(), request.scope)
    };
    if !owns {
        return;
    }
    match &request.action {
        SettingsAction::PickModelFile => {
            let chosen = app.services.pick_denoise_model.as_mut().and_then(|pick| pick().into_iter().next());
            if let Some(path) = chosen {
                match runtime::Cache::inspect(app.runtime_mut().session_mut(), &path) {
                    Ok((info, _)) => {
                        app.caches.denoise.rejected = None;
                        app.ui.dialog = Some(crate::state::Dialog::DenoiseModel { info, accepted: false });
                    }
                    Err(why) => app.caches.denoise.rejected = Some(why),
                }
                ctx.request_repaint();
            }
            return;
        }
        SettingsAction::OpenPage(url) => {
            open_page(app, url);
            return;
        }
        SettingsAction::Download(id) => {
            if let Some(model) = settings.models.iter().find(|model| model.id == *id) {
                app.ui.dialog = Some(crate::state::Dialog::DenoiseModel { info: download_info(model), accepted: false });
                ctx.request_repaint();
            }
            return;
        }
        SettingsAction::CancelDownload(id) => app.caches.denoise.unwatch(id),
        _ => {}
    }
    let command = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.denoise.cache.settings_command(runtime.session(), &request)
    };
    let Ok((name, params)) = command else { return };
    let _ = app.run(name, params);
    if invalidates_model_list(&request.action) {
        app.caches.denoise.invalidate();
        ctx.request_repaint();
    }
}

/// The Settings ▸ AI Denoise tab.
pub fn settings_tab(app: &mut LightcraftApp, ui: &mut egui::Ui, _t: &crate::theme::Tokens) {
    let now = app.tick_now();
    let settings = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.denoise.cache.settings(runtime.session_mut(), now)
    };
    let text = words(ui.ctx());
    let rejected = app.caches.denoise.rejected.clone();
    let options = view::SettingsOptions {
        can_pick_file: settings.runtime && app.services.pick_denoise_model.is_some(),
        rejected: rejected.as_deref(),
        joined_choices: crate::workspace::in_workspace(ui.ctx()),
    };
    if let Some(request) = view::settings_page(ui, &settings, &text, options) {
        handle_settings(app, ui.ctx(), &settings, request);
    }
}

/// The dialog's OK for a denoise model: start the download or background install and watch it.
pub fn install(app: &mut LightcraftApp, info: &Value, accepted: bool) -> Result<Value, String> {
    if !accepted {
        return Err(tr("Tick the box to accept the model's terms first").into());
    }
    let terms = runtime::parse_terms(info);
    if terms.download.is_none() && terms.path.is_none() {
        return Err(tr("There is no model file to install").into());
    }
    let (command, watched) = runtime::Cache::install_command(&terms)?;
    app.caches.denoise.invalidate();
    let result = app.run(command.0, command.1);
    if result.is_ok() {
        app.caches.denoise.watch(&watched);
        app.ui.dialog = Some(crate::state::Dialog::Settings { tab: "denoise".into() });
    }
    result
}

/// Draw the model's terms from the dialog's stored JSON through the independent view.
pub fn model_dialog(app: &mut LightcraftApp, ui: &mut egui::Ui, _t: &crate::theme::Tokens, info: &Value, accepted: &mut bool) {
    let terms = runtime::parse_terms(info);
    let text = words(ui.ctx());
    let out = view::model_terms(ui, &terms, *accepted, &text);
    if let Some(on) = out.accepted {
        *accepted = on;
    }
    if let Some(url) = out.open_page {
        open_page(app, &url);
    }
}

/// The bar under the Denoise slider, kept for existing progress tests.
#[cfg(test)]
pub(crate) fn detail_bar(ui: &mut egui::Ui, done: u64, total: u64) -> Response {
    let text = words(ui.ctx());
    view::detail_bar(ui, done, total, &text)
}

/// The bar in Settings, AI Denoise, kept for existing progress tests.
#[cfg(test)]
pub(crate) fn settings_bar(ui: &mut egui::Ui, done: u64, total: u64, text: String) -> Response {
    view::settings_bar(ui, done, total, &text)
}

/// Queue/Stop action row with synchronous command dispatch for the existing command-recording tests.
#[cfg(test)]
fn photos_queue_actions(ui: &mut egui::Ui, running: Option<(u64, u64)>, queued: u64, mut run: impl FnMut(&str, Value)) {
    let text = words(ui.ctx());
    match view::queue_actions(ui, running.is_some(), queued, &text) {
        Some(SettingsAction::QueueAll) => run("denoise.queue", json!({"scope": "withAmount"})),
        Some(SettingsAction::CancelAll) => run("denoise.cancel", json!({})),
        _ => {}
    }
}

/// Why a model download failed, as a sentence: the engine's reason, or a message in the UI language.
#[cfg(test)]
pub(crate) fn download_failure(d: &Value) -> String {
    sentence(d["error"].as_str().unwrap_or_else(|| tr("The download failed")))
}

#[cfg(test)]
pub(super) fn sentence(s: &str) -> String {
    view::sentence(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_failure_without_a_reason_is_said_in_the_ui_language() {
        let de = crate::i18n::Locale::De;
        crate::i18n::set_language(de);
        let said = download_failure(&json!({}));
        crate::i18n::set_language(crate::i18n::Locale::En);
        assert_eq!(said, sentence(de.tr("The download failed")));
        assert_eq!(download_failure(&json!({"error": "no space left"})), "No space left.", "the engine's own reason is shown as given");
        assert_eq!(sentence("下载失败。"), "下载失败。", "a Chinese or Japanese full stop ends the sentence");
    }

    #[test]
    fn byte_labels_keep_each_languages_format_template() {
        let ctx = egui::Context::default();
        let mut mismatches = Vec::new();
        for &locale in crate::i18n::Locale::ALL {
            crate::i18n::set_language(locale);
            let text = words(&ctx);
            for (bytes, expected) in [
                (12_340_000, crate::i18n::tr_format!("{} MB", 12)),
                (1_260_000, crate::i18n::tr_format!("{:.1} MB", 1.26)),
                (840_000, crate::i18n::tr_format!("{} KB", 840)),
            ] {
                let shown = view::mb(Some(bytes), &text);
                if shown != expected {
                    mismatches.push((locale.code(), bytes, shown, expected));
                }
            }
        }
        crate::i18n::set_language(crate::i18n::Locale::En);
        assert!(mismatches.is_empty(), "{mismatches:?}");
    }
}

#[cfg(test)]
#[path = "denoise_queue_actions_tests.rs"]
mod queue_actions_tests;

#[cfg(test)]
#[path = "denoise_qualified_work_flow_tests.rs"]
mod qualified_work_flow_tests;

#[cfg(test)]
#[path = "denoise_per_photo_qualified_flow_tests.rs"]
mod per_photo_qualified_flow_tests;

#[cfg(test)]
#[path = "denoise_work_flow_tests.rs"]
mod work_flow_tests;
