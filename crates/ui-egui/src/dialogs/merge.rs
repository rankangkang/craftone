//! Photo Merge host adapter: background merge jobs, display-profile conversion and texture
//! upload. The dialog's controls and pure state live in `lightcraft-workspace-ui` and
//! `lightcraft-workspace-api`.

use std::sync::{Arc, atomic::Ordering};

use lightcraft_workspace_api::dialogs::merge as api;
use lightcraft_workspace_runtime::dialogs::merge as runtime;
use lightcraft_workspace_runtime::merge::Merge;
use lightcraft_workspace_ui::dialogs::merge as view;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Value, json};

use lightcraft_catalog::PhotoId;

use crate::LightcraftApp;

mod inspection;
mod source_brush;

/// The dialog's options (also the parameters of the `merge.*` commands). The host retains this
/// serde-compatible shape for persisted `Dialog::Merge` state; encoding and decoding delegate to
/// `lightcraft-workspace-runtime`.
#[derive(Clone, Debug, PartialEq)]
pub struct MergeDialog {
    pub command: String,
    pub mode: api::StackMode,
    pub dark_frame: Option<usize>,
    pub gap_pixels: u8,
    pub trail_decay: u8,
    pub sequence: bool,
    pub master: api::Master,
    pub strokes: Vec<api::Stroke>,
    pub disabled: Vec<usize>,
    pub align: bool,
    pub deghost: String,
    pub show_overlay: bool,
    pub auto_settings: bool,
    pub stack: bool,
    pub projection: String,
    pub boundary_warp: f64,
    pub auto_crop: bool,
    pub fill_edges: bool,
    pub bracket: u32,
    pub max_megapixels: Option<f64>,
    pub inspect_source: Option<usize>,
}

impl Default for MergeDialog {
    fn default() -> Self {
        Self::from_api(api::MergeOptions::default())
    }
}

impl MergeDialog {
    pub fn for_command(command: &str) -> MergeDialog {
        MergeDialog { command: command.into(), ..Self::default() }
    }

    pub fn title(&self) -> &'static str {
        match self.command.as_str() {
            "merge.stack" => "Image Stack Preview",
            "merge.panorama" => "Panorama Merge Preview",
            "merge.hdrPanorama" => "HDR Panorama Merge Preview",
            _ => "HDR Merge Preview",
        }
    }

    pub fn is_hdr(&self) -> bool {
        matches!(self.command.as_str(), "merge.hdr" | "merge.hdrPanorama")
    }

    pub fn is_pano(&self) -> bool {
        matches!(self.command.as_str(), "merge.panorama" | "merge.hdrPanorama")
    }

    pub fn params(&self) -> Value {
        runtime::params(&self.to_api())
    }

    pub(crate) fn to_api(&self) -> api::MergeOptions {
        api::MergeOptions {
            command: self.command.clone(),
            mode: self.mode,
            dark_frame: self.dark_frame,
            gap_pixels: self.gap_pixels,
            trail_decay: self.trail_decay,
            sequence: self.sequence,
            master: self.master,
            strokes: self.strokes.clone(),
            disabled: self.disabled.clone(),
            align: self.align,
            deghost: self.deghost.clone(),
            show_overlay: self.show_overlay,
            auto_settings: self.auto_settings,
            stack: self.stack,
            projection: self.projection.clone(),
            boundary_warp: self.boundary_warp,
            auto_crop: self.auto_crop,
            fill_edges: self.fill_edges,
            bracket: self.bracket,
            max_megapixels: self.max_megapixels,
            inspect_source: self.inspect_source,
        }
    }

    pub(crate) fn from_api(options: api::MergeOptions) -> Self {
        MergeDialog {
            command: options.command,
            mode: options.mode,
            dark_frame: options.dark_frame,
            gap_pixels: options.gap_pixels,
            trail_decay: options.trail_decay,
            sequence: options.sequence,
            master: options.master,
            strokes: options.strokes,
            disabled: options.disabled,
            align: options.align,
            deghost: options.deghost,
            show_overlay: options.show_overlay,
            auto_settings: options.auto_settings,
            stack: options.stack,
            projection: options.projection,
            boundary_warp: options.boundary_warp,
            auto_crop: options.auto_crop,
            fill_edges: options.fill_edges,
            bracket: options.bracket,
            max_megapixels: options.max_megapixels,
            inspect_source: options.inspect_source,
        }
    }
}

