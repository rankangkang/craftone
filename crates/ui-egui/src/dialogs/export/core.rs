//! Export dialog host adapter: engine conversion, catalog/preview work, and OS callbacks.

use lightcraft_engine::export::ExportOptions;
use lightcraft_workspace_api::dialogs::export::{self as api, ExportDraft};
use lightcraft_workspace_api::files::NameExample;
use lightcraft_workspace_runtime::delivery;
use lightcraft_workspace_runtime::dialogs::export as runtime;
use lightcraft_workspace_ui::dialogs::export::{self as view, ExportHost, ExportInfo, PreflightState, WatermarkPreview};
use serde_json::json;

use crate::LightcraftApp;
use crate::state::Dialog;

pub(super) struct Host<'a> {
    pub(super) app: &'a mut LightcraftApp,
    pub(super) photos: Option<&'a [lightcraft_catalog::PhotoId]>,
    pub(super) refresh: bool,
    pub(super) ctx: egui::Context,
}

impl ExportHost for Host<'_> {
    fn presets(&self) -> Vec<api::ExportPresetEntry> {
        self.app
            .runtime()
            .session()
            .all_export_presets()
            .into_iter()
            .map(|(preset, builtin)| api::ExportPresetEntry {
                label: crate::i18n::builtin_label(&preset.name, builtin).to_owned(),
                lzw_note: runtime::preset_lzw_note(&preset.params),
                name: preset.name,
                builtin,
            })
            .collect()
    }

    fn load_preset(&mut self, name: &str) -> Option<api::ExportOptions> {
        let params = self.app.runtime().session().export_params(&json!({"preset": name})).ok()?;
        Some(runtime::options_from_engine(&ExportOptions::from_json(&params)))
    }

    fn pick_folder(&mut self) -> Option<String> {
        self.app.services.pick_folder.as_mut().and_then(|pick| pick())
    }

    fn pick_graphic(&mut self) -> Option<String> {
        self.app.services.pick_files.as_mut().and_then(|pick| pick().into_iter().next())
    }

    fn save_preset(&mut self, name: &str, draft: &ExportDraft) -> bool {
        let params = runtime::draft_params(draft);
        match self.app.run("export.savePreset", json!({"name": name, "params": params})) {
            Ok(_) => {
                self.app.toast(&self.ctx, crate::i18n::tr_format!("Saved export preset “{}”", name));
                true
            }
            Err(error) => {
                self.app.toast(&self.ctx, error);
                false
            }
        }
    }

    fn save_output_set(&mut self, name: &str, variants: &[api::Variant], replace: bool) -> bool {
        let params = runtime::save_set_params(name, variants, replace);
        match self.app.run("export.saveSet", params) {
            Ok(_) => {
                self.app.toast(&self.ctx, crate::i18n::tr_format!("Saved output set “{}”", name));
                true
            }
            Err(error) => {
                self.app.toast(&self.ctx, error);
                false
            }
        }
    }

    fn delete_output_set(&mut self, name: &str) -> bool {
        match self.app.run("export.deleteSet", runtime::delete_set_params(name)) {
            Ok(_) => {
                self.app.toast(&self.ctx, crate::i18n::tr_format!("Deleted output set “{}”", name));
                true
            }
            Err(error) => {
                self.app.toast(&self.ctx, error);
                false
            }
        }
    }

    fn naming_examples(&mut self, draft: &ExportDraft) -> Vec<NameExample> {
        let ids = {
            let epoch = self.app.selection_seen.1;
            let (runtime, caches) = self.app.split_runtime_caches();
            caches.photos.selected(runtime.session_mut(), epoch)
        };
        if ids.is_empty() {
            return Vec::new();
        }
        let options = runtime::options_to_engine(&draft.options);
        delivery::examples(self.app.runtime().session(), &options, &ids).collect()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn preflight(&mut self, ui: &egui::Ui, draft: &ExportDraft) -> PreflightState {
        use lightcraft_workspace_runtime::delivery::ReviewResult;
        let options = runtime::options_to_engine(&draft.options);
        let cache = ui.make_persistent_id("file-check");
        let (generation, revision, source, visible_generation) = {
            let session = self.app.runtime_mut().session_mut();
            (session.library_generation(), session.catalog.revision, format!("{:?}", session.source), session.visible_shared().0)
        };
        let key = egui::Id::unique((
            generation,
            revision,
            source,
            self.app.selection_seen.1,
            visible_generation,
            options.to_json().to_string(),
            &draft.dir,
        ));
        let frame = ui.ctx().cumulative_frame_nr();
        let stored = ui.data_mut(|data| {
            let last = cache.with("last-check");
            let prior = data.get_temp::<u64>(last);
            data.insert_temp(last, frame);
            data.get_temp::<(egui::Id, ReviewResult)>(cache).filter(|_| prior.is_some_and(|previous| frame.saturating_sub(previous) <= 1))
        });
        let refresh = std::mem::take(&mut self.refresh);
        let result = if let Some((_, result)) = stored.filter(|(id, _)| *id == key && !refresh) {
            result
        } else {
            let result = delivery::preflight(self.app.runtime_mut().session_mut(), &options, &draft.dir, crate::tasks::waker(ui.ctx()));
            ui.data_mut(|data| data.insert_temp(cache, (key, result.clone())));
            result
        };
        let view_key = key.value();
        match result.get() {
            None => PreflightState::Loading,
            Some(Err(message)) => PreflightState::Error { message: message.clone(), key: view_key },
            Some(Ok(rows)) => PreflightState::Ready { review: api::PreflightReview::new(rows.rows.clone()), key: view_key },
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn preflight(&mut self, _ui: &egui::Ui, _draft: &ExportDraft) -> PreflightState {
        self.refresh = false;
        PreflightState::Loading
    }

    fn refresh_preflight(&mut self) {
        self.refresh = true;
    }

    fn last_export(&mut self) -> Option<api::LastExportView> {
        let result = self.app.last_export_result.as_ref()?;
        let mut view = runtime::last_export_view(result, self.app.caches.export_rows.batch, self.app.caches.export_rows.groups.clone());
        if !result["applePhotos"].is_null() {
            view.apple_photos_note = Some(crate::export_task::apple_photos_note(&result["applePhotos"]));
        }
        Some(view)
    }

    fn watermark_preview(&mut self, ui: &mut egui::Ui, options: &api::ExportOptions, resize: Option<api::Resize>) -> WatermarkPreview {
        let options = runtime::options_to_engine(options);
        let resize = resize.map(runtime::resize_to_engine);
        let Some(id) = self.photos.and_then(|ids| ids.first().copied()).or_else(|| first_export_photo(self.app, ui)) else {
            return WatermarkPreview::None;
        };
        super::watermark_preview(self.app, ui, &options, resize, id)
    }
}

/// A batch follows grid order. Avoid rebuilding the ordered selection on every
/// paint and layout pass of the dialog, especially for a large library.
fn first_export_photo(app: &mut LightcraftApp, ui: &egui::Ui) -> Option<lightcraft_catalog::PhotoId> {
    use lightcraft_catalog::PhotoId;
    use std::sync::Arc;
    let measuring = ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx());
    {
        let session = app.runtime().session();
        match session.selection.ids.as_slice() {
            [] => return session.active(),
            [id] => return Some(*id),
            ids if measuring => return ids.first().copied(),
            _ => {}
        }
    }
    let generation = app.runtime_mut().session_mut().visible_shared().0;
    let key = egui::Id::unique("export-watermark-first-photo");
    type First = (u64, Arc<[PhotoId]>, PhotoId);
    if let Some((grid, ids, first)) = ui.data(|data| data.get_temp::<First>(key))
        && grid == generation
        && ids.as_ref() == app.runtime().session().selection.ids.as_slice()
    {
        return Some(first);
    }
    let first = *crate::control::export_selection(app).first()?;
    let ids = Arc::<[PhotoId]>::from(app.runtime().session().selection.ids.as_slice());
    ui.data_mut(|data| data.insert_temp(key, (generation, ids, first)));
    Some(first)
}

/// The Export dialog body, dispatching to Classic or Craftone and writing back only outside measurement.
pub(super) fn body(app: &mut LightcraftApp, ui: &mut egui::Ui, dlg: &mut Dialog) {
    let measuring = ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx());
    let workspace = app.ui.workflow.is_some();
    let Dialog::Export { opts, full_size, resize, preset_name, limit_kb, dir, photos } = dlg else { return };
    let mut draft = ExportDraft {
        options: runtime::options_from_engine(opts),
        full_size: *full_size,
        resize: runtime::resize_from_engine(*resize),
        preset_name: preset_name.clone(),
        limit_kb: *limit_kb,
        dir: dir.clone(),
    };
    let engine_options: ExportOptions = runtime::options_to_engine(&draft.options);
    let selected_count = photos.as_ref().map_or_else(|| app.runtime().session().selection.ids.len().max(1), |(_, ids)| ids.len());
    let subfolder_warning = (!draft.options.subfolder.trim().is_empty())
        .then(|| lightcraft_engine::export::subfolder_album_warning(app.runtime().session(), &engine_options, None, 0))
        .flatten();
    let template_help = lightcraft_workspace_runtime::intake::template_help();
    let unknown_tokens = lightcraft_workspace_runtime::intake::unknown_tokens(&draft.options.naming);
    let workspace_info = if workspace {
        let session = app.runtime().session();
        let n = session.selection.ids.len().max(1);
        let summary = crate::i18n::tr_format!("{n} photo{}", if n == 1 { "" } else { "s" }, n = n);
        let active = session.active().and_then(|id| session.catalog.photo(id));
        let output_size = if engine_options.format.is_rendered() {
            active.map(|photo| {
                let mut effective = engine_options.clone();
                effective.resize = (!*full_size).then_some(*resize);
                lightcraft_engine::export::output_size(photo, &effective)
            })
        } else {
            None
        };
        let previews = session.selection.ids.iter().filter_map(|id| session.catalog.photo(*id)).filter(|photo| photo.preview_only.is_some()).count();
        api::ExportWorkspaceInfo {
            summary,
            extension: engine_options.format.extension().to_uppercase(),
            output_size,
            file_name: active.map(|photo| photo.file_name.clone()),
            preview_only: (previews > 0)
                .then(|| crate::i18n::tr_format!("Preview only · {n} selected photos use an embedded preview for export.", n = previews)),
            has_last_export: app.last_export_result.is_some(),
        }
    } else {
        api::ExportWorkspaceInfo::default()
    };
    let info = ExportInfo {
        selected_count,
        folder_picker: app.services.pick_folder.is_some(),
        graphic_picker: app.services.pick_files.is_some(),
        subfolder_warning: subfolder_warning.as_deref(),
        template_help,
        unknown_tokens: &unknown_tokens,
        workspace: workspace_info,
        field_edges: super::field_edges(ui),
    };
    let labels = super::labels(ui.ctx());
    let mut host = Host { app, photos: photos.as_ref().map(|(_, ids)| ids.as_slice()), refresh: false, ctx: ui.ctx().clone() };
    if workspace {
        view::workspace(ui, &labels, &mut draft, &info, &mut host);
    } else {
        view::body(ui, &labels, &mut draft, &info, &mut host);
    }
    drop(host);
    if !measuring {
        *opts = runtime::options_to_engine(&draft.options);
        *full_size = draft.full_size;
        *resize = runtime::resize_to_engine(draft.resize);
        *preset_name = draft.preset_name;
        *limit_kb = draft.limit_kb;
        *dir = draft.dir;
    }
}

