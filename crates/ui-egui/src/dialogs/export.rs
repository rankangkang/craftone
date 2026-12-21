mod core;

use std::sync::Arc;

use lightcraft_workspace_ui::dialogs::export as view;
use lightcraft_workspace_ui::labels::Labels;

use crate::LightcraftApp;
use crate::theme::Tokens;

pub(crate) use lightcraft_workspace_api::dialogs::export::{TIFF_LZW_NOTE, TIFF_LZW_NOTE_16};

/// How many watermark previews for `ctx` are still rendering on their worker threads. The headless
/// harness waits for them ([`crate::headless::Headless::busy`]): a render that lands after a test has
/// scrolled to a field moves every row under the preview, and the field is no longer where the test clicks.
/// Counted per context, so one harness's preview does not hold up another harness running in the same process.
pub(crate) fn previews_rendering(ctx: &egui::Context) -> bool {
    previews_counter(ctx).load(std::sync::atomic::Ordering::SeqCst) > 0
}

/// The counter behind [`previews_rendering`], kept in `ctx`'s temporary data.
fn previews_counter(ctx: &egui::Context) -> std::sync::Arc<std::sync::atomic::AtomicUsize> {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<std::sync::Arc<std::sync::atomic::AtomicUsize>>(egui::Id::unique("watermark-previews-rendering")).clone()
    })
}