impl Serialize for MergeDialog {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.params().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for MergeDialog {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        runtime::options_from_json(&value).map(Self::from_api).map_err(serde::de::Error::custom)
    }
}

/// A merge running on a worker thread.
pub struct MergeTask {
    pub preview: bool,
    pub work: Merge,
    pub options: MergeDialog,
    pub ids: Vec<PhotoId>,
}

/// Merge state of the app.
#[derive(Default)]
pub struct MergeState {
    brush: source_brush::Brush,
    inspect: inspection::Inspect,
    pub preview_task: Option<MergeTask>,
    pub final_task: Option<MergeTask>,
    /// A cancelled preview whose thread has not ended yet. No new preview starts until it has.
    pub retiring: Option<MergeTask>,
    /// The latest preview (texture, size, its options, stats) and the latest error.
    pub preview: Option<(egui::TextureHandle, [usize; 2], MergeDialog, Value)>,
    pub preview_pixels: Option<Arc<egui::ColorImage>>,
    pub error: Option<String>,
    pub failed_options: Option<(Vec<PhotoId>, MergeDialog)>,
    pub zoom: Option<(f32, f32)>,
    pub last_result: Option<Value>,
    pub ids: Vec<PhotoId>,
    pub batch: std::collections::VecDeque<Vec<PhotoId>>,
    pub pending_result: Option<crate::state::Dialog>,
}

impl MergeState {
    pub fn busy(&self) -> bool {
        self.preview_task.is_some() || self.final_task.is_some() || self.retiring.is_some()
    }

    fn retire(&mut self, task: MergeTask) {
        task.work.cancel.store(true, Ordering::Relaxed);
        if self.retiring.is_none() {
            self.retiring = Some(task);
        }
    }
}

fn spawn(app: &LightcraftApp, options: &MergeDialog, ids: &[PhotoId], preview: bool) -> Result<MergeTask, String> {
    let api_options = options.to_api();
    runtime::validate(&api_options)?;
    let params = runtime::params(&api_options);
    let work = Merge::start(app.runtime().session(), &options.command, &params, ids, preview, options.inspect_source)?;
    Ok(MergeTask { preview, work, options: options.clone(), ids: ids.to_vec() })
}

/// The options of the last merge of kind `command` started, or the defaults the first time.
pub fn last_options(app: &LightcraftApp, command: &str) -> MergeDialog {
    MergeDialog::from_api(runtime::last_options(command, app.runtime().session().last_merge.get(command)))
}

/// Set the photos the dialog merges. A preview of other photos is dropped and cancelled.
fn set_ids(app: &mut LightcraftApp, ids: Vec<PhotoId>) {
    app.merge.ids = ids;
    app.merge.preview = None;
    app.merge.preview_pixels = None;
    app.merge.zoom = None;
    if let Some(task) = app.merge.preview_task.take() {
        app.merge.retire(task);
    }
}

/// Open the merge dialog for the selection, with the options of the last merge of this kind.
pub fn open(app: &mut LightcraftApp, command: &str) -> Result<Value, String> {
    let mut ids = app.runtime().session().selected();
    if command == "merge.stack" {
        let visible = app.runtime_mut().session_mut().visible().to_vec();
        let order: std::collections::HashMap<_, _> = visible.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        ids.sort_by_key(|id| order.get(id).copied().unwrap_or(usize::MAX));
    }
    if ids.len() < 2 {
        return Err("select at least 2 photos to merge".into());
    }
    show_project(app, ids, last_options(app, command))
}

pub fn reopen(app: &mut LightcraftApp) -> Result<Value, String> {
    let project = app.runtime_mut().session_mut().execute("merge.project", &json!({})).map_err(|e| e.to_string())?;
    let ids = serde_json::from_value(project["ids"].clone()).map_err(|e| e.to_string())?;
    let mut options = MergeDialog::from_api(runtime::options_from_json(&project["params"])?);
    options.command = project["command"].as_str().ok_or("Missing project type")?.to_owned();
    show_project(app, ids, options)
}

