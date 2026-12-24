//! Faces: host caching, scan pacing, model commands and the inline name-edit bridge.
//!
//! Rendering and pure policy live in `lightcraft-workspace-api` / `lightcraft-workspace-ui`;
//! JSON decoding and command payloads live in `lightcraft-workspace-runtime`.

use serde_json::{Value, json};

#[cfg(test)]
use lightcraft_workspace_api::dialogs::faces::RowAction;
use lightcraft_workspace_api::dialogs::faces::{InstallOutcome, REFRESH_SECS, ScanProgress, SettingsAction, pace_for};
use lightcraft_workspace_runtime::dialogs::faces as runtime;
use lightcraft_workspace_ui::dialogs::faces as view;

use super::text::HostText;
use crate::LightcraftApp;
use crate::theme::Tokens;
pub use lightcraft_workspace_api::dialogs::faces::{Editor, Hint, Hints, Setup};

fn measuring(ui: &egui::Ui) -> bool {
    ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx())
}

fn list_id() -> egui::Id {
    egui::Id::unique("faces-model-list")
}

fn cached_models(ctx: &egui::Context) -> Option<Value> {
    ctx.data(|d| d.get_temp::<(u64, f64, Value)>(list_id())).map(|(_, _, value)| value)
}

/// The engine's model list, re-read at most every [`REFRESH_SECS`], or at once after an action changed it.
fn models(app: &mut LightcraftApp, ctx: &egui::Context) -> Value {
    let now = app.tick_now();
    let epoch = app.caches.faces_epoch;
    if let Some((e, at, value)) = ctx.data(|d| d.get_temp::<(u64, f64, Value)>(list_id()))
        && e == epoch
        && now - at < REFRESH_SECS
    {
        return value;
    }
    let value = app.run("faces.models.list", runtime::list_models_params()).unwrap_or(Value::Null);
    ctx.data_mut(|d| d.insert_temp(list_id(), (epoch, now, value.clone())));
    value
}

fn setup_snapshot(app: &mut LightcraftApp, ctx: &egui::Context, measuring_now: bool) -> Setup {
    if app.caches.faces_active {
        return Setup::Running;
    }
    let list = if measuring_now { cached_models(ctx).unwrap_or(Value::Null) } else { models(app, ctx) };
    runtime::parse_models_list(&list, &Value::Null).setup(false)
}

/// Where the user stands with face recognition. Cheap: the model list is read at most every 1.5 s, and not at all while
/// recognition runs.
pub fn setup(app: &mut LightcraftApp, ctx: &egui::Context) -> Setup {
    setup_snapshot(app, ctx, craft::ui::runtime::measure::active(ctx))
}

/// The prompt's button: switch recognition on, or open Settings ▸ Faces, where the model is one click away.
pub fn take_step(app: &mut LightcraftApp, ctx: &egui::Context, step: Setup) {
    match step {
        Setup::TurnOn => {
            if app.run("faces.enable", runtime::enable_params(true)).is_ok() {
                app.caches.faces_epoch += 1;
                app.ui.status = "Face recognition is on".into();
                app.toast(ctx, crate::i18n::tr("Face recognition is on"));
            }
        }
        Setup::GetModel => {
            let _ = app.run("app.settings", json!({"tab": "faces"}));
        }
        Setup::Running | Setup::Unavailable => {}
    }
}

/// A slim line under a view's heading offering to set recognition up, shown only while it is not set up.
pub fn setup_banner(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let measuring_now = measuring(ui);
    let step = setup_snapshot(app, ui.ctx(), measuring_now);
    if view::setup_banner(ui, step, &HostText) && !measuring_now {
        take_step(app, ui.ctx(), step);
    }
}