/// One preview render on its worker, counted from the start of the render until the worker
/// ends. A thread that fails to start drops the closure unrun, which ends the count too.
struct PreviewRender(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl PreviewRender {
    fn start(ctx: &egui::Context) -> Self {
        let counter = previews_counter(ctx);
        counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Self(counter)
    }
}

impl Drop for PreviewRender {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

#[cfg(test)]
mod preview_rendering_tests {
    use super::{PreviewRender, previews_rendering};

    #[test]
    fn a_preview_rendering_in_one_context_is_not_pending_work_in_another() {
        let (rendering_ctx, other_ctx) = (egui::Context::default(), egui::Context::default());
        let rendering = PreviewRender::start(&rendering_ctx);
        assert!(previews_rendering(&rendering_ctx), "the preview's own context sees its render");
        assert!(!previews_rendering(&other_ctx), "another context's harness is not held up by it");
        drop(rendering);
        assert!(!previews_rendering(&rendering_ctx), "the render is no longer pending once it ends");
    }
}

/// SDK export settings over the existing dialog draft. Measuring never mutates the live draft.
pub(super) fn export_body(app: &mut LightcraftApp, ui: &mut egui::Ui, _tokens: &Tokens, dialog: &mut super::Dialog) {
    let popup = craft::ui::runtime::overlay::top(ui.ctx())
        .and_then(|id| craft::ui::runtime::overlay::entry(ui.ctx(), id))
        .is_some_and(|entry| entry.rank == craft::ui::runtime::overlay::Rank::Popup);
    if popup && ui.is_enabled() && ui.input(|input| input.key_pressed(egui::Key::Escape)) {
        crate::widgets::take_escape(ui.ctx());
    }
    core::body(app, ui, dialog);
}

/// The Export dialog's watermark preview: the first exported photo, as wide as the dialog whatever
/// its shape, with the watermark drawn on it as the file will have it at size `resize` (`None` =
/// full size). On a worker thread, once per photo, catalog change and size step, the cached
/// thumbnail comes first (at once, a little soft) and then a render at the preview's own pixel size
/// replaces it. The watermark is redrawn on a copy only when it, the output size or the picture
/// changes, which is quick at this size, so the preview follows the sliders.
pub(super) fn watermark_preview(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    opts: &lightcraft_engine::export::ExportOptions,
    resize: Option<lightcraft_engine::export::Resize>,
    id: lightcraft_catalog::PhotoId,
) -> view::WatermarkPreview {
    use std::hash::{Hash, Hasher};
    // (pictures received so far: 1 the thumbnail, 2 the sharp render; the latest, or why none came)
    type Base = std::sync::Arc<std::sync::Mutex<(u8, Option<Result<lightcraft_raster::Rgba8, String>>)>>;
    type Shown = (u64, u8, lightcraft_engine::export::Watermark, usize, egui::TextureHandle);
    let Some(photo) = app.runtime().session().catalog.photo(id).cloned() else { return view::WatermarkPreview::None };
    let (base_id, shown_id) = (egui::Id::unique("export-wm-preview-base"), egui::Id::unique("export-wm-preview-shown"));
    // The measuring pass starts no render and publishes nothing, but takes the room the real pass
    // will: the picture last shown, at this width, or a line of text while none has come.
    if ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx()) {
        let width = ui.available_width();
        let height = match ui.ctx().data(|d| d.get_temp::<Shown>(shown_id)) {
            Some((.., tex)) => tex.size_vec2().y * width / tex.size_vec2().x.max(1.0),
            None => ui.text_style_height(&egui::TextStyle::Body),
        };
        return view::WatermarkPreview::Measure { height };
    }
    let Some(mut wm) = opts.watermark.clone() else { return view::WatermarkPreview::None };
    wm.expand_text(&photo, opts.rights.as_deref());
    let label = if !wm.image.trim().is_empty() {
        crate::i18n::tr("Watermark preview with graphic").to_owned()
    } else if wm.text.trim().is_empty() {
        crate::i18n::tr("Watermark preview without text for this photo").to_owned()
    } else {
        crate::i18n::tr_format!("Watermark preview with “{}”", wm.text.trim())
    };
    let (out_w, out_h) = lightcraft_engine::export::output_size(&photo, &lightcraft_engine::export::ExportOptions { resize, ..Default::default() });
    let export_short = out_w.min(out_h);
    // pixels across the dialog, in steps so a scroll bar or a point of layout doesn't re-render
    let step = 128.0;
    let px = ((ui.available_width() * ui.ctx().pixels_per_point() / step).ceil() * step).clamp(step, 2048.0) as usize;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (id, app.runtime().session().catalog.revision, px).hash(&mut h);
    let key = h.finish();
    let ctx = ui.ctx().clone();
    let base = match ctx.data(|d| d.get_temp::<(u64, Base)>(base_id)) {
        Some((k, base)) if k == key => base,
        _ => {
            let base: Base = Default::default();
            // the thumbnail, then as wide as the dialog (a tall photo up to three times that high)
            let (thumb, render) = {
                let session = app.runtime_mut().session_mut();
                (session.thumb_job(id, 512), session.render_job(id, px, px * 3, false, true))
            };
            let jobs: Vec<_> = [thumb, render].into_iter().flatten().collect();
            // the web build has no worker thread: a full render there would hold up the page
            #[cfg(target_arch = "wasm32")]
            let jobs: Vec<_> = jobs.into_iter().take(1).collect();
            if jobs.is_empty() {
                *base.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = (1, Some(Err("no such photo".into())));
            } else {
                let (out, repaint) = (base.clone(), ctx.clone());
                let rendering = PreviewRender::start(&ctx);
                let work = move || {
                    // (counted until the last picture is stored, or the thread never starts)
                    let _rendering = rendering;
                    for job in jobs {
                        // (a panic in the render is its failure: `RenderJob::run`)
                        let r = job.run().rendered.map(|r| r.image);
                        let mut got = out.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        // a failed sharp render keeps the thumbnail
                        if r.is_ok() || !matches!(got.1, Some(Ok(_))) {
                            *got = (got.0.saturating_add(1), Some(r));
                            repaint.request_repaint();
                        }
                    }
                };
                #[cfg(not(target_arch = "wasm32"))]
                if let Err(e) = std::thread::Builder::new().name("lc-watermark-preview".into()).spawn(work) {
                    log::warn!("watermark preview: {e}");
                }
                #[cfg(target_arch = "wasm32")]
                work();
            }
            ctx.data_mut(|d| d.insert_temp(base_id, (key, base.clone())));
            base
        }
    };
    let shown = ctx.data(|d| d.get_temp::<Shown>(shown_id));
    let stage = base.lock().unwrap_or_else(std::sync::PoisonError::into_inner).0;
    let tex = match shown {
        Some((k, g, w, s, tex)) if k == key && g == stage && w == wm && s == export_short => tex,
        _ => {
            let photo_px = match &base.lock().unwrap_or_else(std::sync::PoisonError::into_inner).1 {
                Some(Ok(img)) => Ok(img.clone()),
                Some(Err(e)) => Err(Some(e.clone())),
                None => Err(None),
            };
            let mut img = match photo_px {
                Ok(img) => img,
                Err(Some(detail)) => return view::WatermarkPreview::Unavailable { detail },
                Err(None) => return view::WatermarkPreview::Loading { detail: None },
            };
            lightcraft_engine::export::draw_watermark_preview(&mut img, &wm, export_short);
            // shown through the monitor profile like every other preview
            if let Some(d) = app.renderer.display()
                && let Err(e) = d.profile.from_srgb(&mut img)
            {
                log::warn!("display profile: {e}");
            }
            let color = std::sync::Arc::new(egui::ColorImage::from_rgba_unmultiplied([img.width, img.height], &img.as_bytes()));
            let tex = match shown {
                Some((.., mut tex)) => {
                    tex.set(color, egui::TextureOptions::LINEAR);
                    tex
                }
                None => ctx.load_texture("export-wm-preview", color, egui::TextureOptions::LINEAR),
            };
            ctx.data_mut(|d| d.insert_temp(shown_id, (key, stage, wm, export_short, tex.clone())));
            tex
        }
    };
    view::WatermarkPreview::Image { texture: tex.id(), size: tex.size_vec2(), label }
}

/// The note shown under Compression when a TIFF export uses LZW (none otherwise). The export
/// keeps LZW: some software reads only LZW TIFFs.
pub(crate) fn tiff_lzw_note(o: &lightcraft_engine::export::ExportOptions) -> Option<&'static str> {
    let note = lightcraft_workspace_runtime::dialogs::export::tiff_lzw_note(o)?;
    Some(if note == TIFF_LZW_NOTE_16 { TIFF_LZW_NOTE_16 } else { TIFF_LZW_NOTE })
}