fn show_project(app: &mut LightcraftApp, ids: Vec<PhotoId>, opts: MergeDialog) -> Result<Value, String> {
    app.merge.ids = ids;
    app.merge.error = None;
    app.merge.failed_options = None;
    app.merge.preview = None;
    app.merge.preview_pixels = None;
    app.merge.zoom = None;
    app.merge.brush = Default::default();
    app.merge.inspect = Default::default();
    if let Some(task) = app.merge.preview_task.take() {
        task.work.cancel.store(true, Ordering::Relaxed);
    }
    app.ui.dialog = Some(crate::state::Dialog::Merge { opts });
    Ok(json!({"photos": app.merge.ids.len()}))
}

/// Start the full-resolution merge (the dialog's Merge button / `ui.dialog.confirm`).
pub fn start_final(app: &mut LightcraftApp, opts: &MergeDialog) -> Result<Value, String> {
    if app.merge.final_task.is_some() {
        return Err("a merge is already running".into());
    }
    if let Some(task) = app.merge.preview_task.take() {
        app.merge.retire(task);
    }
    let ids = app.merge.ids.clone();
    let task = spawn(app, opts, &ids, false)?;
    app.merge.final_task = Some(task);
    app.runtime_mut().session_mut().last_merge.insert(opts.command.clone(), runtime::defaults_to_save(&opts.to_api()));
    if let Err(error) = app.runtime_mut().session_mut().save_prefs() {
        log::warn!("merge: {error}");
    }
    Ok(json!({"started": true, "photos": ids.len()}))
}

/// Merge the selection without the dialog, with the options last used for `command`.
pub fn start_last(app: &mut LightcraftApp, command: &str) -> Result<Value, String> {
    let ids = app.runtime().session().selected();
    if ids.len() < 2 {
        return Err("select at least 2 photos to merge".into());
    }
    set_ids(app, ids);
    let opts = last_options(app, command);
    start_final(app, &opts)
}

/// HDR for Each Bracket Set (`merge.hdrBatch`).
pub fn start_batch(app: &mut LightcraftApp, p: &Value) -> Result<Value, String> {
    if app.merge.final_task.is_some() {
        return Err("a merge is already running".into());
    }
    let session = app.runtime().session();
    let ids = session.targets(p).map_err(|e| e.to_string())?;
    let sets = session.catalog.bracket_sets(&ids);
    if sets.is_empty() {
        return Err(lightcraft_engine::merge::NO_BRACKET_SETS.into());
    }
    let n = sets.len();
    app.merge.batch = sets.into();
    next_in_batch(app)?;
    Ok(json!({"started": true, "sets": n}))
}

fn next_in_batch(app: &mut LightcraftApp) -> Result<(), String> {
    let Some(ids) = app.merge.batch.pop_front() else { return Ok(()) };
    set_ids(app, ids);
    let opts = last_options(app, "merge.hdr");
    start_final(app, &opts).map(|_| ())
}