/// How hard the background scan may work (the engine's `faces.pump` pace), from what the user is doing: nothing new
/// while they drag, type or scroll; one photo at a time while they are around or the window is minimized; half the
/// machine once they have been idle for a few seconds, or while another app has the keyboard but this window is still
/// on screen; most of it while they are looking at the scan's progress.
fn scan_pace(app: &LightcraftApp, ctx: &egui::Context, now: f64) -> (&'static str, bool) {
    let (focused, minimized) = ctx.input(|i| (i.raw.focused, i.viewport().minimized.unwrap_or(false)));
    let watching =
        matches!(&app.ui.dialog, Some(crate::state::Dialog::Settings { tab }) if tab == "faces") || app.ui.view == crate::state::ViewMode::People;
    (pace_for(focused, minimized, now - app.caches.last_input, now - app.caches.last_move, watching), focused && !minimized)
}

/// The pace for other background work that reads the library's files (the focus-point reader): the face scan's, without
/// the "watching" speed-up.
pub(crate) fn background_pace(app: &LightcraftApp, ctx: &egui::Context, now: f64) -> &'static str {
    let (focused, minimized) = ctx.input(|i| (i.raw.focused, i.viewport().minimized.unwrap_or(false)));
    pace_for(focused, minimized, now - app.caches.last_input, now - app.caches.last_move, false)
}

fn open_page(app: &mut LightcraftApp, url: &str) {
    if let Some(f) = app.services.open_url.as_mut() {
        let _ = f(url);
    }
}

fn dispatch_settings(app: &mut LightcraftApp, ctx: &egui::Context, list: &Value, actions: Vec<SettingsAction>) {
    for action in actions {
        match action {
            SettingsAction::Enable(enabled) => match app.run("faces.enable", runtime::enable_params(enabled)) {
                Ok(_) => app.caches.faces_epoch += 1,
                Err(e) => app.toast(ctx, e),
            },
            SettingsAction::SetCpuOnly(cpu_only) => match app.run("faces.gpu", runtime::gpu_params(cpu_only)) {
                Ok(_) => app.caches.faces_epoch += 1,
                Err(e) => app.toast(ctx, e),
            },
            SettingsAction::Remove(id) => {
                let _ = app.run("faces.models.remove", runtime::remove_params(&id));
                app.caches.faces_epoch += 1;
            }
            SettingsAction::Use(id) => {
                let _ = app.run("faces.models.select", runtime::select_params(&id));
                app.caches.faces_epoch += 1;
            }
            SettingsAction::CancelDownload(id) => {
                let _ = app.run("faces.models.downloadCancel", runtime::cancel_params(&id));
                app.caches.faces_dl_watch.retain(|watched| watched != &id);
            }
            SettingsAction::OpenPage(url) => open_page(app, &url),
            SettingsAction::Download(id) => {
                if let Some(model) = list["models"].as_array().and_then(|models| models.iter().find(|model| model["id"] == id.as_str())) {
                    open_download_dialog(app, model);
                }
            }
            SettingsAction::AddModel => {
                let _ = app.run("dialog.faceModel", json!({}));
            }
        }
    }
}

/// The Settings ▸ Faces tab.
pub fn settings_tab(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let measuring_now = measuring(ui);
    let list = if measuring_now { cached_models(ui.ctx()).unwrap_or(Value::Null) } else { models(app, ui.ctx()) };
    let snapshot =
        if measuring_now { runtime::parse_models_list(&list, &Value::Null) } else { runtime::snapshot(app.runtime_mut().session_mut(), &list) };
    let scan = ScanProgress {
        active: app.caches.faces_active,
        pending: app.caches.faces_pending,
        peak: app.caches.faces_peak,
        indexed: app.caches.faces_indexed,
    };
    let can_pick_model_file = app.services.pick_model_file.is_some();
    let actions = view::settings_tab(ui, t, &snapshot, scan, can_pick_model_file, &HostText);
    if !measuring_now && !actions.is_empty() {
        dispatch_settings(app, ui.ctx(), &list, actions);
    }
}