/// [`tiff_lzw_note`] for an export preset's params: the hint on presets that write LZW TIFFs.
pub(crate) fn preset_lzw_note(params: &serde_json::Value) -> Option<&'static str> {
    tiff_lzw_note(&lightcraft_engine::export::ExportOptions::from_json(params))
}

/// The Export dialog's choices as `app.export` params (without the folder).
#[cfg(test)]
pub(super) fn export_dialog_params(
    opts: &lightcraft_engine::export::ExportOptions,
    full_size: bool,
    resize: &lightcraft_engine::export::Resize,
    limit_kb: u32,
) -> serde_json::Value {
    lightcraft_workspace_runtime::dialogs::export::dialog_params(opts, full_size, resize, limit_kb)
}

pub(super) fn labels(ctx: &egui::Context) -> Arc<Labels> {
    type Cached = (crate::i18n::Locale, Arc<Labels>);
    let language = crate::i18n::language();
    let key = egui::Id::unique("workspace-export-labels");
    if let Some((_, labels)) = ctx.data(|d| d.get_temp::<Cached>(key)).filter(|(old, _)| *old == language) {
        return labels;
    }
    let help = lightcraft_workspace_runtime::intake::template_help();
    let keys = lightcraft_workspace_ui::template::KEYS
        .iter()
        .copied()
        .chain(view::KEYS.iter().copied())
        .chain(help.tokens.iter().map(|token| token.meaning))
        .chain(help.directives.iter().map(|(_, meaning)| *meaning))
        .chain(help.notes.iter().copied());
    let formats = [
        ("{n} photo{}", crate::i18n::tr_format!("{n} photo{}", "{0}", n = "{n}")),
        ("Output {n}", crate::i18n::tr_format!("Output {n}", n = "{n}")),
        (
            "{time} · {photos} photos · {total} files",
            crate::i18n::tr_format!("{time} · {photos} photos · {total} files", time = "{time}", photos = "{photos}", total = "{total}"),
        ),
        (
            "Last run · {written} written · {verified} verified · {failed} failed",
            crate::i18n::tr_format!(
                "Last run · {written} written · {verified} verified · {failed} failed",
                written = "{written}",
                verified = "{verified}",
                failed = "{failed}"
            ),
        ),
        (
            "Unknown tag{s} {} stay{} as typed (see Tags)",
            crate::i18n::tr_format!("Unknown tag{s} {} stay{} as typed (see Tags)", "{0}", "{1}", s = "{s}"),
        ),
        ("Insert at the cursor (also written {})", crate::i18n::tr_format!("Insert at the cursor (also written {})", "{0}")),
        ("{{date:…}} directives: {}", crate::i18n::tr_format!("{{date:…}} directives: {}", "{0}")),
    ];
    let labels = Arc::new(Labels::new(keys.map(|key| (key, crate::i18n::tr(key).to_owned())).chain(formats)));
    ctx.data_mut(|d| d.insert_temp(key, (language, Arc::clone(&labels))));
    labels
}