/// Per frame: keep the preview in sync with the dialog's options, collect finished jobs.
pub fn poll(app: &mut LightcraftApp, ctx: &egui::Context) {
    if app.merge.final_task.iter().chain(app.merge.preview_task.iter()).any(|task| !task.work.current(app.runtime().session())) {
        app.merge = MergeState::default();
        if matches!(app.ui.dialog, Some(crate::state::Dialog::Merge { .. })) {
            app.ui.dialog = None
        }
        return;
    }
    if let Some(task) = &app.merge.retiring {
        match task.work.poll() {
            None => ctx.request_repaint_after(std::time::Duration::from_millis(50)),
            _ => app.merge.retiring = None,
        }
    }
    let dialog_opts = match &app.ui.dialog {
        Some(crate::state::Dialog::Merge { opts }) => Some(opts.clone()),
        _ => None,
    };
    match &dialog_opts {
        Some(opts) => {
            let current = app.merge.preview_task.as_ref().map(|task| &task.options).or(app.merge.preview.as_ref().map(|p| &p.2));
            let stale = current != Some(opts) && !last_failed_matches(app, opts);
            if stale {
                if let Some(task) = app.merge.preview_task.take() {
                    app.merge.retire(task);
                }
                if app.merge.retiring.is_none() {
                    let ids = app.merge.ids.clone();
                    match spawn(app, opts, &ids, true) {
                        Ok(task) => {
                            app.merge.error = None;
                            app.merge.preview_task = Some(task);
                        }
                        Err(error) => {
                            app.merge.error = Some(error);
                            app.merge.failed_options = Some((ids, opts.clone()));
                        }
                    }
                }
            }
        }
        None => {
            app.merge.inspect = Default::default();
            if let Some(task) = app.merge.preview_task.take() {
                app.merge.retire(task);
            }
        }
    }
    if let Some(task) = &app.merge.preview_task {
        match task.work.poll() {
            Some(Ok(out)) => {
                let Some(task) = app.merge.preview_task.take() else { return };
                app.merge.inspect.images = out.comparison;
                app.merge.inspect.size = [0; 2];
                app.merge.inspect.frame = None;
                if let Some(mut img) = out.preview {
                    if let Some(display) = app.renderer.display()
                        && let Err(error) = display.profile.from_srgb(&mut img)
                    {
                        log::warn!("display profile: {error}");
                    }
                    let color = Arc::new(egui::ColorImage::from_rgba_unmultiplied([img.width, img.height], &img.as_bytes()));
                    let texture = ctx.load_texture("merge-preview", color.clone(), egui::TextureOptions::LINEAR);
                    app.merge.preview_pixels = Some(color);
                    app.merge.preview = Some((texture, [img.width, img.height], task.options, out.info));
                }
            }
            Some(Err(error)) => {
                let Some(task) = app.merge.preview_task.take() else { return };
                if error != "cancelled" {
                    app.merge.error = Some(error);
                    app.merge.failed_options = Some((task.ids, task.options));
                }
            }
            None => ctx.request_repaint_after(std::time::Duration::from_millis(50)),
        }
    }
    poll_final(app, ctx);
    if app.ui.dialog.is_none()
        && let Some(dialog) = app.merge.pending_result.take()
    {
        app.ui.dialog = Some(dialog);
    }
}