#[cfg(test)]
fn model_row(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, m: &Value, dl: Option<&Value>, can_run: bool) {
    let model = runtime::parse_model(m);
    let download = dl.map(runtime::parse_download);
    let action = view::model_row(ui, t, &model, download.as_ref(), can_run, &HostText);
    if measuring(ui) {
        return;
    }
    match action {
        Some(RowAction::Remove(id)) => {
            let _ = app.run("faces.models.remove", runtime::remove_params(&id));
            app.caches.faces_epoch += 1;
        }
        Some(RowAction::Use(id)) => {
            let _ = app.run("faces.models.select", runtime::select_params(&id));
            app.caches.faces_epoch += 1;
        }
        Some(RowAction::CancelDownload(id)) => {
            let _ = app.run("faces.models.downloadCancel", runtime::cancel_params(&id));
            app.caches.faces_dl_watch.retain(|watched| watched != &id);
        }
        Some(RowAction::OpenPage(url)) => open_page(app, &url),
        Some(RowAction::Download(_)) => open_download_dialog(app, m),
        None => {}
    }
}

/// The body of the "Add Face Model" dialog: what the file is, its terms, and the accept box.
/// `info` is the engine's `faces.models.inspect` answer.
pub fn model_dialog(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, info: &Value, accepted: &mut bool) {
    let measuring_now = measuring(ui);
    let terms = runtime::parse_terms(info);
    let mut ticked = *accepted;
    let action = view::model_dialog(ui, t, &terms, &mut ticked, &HostText);
    if !measuring_now {
        *accepted = ticked;
        if let Some(url) = action.open_page {
            open_page(app, &url);
        }
    }
}

/// Pressing Download: the model's terms first, in the same dialog as a model file. Accepting them starts the download;
/// nothing is fetched before.
pub fn open_download_dialog(app: &mut LightcraftApp, m: &Value) {
    let info = runtime::download_info(m);
    app.ui.dialog = Some(crate::state::Dialog::FaceModel { path: String::new(), info, accepted: false });
}

/// Photo ▸ Metadata ▸ Detect Faces without the detector: offer to download it (its terms first), the same as in Settings.
pub fn offer_detector(app: &mut LightcraftApp) {
    let list = runtime::read_models(app.runtime_mut().session_mut());
    if let Some(m) = list["models"].as_array().and_then(|models| models.iter().find(|m| m["role"] == "detector" && m["installed"] != true)) {
        open_download_dialog(app, m);
    }
}

/// Inspect `path` and open the dialog for it (also what dropping a `.onnx` file on the window does).
pub fn open_dialog(app: &mut LightcraftApp, path: &str) -> Result<Value, String> {
    let info = app.run("faces.models.inspect", json!({"path": path}))?;
    app.ui.dialog = Some(crate::state::Dialog::FaceModel { path: path.to_string(), info, accepted: false });
    Ok(Value::Null)
}

/// The dialog's OK (the engine refuses without the acceptance): for a download, start it and watch it; for a file,
/// install it. Either way the model ends up installed, in use, with recognition on.
pub fn install(app: &mut LightcraftApp, path: &str, info: &Value, accepted: bool) -> Result<Value, String> {
    let terms = runtime::parse_terms(info);
    let (command, params) = runtime::install_command(path, &terms, accepted)?;
    app.caches.faces_epoch += 1;
    let back_to_settings = |app: &mut LightcraftApp| app.ui.dialog = Some(crate::state::Dialog::Settings { tab: "faces".into() });
    if terms.is_download() {
        let result = app.run(command, params);
        if result.is_ok() {
            if let Some(id) = &terms.download {
                app.caches.faces_dl_watch.push(id.clone());
            }
            // the progress is in Settings: stay there
            back_to_settings(app);
        }
        return result;
    }
    let result = app.run(command, params);
    if let Ok(value) = &result {
        let (name, detector) = runtime::parse_install_outcome(value);
        app.ui.status = InstallOutcome { name: &name, detector }.status_sentence();
        back_to_settings(app);
    }
    result
}

// ---------------------------------------------------------------------------------------------------
// Naming faces in the loupe