pub(super) fn field_edges(ui: &egui::Ui) -> Option<lightcraft_workspace_ui::text_field::Edges> {
    crate::workspace::in_workspace(ui.ctx()).then(|| {
        let t = crate::theme::Tokens::get(ui.ctx());
        lightcraft_workspace_ui::text_field::Edges { accent: t.accent, dim: t.text_dim, border: t.button_border, divider: t.divider }
    })
}

// ------------------------------------------------------------------------------------------ dialog widgets

/// Two columns of settings-group checkboxes (Copy Settings, Create Preset) plus All / None.
#[cfg(test)]
pub(super) fn group_checklist(ui: &mut egui::Ui, tag: &str, groups: &mut Vec<String>) {
    view::group_checklist(ui, &labels(ui.ctx()), tag, groups);
}

/// Image Sizing: full size, or a resize mode and its value(s), don't enlarge, ppi.
#[cfg(test)]
pub(super) fn export_size(ui: &mut egui::Ui, full: &mut bool, r: &mut lightcraft_engine::export::Resize, ppi: &mut u16) {
    let measuring = ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx());
    let mut full_draft = *full;
    let mut resize_draft = lightcraft_workspace_runtime::dialogs::export::resize_from_engine(*r);
    let mut ppi_draft = *ppi;
    view::export_size(ui, &labels(ui.ctx()), &mut full_draft, &mut resize_draft, &mut ppi_draft);
    if !measuring {
        *full = full_draft;
        *r = lightcraft_workspace_runtime::dialogs::export::resize_to_engine(resize_draft);
        *ppi = ppi_draft;
    }
}

/// All nine positions supported by both the text and graphic watermark renderer.
/// Keep them in grid order so bottom-centre and edge-centre anchors are available in Export.
#[cfg(test)]
pub(super) const WM_POSITIONS: [(lightcraft_engine::export::Anchor, &str); 9] = {
    use lightcraft_engine::export::Anchor::*;
    [(TopLeft, "↖"), (Top, "↑"), (TopRight, "↗"), (Left, "←"), (Center, "•"), (Right, "→"), (BottomLeft, "↙"), (Bottom, "↓"), (BottomRight, "↘")]
};

#[cfg(test)]
mod watermark_position_tests {
    use super::WM_POSITIONS;
    use lightcraft_engine::export::Anchor;

    #[test]
    fn export_dialog_offers_every_rendered_anchor_exactly_once() {
        let anchors = [
            Anchor::TopLeft,
            Anchor::Top,
            Anchor::TopRight,
            Anchor::Left,
            Anchor::Center,
            Anchor::Right,
            Anchor::BottomLeft,
            Anchor::Bottom,
            Anchor::BottomRight,
        ];
        assert_eq!(WM_POSITIONS.len(), anchors.len());
        for anchor in anchors {
            assert_eq!(WM_POSITIONS.iter().filter(|(position, _)| *position == anchor).count(), 1);
        }
    }
}

#[cfg(test)]
mod tiff_lzw_note_tests {
    use std::time::Duration;

    use lightcraft_engine::export::{ExportFormat, ExportOptions, TiffCompression};
    use serde_json::json;

    use super::{TIFF_LZW_NOTE, TIFF_LZW_NOTE_16, export_dialog_params, preset_lzw_note, tiff_lzw_note};
    use crate::headless::Headless;
    use crate::state::Dialog;
    use crate::{LightcraftApp, Services};

    const T: Duration = Duration::from_secs(20);

    fn tiff(compression: TiffCompression, bit_depth: Option<u8>) -> ExportOptions {
        ExportOptions { format: ExportFormat::Tiff, tiff_compression: compression, bit_depth, ..Default::default() }
    }

    // Issue #2882: the note shows for LZW only, worded more strongly at 16 bit (TIFF's default depth)
    #[test]
    fn lzw_gets_a_note_stronger_at_16_bit() {
        assert_eq!(tiff_lzw_note(&tiff(TiffCompression::Lzw, None)), Some(TIFF_LZW_NOTE_16), "TIFF defaults to 16-bit");
        assert_eq!(tiff_lzw_note(&tiff(TiffCompression::Lzw, Some(16))), Some(TIFF_LZW_NOTE_16));
        assert_eq!(tiff_lzw_note(&tiff(TiffCompression::Lzw, Some(8))), Some(TIFF_LZW_NOTE));
        assert_eq!(tiff_lzw_note(&tiff(TiffCompression::Lzw, Some(32))), Some(TIFF_LZW_NOTE));
        for compression in [TiffCompression::None, TiffCompression::Deflate, TiffCompression::PackBits] {
            for depth in [None, Some(8), Some(16), Some(32)] {
                assert_eq!(tiff_lzw_note(&tiff(compression, depth)), None, "{compression:?} {depth:?}");
            }
        }
        // the setting only matters for TIFF: a JPEG preset that carries it gets no note
        let jpeg = ExportOptions { format: ExportFormat::Jpeg, tiff_compression: TiffCompression::Lzw, ..Default::default() };
        assert_eq!(tiff_lzw_note(&jpeg), None);
        assert!(TIFF_LZW_NOTE_16.contains("16 bit") && TIFF_LZW_NOTE.contains("other software needs LZW"));
    }