fn poll_final(app: &mut LightcraftApp, ctx: &egui::Context) {
    if let Some(task) = &app.merge.final_task {
        match task.work.poll() {
            Some(result) => {
                let Some(task) = app.merge.final_task.take() else { return };
                let what = crate::i18n::tr(if task.options.command == "merge.stack" {
                    "Image stack"
                } else if task.options.command == "merge.panorama" {
                    "Panorama"
                } else if task.options.command == "merge.hdrPanorama" {
                    "HDR panorama"
                } else {
                    "HDR"
                });
                match task.work.finish(app.runtime_mut().session_mut(), result) {
                    Ok(info) => finished(app, ctx, what, info),
                    Err(_) if task.work.cancel.load(Ordering::Relaxed) => {
                        app.merge.batch.clear();
                        app.toast(ctx, crate::i18n::tr_format!("{what} merge cancelled", what = what))
                    }
                    Err(error) => {
                        app.ui.status = error.to_string();
                        app.toast(ctx, crate::i18n::tr_format!("{what} merge failed: {e}", e = error, what = what));
                    }
                }
                while !app.merge.batch.is_empty() {
                    match next_in_batch(app) {
                        Ok(()) => break,
                        Err(error) => app.toast(ctx, crate::i18n::tr_format!("{what} merge failed: {e}", e = error, what = what)),
                    }
                }
            }
            None => {
                let (fraction, stage) = task.work.progress.lock().map(|progress| progress.clone()).unwrap_or_default();
                if let Some(guard) = &task.work.guard {
                    let fraction = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 0.0 };
                    guard.progress((fraction * 1000.0) as u64, 1000);
                    guard.detail(crate::i18n::tr(&stage));
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
    }
}

pub(crate) fn finished(app: &mut LightcraftApp, ctx: &egui::Context, what: &str, info: Value) {
    let message = added_message(what, &info);
    if let Some(dialog) = result_dialog(&message, &info) {
        app.merge.pending_result = Some(dialog);
    }
    app.merge.last_result = Some(info);
    app.toast(ctx, message);
}

fn result_dialog(message: &str, info: &Value) -> Option<crate::state::Dialog> {
    let omitted: Vec<String> = info["omitted"].as_array()?.iter().filter_map(|photo| photo["path"].as_str().map(str::to_string)).collect();
    (!omitted.is_empty()).then(|| crate::state::Dialog::MergeResult { summary: message.to_string(), omitted })
}

pub fn result_body(ui: &mut egui::Ui, summary: &str, omitted: &[String]) {
    let tokens = crate::theme::Tokens::get(ui.ctx());
    let row = ui.add(egui::Label::new(egui::RichText::new(summary).strong().color(tokens.caution)).wrap());
    ui.ctx().accesskit_node_builder(row.id, |node| node.set_live(egui::accesskit::Live::Polite));
    ui.label(crate::i18n::tr("Craftone could not align these photos with the included set, so the panorama leaves them out."));
    omitted_names(ui, omitted.iter().map(String::as_str));
}

fn added_message(what: &str, info: &Value) -> String {
    if let Some(path) = info["sequencePath"].as_str() {
        return crate::i18n::tr_format!("Image stack added · {} PNG files in {}", info["sequenceFrames"], path);
    }
    if info["unaligned"].as_u64().unwrap_or_default() > 0 {
        return crate::i18n::tr_format!("Image stack added with {} unaligned frames", info["unaligned"]);
    }
    let size = |key: &str| info[key].as_f64().map(|mp| format!("{mp:.0} MP"));
    let message = match (info["limit"].as_str(), size("megapixels"), size("nativeMegapixels")) {
        (Some("memory"), Some(mp), Some(full)) => crate::i18n::tr_format!(
            "{what} merge added at {mp}: its full size, {full}, needs more memory than this computer has",
            what = what,
            mp = mp,
            full = full
        ),
        (Some("size"), Some(mp), Some(full)) => crate::i18n::tr_format!(
            "{what} merge added at {mp}, the largest a panorama can be (its full size is {full})",
            what = what,
            mp = mp,
            full = full
        ),
        _ => crate::i18n::tr_format!("{what} merge added", what = what),
    };
    if info["used"].is_array() && info["omitted"].is_array() { format!("{message}\n{}", inclusion_summary(info)) } else { message }
}

fn inclusion_summary(info: &Value) -> String {
    let used = info["used"].as_array().map_or(0, Vec::len);
    let omitted = info["omitted"].as_array().map_or(0, Vec::len);
    crate::i18n::tr_format!("{used} of {total} photos included", used = used, total = used.saturating_add(omitted))
}

fn omitted_names<'a>(ui: &mut egui::Ui, paths: impl Iterator<Item = &'a str>) {
    egui::ScrollArea::vertical().id_salt("merge-omitted").max_height(76.0).show(ui, |ui| {
        for path in paths {
            let name = std::path::Path::new(path).file_name().and_then(|s| s.to_str()).unwrap_or(path);
            ui.add(egui::Label::new(name).wrap()).on_hover_text(path);
        }
    });
}

fn last_failed_matches(app: &LightcraftApp, opts: &MergeDialog) -> bool {
    app.merge.failed_options.as_ref().is_some_and(|(ids, options)| ids == &app.merge.ids && options == opts)
}

fn measuring(ui: &egui::Ui) -> bool {
    ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx())
}

fn body_view(app: &LightcraftApp, opts: &MergeDialog) -> api::ViewState {
    let progress = app.merge.preview_task.as_ref().map(|task| task.work.progress.lock().map(|progress| progress.clone()).unwrap_or_default());
    let preview_info = app
        .merge
        .preview
        .as_ref()
        .filter(|preview| preview.2 == *opts && app.merge.preview_task.is_none())
        .map(|preview| runtime::preview_info(&preview.3));
    api::ViewState {
        options: opts.to_api(),
        zoom: app.merge.zoom,
        inspection: api::InspectionState { center: app.merge.inspect.center, pane: app.merge.inspect.size },
        brush: app.merge.brush.clone(),
        busy: api::BusyState {
            preview_progress: progress.as_ref().map(|progress| progress.0),
            preview_stage: progress.as_ref().map(|progress| progress.1.clone()),
            updating: app.merge.retiring.is_some(),
            merging: app.merge.final_task.is_some(),
        },
        preview: api::PreviewState { has_image: app.merge.preview.is_some(), current: preview_info.is_some(), info: preview_info },
        error: app.merge.error.clone(),
    }
}