#[cfg(test)]
use super::export_dialog_params;

#[cfg(test)]
mod sdk_export_tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use lightcraft_engine::export::{DestinationMode, ExportFormat, Resize};
    use serde_json::{Value, json};

    use crate::headless::{Headless, HeadlessView};
    use crate::state::Dialog;
    use crate::{LightcraftApp, Services};

    const T: Duration = Duration::from_secs(20);
    type Writes = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

    fn fixture() -> (Headless, Writes) {
        let writes: Writes = Arc::default();
        let output = writes.clone();
        let services = Services {
            png: None,
            // In-memory sink only. No file, directory or real host picker is ever opened.
            write_shared: Some(Arc::new(move |path, bytes| {
                output.lock().unwrap().push((path.to_owned(), bytes.to_vec()));
                Ok(())
            })),
            ..Default::default()
        };
        let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), services);
        app.ui.view = crate::state::ViewMode::PhotoGrid;
        let mut h = Headless::new(app, [1600.0, 1500.0], 1.0);
        h.settle(T);
        ask(&mut h, "engine.execute", json!({"command": "dialog.export", "params": {}}));
        if let Some(Dialog::Export { full_size, resize, dir, .. }) = &mut h.app.ui.dialog {
            *full_size = false;
            *resize = Resize::long_edge(16);
            *dir = "/lc-sdk-export-fixture".into();
        }
        h.settle(T);
        (h, writes)
    }

    fn ask(h: &mut Headless, method: &str, params: Value) -> Value {
        let target = params.get("id").and_then(Value::as_str).map(str::to_owned);
        let rects =
            |h: &Headless| h.app.widgets.iter().filter(|(id, _)| Some(id) == target.as_ref() || id == "dialog:window").cloned().collect::<Vec<_>>();
        let before = rects(h);
        let response = h.request(method, params, T);
        assert_eq!(response["ok"], true, "{method}: {response}; before={before:?}; after={:?}", rects(h));
        h.step();
        h.step();
        response
    }

    fn click(h: &mut Headless, id: &str) {
        ask(h, "ui.clickWidget", json!({"id": id}));
    }

    /// Wheel the dialog in steps until the widget lies inside its window, settling after each step, as the
    /// import dialog's tests do. One wheel gesture of the dialog's height is not relied on to land.
    fn reveal(h: &mut Headless, id: &str) {
        for _ in 0..30 {
            let widget = h.app.widgets.iter().find(|(key, _)| key == id).unwrap_or_else(|| panic!("missing {id}")).1;
            let window = h.app.widgets.iter().find(|(key, _)| key == "dialog:window").unwrap().1;
            let dy = if widget.bottom() > window.bottom() - 30.0 {
                -300.0
            } else if widget.top() < window.top() + 30.0 {
                300.0
            } else {
                return;
            };
            ask(h, "ui.move", json!({"x": window.center().x, "y": window.center().y}));
            ask(h, "ui.scroll", json!({"dy": dy}));
            assert!(h.settle(T), "the dialog settles after a scroll step");
        }
        panic!("{id} could not be scrolled into its window");
    }

    fn choose_format(h: &mut Headless, key: &str) {
        click(h, "dropdown:exportFormat");
        click(h, &format!("exportFormat:{key}"));
    }

    fn edit(h: &mut Headless, id: &str, text: &str) {
        click(h, id);
        ask(h, "ui.key", json!({"key": "A", "cmd": true, "ctrl": true}));
        if text.is_empty() {
            // An empty text event inserts nothing; a real user clears the selected contents.
            ask(h, "ui.key", json!({"key": "Backspace"}));
        } else {
            ask(h, "ui.text", json!({"text": text}));
        }
        ask(h, "ui.key", json!({"key": "Enter"}));
    }

    fn opts(h: &Headless) -> &lightcraft_engine::export::ExportOptions {
        let Some(Dialog::Export { opts, .. }) = &h.app.ui.dialog else { panic!("export draft closed") };
        opts
    }

    fn preview(h: &Headless, text: &str) -> bool {
        h.view.accesskit.as_ref().is_some_and(|tree| {
            tree.nodes.iter().any(|(_, n)| {
                n.role() == egui::accesskit::Role::Image
                    && n.label().is_some_and(|label| label.starts_with("Watermark preview") && label.contains(text))
            })
        })
    }

    #[test]
    fn watermark_preview_follows_grid_order_when_selection_is_reversed() {
        let (mut h, writes) = fixture();
        let ids = h.app.session.visible()[..3].to_vec();
        h.app.session.execute("photo.setMeta", &json!({"ids":[ids[0].0], "caption":"First in grid"})).unwrap();
        h.app.session.execute("photo.setMeta", &json!({"ids":[ids[1].0], "caption":"First selected"})).unwrap();
        h.app.session.execute("library.select", &json!({"ids":[ids[1].0, ids[0].0]})).unwrap();
        let Some(Dialog::Export { opts, .. }) = &mut h.app.ui.dialog else { panic!("export draft closed") };
        opts.watermark = lightcraft_engine::export::ExportOptions::from_json(&json!({"watermark":{"text":"{caption}","photoTags":true}})).watermark;
        h.view.ctx.enable_accesskit();
        assert!(h.step_until(T, |h| preview(h, "First in grid") || preview(h, "First selected")));
        assert!(preview(&h, "First in grid"));
        h.app.session.execute("library.select", &json!({"ids":[ids[2].0, ids[1].0]})).unwrap();
        assert!(h.step_until(T, |h| preview(h, "First selected")));
        assert!(writes.lock().unwrap().is_empty());
    }

    #[test]
    fn watermark_preview_and_export_keep_only_the_rights_drawn_without_metadata() {
        use lightcraft_engine::export::ExportOptions;
        let (mut h, writes) = fixture();
        let Some(Dialog::Export { opts: draft, .. }) = &mut h.app.ui.dialog else { panic!("export draft closed") };
        *draft = ExportOptions::from_json(&json!({
            "format":"png", "metadata":"none", "watermark":{"text":"{copyright}","photoTags":true},
            "rights":{"copyright":"Studio notice", "creator":"Unused creator", "usageTerms":"Unused terms"}
        }));
        h.view.ctx.enable_accesskit();
        assert!(h.step_until(T, |h| preview(h, "Studio notice")));
        let params = super::export_dialog_params(opts(&h), true, &Resize::long_edge(16), 0);
        assert_eq!(params["rights"], json!({"copyright":"Studio notice"}));
        assert!(ExportOptions::from_params(&params).is_ok());
        assert!(writes.lock().unwrap().is_empty());
    }

    #[test]
    fn watermark_preview_uses_the_exported_album_photo_and_keeps_the_template() {
        let (mut h, writes) = fixture();
        let selected = h.app.session.selected();
        let other = h.app.session.visible().iter().copied().find(|id| !selected.contains(id)).unwrap();
        h.app.session.execute("photo.setMeta", &json!({"ids":[other.0], "caption":"Evening rehearsal"})).unwrap();
        let Some(Dialog::Export { opts, photos, .. }) = &mut h.app.ui.dialog else { panic!("export draft closed") };
        *photos = Some((1, vec![other]));
        opts.watermark = Some(lightcraft_engine::export::Watermark { text: "{caption}".into(), photo_tags: true, ..Default::default() });
        h.view.ctx.enable_accesskit();
        assert!(h.step_until(T, |h| preview(h, "Evening rehearsal")));
        h.app.session.execute("photo.setMeta", &json!({"ids":[other.0], "caption":"First performance"})).unwrap();
        assert!(h.step_until(T, |h| preview(h, "First performance")));
        let Some(Dialog::Export { opts, .. }) = &h.app.ui.dialog else { panic!("export draft closed") };
        assert_eq!(opts.watermark.as_ref().unwrap().text, "{caption}");
        assert!(writes.lock().unwrap().is_empty());
    }

    #[test]
    fn watermark_picker_inserts_a_photo_tag_without_exporting_or_losing_the_prefix() {
        let (mut h, writes) = fixture();
        click(&mut h, "check:exportWatermark");
        // Loading the preview pushes the template into the scrollable part of the dialog.
        assert!(h.step_until(T, |h| h.app.widgets.iter().any(|(id, _)| id == "image:exportWatermarkPreview")));
        h.settle(T);
        reveal(&mut h, "field:exportWmText");
        // The single-line edit helper commits with Enter, which here would insert a line break.
        click(&mut h, "field:exportWmText");
        ask(&mut h, "ui.key", json!({"key":"A", "cmd":true, "ctrl":true}));
        ask(&mut h, "ui.text", json!({"text":"Proof – "}));
        assert_eq!(opts(&h).watermark.as_ref().unwrap().text, "Proof – ");
        click(&mut h, "combo:exportWmTags");
        ask(&mut h, "ui.key", json!({"key":"Home"}));
        ask(&mut h, "ui.key", json!({"key":"Enter"}));
        assert_eq!(opts(&h).watermark.as_ref().unwrap().text, "Proof – {caption}");
        assert!(opts(&h).watermark.as_ref().unwrap().photo_tags);
        click(&mut h, "check:exportWmPhotoTags");
        assert!(!opts(&h).watermark.as_ref().unwrap().photo_tags);
        assert_eq!(opts(&h).watermark.as_ref().unwrap().text, "Proof – {caption}");
        assert!(writes.lock().unwrap().is_empty());
    }

    #[test]
    fn sdk_export_format_and_cancel_are_draft_only() {
        let (mut h, writes) = fixture();
        let ids = h.app.session.selected();
        let undo = h.app.session.undo.len();
        let revision = h.app.session.catalog.revision;
        let last = h.app.session.last_export.clone();
        choose_format(&mut h, "tiff");
        assert_eq!(opts(&h).format, ExportFormat::Tiff);
        click(&mut h, "button:exportBitDepth-2");
        assert_eq!(opts(&h).bit_depth, Some(32));
        choose_format(&mut h, "png");
        assert_eq!(opts(&h).format, ExportFormat::Png);
        assert_eq!(opts(&h).bit_depth, Some(8), "new format starts at its own default");
        edit(&mut h, "field:exportSubfolder", "Proofs");
        assert_eq!(opts(&h).subfolder, "Proofs");
        click(&mut h, "button:dialogCancel");
        assert!(h.app.ui.dialog.is_none());
        assert!(h.app.export.is_none());
        assert!(writes.lock().unwrap().is_empty());
        assert_eq!(h.app.session.last_export, last);
        assert_eq!(h.app.session.selected(), ids);
        assert_eq!(h.app.session.catalog.revision, revision);
        assert_eq!(h.app.session.undo.len(), undo);
        h.settle(T);
    }

    #[test]
    fn sdk_export_folder_picker_cancel_then_choice_and_mode_roundtrip() {
        let (mut h, writes) = fixture();
        let calls = Arc::new(AtomicUsize::new(0));
        let picked = calls.clone();
        h.app.services.pick_folder =
            Some(Box::new(move || (picked.fetch_add(1, Ordering::SeqCst) > 0).then(|| "/lc-sdk-export-fixture/chosen".into())));
        h.settle(T);
        click(&mut h, "button:exportChooseFolder");
        let dir = |h: &Headless| match &h.app.ui.dialog {
            Some(Dialog::Export { dir, .. }) => dir.clone(),
            _ => panic!("no draft"),
        };
        assert_eq!(dir(&h), "/lc-sdk-export-fixture");
        click(&mut h, "button:exportChooseFolder");
        assert_eq!(dir(&h), "/lc-sdk-export-fixture/chosen");
        click(&mut h, "button:exportDestinationMode-1");
        assert_eq!(opts(&h).destination_mode, DestinationMode::SameAsOriginal);
        assert!(!h.app.widgets.iter().any(|(id, _)| id == "field:exportFolder"));
        click(&mut h, "button:exportDestinationMode-0");
        assert_eq!(opts(&h).destination_mode, DestinationMode::SpecificFolder);
        assert_eq!(dir(&h), "/lc-sdk-export-fixture/chosen");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(writes.lock().unwrap().is_empty());
        click(&mut h, "button:dialogCancel");
        h.settle(T);
    }

    #[test]
    fn sdk_export_keyboard_settings_and_exact_pixels_never_start() {
        let (mut h, writes) = fixture();
        let undo = h.app.session.undo.len();
        choose_format(&mut h, "jpeg");
        assert_eq!(opts(&h).format, ExportFormat::Jpeg);
        // Reach the actual SDK dropdown through Tab, not a direct focus request.
        let opener = crate::control::widget_hit(&h.app, "dropdown:exportFormat").expect("real Format dropdown hit");
        let mut visited = Vec::new();
        for _ in 0..48 {
            ask(&mut h, "ui.key", json!({"key": "Tab"}));
            let focused = craft::ui::runtime::focus::focused_rec(&h.view.ctx).map(|record| record.stop.id);
            visited.push(focused);
            if focused == Some(opener.id) {
                break;
            }
        }
        assert_eq!(visited.last(), Some(&Some(opener.id)), "Tab must reach Format, visited {visited:?}");
        ask(&mut h, "ui.key", json!({"key": "Enter"}));
        assert!(crate::control::widget_hit(&h.app, "exportFormat:png").is_some(), "Enter opens the Format menu");
        ask(&mut h, "ui.key", json!({"key": "Home"}));
        ask(&mut h, "ui.key", json!({"key": "ArrowDown"}));
        ask(&mut h, "ui.key", json!({"key": "Space"}));
        assert_eq!(opts(&h).format, ExportFormat::Png, "roving menu keyboard selection");
        assert!(!crate::dialogs::popup_open(&h.view.ctx), "Space closes the Format menu");
        assert_eq!(craft::ui::runtime::focus::focused_rec(&h.view.ctx).map(|record| record.stop.id), Some(opener.id));
        edit(&mut h, "sliderValue:export.sizePx", "3000");
        let Some(Dialog::Export { resize, .. }) = &h.app.ui.dialog else { panic!("no draft") };
        assert_eq!(resize.value, 3000.0, "no snapping to multiples of sixteen");
        click(&mut h, "combo:exportResizeMode");
        ask(&mut h, "ui.key", json!({"key": "Home"}));
        for _ in 0..4 {
            ask(&mut h, "ui.key", json!({"key": "ArrowDown"}));
        }
        ask(&mut h, "ui.key", json!({"key": "Enter"}));
        edit(&mut h, "sliderValue:export.sizeW", "1080");
        edit(&mut h, "sliderValue:export.sizeH", "1350");
        let Some(Dialog::Export { resize, .. }) = &h.app.ui.dialog else { panic!("no draft") };
        assert_eq!((resize.value, resize.height), (1080.0, 1350));
        assert!(h.app.export.is_none(), "Enter in settings is not Start");
        assert!(writes.lock().unwrap().is_empty());
        assert_eq!(h.app.session.undo.len(), undo);
        ask(&mut h, "ui.key", json!({"key": "Escape"}));
        assert!(h.app.ui.dialog.is_none(), "Escape keeps existing cancel semantics");
        h.settle(T);
    }

    #[test]
    fn sdk_export_start_uses_selected_batch_format_and_destination() {
        let (mut h, writes) = fixture();
        let ids: Vec<_> = h.app.session.visible_cloned().iter().take(2).map(|id| id.0).collect();
        assert_eq!(ids.len(), 2);
        ask(&mut h, "engine.execute", json!({"command": "library.select", "params": {"ids": ids}}));
        let undo = h.app.session.undo.len();
        let revision = h.app.session.catalog.revision;
        choose_format(&mut h, "png");
        edit(&mut h, "field:exportSubfolder", "Proofs");
        click(&mut h, "button:dialogOk");
        assert!(h.app.ui.dialog.is_none(), "Start accepted the draft");
        assert!(h.app.export.is_some() || h.app.last_export_result.is_some());
        assert!(h.step_until(T, |h| h.app.export.is_none()), "batch finishes");
        let written = writes.lock().unwrap();
        assert_eq!(written.len(), 2);
        for (path, bytes) in written.iter() {
            assert!(path.starts_with("/lc-sdk-export-fixture/Proofs/"), "{path}");
            assert!(path.ends_with(".png"), "{path}");
            assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "real PNG bytes, not a mocked render");
        }
        assert_eq!(h.app.session.undo.len(), undo);
        assert_eq!(h.app.session.catalog.revision, revision);
        assert_eq!(h.app.session.selected().iter().map(|id| id.0).collect::<Vec<_>>(), ids);
        assert_eq!(h.app.session.last_export.as_ref().unwrap()["format"], "png");
        drop(written);
        h.settle(T);
    }

    #[test]
    fn sdk_export_engine_refusal_keeps_empty_destination_and_writes_nothing() {
        let (mut h, writes) = fixture();
        edit(&mut h, "field:exportFolder", "");
        let Some(Dialog::Export { dir, .. }) = &h.app.ui.dialog else { panic!("draft closed while editing") };
        assert!(dir.is_empty(), "clear must actually remove the destination before checking engine refusal");
        click(&mut h, "button:dialogOk");
        assert!(h.app.ui.dialog.is_some(), "missing destination remains correctable");
        assert!(h.app.export.is_none());
        assert!(writes.lock().unwrap().is_empty());
        assert!(h.app.session.last_export.is_none());
        edit(&mut h, "field:exportFolder", "/lc-sdk-export-fixture/corrected");
        click(&mut h, "button:dialogOk");
        assert!(h.app.ui.dialog.is_none());
        assert!(h.step_until(T, |h| h.app.export.is_none()));
        let written = writes.lock().unwrap();
        assert!(!written.is_empty(), "corrected draft starts normally");
        assert!(written.iter().all(|(path, _)| path.starts_with("/lc-sdk-export-fixture/corrected/")));
        drop(written);
        h.settle(T);
    }

    #[test]
    fn sdk_export_pointer_choice_then_single_escape_cancels_without_writes() {
        for id in ["exportFormat:png", "check:exportHdr"] {
            let (mut h, writes) = fixture();
            let undo = h.app.session.undo.len();
            let selected = h.app.session.selected();
            let last_export = h.app.session.last_export.clone();
            if id == "exportFormat:png" {
                choose_format(&mut h, "png");
                assert_eq!(opts(&h).format, ExportFormat::Png);
            } else {
                let before = opts(&h).hdr;
                click(&mut h, id);
                assert_ne!(opts(&h).hdr, before);
            }
            assert!(h.app.ui.dialog.is_some());
            ask(&mut h, "ui.key", json!({"key": "Escape"}));
            assert!(h.app.ui.dialog.is_none(), "single Escape after pointer pick of {id}");
            assert!(h.app.export.is_none());
            assert!(writes.lock().unwrap().is_empty());
            assert_eq!(h.app.session.last_export, last_export);
            assert_eq!(h.app.session.selected(), selected);
            assert_eq!(h.app.session.undo.len(), undo);
            h.settle(T);
        }
    }

    #[test]
    fn sdk_export_filename_typing_keeps_focus_across_frames_and_measure() {
        let (mut h, writes) = fixture();
        if let Some(Dialog::Export { opts, .. }) = &mut h.app.ui.dialog {
            opts.naming.clear();
        }
        h.settle(T);
        let naming_id = egui::Id::unique("export-naming");
        click(&mut h, "field:exportNaming");
        for (character, expected) in [("a", "a"), ("b", "ab"), ("c", "abc")] {
            ask(&mut h, "ui.text", json!({"text": character}));
            assert_eq!(opts(&h).naming, expected);
            assert!(h.view.ctx.memory(|memory| memory.has_focus(naming_id)), "lost focus after {expected}");
            h.step();
        }
        click(&mut h, "button:dialogCancel");
        assert!(h.app.export.is_none());
        assert!(writes.lock().unwrap().is_empty());
        h.settle(T);
    }

    #[test]
    fn sdk_export_measure_pass_preserves_draft_and_skips_picker_and_writer() {
        let writes: Writes = Arc::default();
        let picked = Arc::new(AtomicUsize::new(0));
        let count = picked.clone();
        let output = writes.clone();
        let services = Services {
            pick_folder: Some(Box::new(move || {
                count.fetch_add(1, Ordering::SeqCst);
                Some("/must-not-be-picked".into())
            })),
            write_shared: Some(Arc::new(move |path, bytes| {
                output.lock().unwrap().push((path.into(), bytes.to_vec()));
                Ok(())
            })),
            ..Default::default()
        };
        let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), services);
        let view = HeadlessView::new();
        app.install_framework(&view.ctx);
        let mut draft = Dialog::Export {
            opts: Default::default(),
            full_size: false,
            resize: Resize::long_edge(1080),
            preset_name: "Untouched".into(),
            limit_kb: 0,
            dir: "/fixture/unchanged".into(),
            photos: None,
        };
        let before = draft.clone();
        let undo = app.session.undo.len();
        let input = HeadlessView::raw_input(egui::vec2(1000.0, 1400.0), 1.0, 0.0, vec![]);
        let mut rendered = view.ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            let tokens = crate::theme::Tokens::get(&ctx);
            let naming_id = egui::Id::unique("export-naming");
            ctx.memory_mut(|memory| memory.request_focus(naming_id));
            let mut sizing = ui.new_child(egui::UiBuilder::new().max_rect(ui.available_rect_before_wrap()).sizing_pass().invisible());
            craft::ui::runtime::measure::run(&ctx, || super::super::export_body(&mut app, &mut sizing, &tokens, &mut draft));
            assert!(ctx.memory(|memory| memory.has_focus(naming_id)), "measure must not ignore the real template field's focus");
        });
        rendered.textures_delta.clear();
        assert_eq!(draft, before);
        assert_eq!(picked.load(Ordering::SeqCst), 0);
        assert!(writes.lock().unwrap().is_empty());
        assert!(app.export.is_none());
        assert!(app.session.last_export.is_none());
        assert_eq!(app.session.undo.len(), undo);
        assert!(crate::widgets::take_registry(&view.ctx).is_empty(), "measure must not publish interactive automation hits");
        // A real interaction after the speculative run still reaches the existing picker once.
        // Keep the same egui context so a measurement that consumed input/state cannot hide.
        let mut h = Headless::new(app, [1600.0, 1500.0], 1.0);
        h.view = view;
        h.app.ui.dialog = Some(before);
        h.settle(T);
        click(&mut h, "button:exportChooseFolder");
        assert_eq!(picked.load(Ordering::SeqCst), 1, "the first real picker click is not consumed by measure");
        let Some(Dialog::Export { dir, .. }) = &h.app.ui.dialog else { panic!("real draft closed") };
        assert_eq!(dir, "/must-not-be-picked");
        click(&mut h, "button:dialogCancel");
        assert!(writes.lock().unwrap().is_empty());
        h.settle(T);
    }
}