    // Presets that write LZW TIFFs carry the same hint; the built-in ones don't write LZW
    #[test]
    fn presets_with_lzw_get_the_same_hint() {
        assert_eq!(preset_lzw_note(&json!({"format": "tiff", "tiffCompression": "lzw"})), Some(TIFF_LZW_NOTE_16));
        assert_eq!(preset_lzw_note(&json!({"format": "tiff", "tiffCompression": "LZW", "bitDepth": 8})), Some(TIFF_LZW_NOTE));
        assert_eq!(preset_lzw_note(&json!({"format": "tiff", "tiffCompression": "zip"})), None);
        assert_eq!(preset_lzw_note(&json!({"format": "tiff"})), None, "ZIP is the default");
        for p in lightcraft_engine::export::builtin_presets() {
            assert_eq!(preset_lzw_note(&p.params), None, "{}", p.name);
        }
    }

    // The note never changes the choice: the dialog exports exactly the compression picked
    #[test]
    fn the_dialog_keeps_lzw_as_picked() {
        for depth in [None, Some(8), Some(16), Some(32)] {
            let o = tiff(TiffCompression::Lzw, depth);
            let params = export_dialog_params(&o, true, &Default::default(), 0);
            assert_eq!(ExportOptions::from_json(&params).tiff_compression, TiffCompression::Lzw, "{depth:?}: {params}");
        }
    }

    fn set(h: &mut Headless, compression: TiffCompression, bit_depth: Option<u8>) {
        if let Some(Dialog::Export { opts, .. }) = &mut h.app.ui.dialog {
            opts.format = ExportFormat::Tiff;
            opts.tiff_compression = compression;
            opts.bit_depth = bit_depth;
        } else {
            panic!("no Export dialog");
        }
        h.settle(T);
    }

    fn note_rect(h: &Headless) -> Option<egui::Rect> {
        h.app.widgets.iter().find(|(w, _)| w == "note:exportTiffLzw").map(|(_, r)| *r)
    }

    fn widget(h: &Headless, id: &str) -> egui::Rect {
        h.app.widgets.iter().find(|(w, _)| w == id).map(|(_, r)| *r).unwrap_or_else(|| panic!("no widget {id}"))
    }

    // Scenario: in the Export dialog, picking LZW for a TIFF shows the note under Compression; ZIP
    // and None show none, and the choice stays LZW
    #[test]
    fn export_dialog_shows_the_lzw_note_under_compression() {
        let services = Services { png: None, write_shared: Some(std::sync::Arc::new(|_: &str, _: &[u8]| Ok(()))), ..Default::default() };
        let app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), services);
        let mut h = Headless::new(app, [1600.0, 1000.0], 1.0);
        h.settle(T);
        let r = h.request("engine.execute", json!({"command": "dialog.export", "params": {}}), T);
        assert_eq!(r["ok"], true, "{r}");
        h.settle(T);
        for compression in [TiffCompression::Deflate, TiffCompression::None] {
            set(&mut h, compression, None);
            assert!(note_rect(&h).is_none(), "{compression:?} has no note");
        }
        for depth in [None, Some(8), Some(32)] {
            set(&mut h, TiffCompression::Lzw, depth);
            let note = note_rect(&h).unwrap_or_else(|| panic!("LZW at {depth:?} shows the note"));
            // under the Compression choice, inside the dialog
            assert!(note.top() >= widget(&h, "button:exportTiffCompression-1").bottom() - 1.0, "{note:?}");
            assert!(widget(&h, "dialog:window").contains_rect(note), "{note:?}");
            let Some(Dialog::Export { opts, .. }) = &h.app.ui.dialog else { panic!("dialog closed") };
            assert_eq!(opts.tiff_compression, TiffCompression::Lzw, "the note leaves the choice alone");
        }
        set(&mut h, TiffCompression::Deflate, None);
        assert!(note_rect(&h).is_none(), "back to ZIP: the note goes");
    }
}