/// The dialog body: preview/canvas on the left, options on the right.
pub fn body(app: &mut LightcraftApp, ui: &mut egui::Ui, opts: &mut MergeDialog) {
    let real = !measuring(ui);
    let sources = runtime::source_snapshot(app.runtime().session(), &app.merge.ids);
    let host_text = super::text::HostText;
    let mut state = body_view(app, opts);
    let image = if app.merge.inspect.images.is_some() {
        None
    } else {
        app.merge.preview.as_ref().map(|(texture, size, _, _)| view::PreviewImage { texture: texture.id(), size: *size })
    };

    if app.merge.inspect.images.is_some() && app.merge.preview.is_some() {
        let mut bridge = inspection::HostBridge {
            inspect: &mut app.merge.inspect,
            preview: &mut app.merge.preview,
            preview_pixels: &mut app.merge.preview_pixels,
            renderer: &mut app.renderer,
        };
        let master_size = bridge.master_size();
        let frame = bridge.frame();
        let mut refresh = |ctx: &egui::Context, center: [f64; 2], pane: [usize; 2]| bridge.refresh(ctx, center, pane);
        let host = view::PreviewHost {
            sources: &sources,
            image: None,
            inspection: Some(view::inspection::Host { master_size, frame, refresh: &mut refresh }),
        };
        view::body(ui, &host_text, &mut state, host);
    } else {
        let host = view::PreviewHost { sources: &sources, image, inspection: None };
        view::body(ui, &host_text, &mut state, host);
    }

    if real {
        *opts = MergeDialog::from_api(state.options);
        app.merge.zoom = state.zoom;
        app.merge.brush = state.brush;
        app.merge.inspect.center = state.inspection.center;
        app.merge.inspect.size = state.inspection.pane;
    }
}

#[cfg(test)]
fn options(ui: &mut egui::Ui, opts: &mut MergeDialog, photo_count: usize) {
    let host_text = super::text::HostText;
    let mut api_options = opts.to_api();
    view::options(ui, &mut api_options, photo_count, &host_text);
    if !measuring(ui) {
        *opts = MergeDialog::from_api(api_options);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_panorama_reports_its_actual_inclusion_count() {
        for (what, used, omitted) in
            [("Panorama", vec![71, 9], vec![401]), ("HDR panorama", vec![71, 9, 401, 3], vec![6, 12]), ("Panorama", vec![1, 2], vec![])]
        {
            let info = json!({"used": used, "omitted": omitted.iter().map(|id| json!({"id": id})).collect::<Vec<_>>()});
            let message = added_message(what, &info);
            let mut lines = message.lines();
            assert_eq!(lines.next(), Some(added_message(what, &Value::Null).as_str()));
            let count = lines.next().expect("the completion message reports inclusion");
            let numbers = count.split_whitespace().filter_map(|word| word.parse::<usize>().ok());
            assert!(numbers.eq([used.len(), used.len() + omitted.len()]), "{count}");
        }
    }

    #[test]
    fn a_smaller_panorama_says_why() {
        let added = |info: Value| added_message("Panorama", &info);
        assert_eq!(
            added(json!({"limit": "memory", "megapixels": 166.2, "nativeMegapixels": 194.0})),
            "Panorama merge added at 166 MP: its full size, 194 MP, needs more memory than this computer has"
        );
        assert_eq!(
            added(json!({"limit": "size", "megapixels": 512.0, "nativeMegapixels": 700.4})),
            "Panorama merge added at 512 MP, the largest a panorama can be (its full size is 700 MP)"
        );
        assert_eq!(added(json!({"limit": null, "megapixels": 90.0, "nativeMegapixels": 90.0})), "Panorama merge added");
        assert_eq!(added(json!({"limit": "asked", "megapixels": 20.0, "nativeMegapixels": 90.0})), "Panorama merge added");
        assert_eq!(added_message("HDR", &json!({"ev": [0.0]})), "HDR merge added");
    }
}

#[cfg(test)]
#[path = "merge_sdk155_tests.rs"]
mod merge_sdk155_tests;

#[cfg(test)]
#[path = "merge_parent_flow_tests.rs"]
mod merge_parent_flow_tests;