/// Suggestions for `photo`'s unnamed faces from what is already indexed (nothing is embedded for this: the background
/// indexer does that). `None` while recognition is off. Asked again only when the catalog or the index changed.
pub fn hints_for(app: &mut LightcraftApp, photo: u64) -> Option<std::sync::Arc<Hints>> {
    if !app.caches.faces_active {
        return None;
    }
    let (rev, indexed) = (app.runtime().session().catalog.revision, app.caches.faces_indexed);
    if let Some((p, r, i, h)) = &app.caches.face_hints
        && (*p, *r, *i) == (photo, rev, indexed)
    {
        return Some(h.clone());
    }
    let answer = app.runtime_mut().session_mut().execute("faces.suggest", &runtime::suggest_params(photo)).ok()?;
    let hints = std::sync::Arc::new(runtime::parse_suggestions(&answer));
    app.caches.face_hints = Some((photo, rev, indexed, hints.clone()));
    Some(hints)
}

/// The inline name box under a face: type a name (completed from the people already named), pick one of the
/// suggestions, Enter to confirm, Escape to cancel. While recognition is not set up it offers the next step (`setup`).
pub fn name_editor(
    ctx: &egui::Context,
    at: egui::Pos2,
    edit: &mut crate::state::NameEdit,
    candidates: &[(String, f32)],
    people: &[String],
    setup: Setup,
) -> Editor {
    view::name_editor(ctx, at, view::NameEditor { text: &mut edit.text, fresh: &mut edit.fresh, candidates, people, setup }, &HostText)
}

/// Called every frame: keeps the background face indexer going while recognition is on, and notes whether it is
/// running, how many faces it has done and how many photos are left (the loupe's suggestions depend on it).
pub fn pump(app: &mut LightcraftApp, ctx: &egui::Context) {
    let now = app.tick_now();
    pump_ui_input(app, ctx, now);
    pump_background(app, ctx, now);
}

/// Fresh pointer/key activity (UI phase only).
pub fn pump_ui_input(app: &mut LightcraftApp, ctx: &egui::Context, now: f64) {
    let (working, moving) = ctx.input(|i| {
        let key_or_scroll = i.events.iter().any(|e| matches!(e, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::MouseWheel { .. }));
        (i.pointer.any_down() || key_or_scroll, i.pointer.is_moving())
    });
    if working {
        app.caches.last_input = now;
    }
    if moving || working {
        app.caches.last_move = now;
    }
}

/// Worker results and pacing on monotonic deadlines; safe while hidden.
pub fn pump_background(app: &mut LightcraftApp, ctx: &egui::Context, now: f64) {
    if craft::ui::runtime::measure::active(ctx) {
        return;
    }
    watch_downloads(app, ctx);
    if now < app.caches.faces_next_pump {
        return;
    }
    let (pace, in_front) = scan_pace(app, ctx, now);
    app.caches.faces_pace = pace;
    app.caches.faces_in_front = in_front;
    let Ok(value) = app.runtime_mut().session_mut().execute("faces.pump", &runtime::pump_params(pace)) else { return };
    let snapshot = runtime::parse_pump(&value);
    app.caches.faces_active = snapshot.active;
    app.caches.faces_indexed = snapshot.indexed_faces;
    app.caches.faces_pending = snapshot.pending_photos;
    let save_error = snapshot.save_error.clone();
    if save_error != app.caches.faces_save_error {
        if let Some(message) = &save_error {
            app.toast(ctx, crate::i18n::tr_format!("Could not save face embeddings: {}", message));
        }
        app.caches.faces_save_error = save_error;
    }
    app.caches.faces_peak = snapshot.peak;
    let schedule = snapshot.schedule(app.caches.faces_active);
    app.caches.faces_next_pump = now + schedule.next_pump_secs;
    if let Some(seconds) = schedule.wait_secs {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(seconds));
    }
}

/// Sort the watched downloads: those that have been installed (to announce), and those still to watch (running, or
/// arrived and being installed). A failed or cancelled one is dropped: the model's row in Settings says what happened.
fn due(rows: &[Value], watched: Vec<String>) -> (Vec<String>, Vec<String>) {
    runtime::due(rows, watched)
}