pub(super) fn variants(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    dir: &mut String,
    variants: &mut Vec<lightcraft_engine::export::variants::Variant>,
    set_name: &mut String,
) {
    use lightcraft_workspace_api::dialogs::export as api;
    let measuring = ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx());
    let sets: Vec<api::VariantSet> =
        app.runtime().session().export_sets.iter().map(lightcraft_workspace_runtime::dialogs::export::variant_set_from_engine).collect();
    let mut draft = api::ExportVariantsDraft {
        dir: dir.clone(),
        variants: variants.iter().map(lightcraft_workspace_runtime::dialogs::export::variant_from_engine).collect(),
        set_name: set_name.clone(),
    };
    let error = lightcraft_workspace_runtime::dialogs::export::validate_variants(&draft.variants).err();
    let help = lightcraft_workspace_runtime::intake::template_help();
    let info = view::ExportInfo {
        selected_count: 0,
        folder_picker: app.services.pick_folder.is_some(),
        graphic_picker: false,
        subfolder_warning: None,
        template_help: help,
        unknown_tokens: &[],
        workspace: Default::default(),
        field_edges: field_edges(ui),
    };
    let mut host = core::Host { app, photos: None, refresh: false, ctx: ui.ctx().clone() };
    let labels = labels(ui.ctx());
    view::variants(ui, &labels, &mut draft, &sets, error.as_deref(), &info, &mut host);
    if !measuring {
        *dir = draft.dir;
        *variants = draft.variants.into_iter().map(|variant| lightcraft_workspace_runtime::dialogs::export::variant_to_engine(&variant)).collect();
        *set_name = draft.set_name;
    }
}

pub(super) fn history(app: &mut LightcraftApp, ui: &mut egui::Ui, records: &serde_json::Value) {
    let Some(history) = lightcraft_workspace_runtime::dialogs::export::history(records) else { return };
    let running = app.runtime().session().activity.any_of(&["export", "multiExport"]);
    let labels = labels(ui.ctx());
    let ctx = ui.ctx().clone();
    let mut resume = |job: &lightcraft_workspace_api::dialogs::export::ExportJob| {
        let params = lightcraft_workspace_runtime::dialogs::export::resume_params(job);
        if let Err(error) = app.run("app.export", params) {
            app.toast_error(&ctx, error);
        }
    };
    view::history(ui, &labels, &history, running, &mut resume);
}

#[cfg(test)]
#[path = "export/size_controls_flow_tests.rs"]
mod size_controls_flow_tests;

#[cfg(test)]
#[path = "settings_group_checklist_flow_tests.rs"]
mod settings_group_checklist_flow_tests;

#[cfg(test)]
mod adapter_tests {
    use lightcraft_engine::export::{Resize, ResizeMode};

    use super::export_size;
    use crate::headless::HeadlessView;

    #[test]
    fn export_size_adapter_roundtrips_engine_resize_and_skips_writes_when_measuring() {
        let view = HeadlessView::new();
        let expected = Resize { mode: ResizeMode::WidthHeight, value: 1080.0, height: 1350, dont_enlarge: false };
        let mut output = view.ctx.run_ui(HeadlessView::raw_input(egui::vec2(720.0, 900.0), 1.0, 0.0, vec![]), |ui| {
            let mut full = false;
            let mut resize = expected;
            let mut ppi = 300;
            export_size(ui, &mut full, &mut resize, &mut ppi);
            assert_eq!((full, resize, ppi), (false, expected, 300));
        });
        output.textures_delta.clear();
        let mut full = true;
        let mut resize = expected;
        let mut ppi = 300;
        let mut output = view.ctx.run_ui(HeadlessView::raw_input(egui::vec2(720.0, 900.0), 1.0, 0.0, vec![]), |ui| {
            let ctx = ui.ctx().clone();
            let mut sizing = ui.new_child(egui::UiBuilder::new().max_rect(ui.available_rect_before_wrap()).sizing_pass().invisible());
            craft::ui::runtime::measure::run(&ctx, || export_size(&mut sizing, &mut full, &mut resize, &mut ppi));
        });
        output.textures_delta.clear();
        assert_eq!((full, resize, ppi), (true, expected, 300));
    }
}