/// Follows the downloads the user started: keeps redrawing while one runs (the progress bar), and says so when a
/// model has been installed, is in use and recognition is on (the engine does all of that by itself).
fn watch_downloads(app: &mut LightcraftApp, ctx: &egui::Context) {
    if craft::ui::runtime::measure::active(ctx) || app.caches.faces_dl_watch.is_empty() {
        return;
    }
    let Ok(value) = app.runtime_mut().session_mut().execute("faces.models.downloads", &runtime::list_downloads_params()) else {
        app.caches.faces_dl_watch.clear();
        return;
    };
    let rows: Vec<Value> = value["downloads"].as_array().cloned().unwrap_or_default();
    let (installed, keep) = due(&rows, std::mem::take(&mut app.caches.faces_dl_watch));
    app.caches.faces_dl_watch = keep;
    for id in installed {
        let list = runtime::read_models(app.runtime_mut().session_mut());
        let model = list["models"].as_array().and_then(|models| models.iter().find(|model| model["id"] == id.as_str()));
        let name = model.and_then(|m| m["name"].as_str().map(str::to_owned)).unwrap_or_else(|| id.clone());
        let _ = app.runtime_mut().session_mut().execute("faces.models.downloadCancel", &runtime::cancel_params(&id));
        app.caches.faces_epoch += 1;
        let detector = model.is_some_and(|m| runtime::parse_model(m).role.is_detector());
        let text = if detector { format!("{name} is installed") } else { format!("{name} is installed and in use: face recognition is on") };
        let toast = if detector {
            crate::i18n::tr_format!("{name} is installed", name = name)
        } else {
            crate::i18n::tr_format!("{name} is installed and in use: face recognition is on", name = name)
        };
        app.ui.status = text;
        app.toast(ctx, toast);
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(120));
}

#[cfg(test)]
#[path = "faces_port110_tests.rs"]
mod faces_port110_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scan_works_hard_only_when_nobody_is_in_the_way() {
        // (focused, minimized, seconds since a drag/key/scroll, seconds since the pointer moved, watching the progress)
        assert_eq!(pace_for(true, false, 0.1, 0.1, true), "pause", "dragging a slider: nothing new, even if watching");
        assert_eq!(pace_for(true, false, 2.0, 0.2, false), "light", "the pointer is moving: one photo at a time");
        assert_eq!(pace_for(true, false, 5.0, 2.9, true), "light");
        assert_eq!(pace_for(true, false, 5.0, 4.0, false), "normal", "idle for a few seconds: half the machine");
        assert_eq!(pace_for(true, false, 60.0, 60.0, true), "full", "idle and looking at the progress: most of it");
        // minimized: gentle, whatever the user did last
        assert_eq!([pace_for(true, true, 0.0, 0.0, true), pace_for(false, true, 99.0, 99.0, true)], ["light", "light"]);
        // on screen behind another app: the user is elsewhere, so the scan gets on with it, however recent the last input
        assert_eq!([pace_for(false, false, 0.0, 0.0, true), pace_for(false, false, 99.0, 99.0, false)], ["normal", "normal"]);
    }

    fn row(id: &str, state: &str) -> Value {
        json!({"id": id, "state": state})
    }

    #[test]
    fn an_installed_download_is_announced_once_and_the_rest_are_followed() {
        let rows = vec![row("a", "running"), row("b", "done"), row("c", "installed"), row("d", "failed"), row("e", "cancelled")];
        let watched = ["a", "b", "c", "d", "e", "gone"].map(String::from).to_vec();
        let (installed, keep) = due(&rows, watched);
        assert_eq!(installed, ["c"]);
        // running and just-arrived ones are watched; failed, cancelled and vanished ones are dropped
        assert_eq!(keep, ["a", "b"]);
        assert_eq!(due(&[], vec!["x".into()]), (vec![], vec![]));
    }
}
