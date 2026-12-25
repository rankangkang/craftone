//! Headless Core Dialog views: Export, Slideshow Export, Rename (photo/person/keyword), and Auto-Cull.

use std::collections::HashSet;

use craft::ui::contract::Entry;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::dialogs::{
    credits as credits_api,
    cull::CullSettings,
    export as api, faces as faces_api, import as import_api, keymap as keymap_api, keyword_set as keyword_api,
    lightroom_destination as lightroom_api, merge as merge_api,
    rename::{BLOCK_EMPTY, PersonRenamePlan, RenamePreviewRow},
    rules_editor as rules_api, sam_model as sam_api,
    slideshow_export::{ExportSettings, Format},
    updates as updates_api,
};
use lightcraft_workspace_api::files::{CheckedFile, ImportDraft, NameExample, Number, Placement, SourceSummary, TemplateHelp, TemplateToken};
use lightcraft_workspace_ui::album_picker::AlbumEntry;
use lightcraft_workspace_ui::dialogs::{
    credits as credits_view, cull, export, faces as faces_view, import as import_view, keymap as keymap_view, keyword_set as keyword_view,
    lightroom_destination as lightroom_view, merge as merge_view, rename, rules_editor as rules_view, sam_model as sam_view, slideshow_export,
    updates as updates_view,
};
use lightcraft_workspace_ui::labels::Labels;
use lightcraft_workspace_ui::registry;
use lightcraft_workspace_ui::text::LabelsText;

use super::import_forms::setup;

fn rect_at(rects: &[(String, Rect)], id: &str) -> Rect {
    rects
        .iter()
        .find_map(|(name, rect)| (name == id).then_some(*rect))
        .unwrap_or_else(|| panic!("missing widget {id}; have {:?}", rects.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>()))
}

fn has_rect(rects: &[(String, Rect)], id: &str) -> bool {
    rects.iter().any(|(name, _)| name == id)
}

fn pointer<S>(h: &mut Harness<'_, S>, at: Pos2, pressed: bool) {
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

fn click_at<S>(h: &mut Harness<'_, S>, at: Pos2) {
    pointer(h, at, true);
    pointer(h, at, false);
    h.run_steps(1);
}

trait HasRects {
    fn rects(&self) -> &[(String, Rect)];
}

fn click_id<S: HasRects>(h: &mut Harness<'_, S>, id: &str) {
    let at = rect_at(h.state().rects(), id).center();
    click_at(h, at);
}

fn select_all<S>(h: &mut Harness<'_, S>) {
    h.key_press_modifiers(Modifiers { ctrl: true, command: true, ..Modifiers::NONE }, Key::A);
    h.run_steps(2);
}

fn replace_text_at<S>(h: &mut Harness<'_, S>, at: Pos2, text: &str) {
    click_at(h, at);
    h.run_steps(2);
    select_all(h);
    h.event(Event::Text(text.to_owned()));
    h.run_steps(2);
}

fn template_help() -> &'static TemplateHelp {
    static HELP: std::sync::OnceLock<TemplateHelp> = std::sync::OnceLock::new();
    HELP.get_or_init(|| TemplateHelp {
        tokens: vec![
            TemplateToken { tag: "{name}", meaning: "File name without extension", aliases: &[], example: "IMG_0042".into() },
            TemplateToken { tag: "{date}", meaning: "Capture date", aliases: &[], example: "20260114".into() },
        ],
        directives: &[],
        notes: &[],
    })
}

// --------------------------------------------------------------------------------- Export

#[derive(Clone, Copy, PartialEq, Eq)]
enum ExportMode {
    Classic,
    Workspace,
}

#[derive(Default)]
struct TestHost {
    calls: Vec<String>,
    presets: Vec<api::ExportPresetEntry>,
    preset: Option<api::ExportOptions>,
    folder: Option<String>,
    graphic: Option<String>,
    names: Vec<NameExample>,
    preflight: Option<export::PreflightState>,
    last: Option<api::LastExportView>,
}

impl export::ExportHost for TestHost {
    fn presets(&self) -> Vec<api::ExportPresetEntry> {
        self.presets.clone()
    }
    fn load_preset(&mut self, name: &str) -> Option<api::ExportOptions> {
        self.calls.push(format!("load:{name}"));
        self.preset.clone()
    }
    fn pick_folder(&mut self) -> Option<String> {
        self.calls.push("pickFolder".into());
        self.folder.clone()
    }
    fn pick_graphic(&mut self) -> Option<String> {
        self.calls.push("pickGraphic".into());
        self.graphic.clone()
    }
    fn save_preset(&mut self, name: &str, draft: &api::ExportDraft) -> bool {
        self.calls.push(format!("savePreset:{name}:{}", draft.options.naming));
        true
    }
    fn save_output_set(&mut self, name: &str, variants: &[api::Variant], replace: bool) -> bool {
        self.calls.push(format!("saveSet:{name}:{replace}:{}", variants.len()));
        true
    }
    fn delete_output_set(&mut self, name: &str) -> bool {
        self.calls.push(format!("deleteSet:{name}"));
        true
    }
    fn naming_examples(&mut self, _draft: &api::ExportDraft) -> Vec<NameExample> {
        self.calls.push("examples".into());
        self.names.clone()
    }
    fn preflight(&mut self, _ui: &egui::Ui, _draft: &api::ExportDraft) -> export::PreflightState {
        self.calls.push("preflight".into());
        self.preflight.clone().unwrap_or(export::PreflightState::Loading)
    }
    fn refresh_preflight(&mut self) {
        self.calls.push("refreshPreflight".into());
    }
    fn last_export(&mut self) -> Option<api::LastExportView> {
        self.calls.push("lastExport".into());
        self.last.clone()
    }
    fn watermark_preview(&mut self, ui: &mut egui::Ui, _options: &api::ExportOptions, _resize: Option<api::Resize>) -> export::WatermarkPreview {
        if ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx()) {
            return export::WatermarkPreview::Measure { height: 96.0 };
        }
        self.calls.push("watermarkPreview".into());
        export::WatermarkPreview::Image {
            texture: egui::TextureId::User(1),
            size: vec2(ui.available_width().max(1.0), 96.0),
            label: "Watermark preview".into(),
        }
    }
}

struct ExportUi {
    mode: ExportMode,
    draft: api::ExportDraft,
    host: TestHost,
    selected_count: usize,
    workspace: api::ExportWorkspaceInfo,
    warning: Option<String>,
    unknown: Vec<String>,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, lightcraft_workspace_ui::registry::WidgetHit)>,
}

impl HasRects for ExportUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
}

fn export_harness(mode: ExportMode, mut state: ExportUi) -> Harness<'static, ExportUi> {
    state.mode = mode;
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(1300., 1800.)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut ExportUi| {
            let _ = registry::take_registries(ui.ctx());
            let ExportUi { mode, draft, host, selected_count, workspace, warning, unknown, rects, hits } = state;
            let info = export::ExportInfo {
                selected_count: *selected_count,
                folder_picker: true,
                graphic_picker: true,
                subfolder_warning: warning.as_deref(),
                template_help: template_help(),
                unknown_tokens: unknown,
                workspace: workspace.clone(),
                field_edges: None,
            };
            match mode {
                ExportMode::Classic => export::body(ui, &Labels::default(), draft, &info, host),
                ExportMode::Workspace => export::workspace(ui, &Labels::default(), draft, &info, host),
            }
            let (next_rects, next_hits) = registry::take_registries(ui.ctx());
            *rects = next_rects;
            *hits = next_hits;
        },
        state,
    )
}

fn classic_export_ui() -> ExportUi {
    let mut host = TestHost {
        folder: Some("/picked".into()),
        graphic: Some("/logo.png".into()),
        presets: vec![
            api::ExportPresetEntry { name: "JPEG (Small)".into(), label: "JPEG (Small)".into(), builtin: true, lzw_note: None },
            api::ExportPresetEntry { name: "Print TIFF".into(), label: "Print TIFF".into(), builtin: false, lzw_note: Some(api::TIFF_LZW_NOTE_16) },
        ],
        ..Default::default()
    };
    host.preset = Some(api::ExportOptions {
        format: api::ExportFormat::Tiff,
        tiff_compression: api::TiffCompression::Lzw,
        resize: Some(api::Resize::long_edge(1600)),
        limit_kb: Some(250),
        ..Default::default()
    });
    ExportUi {
        mode: ExportMode::Classic,
        draft: api::ExportDraft { dir: "/out".into(), ..Default::default() },
        host,
        selected_count: 2,
        workspace: api::ExportWorkspaceInfo::default(),
        warning: None,
        unknown: Vec::new(),
        rects: Vec::new(),
        hits: Vec::new(),
    }
}

#[test]
fn classic_export_loads_presets_changes_format_and_keeps_host_callbacks_boundaried() {
    let mut h = export_harness(ExportMode::Classic, classic_export_ui());
    h.run_steps(3);
    h.get_by_label("2 photos");
    assert!(has_rect(&h.state().rects, "combo:exportPreset"));
    assert!(has_rect(&h.state().rects, "field:exportNaming"));
    assert!(has_rect(&h.state().rects, "button:exportChooseFolder"));
    assert!(has_rect(&h.state().rects, "check:exportWatermark"));

    click_id(&mut h, "combo:exportPreset");
    h.get_by_label("Print TIFF").click();
    h.run_steps(3);
    let loaded = &h.state().draft;
    assert_eq!(loaded.options.format, api::ExportFormat::Tiff);
    assert_eq!(loaded.options.tiff_compression, api::TiffCompression::Lzw);
    assert_eq!(loaded.resize.mode, api::ResizeMode::LongEdge);
    assert_eq!(loaded.resize.value, 1600.0);
    assert_eq!(loaded.limit_kb, 250);
    assert!(h.state().host.calls.iter().any(|call| call == "load:Print TIFF"));
    assert!(has_rect(&h.state().rects, "note:exportTiffLzw"));
    h.get_by_label(api::TIFF_LZW_NOTE_16);

    click_id(&mut h, "dropdown:exportFormat");
    click_id(&mut h, "exportFormat:png");
    assert_eq!(h.state().draft.options.format, api::ExportFormat::Png);
    assert_eq!(h.state().draft.options.bit_depth, Some(8));
    assert!(has_rect(&h.state().rects, "button:exportBitDepth-1"));
    assert!(!has_rect(&h.state().rects, "note:exportTiffLzw"));

    h.get_by_label("Full size").focus();
    h.run_steps(2);
    h.key_press(Key::Space);
    h.run_steps(3);
    assert!(h.state().draft.full_size, "Space on the focused Full size checkbox edits the draft");

    let naming = rect_at(&h.state().rects, "field:exportNaming").center();
    replace_text_at(&mut h, naming, "Trip-{seq}");
    h.run_steps(2);
    assert_eq!(h.state().draft.options.naming, "Trip-{seq}");
    h.run_steps(2);
    assert!(h.ctx.memory(|memory| memory.has_focus(egui::Id::unique("export-naming"))), "the template field keeps its raw caret id across frames");

    click_id(&mut h, "button:exportChooseFolder");
    assert_eq!(h.state().draft.dir, "/picked");
    assert!(h.state().host.calls.iter().any(|call| call == "pickFolder"));

    let preset_name = rect_at(&h.state().rects, "field:exportPresetName").center();
    replace_text_at(&mut h, preset_name, "Proof");
    h.run_steps(2);
    click_id(&mut h, "button:exportSavePreset");
    assert!(h.state().draft.preset_name.is_empty(), "a saved preset clears the name field");
    assert!(h.state().host.calls.iter().any(|call| call == "savePreset:Proof:Trip-{seq}"));

    click_id(&mut h, "check:exportWatermark");
    h.run_steps(3);
    assert!(h.state().draft.options.watermark.is_some());
    assert!(h.state().host.calls.iter().any(|call| call == "watermarkPreview"));
}

fn workspace_export_ui() -> ExportUi {
    let rows = vec![
        CheckedFile { source_name: "a.CR3".into(), path: "/out/a.jpg".into(), action: Placement::Write },
        CheckedFile { source_name: "b.CR3".into(), path: "/out/b.jpg".into(), action: Placement::Skip },
        CheckedFile { source_name: "c.CR3".into(), path: "/out/c.jpg".into(), action: Placement::Error("offline".into()) },
        CheckedFile { source_name: "d.CR3".into(), path: "/out/d.jpg".into(), action: Placement::Renumber },
        CheckedFile { source_name: "e.CR3".into(), path: "/out/e.jpg".into(), action: Placement::Replace },
    ];
    let mut host = TestHost {
        names: vec![
            NameExample { index: 0, source: "a.CR3".into(), destination: "/out/same.jpg".into() },
            NameExample { index: 1, source: "b.CR3".into(), destination: "/out/same.jpg".into() },
        ],
        preflight: Some(export::PreflightState::Ready { review: api::PreflightReview::new(rows), key: 42 }),
        last: Some(api::LastExportView {
            batch: 3,
            error: None,
            cancelled: false,
            apple_photos_note: Some("2 added to Apple Photos".into()),
            files: true,
            rows: vec![
                api::LastExportRow {
                    index: 0,
                    status: api::ExportRowStatus::Written,
                    name: Some("a.jpg".into()),
                    path: "/out/a.jpg".into(),
                    error: None,
                },
                api::LastExportRow {
                    index: 1,
                    status: api::ExportRowStatus::Skipped,
                    name: Some("b.jpg".into()),
                    path: "/out/b.jpg".into(),
                    error: None,
                },
                api::LastExportRow {
                    index: 2,
                    status: api::ExportRowStatus::Error,
                    name: Some("c.jpg".into()),
                    path: String::new(),
                    error: Some("disk full".into()),
                },
            ],
            groups: [vec![2], vec![1], vec![0]],
        }),
        ..Default::default()
    };
    host.presets = vec![api::ExportPresetEntry { name: "Print".into(), label: "Print".into(), builtin: true, lzw_note: None }];
    ExportUi {
        mode: ExportMode::Workspace,
        draft: api::ExportDraft { dir: "/out".into(), ..Default::default() },
        host,
        selected_count: 2,
        workspace: api::ExportWorkspaceInfo {
            summary: "2 photos".into(),
            extension: "JPG".into(),
            output_size: Some((2048, 1365)),
            file_name: Some("IMG_0042.CR3".into()),
            preview_only: Some("Preview only · 1 selected photos use an embedded preview for export.".into()),
            has_last_export: true,
        },
        warning: None,
        unknown: Vec::new(),
        rects: Vec::new(),
        hits: Vec::new(),
    }
}

#[test]
fn craftone_export_pages_use_host_examples_preflight_and_last_batch() {
    let mut h = export_harness(ExportMode::Workspace, workspace_export_ui());
    h.run_steps(3);
    for label in ["2 photos", "JPG", "2048 × 1365", "IMG_0042.CR3", "Preview only · 1 selected photos use an embedded preview for export."] {
        h.get_by_label(label);
    }
    assert!(has_rect(&h.state().rects, "workspace:exportPage:3"));
    assert!(has_rect(&h.state().rects, "workspace:exportPage:5"));
    assert!(has_rect(&h.state().rects, "workspace:lastExport"));

    click_id(&mut h, "workspace:exportPage:3");
    h.run_steps(3);
    assert!(has_rect(&h.state().rects, "field:exportNaming"));
    assert!(has_rect(&h.state().rects, "exportNameExample:0"));
    assert!(has_rect(&h.state().rects, "exportNameExample:1"));
    h.get_by_label("These examples include duplicate names. Add {seq} for a sequence number.");
    assert!(h.state().host.calls.iter().any(|call| call == "examples"));

    click_id(&mut h, "workspace:exportPage:5");
    h.run_steps(3);
    assert!(has_rect(&h.state().rects, "exportCheck:0"));
    assert!(has_rect(&h.state().rects, "exportCheck:4"));
    assert!(h.state().host.calls.iter().any(|call| call == "preflight"));
    let before = h.state().host.calls.iter().filter(|call| call.as_str() == "preflight").count();
    click_id(&mut h, "button:checkFilter:4");
    h.run_steps(3);
    assert!(has_rect(&h.state().rects, "exportCheck:2"), "Errors keeps only the offline row");
    assert!(!has_rect(&h.state().rects, "exportCheck:0"));
    click_id(&mut h, "button:refreshCheck");
    h.run_steps(3);
    assert!(h.state().host.calls.iter().any(|call| call == "refreshPreflight"));
    assert!(h.state().host.calls.iter().filter(|call| call.as_str() == "preflight").count() > before, "Refresh asks the host to check again");

    click_id(&mut h, "workspace:exportPage:6");
    h.run_steps(3);
    h.get_by_label("2 added to Apple Photos");
    assert!(has_rect(&h.state().rects, "exportResult:file:2"));
    h.get_by_label("c.jpg — disk full");
    click_id(&mut h, "button:exportResult:2");
    h.run_steps(3);
    assert!(has_rect(&h.state().rects, "exportResult:file:0"));
    assert!(!has_rect(&h.state().rects, "exportResult:file:2"));
    assert!(h.state().host.calls.iter().any(|call| call == "lastExport"));
}

// --------------------------------------------------------------------------------- Slideshow export

struct SlideshowUi {
    settings: ExportSettings,
    summary: String,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, lightcraft_workspace_ui::registry::WidgetHit)>,
}

fn slideshow_harness() -> Harness<'static, SlideshowUi> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(900., 700.)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut SlideshowUi| {
            let _ = registry::take_registries(ui.ctx());
            slideshow_export::body(ui, &Labels::default(), &mut state.settings, &state.summary);
            let (rects, hits) = registry::take_registries(ui.ctx());
            state.rects = rects;
            state.hits = hits;
        },
        SlideshowUi { settings: ExportSettings::default(), summary: "2 photos · 4 slides · 0:12".into(), rects: Vec::new(), hits: Vec::new() },
    )
}

impl HasRects for SlideshowUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
}

#[test]
fn slideshow_export_formats_defaults_quality_and_keyboard_draft_roundtrip() {
    let mut h = slideshow_harness();
    h.run_steps(3);
    h.get_by_label("2 photos · 4 slides · 0:12");
    assert_eq!(h.state().settings.format, Format::Pdf);
    assert!(has_rect(&h.state().rects, "check:slideshowExportFullScreen"));

    click_id(&mut h, "check:slideshowExportFullScreen");
    assert!(!h.state().settings.full_screen);
    click_id(&mut h, "button:slideshowExportSize-2");
    assert_eq!(h.state().settings.size, 3840);
    click_id(&mut h, "button:slideshowExportFormat-2");
    assert_eq!(h.state().settings.format, Format::Video);
    assert_eq!((h.state().settings.size, h.state().settings.quality, h.state().settings.fps), (720, 75, 30));
    assert!(!h.state().settings.full_screen, "format changes preserve the PDF full-screen preference");
    assert!(has_rect(&h.state().rects, "button:slideshowExportFps-0"));
    assert!(has_rect(&h.state().rects, "button:slideshowExportContainer-1"));
    assert!(!has_rect(&h.state().rects, "check:slideshowExportFullScreen"));

    click_id(&mut h, "button:slideshowExportSize-1");
    click_id(&mut h, "button:slideshowExportFps-0");
    click_id(&mut h, "button:slideshowExportContainer-1");
    assert_eq!((h.state().settings.size, h.state().settings.fps, h.state().settings.container.as_str()), (1080, 24, "webm"));

    let quality = rect_at(&h.state().rects, "sliderValue:slideshowExportQuality").center();
    replace_text_at(&mut h, quality, "37");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().settings.quality, 37);

    // Arrow keys + Space on the focused radio preserve the framework roving selection.
    click_id(&mut h, "button:slideshowExportFormat-2");
    let focus = h.state().hits.iter().find(|(id, _)| id == "button:slideshowExportFormat-2").unwrap().1.id;
    assert!(craft::ui::runtime::focus::request(&h.ctx, craft::ui::runtime::focus::FocusTarget::Id(focus)));
    h.run_steps(2);
    h.key_press(Key::ArrowLeft);
    h.key_press(Key::Space);
    h.run_steps(3);
    assert_eq!(h.state().settings.format, Format::Jpeg);
    assert_eq!((h.state().settings.size, h.state().settings.quality), (1920, 90));
}

// --------------------------------------------------------------------------------- Auto-Cull

struct CullUi {
    settings: CullSettings,
    selected: usize,
    visible: usize,
    rects: Vec<(String, Rect)>,
}

fn cull_harness() -> Harness<'static, CullUi> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(900., 1000.)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut CullUi| {
            let _ = registry::take_registries(ui.ctx());
            cull::body(ui, &Labels::default(), None, craft::theme::Mode::Dark, &mut state.settings, state.selected, state.visible);
            state.rects = registry::take_registries(ui.ctx()).0;
        },
        CullUi { settings: CullSettings::default(), selected: 3, visible: 7, rects: Vec::new() },
    )
}

impl HasRects for CullUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
}

#[test]
fn cull_view_keeps_exact_gap_and_similarity_entries_with_keyboard_draft_semantics() {
    let mut h = cull_harness();
    h.run_steps(3);
    h.get_by_label("Scores the 3 selected photos for focus and exposure and finds similar shots taken within seconds of each other (bursts).");
    h.get_by_label("Pick the sharpest photo of each burst").focus();
    h.run_steps(2);
    h.key_press(Key::Space);
    h.run_steps(2);
    assert!(!h.state().settings.pick_best);
    assert!(h.get_by_label("Pick the sharpest photo of each burst").is_focused());

    let gap = rect_at(&h.state().rects, "value:cullGap").center();
    replace_text_at(&mut h, gap, "1 h");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().settings.burst_gap, 3600.0, "the typed gap past the 600 s track is kept");

    let gap = rect_at(&h.state().rects, "value:cullGap").center();
    replace_text_at(&mut h, gap, "2 h");
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert_eq!(h.state().settings.burst_gap, 3600.0, "Esc restores the prior gap");

    let gap = rect_at(&h.state().rects, "value:cullGap").center();
    replace_text_at(&mut h, gap, "not a time");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().settings.burst_gap, 3600.0, "an unreadable gap leaves the value alone");

    let similarity = rect_at(&h.state().rects, "value:field:cullSimilar").center();
    replace_text_at(&mut h, similarity, "0.55");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!((h.state().settings.similarity - 0.55).abs() < 0.001, "exact similarity below the 0.70 slider floor is kept");

    let reject = rect_at(&h.state().rects, "value:field:cullReject").center();
    replace_text_at(&mut h, reject, "42");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().settings.reject_below, 42.0);
    h.get_by_label("Blurry photos below the score are flagged as rejects.");

    click_id(&mut h, "check:cullResetBursts");
    assert!(h.state().settings.reset_bursts);
    h.state_mut().selected = 1;
    h.run_steps(3);
    h.get_by_label("Scores the 7 photos in view for focus and exposure and finds similar shots taken within seconds of each other (bursts).");
    assert!(!h.state().settings.pick_best && h.state().settings.reset_bursts);
}

// --------------------------------------------------------------------------------- Rename

struct RenameUi {
    template: String,
    start: u32,
    selected: usize,
    total: usize,
    preview: Option<Vec<RenamePreviewRow>>,
    unknown: Vec<String>,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, lightcraft_workspace_ui::registry::WidgetHit)>,
}

impl HasRects for RenameUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
}

fn rename_harness(state: RenameUi) -> Harness<'static, RenameUi> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(900.0, 1100.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut RenameUi| {
            let _ = registry::take_registries(ui.ctx());
            let RenameUi { template, start, selected, total, preview, unknown, rects, hits } = state;
            let info =
                rename::Body { selected: *selected, total: *total, preview: preview.as_deref(), help: template_help(), unknown, field_edges: None };
            rename::body(ui, &Labels::default(), template, start, info);
            let (next_rects, next_hits) = registry::take_registries(ui.ctx());
            *rects = next_rects;
            *hits = next_hits;
        },
        state,
    )
}

#[test]
fn rename_batch_presets_template_tags_start_and_preview_draft_roundtrip() {
    let preview = vec![
        RenamePreviewRow { id: 1, from: "IMG_0042.CR3".into(), to: "Trip-005.CR3".into() },
        RenamePreviewRow { id: 2, from: "IMG_0099.JPG".into(), to: "Trip-006.JPG".into() },
    ];
    let mut h = rename_harness(RenameUi {
        template: "{name}".into(),
        start: 5,
        selected: 2,
        total: 8,
        preview: Some(preview),
        unknown: vec!["{bogus}".into()],
        rects: Vec::new(),
        hits: Vec::new(),
    });
    h.run_steps(3);
    h.get_by_label("2 photos");
    h.get_by_label("IMG_0042.CR3");
    h.get_by_label("IMG_0099.JPG");
    h.get_by_label("… and 2 more");
    h.get_by_label("Unknown tag {bogus} stays as typed (see Tags)");
    assert!(has_rect(&h.state().rects, "button:renamePreset-3"));
    assert!(has_rect(&h.state().rects, "field:renameTemplate"));
    assert!(has_rect(&h.state().rects, "field:renameStart"));

    click_id(&mut h, "button:renamePreset-3");
    h.run_steps(2);
    assert_eq!(h.state().template, "Photo-{seq:3}");
    click_id(&mut h, "button:renameTemplateTags");
    h.run_steps(2);
    assert!(has_rect(&h.state().rects, "button:renameTemplateTag-0"));
    let edit_id = egui::Id::unique("rename-template");
    let text_id = lightcraft_workspace_ui::text_field::text_id(edit_id);
    let mut edit = egui::text_edit::TextEditState::default();
    edit.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(0))));
    edit.store(&h.ctx, text_id);
    click_id(&mut h, "button:renameTemplateTag-0");
    h.run_steps(2);
    assert_eq!(h.state().template, "{name}Photo-{seq:3}", "a tag inserts at the template caret");

    let template_at = rect_at(&h.state().rects, "field:renameTemplate").center();
    replace_text_at(&mut h, template_at, "Trip-{seq:3}");
    h.run_steps(2);
    assert_eq!(h.state().template, "Trip-{seq:3}");
    assert!(lightcraft_workspace_ui::text_field::has_focus_id(&h.ctx, edit_id), "typing in the template keeps its raw edit id focused across frames");

    let start_at = rect_at(&h.state().rects, "field:renameStart").center();
    replace_text_at(&mut h, start_at, "42");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().start, 42, "Return commits the number field without clearing the template");
}

struct PersonRenameUi {
    to: String,
    merge: bool,
    submitted: bool,
    rects: Vec<(String, Rect)>,
}

impl HasRects for PersonRenameUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
}

fn person_rename_harness() -> Harness<'static, PersonRenameUi> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(900.0, 700.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut PersonRenameUi| {
            let _ = registry::take_registries(ui.ctx());
            let PersonRenameUi { to, merge, submitted, rects } = state;
            let outcome = rename::person_body(ui, &Labels::default(), None, to, merge, |draft| {
                let trimmed = draft.trim();
                if trimmed.is_empty() {
                    PersonRenamePlan { faces: 2, needs_merge: false, block: Some(BLOCK_EMPTY) }
                } else {
                    PersonRenamePlan { faces: 2, needs_merge: trimmed == "Bea", block: None }
                }
            });
            if outcome.submitted && outcome.plan.block.is_none() && (!outcome.plan.needs_merge || *merge) {
                *submitted = true;
            }
            *rects = registry::take_registries(ui.ctx()).0;
        },
        PersonRenameUi { to: "Jane".into(), merge: false, submitted: false, rects: Vec::new() },
    )
}

#[test]
fn person_rename_recomputes_plan_requires_merge_confirmation_and_submits_on_enter() {
    let mut h = person_rename_harness();
    h.run_steps(3);
    h.get_by_label("Renames 2 faces across the library. The files are not changed.");
    assert!(!has_rect(&h.state().rects, "check:personMerge"));

    let field = rect_at(&h.state().rects, "field:personName").center();
    replace_text_at(&mut h, field, "Bea");
    h.run_steps(3);
    h.get_by_label("“Bea” is already a person. Combining them makes one person; Undo separates them again.");
    assert!(has_rect(&h.state().rects, "check:personMerge"));
    assert!(!h.state().merge);

    let field = rect_at(&h.state().rects, "field:personName").center();
    click_at(&mut h, field);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(!h.state().submitted, "Enter on a merge does nothing until the combine checkbox is ticked");

    click_id(&mut h, "check:personMerge");
    h.run_steps(2);
    assert!(h.state().merge);
    let field = rect_at(&h.state().rects, "field:personName").center();
    click_at(&mut h, field);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(h.state().submitted);

    h.state_mut().submitted = false;
    let field = rect_at(&h.state().rects, "field:personName").center();
    replace_text_at(&mut h, field, " ");
    h.run_steps(3);
    h.get_by_label(BLOCK_EMPTY);
    assert!(!has_rect(&h.state().rects, "check:personMerge"));
    assert!(!h.state().merge, "a name that no longer merges clears the merge confirmation");
}

struct KeywordRenameUi {
    to: String,
    submitted: bool,
    rects: Vec<(String, Rect)>,
}

impl HasRects for KeywordRenameUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
}

#[test]
fn keyword_rename_keeps_draft_text_and_returns_submission_on_enter() {
    let mut h =
        Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(900.0, 500.0)).with_step_dt(1.0 / 60.0).build_ui_state(
            |ui, state: &mut KeywordRenameUi| {
                let _ = registry::take_registries(ui.ctx());
                let KeywordRenameUi { to, submitted, rects } = state;
                *submitted |= rename::keyword_body(ui, &Labels::default(), None, to, "holiday", 2);
                *rects = registry::take_registries(ui.ctx()).0;
            },
            KeywordRenameUi { to: "holiday".into(), submitted: false, rects: Vec::new() },
        );
    h.run_steps(3);
    h.get_by_label("Renames “holiday” on 2 photos (keywords below it too). Use | for levels, e.g. Travel|Italy. An existing name merges the two.");
    assert!(has_rect(&h.state().rects, "field:keywordName"));
    let field = rect_at(&h.state().rects, "field:keywordName").center();
    replace_text_at(&mut h, field, "travel");
    h.run_steps(2);
    assert_eq!(h.state().to, "travel");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(h.state().submitted, "Enter submits the keyword draft");
}

// --------------------------------------------------------------------------------- Purity

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Pass {
    #[default]
    Real,
    Sizing,
    Measure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PurityView {
    ExportClassic,
    ExportWorkspace,
    Slideshow,
    Rename,
    Person,
    Keyword,
    Cull,
}

struct PurityUi {
    view: PurityView,
    pass: Pass,
    export: api::ExportDraft,
    export_host: TestHost,
    slideshow: ExportSettings,
    rename_template: String,
    rename_start: u32,
    rename_preview: Vec<RenamePreviewRow>,
    rename_unknown: Vec<String>,
    person_to: String,
    person_merge: bool,
    person_submitted: bool,
    keyword_to: String,
    keyword_submitted: bool,
    cull: CullSettings,
    rects: Vec<(String, Rect)>,
    used: Rect,
}

impl PurityUi {
    fn snapshot(&self) -> String {
        format!(
            "{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}",
            self.export,
            self.export_host.calls,
            self.slideshow,
            self.rename_template,
            self.rename_start,
            self.person_to,
            self.person_merge,
            self.keyword_to,
            self.cull,
            self.person_submitted | self.keyword_submitted
        )
    }
}

fn purity_state(view: PurityView) -> PurityUi {
    let mut export = api::ExportDraft { dir: "/out".into(), ..Default::default() };
    export.options.naming = "Trip-{seq:3}".into();
    export.options.watermark = Some(api::Watermark { text: "© Ada".into(), ..Default::default() });
    PurityUi {
        view,
        pass: Pass::Real,
        export,
        export_host: TestHost {
            presets: vec![api::ExportPresetEntry { name: "Print".into(), label: "Print".into(), builtin: true, lzw_note: None }],
            ..Default::default()
        },
        slideshow: ExportSettings { format: Format::Video, size: 1080, quality: 75, fps: 30, container: "webm".into(), full_screen: false, speed: 4 },
        rename_template: "Trip-{seq:3}".into(),
        rename_start: 5,
        rename_preview: vec![
            RenamePreviewRow { id: 1, from: "IMG_0042.CR3".into(), to: "Trip-005.CR3".into() },
            RenamePreviewRow { id: 2, from: "IMG_0099.JPG".into(), to: "Trip-006.JPG".into() },
        ],
        rename_unknown: vec!["{bogus}".into()],
        person_to: "Bea".into(),
        person_merge: false,
        person_submitted: false,
        keyword_to: "travel".into(),
        keyword_submitted: false,
        cull: CullSettings { reject_below: 25.0, pick_best: true, stack_groups: true, burst_gap: 3600.0, similarity: 0.55, reset_bursts: true },
        rects: Vec::new(),
        used: Rect::NOTHING,
    }
}

fn draw_purity_view(ui: &mut egui::Ui, state: &mut PurityUi) {
    let labels = Labels::default();
    match state.view {
        PurityView::ExportClassic | PurityView::ExportWorkspace => {
            let info = export::ExportInfo {
                selected_count: 2,
                folder_picker: true,
                graphic_picker: true,
                subfolder_warning: None,
                template_help: template_help(),
                unknown_tokens: &[],
                workspace: api::ExportWorkspaceInfo {
                    summary: "2 photos".into(),
                    extension: "JPG".into(),
                    output_size: Some((2048, 1365)),
                    file_name: Some("IMG_0042.CR3".into()),
                    preview_only: None,
                    has_last_export: true,
                },
                field_edges: None,
            };
            if state.view == PurityView::ExportClassic {
                export::body(ui, &labels, &mut state.export, &info, &mut state.export_host);
            } else {
                export::workspace(ui, &labels, &mut state.export, &info, &mut state.export_host);
            }
        }
        PurityView::Slideshow => slideshow_export::body(ui, &labels, &mut state.slideshow, "2 photos · 4 slides · 0:12"),
        PurityView::Rename => {
            let PurityUi { rename_template, rename_start, rename_preview, rename_unknown, .. } = state;
            let info = rename::Body {
                selected: 2,
                total: 8,
                preview: Some(rename_preview.as_slice()),
                help: template_help(),
                unknown: rename_unknown,
                field_edges: None,
            };
            rename::body(ui, &labels, rename_template, rename_start, info);
        }
        PurityView::Person => {
            let outcome = rename::person_body(ui, &labels, None, &mut state.person_to, &mut state.person_merge, |draft| PersonRenamePlan {
                faces: 2,
                needs_merge: draft.trim() == "Bea",
                block: None,
            });
            state.person_submitted |= outcome.submitted;
        }
        PurityView::Keyword => {
            state.keyword_submitted |= rename::keyword_body(ui, &labels, None, &mut state.keyword_to, "holiday", 2);
        }
        PurityView::Cull => {
            cull::body(ui, &labels, None, craft::theme::Mode::Dark, &mut state.cull, 3, 7);
        }
    }
}

fn purity_harness(view: PurityView, workspace_page: Option<usize>) -> Harness<'static, PurityUi> {
    let h =
        Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(1200.0, 1800.0)).with_step_dt(1.0 / 60.0).build_ui_state(
            |ui, state: &mut PurityUi| {
                let _ = registry::take_registries(ui.ctx());
                state.used = match state.pass {
                    Pass::Real => {
                        draw_purity_view(ui, state);
                        ui.min_rect()
                    }
                    Pass::Sizing => {
                        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
                        draw_purity_view(&mut child, state);
                        child.min_rect()
                    }
                    Pass::Measure => {
                        let ctx = ui.ctx().clone();
                        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()));
                        craft::ui::runtime::measure::run(&ctx, || draw_purity_view(&mut child, state));
                        child.min_rect()
                    }
                };
                state.rects = registry::take_registries(ui.ctx()).0;
            },
            purity_state(view),
        );
    if let Some(page) = workspace_page {
        h.ctx.data_mut(|data| data.insert_temp(egui::Id::unique("workspace-export-page"), page));
    }
    h
}

#[test]
fn all_core_dialogs_keep_sizing_and_measurement_passes_pure_and_stable() {
    let views = [
        (PurityView::ExportClassic, "combo:exportPreset"),
        (PurityView::Slideshow, "button:slideshowExportFormat-0"),
        (PurityView::Rename, "button:renamePreset-3"),
        (PurityView::Person, "field:personName"),
        (PurityView::Keyword, "field:keywordName"),
        (PurityView::Cull, "check:cullPick"),
    ]
    .map(|(view, live_id)| (view, live_id, None));
    let workspace_pages = (0..=5).map(|page| (PurityView::ExportWorkspace, "workspace:exportPage:3", Some(page)));
    for (view, live_id, workspace_page) in views.into_iter().chain(workspace_pages) {
        let name = workspace_page.map_or_else(|| format!("{view:?}"), |page| format!("{view:?} page {page}"));
        let mut h = purity_harness(view, workspace_page);
        h.run_steps(3);
        assert!(has_rect(&h.state().rects, live_id), "{name} must publish live controls on a real pass");
        let snapshot = h.state().snapshot();
        let real_used = h.state().used;
        assert!(real_used.is_finite() && real_used.width() > 0.0 && real_used.height() > 0.0);

        h.state_mut().pass = Pass::Sizing;
        h.run_steps(2);
        let sizing_used = h.state().used;
        h.run_steps(1);
        assert!(sizing_used.is_finite() && sizing_used.width() > 0.0 && sizing_used.height() > 0.0);
        assert_eq!(h.state().used, sizing_used, "{name} sizing geometry was not stable between frames");
        assert!(h.state().rects.is_empty(), "{name} published controls during sizing: {:?}", h.state().rects);
        assert_eq!(h.state().snapshot(), snapshot, "{name} changed a draft or host action during sizing");
        assert_eq!(h.ctx.memory(|memory| memory.focused()), None, "{name} took focus during sizing");

        h.state_mut().pass = Pass::Measure;
        h.run_steps(2);
        let measure_used = h.state().used;
        h.run_steps(1);
        assert!(measure_used.is_finite() && measure_used.width() > 0.0 && measure_used.height() > 0.0);
        assert_eq!(h.state().used, measure_used, "{name} measurement geometry was not stable between frames");
        assert!(h.state().rects.is_empty(), "{name} published controls during measurement: {:?}", h.state().rects);
        assert_eq!(h.state().snapshot(), snapshot, "{name} changed a draft or host action during measurement");
        assert_eq!(h.ctx.memory(|memory| memory.focused()), None, "{name} took focus during measurement");

        h.state_mut().pass = Pass::Real;
        h.run_steps(2);
        assert!(has_rect(&h.state().rects, live_id), "{name} did not restore live controls after speculative passes");
    }
}

// --------------------------------------------------------------------------------- Merge

struct MergeUi {
    view: merge_api::ViewState,
    sources: Vec<merge_api::SourcePhoto>,
    image: Option<merge_view::PreviewImage>,
    inspection: Option<merge_view::inspection::Frame>,
    pass: Pass,
    rects: Vec<(String, Rect)>,
    used: Rect,
    refresh_calls: usize,
}

impl HasRects for MergeUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
}

fn draw_merge(ui: &mut egui::Ui, state: &mut MergeUi) {
    let labels = Labels::default();
    let text = LabelsText(&labels);
    let MergeUi { view, sources, image, inspection, refresh_calls, .. } = state;
    if let Some(frame) = *inspection {
        let mut refresh = |_: &egui::Context, center: [f64; 2], pane: [usize; 2]| {
            *refresh_calls += 1;
            let next = merge_view::inspection::Frame { texture: egui::TextureId::User(2), size: pane, source_covers: center[0] < 0.5 };
            *inspection = Some(next);
            Some(next)
        };
        let host = merge_view::PreviewHost {
            sources,
            image: None,
            inspection: Some(merge_view::inspection::Host { master_size: [1600, 1000], frame: Some(frame), refresh: &mut refresh }),
        };
        merge_view::body(ui, &text, view, host);
    } else {
        let host = merge_view::PreviewHost { sources, image: *image, inspection: None };
        merge_view::body(ui, &text, view, host);
    }
}

fn merge_harness(state: MergeUi) -> Harness<'static, MergeUi> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(900., 760.)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut MergeUi| {
            let _ = registry::take_registries(ui.ctx());
            state.used = match state.pass {
                Pass::Real => {
                    draw_merge(ui, state);
                    ui.min_rect()
                }
                Pass::Sizing => {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
                    draw_merge(&mut child, state);
                    child.min_rect()
                }
                Pass::Measure => {
                    let ctx = ui.ctx().clone();
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()));
                    craft::ui::runtime::measure::run(&ctx, || draw_merge(&mut child, state));
                    child.min_rect()
                }
            };
            state.rects = registry::take_registries(ui.ctx()).0;
        },
        state,
    )
}

fn merge_ui(view: merge_api::ViewState, image: Option<merge_view::PreviewImage>) -> MergeUi {
    MergeUi {
        view,
        sources: vec![
            merge_api::SourcePhoto { id: 10, name: Some("A.CR3".into()) },
            merge_api::SourcePhoto { id: 20, name: Some("B.CR3".into()) },
            merge_api::SourcePhoto { id: 30, name: Some("C.CR3".into()) },
        ],
        image,
        inspection: None,
        pass: Pass::Real,
        rects: Vec::new(),
        used: Rect::NOTHING,
        refresh_calls: 0,
    }
}

#[test]
fn merge_view_renders_mode_controls_selection_brush_and_zoom() {
    let mut options = merge_api::MergeOptions::for_command("merge.hdr");
    options.deghost = "medium".into();
    let mut h = merge_harness(merge_ui(merge_api::ViewState { options, ..Default::default() }, None));
    h.run_steps(3);
    for id in [
        "merge.preview",
        "combo:mergeMaster",
        "check:merge.align",
        "button:mergeDeghost-0",
        "check:merge.showOverlay",
        "check:merge.autoSettings",
        "check:merge.stack",
    ] {
        assert!(has_rect(&h.state().rects, id), "HDR is missing {id}");
    }
    for id in ["button:mergeProjection-0", "slider:merge.bracket", "combo:stackMethod"] {
        assert!(!has_rect(&h.state().rects, id), "HDR must not show {id}");
    }
    click_id(&mut h, "check:merge.align");
    h.run_steps(2);
    assert!(!h.state().view.options.align);

    h.state_mut().image = Some(merge_view::PreviewImage { texture: egui::TextureId::User(1), size: [1024, 683] });
    h.run_steps(3);
    click_id(&mut h, "merge.preview");
    h.run_steps(2);
    assert!(h.state().view.zoom.is_some(), "clicking the preview zooms in on that point");
    click_id(&mut h, "merge.preview");
    h.run_steps(2);
    assert_eq!(h.state().view.zoom, None, "clicking a zoomed preview fits it again");

    h.state_mut().view.options = merge_api::MergeOptions::for_command("merge.panorama");
    h.run_steps(3);
    for id in ["button:mergeProjection-0", "slider:merge.boundaryWarp", "check:merge.fillEdges", "check:merge.autoCrop"] {
        assert!(has_rect(&h.state().rects, id), "panorama is missing {id}");
    }
    assert!(!has_rect(&h.state().rects, "button:mergeDeghost-0"));

    h.state_mut().view.options = merge_api::MergeOptions::for_command("merge.hdrPanorama");
    h.run_steps(3);
    for id in ["button:mergeProjection-0", "button:mergeDeghost-0", "slider:merge.bracket"] {
        assert!(has_rect(&h.state().rects, id), "HDR panorama is missing {id}");
    }
    assert!(!has_rect(&h.state().rects, "check:merge.showOverlay"), "the deghost overlay is HDR-only");

    let mut stack = merge_api::MergeOptions::for_command("merge.stack");
    stack.mode = merge_api::StackMode::StarTrails;
    h.state_mut().view.options = stack;
    h.state_mut().view.zoom = None;
    h.run_steps(3);
    for id in [
        "combo:stackMethod",
        "combo:darkFrame",
        "merge.sourceBrush",
        "check:merge.autoSettings",
        "check:merge.stack",
        "slider:merge.trailDecay",
        "slider:merge.gapPixels",
    ] {
        assert!(has_rect(&h.state().rects, id), "star trails is missing {id}");
    }
    for id in ["check:merge.align", "check:merge.fillEdges", "button:mergeProjection-0", "button:mergeDeghost-0"] {
        assert!(!has_rect(&h.state().rects, id), "star trails must not show {id}");
    }
    click_id(&mut h, "merge.sourceBrush");
    h.run_steps(3);
    assert!(h.state().view.brush.enabled);
    for id in ["combo:brushSource", "slider:merge.brushRadius", "slider:merge.brushX", "slider:merge.brushY"] {
        assert!(has_rect(&h.state().rects, id), "source brush is missing {id}");
    }
    // The options column scrolls; AccessKit activation also proves the raw button is reachable without pointer clipping.
    h.get_by_label("Place dab").click_accesskit();
    h.run_steps(2);
    assert_eq!(h.state().view.options.strokes.len(), 1);
    let stroke = &h.state().view.options.strokes[0];
    assert_eq!((stroke.source, stroke.action), (1, merge_api::BrushAction::Keep));
    assert!((stroke.radius - 0.05).abs() < 1e-6);
    assert_eq!(stroke.points, vec![[0.5, 0.5]]);
    assert!(h.state().view.brush.points.is_empty());
    h.get_by_label("Undo last stroke").click_accesskit();
    h.run_steps(2);
    assert!(h.state().view.options.strokes.is_empty());
}

#[test]
fn merge_view_keeps_sizing_and_measurement_passes_pure_and_stable() {
    for (command, mode, image) in [
        ("merge.hdr", merge_api::StackMode::Focus, Some(merge_view::PreviewImage { texture: egui::TextureId::User(1), size: [1200, 800] })),
        ("merge.stack", merge_api::StackMode::StarTrails, None),
    ] {
        let mut options = merge_api::MergeOptions::for_command(command);
        options.mode = mode;
        let view = merge_api::ViewState { options, brush: merge_api::BrushState { enabled: true, ..Default::default() }, ..Default::default() };
        let mut h = merge_harness(merge_ui(view, image));
        h.run_steps(3);
        assert!(!h.state().rects.is_empty(), "{command} must publish live controls");
        let snapshot = format!("{:?}", h.state().view);
        let real_used = h.state().used;
        assert!(real_used.is_finite() && real_used.width() > 0.0 && real_used.height() > 0.0);

        for pass in [Pass::Sizing, Pass::Measure] {
            h.state_mut().pass = pass;
            h.run_steps(2);
            let used = h.state().used;
            assert!(used.is_finite() && used.width() > 0.0 && used.height() > 0.0, "{command} {pass:?} geometry");
            h.run_steps(1);
            assert_eq!(h.state().used, used, "{command} {pass:?} geometry must stay stable");
            assert!(h.state().rects.is_empty(), "{command} {pass:?} published controls");
            assert_eq!(format!("{:?}", h.state().view), snapshot, "{command} {pass:?} changed the draft");
            assert_eq!(h.ctx.memory(|m| m.focused()), None, "{command} {pass:?} took focus");
        }
        h.state_mut().pass = Pass::Real;
        h.run_steps(2);
        assert!(!h.state().rects.is_empty(), "{command} restores live controls after speculative passes");
    }
}

#[test]
fn merge_inspection_refreshes_only_on_live_passes_and_pans_with_keys() {
    let options = merge_api::MergeOptions { command: "merge.stack".into(), inspect_source: Some(1), ..Default::default() };
    let mut state = merge_ui(merge_api::ViewState { options, ..Default::default() }, None);
    state.inspection = Some(merge_view::inspection::Frame { texture: egui::TextureId::User(2), size: [450, 360], source_covers: true });
    let mut h = merge_harness(state);
    h.run_steps(3);
    assert_eq!(h.state().refresh_calls, 1, "the first live pass renders the comparison slice");
    assert_eq!(h.state().view.inspection.center, Some([0.5, 0.5]));
    assert!(h.state().view.inspection.pane.iter().all(|&n| n > 0));
    for id in ["merge.compare", "combo:inspect-source", "merge.preview"] {
        assert!(has_rect(&h.state().rects, id), "inspection is missing {id}");
    }
    assert!(h.query_by_label("The selected source does not cover this point.").is_some());

    let snapshot = format!("{:?}", h.state().view);
    let calls = h.state().refresh_calls;
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty(), "{pass:?} must not publish controls");
        assert_eq!(h.state().refresh_calls, calls, "{pass:?} must not render a comparison slice");
        assert_eq!(format!("{:?}", h.state().view), snapshot, "{pass:?} changed the draft");
        assert_eq!(h.ctx.memory(|m| m.focused()), None, "{pass:?} took focus");
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(2);

    click_id(&mut h, "merge.preview");
    h.run_steps(2);
    h.key_press(Key::ArrowLeft);
    h.run_steps(3);
    let center = h.state().view.inspection.center.unwrap();
    assert!(center[0] < 0.5 && (center[1] - 0.5).abs() < 1e-6, "{center:?}");
    assert!(h.state().refresh_calls > calls);
    assert!(h.query_by_label("The selected source does not cover this point.").is_none(), "moving into the covered region clears the notice");
}

// --------------------------------------------------------------------------------- Rules editor

fn rules_test_catalog() -> rules_api::FieldCatalog {
    const TEXT_OPS: &[rules_api::Operator] = &[("contains", "contains"), ("isEmpty", "is empty")];
    const BOOL_OPS: &[rules_api::Operator] = &[("is", "is")];
    const NUMBER_OPS: &[rules_api::Operator] = &[("is", "is"), ("gte", "is ≥"), ("between", "is between")];
    const DATE_OPS: &[rules_api::Operator] = &[("is", "is"), ("between", "is between"), ("inLast", "is in the last")];
    const GEO_OPS: &[rules_api::Operator] = &[("inside", "is inside"), ("outside", "is outside")];
    const FLAG_CHOICES: &[rules_api::Choice] = &[("pick", "Picked"), ("reject", "Rejected"), ("none", "Unflagged")];
    rules_api::FieldCatalog {
        top_level: &["rating", "flag", "album", "edited"],
        groups: &[("Date", &["captureDate"]), ("Location", &["gpsArea", "gpsRadius"]), ("Description", &["person"])],
        fields: vec![
            rules_api::FieldMeta { id: "rating", label: "Rating", kind: rules_api::Kind::Number, operators: NUMBER_OPS },
            rules_api::FieldMeta { id: "flag", label: "Pick Flag", kind: rules_api::Kind::Choice(FLAG_CHOICES), operators: BOOL_OPS },
            rules_api::FieldMeta { id: "album", label: "Album", kind: rules_api::Kind::Album, operators: BOOL_OPS },
            rules_api::FieldMeta { id: "edited", label: "Has Edits", kind: rules_api::Kind::Bool, operators: BOOL_OPS },
            rules_api::FieldMeta { id: "captureDate", label: "Capture Date", kind: rules_api::Kind::Date, operators: DATE_OPS },
            rules_api::FieldMeta { id: "gpsArea", label: "GPS Area", kind: rules_api::Kind::Area, operators: GEO_OPS },
            rules_api::FieldMeta { id: "gpsRadius", label: "GPS Radius", kind: rules_api::Kind::Circle, operators: GEO_OPS },
            rules_api::FieldMeta { id: "person", label: "People", kind: rules_api::Kind::Keywords, operators: TEXT_OPS },
        ],
        text_operators: TEXT_OPS,
    }
}

fn test_date_picker(ui: &mut egui::Ui, salt: &str, value: &mut Option<String>, min: Option<&str>, max: Option<&str>, today: &str) {
    if ui.button(format!("Pick date {salt}")).clicked() {
        *value = Some(max.or(min).unwrap_or(today).to_owned());
    }
}

struct RulesUi {
    rules: rules_api::RuleSet,
    problems: Vec<rules_api::Problem>,
    albums: Vec<AlbumEntry>,
    catalog: rules_api::FieldCatalog,
    refocus: rules_view::rules_reorder::Refocus,
    pass: Pass,
    rects: Vec<(String, Rect)>,
    used: Rect,
}

impl HasRects for RulesUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
}

fn draw_rules(ui: &mut egui::Ui, state: &mut RulesUi) {
    let labels = Labels::default();
    let text = LabelsText(&labels);
    let RulesUi { rules, problems, albums, catalog, refocus, .. } = state;
    let env = rules_view::Env { problems, today: "2026-12-21", albums, catalog, text: &text, date_picker: Some(test_date_picker) };
    rules_view::edit(ui, rules, &env, refocus);
}

fn rules_harness(state: RulesUi) -> Harness<'static, RulesUi> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(1200., 1200.)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut RulesUi| {
            let _ = registry::take_registries(ui.ctx());
            state.used = match state.pass {
                Pass::Real => {
                    draw_rules(ui, state);
                    ui.min_rect()
                }
                Pass::Sizing => {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
                    draw_rules(&mut child, state);
                    child.min_rect()
                }
                Pass::Measure => {
                    let ctx = ui.ctx().clone();
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()));
                    craft::ui::runtime::measure::run(&ctx, || draw_rules(&mut child, state));
                    child.min_rect()
                }
            };
            state.rects = registry::take_registries(ui.ctx()).0;
        },
        state,
    )
}

fn rules_ui(rules: rules_api::RuleSet, problems: Vec<rules_api::Problem>) -> RulesUi {
    RulesUi {
        rules,
        problems,
        albums: vec![
            AlbumEntry { id: 7, name: "Trip".into(), parent: None, depth: 0, folder: false, smart: false, blocked: None },
            AlbumEntry { id: 9, name: "Portraits".into(), parent: None, depth: 0, folder: false, smart: false, blocked: None },
        ],
        catalog: rules_test_catalog(),
        refocus: Default::default(),
        pass: Pass::Real,
        rects: Vec::new(),
        used: Rect::NOTHING,
    }
}

fn rule_num(n: i64) -> rules_api::RuleValue {
    rules_api::RuleValue::Number(rules_api::RuleNumber::Int(n))
}

fn rule_float(n: f64) -> rules_api::RuleValue {
    rules_api::RuleValue::Number(rules_api::RuleNumber::Float(n))
}

fn rule_field(field: &str, op: &str, value: rules_api::RuleValue) -> rules_api::Rule {
    rules_api::Rule::Field { field: field.into(), op: op.into(), value }
}

fn rules_object(entries: impl IntoIterator<Item = (&'static str, rules_api::RuleValue)>) -> rules_api::RuleValue {
    rules_api::RuleValue::Object(entries.into_iter().map(|(key, value)| (key.to_owned(), value)).collect())
}

fn nested_rules() -> rules_api::RuleSet {
    rules_api::RuleSet {
        mode: rules_api::Match::All,
        rules: vec![
            rule_field("rating", "gte", rule_num(3)),
            rule_field("flag", "is", rules_api::RuleValue::String("pick".into())),
            rule_field("edited", "is", rules_api::RuleValue::Bool(true)),
            rule_field("album", "is", rules_api::RuleValue::Number(rules_api::RuleNumber::UInt(1))),
            rules_api::Rule::Group {
                group: rules_api::RuleSet {
                    mode: rules_api::Match::Any,
                    rules: vec![
                        rule_field("captureDate", "is", rules_api::RuleValue::String("2026".into())),
                        rule_field(
                            "gpsArea",
                            "inside",
                            rules_object([
                                ("south", rule_float(10.0)),
                                ("west", rule_float(-5.0)),
                                ("north", rule_float(20.0)),
                                ("east", rule_float(8.0)),
                            ]),
                        ),
                        rule_field(
                            "gpsRadius",
                            "inside",
                            rules_object([("lat", rule_float(48.8)), ("lon", rule_float(2.3)), ("radius", rule_float(500.0))]),
                        ),
                        rule_field("person", "contains", rules_api::RuleValue::String("Ada".into())),
                    ],
                },
            },
        ],
    }
}

#[test]
fn rules_editor_view_renders_nested_controls_and_edits_every_value_kind() {
    let problems =
        vec![rules_api::Problem { path: vec![2], field: Some("edited".into()), issue: rules_api::Issue::NotYesNo, message: "is yes or no".into() }];
    let mut h = rules_harness(rules_ui(nested_rules(), problems));
    h.run_steps(3);
    for id in [
        "ruleGrip:rules-0",
        "ruleGrip:rules-4",
        "ruleGrip:rules-4-0",
        "ruleMatch:rules",
        "ruleMatch:rules-4",
        "ruleField:rules-0",
        "ruleOp:rules-0",
        "field:rules-0",
        "ruleChoice:rules-1",
        "ruleBool:rules-2",
        "albumPicker:rules-3",
        "ruleProblem:rules-2",
        "button:ruleRemove-rules-0",
        "button:ruleAdd-rules-0",
        "button:ruleAddEnd-rules",
        "button:ruleAddGroup-rules",
    ] {
        assert!(has_rect(&h.state().rects, id), "rules editor is missing {id}");
    }
    assert!(h.query_by_label("Rule 1 of 5: Rating is ≥ 3. Move with the arrow keys").is_some());
    assert!(h.query_by_label("Group 5 of 5: match any, 4 inside. Move with the arrow keys").is_some());
    for label in ["South", "West", "North", "East", "Latitude", "Longitude", "Radius (m)"] {
        assert!(h.query_by_label(label).is_some(), "GPS value is missing label {label}");
    }

    click_id(&mut h, "ruleOp:rules-0");
    h.run_steps(2);
    click_id(&mut h, "ruleOp:rules-0:item:between");
    h.run_steps(2);
    assert_eq!(
        h.state().rules.rules[0],
        rule_field("rating", "between", rules_api::RuleValue::Array(vec![rule_num(0), rule_num(0)])),
        "switching to a range resets its value to the default pair"
    );
    click_id(&mut h, "ruleField:rules-0");
    h.run_steps(2);
    click_id(&mut h, "ruleFieldItem:flag:rules-0");
    h.run_steps(2);
    assert_eq!(h.state().rules.rules[0], rule_field("flag", "is", rules_api::RuleValue::String("pick".into())));

    click_id(&mut h, "ruleChoice:rules-1");
    h.run_steps(2);
    click_id(&mut h, "ruleChoice:rules-1:item:reject");
    h.run_steps(2);
    assert_eq!(h.state().rules.rules[1], rule_field("flag", "is", rules_api::RuleValue::String("reject".into())));

    click_id(&mut h, "ruleBool:rules-2");
    h.run_steps(2);
    click_id(&mut h, "ruleBool:rules-2:item:false");
    h.run_steps(2);
    assert_eq!(h.state().rules.rules[2], rule_field("edited", "is", rules_api::RuleValue::Bool(false)));

    click_id(&mut h, "albumPicker:rules-3");
    h.run_steps(3);
    click_id(&mut h, "albumPickerItem:9:rules-3");
    h.run_steps(3);
    assert_eq!(h.state().rules.rules[3], rule_field("album", "is", rules_api::RuleValue::Number(rules_api::RuleNumber::UInt(9))));

    h.get_by_label("Pick date rules-4-0").click();
    h.run_steps(2);
    assert_eq!(
        h.state().rules.rules[4],
        rules_api::Rule::Group {
            group: rules_api::RuleSet {
                mode: rules_api::Match::Any,
                rules: vec![
                    rule_field("captureDate", "is", rules_api::RuleValue::String("2026-12-21".into())),
                    rule_field(
                        "gpsArea",
                        "inside",
                        rules_object([
                            ("south", rule_float(10.0)),
                            ("west", rule_float(-5.0)),
                            ("north", rule_float(20.0)),
                            ("east", rule_float(8.0))
                        ]),
                    ),
                    rule_field(
                        "gpsRadius",
                        "inside",
                        rules_object([("lat", rule_float(48.8)), ("lon", rule_float(2.3)), ("radius", rule_float(500.0))]),
                    ),
                    rule_field("person", "contains", rules_api::RuleValue::String("Ada".into())),
                ],
            },
        }
    );

    click_id(&mut h, "ruleMatch:rules");
    h.run_steps(2);
    click_id(&mut h, "ruleMatch:rules:item:any");
    h.run_steps(2);
    assert_eq!(h.state().rules.mode, rules_api::Match::Any);
    click_id(&mut h, "ruleMatch:rules-4");
    h.run_steps(2);
    click_id(&mut h, "ruleMatch:rules-4:item:none");
    h.run_steps(2);
    assert!(matches!(&h.state().rules.rules[4], rules_api::Rule::Group { group } if group.mode == rules_api::Match::None));

    click_id(&mut h, "button:ruleAddGroup-rules");
    h.run_steps(3);
    assert_eq!(h.state().rules.rules.len(), 6);
    assert_eq!(
        h.state().rules.rules[5],
        rules_api::Rule::Group { group: rules_api::RuleSet { mode: rules_api::Match::Any, rules: vec![rules_api::new_rule()] } }
    );
}

fn reorder_rules() -> rules_api::RuleSet {
    rules_api::RuleSet {
        mode: rules_api::Match::All,
        rules: vec![
            rule_field("rating", "is", rule_num(1)),
            rules_api::Rule::Group {
                group: rules_api::RuleSet {
                    mode: rules_api::Match::Any,
                    rules: vec![rule_field("rating", "is", rule_num(2)), rule_field("rating", "is", rule_num(3))],
                },
            },
            rule_field("rating", "is", rule_num(4)),
        ],
    }
}

#[test]
fn rules_editor_reorders_with_keyboard_and_refuses_dragging_a_group_into_itself() {
    let original = reorder_rules();
    let mut h = rules_harness(rules_ui(original.clone(), Vec::new()));
    h.run_steps(3);
    h.get_by_label("Rule 1 of 3: Rating is 1. Move with the arrow keys").focus();
    h.run_steps(2);
    h.key_press(Key::ArrowDown);
    h.run_steps(3);
    assert!(matches!(&h.state().rules.rules[0], rules_api::Rule::Group { .. }), "Down passes the group above the moved rule");
    assert_eq!(h.state().rules.rules[1], rule_field("rating", "is", rule_num(1)));
    assert_eq!(h.state().rules.rules[2], rule_field("rating", "is", rule_num(4)));
    assert_eq!(
        craft::ui::runtime::focus::focused_rec(&h.ctx).map(|record| record.stop.id),
        Some(rules_view::rules_reorder::grip_id("rules-1")),
        "focus follows the moved row"
    );

    let mut h = rules_harness(rules_ui(original.clone(), Vec::new()));
    h.run_steps(3);
    let from = rect_at(&h.state().rects, "ruleGrip:rules-1").center();
    let into = rect_at(&h.state().rects, "ruleGrip:rules-1-0").center();
    h.event(Event::PointerMoved(from));
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(1);
    h.event(Event::PointerMoved(into));
    h.run_steps(3);
    assert!(h.query_by_label("A group can't go inside itself").is_some(), "a refused drop shows why");
    h.event(Event::PointerButton { pos: into, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
    assert_eq!(h.state().rules, original, "a refused drop leaves the rules unchanged");
}

#[test]
fn rules_editor_keeps_sizing_and_measurement_passes_pure_and_stable() {
    let rules = nested_rules();
    let problems =
        vec![rules_api::Problem { path: vec![2], field: Some("edited".into()), issue: rules_api::Issue::NotYesNo, message: "is yes or no".into() }];
    let mut h = rules_harness(rules_ui(rules, problems));
    h.run_steps(3);
    assert!(has_rect(&h.state().rects, "ruleGrip:rules-0"));
    let snapshot = format!("{:?}|{:?}", h.state().rules, h.state().problems);
    let real_used = h.state().used;
    assert!(real_used.is_finite() && real_used.width() > 0.0 && real_used.height() > 0.0);
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        let used = h.state().used;
        assert!(used.is_finite() && used.width() > 0.0 && used.height() > 0.0, "{pass:?} geometry");
        h.run_steps(1);
        assert_eq!(h.state().used, used, "{pass:?} geometry must stay stable");
        assert!(h.state().rects.is_empty(), "{pass:?} published controls");
        assert_eq!(format!("{:?}|{:?}", h.state().rules, h.state().problems), snapshot, "{pass:?} edited the rule tree");
        assert_eq!(h.ctx.memory(|m| m.focused()), None, "{pass:?} took focus");
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    assert!(has_rect(&h.state().rects, "ruleGrip:rules-0"), "live controls return after speculative passes");
}

// --------------------------------------------------------------------------------- P19c dialogs

fn draw_with_pass<S>(ui: &mut egui::Ui, pass: Pass, state: &mut S, draw: fn(&mut egui::Ui, &mut S)) -> (Rect, Vec<(String, Rect)>) {
    let _ = registry::take_registries(ui.ctx());
    let used = match pass {
        Pass::Real => {
            draw(ui, state);
            ui.min_rect()
        }
        Pass::Sizing => {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
            draw(&mut child, state);
            child.min_rect()
        }
        Pass::Measure => {
            let ctx = ui.ctx().clone();
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()));
            craft::ui::runtime::measure::run(&ctx, || draw(&mut child, state));
            child.min_rect()
        }
    };
    (used, registry::take_registries(ui.ctx()).0)
}

trait P19cState: HasRects {
    fn pass_mut(&mut self) -> &mut Pass;
    fn bounds(&self) -> Rect;
    fn set_bounds(&mut self, bounds: Rect);
    fn set_rects(&mut self, rects: Vec<(String, Rect)>);
}

fn p19c_harness<S: P19cState + 'static>(state: S, draw: fn(&mut egui::Ui, &mut S), size: egui::Vec2) -> Harness<'static, S> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(size).with_step_dt(1.0 / 60.0).build_ui_state(
        move |ui, state: &mut S| {
            let pass = *state.pass_mut();
            let (bounds, rects) = draw_with_pass(ui, pass, state, draw);
            state.set_bounds(bounds);
            state.set_rects(rects);
        },
        state,
    )
}

fn assert_p19c_passes_stable<S: P19cState>(h: &mut Harness<'static, S>, name: &str, live_ids: &[&str], snapshot: fn(&S) -> String) {
    h.run_steps(3);
    for id in live_ids {
        assert!(has_rect(h.state().rects(), id), "{name} is missing live control {id}");
    }
    let base = snapshot(h.state());
    let real_bounds = h.state().bounds();
    let check_bounds = real_bounds.is_finite() && real_bounds.width() > 0.0 && real_bounds.height() > 0.0;
    for pass in [Pass::Sizing, Pass::Measure] {
        *h.state_mut().pass_mut() = pass;
        h.run_steps(2);
        if check_bounds {
            let bounds = h.state().bounds();
            if bounds.is_finite() && bounds.width() > 0.0 && bounds.height() > 0.0 {
                h.run_steps(1);
                assert_eq!(h.state().bounds(), bounds, "{name} {pass:?} geometry moved between frames");
            }
        }
        assert!(h.state().rects().is_empty(), "{name} {pass:?} published controls: {:?}", h.state().rects());
        assert_eq!(snapshot(h.state()), base, "{name} {pass:?} changed state or emitted an intent");
        assert_eq!(h.ctx.memory(|memory| memory.focused()), None, "{name} {pass:?} took focus");
    }
    *h.state_mut().pass_mut() = Pass::Real;
    h.run_steps(2);
    for id in live_ids {
        assert!(has_rect(h.state().rects(), id), "{name} did not restore live control {id}");
    }
}

// --------------------------------------------------------------------------------- Faces

fn face_model(id: &str, name: &str, role: faces_api::Role, installed: bool, selected: bool) -> faces_api::Model {
    faces_api::Model {
        id: id.into(),
        name: name.into(),
        role,
        installed,
        selected,
        size_bytes: Some(1_500_000),
        download_host: "example.invalid".into(),
        source: None,
        provenance: None,
        licence: faces_api::Licence { name: "MIT".into(), commercial: faces_api::Commercial::Yes, notice: "Keep the notice".into(), url: None },
        speed_text: None,
        self_test: None,
        known: true,
    }
}

fn faces_snapshot() -> faces_api::ModelsSnapshot {
    let mut detector = face_model("detector-a", "Detector", faces_api::Role::Detector, false, false);
    detector.source = Some("https://example.invalid/detector".into());
    detector.provenance = Some("Open detection corpus".into());
    let mut embedder = face_model("embed-selected", "Embedder", faces_api::Role::Embedder, true, true);
    embedder.licence.name = "Apache-2.0".into();
    let other = face_model("embed-other", "Other embedder", faces_api::Role::Embedder, true, false);
    let mut running = face_model("embed-running", "Running model", faces_api::Role::Embedder, false, false);
    running.download_host = "mirror.invalid".into();
    running.licence =
        faces_api::Licence { name: "Research".into(), commercial: faces_api::Commercial::No, notice: "Non-commercial use".into(), url: None };
    faces_api::ModelsSnapshot {
        dir_available: true,
        enabled: true,
        embedder: Some("embed-selected".into()),
        runtime: true,
        gpu: faces_api::GpuSnapshot {
            cpu_only: false,
            detection: faces_api::GpuDevice::Device("Metal".into()),
            recognition: faces_api::GpuDevice::Cpu(Some("slower than the CPU".into())),
        },
        models: vec![detector, embedder, other, running],
        downloads: vec![faces_api::Download {
            id: "embed-running".into(),
            state: faces_api::DownloadState::Running,
            bytes: 500_000_000,
            total: 2_000_000_000,
            error: None,
        }],
        catalog_errors: vec!["broken entry".into()],
    }
}

struct FacesSettingsUi {
    snapshot: faces_api::ModelsSnapshot,
    scan: faces_api::ScanProgress,
    can_pick_model_file: bool,
    actions: Vec<faces_api::SettingsAction>,
    pass: Pass,
    rects: Vec<(String, Rect)>,
    bounds: Rect,
}

impl HasRects for FacesSettingsUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
}

impl P19cState for FacesSettingsUi {
    fn pass_mut(&mut self) -> &mut Pass {
        &mut self.pass
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }
    fn set_rects(&mut self, rects: Vec<(String, Rect)>) {
        self.rects = rects;
    }
}

fn draw_faces_settings(ui: &mut egui::Ui, state: &mut FacesSettingsUi) {
    let labels = Labels::default();
    let text = LabelsText(&labels);
    let tokens = lightcraft_workspace_ui::theme::Tokens::get(ui.ctx());
    state.actions.extend(faces_view::settings_tab(ui, &tokens, &state.snapshot, state.scan, state.can_pick_model_file, &text));
}

#[test]
fn faces_settings_tab_publishes_exact_ids_and_returns_typed_actions() {
    let state = FacesSettingsUi {
        snapshot: faces_snapshot(),
        scan: faces_api::ScanProgress { active: true, pending: 4, peak: 10, indexed: 6 },
        can_pick_model_file: true,
        actions: Vec::new(),
        pass: Pass::Real,
        rects: Vec::new(),
        bounds: Rect::NOTHING,
    };
    let mut h = p19c_harness(state, draw_faces_settings, vec2(1200.0, 1100.0));
    assert_p19c_passes_stable(
        &mut h,
        "Faces settings",
        &[
            "check:settings.facesEnabled",
            "check:settings.facesCpuOnly",
            "faces:device:detection",
            "faces:device:recognition",
            "faces:scanProgress",
            "faces:download:detector-a",
            "faces:get:detector-a",
            "faces:remove:embed-selected",
            "faces:use:embed-other",
            "faces:cancelDownload:embed-running",
            "faces:addModel",
        ],
        |state| format!("{:?}|{:?}", state.snapshot, state.actions),
    );
    let take = |h: &mut Harness<'static, FacesSettingsUi>| std::mem::take(&mut h.state_mut().actions);
    click_id(&mut h, "check:settings.facesEnabled");
    assert_eq!(take(&mut h), [faces_api::SettingsAction::Enable(false)]);
    click_id(&mut h, "check:settings.facesCpuOnly");
    assert_eq!(take(&mut h), [faces_api::SettingsAction::SetCpuOnly(true)]);
    click_id(&mut h, "faces:download:detector-a");
    assert_eq!(take(&mut h), [faces_api::SettingsAction::Download("detector-a".into())]);
    click_id(&mut h, "faces:get:detector-a");
    assert_eq!(take(&mut h), [faces_api::SettingsAction::OpenPage("https://example.invalid/detector".into())]);
    click_id(&mut h, "faces:remove:embed-selected");
    assert_eq!(take(&mut h), [faces_api::SettingsAction::Remove("embed-selected".into())]);
    click_id(&mut h, "faces:use:embed-other");
    assert_eq!(take(&mut h), [faces_api::SettingsAction::Use("embed-other".into())]);
    click_id(&mut h, "faces:cancelDownload:embed-running");
    assert_eq!(take(&mut h), [faces_api::SettingsAction::CancelDownload("embed-running".into())]);
    click_id(&mut h, "faces:addModel");
    assert_eq!(take(&mut h), [faces_api::SettingsAction::AddModel]);
}

struct FacesTermsUi {
    terms: faces_api::ModelTerms,
    accepted: bool,
    banner: faces_api::Setup,
    accepted_events: Vec<bool>,
    open_pages: Vec<String>,
    banner_clicks: usize,
    pass: Pass,
    rects: Vec<(String, Rect)>,
    bounds: Rect,
}

impl HasRects for FacesTermsUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
}

impl P19cState for FacesTermsUi {
    fn pass_mut(&mut self) -> &mut Pass {
        &mut self.pass
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }
    fn set_rects(&mut self, rects: Vec<(String, Rect)>) {
        self.rects = rects;
    }
}

fn draw_faces_terms(ui: &mut egui::Ui, state: &mut FacesTermsUi) {
    let labels = Labels::default();
    let text = LabelsText(&labels);
    let tokens = lightcraft_workspace_ui::theme::Tokens::get(ui.ctx());
    if faces_view::setup_banner(ui, state.banner, &text) {
        state.banner_clicks += 1;
    }
    let action = faces_view::model_dialog(ui, &tokens, &state.terms, &mut state.accepted, &text);
    if let Some(accepted) = action.accepted {
        state.accepted_events.push(accepted);
    }
    if let Some(url) = action.open_page {
        state.open_pages.push(url);
    }
}

fn faces_terms_state() -> FacesTermsUi {
    let mut model = face_model("detector-a", "Detector", faces_api::Role::Detector, false, false);
    model.source = Some("https://example.invalid/detector".into());
    model.provenance = Some("Open detection corpus".into());
    FacesTermsUi {
        terms: faces_api::ModelTerms {
            kind: faces_api::InspectKind::Known,
            file_name: "detector.onnx".into(),
            size_bytes: Some(1_500_000),
            model: Some(model),
            already_installed: false,
            download: Some("detector-a".into()),
            host: Some("example.invalid".into()),
            assumptions: Vec::new(),
            reason: None,
        },
        accepted: false,
        banner: faces_api::Setup::GetModel,
        accepted_events: Vec::new(),
        open_pages: Vec::new(),
        banner_clicks: 0,
        pass: Pass::Real,
        rects: Vec::new(),
        bounds: Rect::NOTHING,
    }
}

#[test]
fn faces_terms_dialog_and_setup_banner_keep_consent_page_and_measurement_boundaries() {
    let mut h = p19c_harness(faces_terms_state(), draw_faces_terms, vec2(900.0, 800.0));
    assert_p19c_passes_stable(&mut h, "Faces terms", &["faces:setup", "faceModel:page", "check:faceModel.accept"], |state| {
        format!("{:?}|{}|{:?}|{:?}|{}", state.terms, state.accepted, state.accepted_events, state.open_pages, state.banner_clicks)
    });
    click_id(&mut h, "faces:setup");
    assert_eq!(h.state().banner_clicks, 1);
    click_id(&mut h, "faceModel:page");
    assert_eq!(h.state().open_pages, ["https://example.invalid/detector"]);
    for expected in [true, false] {
        click_id(&mut h, "check:faceModel.accept");
        assert_eq!(h.state().accepted, expected);
    }
    assert_eq!(h.state().accepted_events, [true, false]);

    h.state_mut().banner = faces_api::Setup::Running;
    h.state_mut().terms = faces_api::ModelTerms {
        kind: faces_api::InspectKind::Unsupported,
        file_name: "broken.onnx".into(),
        size_bytes: Some(1234),
        model: None,
        already_installed: false,
        download: None,
        host: None,
        assumptions: Vec::new(),
        reason: Some("nested graph unsupported".into()),
    };
    h.run_steps(2);
    assert!(!has_rect(h.state().rects(), "faces:setup"));
    assert!(!has_rect(h.state().rects(), "faceModel:page"));
    assert!(!has_rect(h.state().rects(), "check:faceModel.accept"));
    h.get_by_label("This file cannot be used yet");
    h.get_by_label("Nested graph unsupported.");
}

struct FaceEditorUi {
    text: String,
    fresh: bool,
    candidates: Vec<(String, f32)>,
    people: Vec<String>,
    setup: faces_api::Setup,
    events: Vec<faces_api::Editor>,
    measuring: bool,
    rects: Vec<(String, Rect)>,
}

impl HasRects for FaceEditorUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
}

fn face_editor_harness(state: FaceEditorUi) -> Harness<'static, FaceEditorUi> {
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(vec2(600.0, 400.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut FaceEditorUi| {
            let _ = registry::take_registries(ui.ctx());
            let labels = Labels::default();
            let label_text = LabelsText(&labels);
            if state.measuring {
                let ctx = ui.ctx().clone();
                let mut value = state.text.clone();
                let mut fresh = state.fresh;
                let outcome = craft::ui::runtime::measure::run(&ctx, || {
                    faces_view::name_editor(
                        &ctx,
                        egui::pos2(20.0, 20.0),
                        faces_view::NameEditor {
                            text: &mut value,
                            fresh: &mut fresh,
                            candidates: &state.candidates,
                            people: &state.people,
                            setup: state.setup,
                        },
                        &label_text,
                    )
                });
                assert_eq!(outcome, faces_api::Editor::Open);
                assert_eq!(value, state.text);
                assert_eq!(fresh, state.fresh);
            } else {
                let outcome = {
                    let FaceEditorUi { text: value, fresh, candidates, people, setup, .. } = &mut *state;
                    faces_view::name_editor(
                        ui.ctx(),
                        egui::pos2(20.0, 20.0),
                        faces_view::NameEditor { text: value, fresh, candidates, people, setup: *setup },
                        &label_text,
                    )
                };
                if outcome != faces_api::Editor::Open {
                    state.events.push(outcome);
                }
            }
            state.rects = registry::take_registries(ui.ctx()).0;
        },
        state,
    )
}

#[test]
fn faces_name_editor_keeps_suggestions_setup_keyboard_endings_and_measure_purity() {
    let mut h = face_editor_harness(FaceEditorUi {
        text: String::new(),
        fresh: true,
        candidates: vec![("Ada".into(), 0.95)],
        people: vec!["Ada".into(), "Bea".into()],
        setup: faces_api::Setup::GetModel,
        events: Vec::new(),
        measuring: false,
        rects: Vec::new(),
    });
    h.run_steps(3);
    for id in ["field:faceName", "faceName:pick:Ada", "faces:setup"] {
        assert!(has_rect(&h.state().rects, id), "missing {id}");
    }
    let focus_before = h.ctx.memory(|memory| memory.focused());

    h.state_mut().measuring = true;
    h.state_mut().text = "Ada".into();
    h.state_mut().fresh = true;
    h.run_steps(2);
    assert!(h.state().rects.is_empty(), "measurement registered editor controls");
    assert!(h.state().events.is_empty());
    assert_eq!((h.state().text.as_str(), h.state().fresh), ("Ada", true));
    assert_eq!(h.ctx.memory(|memory| memory.focused()), focus_before, "measurement must not move keyboard focus");
    h.state_mut().measuring = false;
    h.state_mut().text.clear();
    h.run_steps(2);

    click_id(&mut h, "faceName:pick:Ada");
    assert_eq!(h.state().events.last(), Some(&faces_api::Editor::Submit("Ada".into())));
    click_id(&mut h, "faces:setup");
    assert_eq!(h.state().events.last(), Some(&faces_api::Editor::Setup));

    h.state_mut().events.clear();
    let field = rect_at(&h.state().rects, "field:faceName").center();
    replace_text_at(&mut h, field, "  Bea  ");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().events.last(), Some(&faces_api::Editor::Submit("Bea".into())));

    h.state_mut().events.clear();
    h.state_mut().fresh = true;
    h.state_mut().text = "Ada".into();
    h.run_steps(2);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.state().events.contains(&faces_api::Editor::Cancel), "{:?}", h.state().events);
}

// --------------------------------------------------------------------------------- SAM 3

fn sam_snapshot(running: bool) -> sam_api::SamSnapshot {
    sam_api::SamSnapshot {
        installed: false,
        download: if running {
            sam_api::DownloadSnapshot {
                running: true,
                done: 500_000_000,
                total: 2_000_000_000,
                file: "model.safetensors".into(),
                error: None,
                cancelled: false,
                finished: false,
            }
        } else {
            sam_api::DownloadSnapshot::default()
        },
        dir: Some("/models/sam3".into()),
        mirrors: if running { vec!["https://mirror.invalid".into()] } else { Vec::new() },
        can_open_folder: true,
        model_bytes: sam_api::MODEL_BYTES,
        license_name: sam_api::LICENSE_NAME.into(),
        license_url: sam_api::LICENSE_URL.into(),
    }
}

struct SamUi {
    snapshot: sam_api::SamSnapshot,
    error: Option<String>,
    folder_label: &'static str,
    actions: Vec<sam_api::SamAction>,
    pass: Pass,
    rects: Vec<(String, Rect)>,
    bounds: Rect,
}

impl HasRects for SamUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
}

impl P19cState for SamUi {
    fn pass_mut(&mut self) -> &mut Pass {
        &mut self.pass
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }
    fn set_rects(&mut self, rects: Vec<(String, Rect)>) {
        self.rects = rects;
    }
}

fn draw_sam(ui: &mut egui::Ui, state: &mut SamUi) {
    let labels = Labels::default();
    let text = LabelsText(&labels);
    if let Some(action) = sam_view::body(ui, &state.snapshot, state.error.as_deref(), state.folder_label, &text) {
        state.actions.push(action);
    }
}

#[test]
fn sam_model_dialog_renders_progress_manual_setup_and_measurement_safe_actions() {
    let mut h = p19c_harness(
        SamUi {
            snapshot: sam_snapshot(true),
            error: None,
            folder_label: "Show in File Manager",
            actions: Vec::new(),
            pass: Pass::Real,
            rects: Vec::new(),
            bounds: Rect::NOTHING,
        },
        draw_sam,
        vec2(900.0, 700.0),
    );
    assert_p19c_passes_stable(&mut h, "SAM download", &["link:samLicense", "progress:samDownload", "button:samCancel"], |state| {
        format!("{:?}|{:?}", state.snapshot, state.actions)
    });
    click_id(&mut h, "button:samCancel");
    assert_eq!(h.state().actions, [sam_api::SamAction::CancelDownload]);
    h.state_mut().actions.clear();
    click_id(&mut h, "link:samLicense");
    assert_eq!(h.state().actions, [sam_api::SamAction::OpenLicense]);

    h.state_mut().snapshot = sam_snapshot(false);
    h.state_mut().actions.clear();
    h.run_steps(3);
    assert_p19c_passes_stable(&mut h, "SAM by hand", &["link:samLicense", "link:samHelp", "button:samFolder"], |state| {
        format!("{:?}|{:?}", state.snapshot, state.actions)
    });
    h.state_mut().actions.clear();
    h.get_by_label("Read the SAM License").focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().actions.last(), Some(&sam_api::SamAction::OpenLicense));
    h.state_mut().actions.clear();
    click_id(&mut h, "button:samFolder");
    assert_eq!(h.state().actions, [sam_api::SamAction::OpenFolder]);
    h.state_mut().actions.clear();
    click_id(&mut h, "link:samHelp");
    assert_eq!(h.state().actions, [sam_api::SamAction::OpenHelp]);

    h.state_mut().snapshot.installed = true;
    h.state_mut().actions.clear();
    h.run_steps(2);
    assert!(!has_rect(&h.state().rects, "link:samLicense"));
    assert!(!has_rect(&h.state().rects, "button:samFolder"));
    h.get_by_label("The SAM 3 model is installed: Object and Describe masks are ready.");
}

// --------------------------------------------------------------------------------- Updates

fn update_info() -> updates_api::UpdateInfo {
    updates_api::UpdateInfo {
        app: "Craftone".into(),
        developer: "Craftone".into(),
        version: "1.2.3".into(),
        releases_url: "https://example.invalid/releases".into(),
        ready_text: "Restart to finish installing.".into(),
    }
}

struct UpdatesResultUi {
    model: updates_api::UpdateModel,
    actions: Vec<updates_api::Action>,
    pass: Pass,
    rects: Vec<(String, Rect)>,
    bounds: Rect,
}

impl HasRects for UpdatesResultUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
}

impl P19cState for UpdatesResultUi {
    fn pass_mut(&mut self) -> &mut Pass {
        &mut self.pass
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }
    fn set_rects(&mut self, rects: Vec<(String, Rect)>) {
        self.rects = rects;
    }
}

fn draw_updates_result(ui: &mut egui::Ui, state: &mut UpdatesResultUi) {
    let labels = Labels::default();
    let text = LabelsText(&labels);
    if let Some(action) = updates_view::result_dialog(ui, &state.model, &text) {
        state.actions.push(action);
    }
}

#[test]
fn updates_result_dialog_renders_footer_hits_and_keeps_measurement_inert() {
    let model = updates_api::UpdateModel::new(update_info(), updates_api::UpdateStatus::Failed("offline".into()));
    let mut h = p19c_harness(
        UpdatesResultUi { model, actions: Vec::new(), pass: Pass::Real, rects: Vec::new(), bounds: Rect::NOTHING },
        draw_updates_result,
        vec2(900.0, 700.0),
    );
    h.run_steps(4);
    for id in ["dialog:updates", "button:updatesOk", "button:updatesCheckAgain"] {
        assert!(has_rect(&h.state().rects, id), "missing {id}");
    }
    let base = format!("{:?}|{:?}", h.state().model, h.state().actions);
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty(), "{pass:?} published update controls");
        assert!(h.state().actions.is_empty(), "{pass:?} emitted an update action");
        assert_eq!(format!("{:?}|{:?}", h.state().model, h.state().actions), base);
        assert_eq!(h.ctx.memory(|memory| memory.focused()), None);
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(3);
    assert!(has_rect(&h.state().rects, "button:updatesCheckAgain"));
    click_id(&mut h, "button:updatesCheckAgain");
    assert_eq!(h.state().actions, [updates_api::Action::CheckAgain]);

    h.state_mut().actions.clear();
    h.state_mut().model = updates_api::UpdateModel::new(update_info(), updates_api::UpdateStatus::Ready);
    h.run_steps(3);
    assert!(has_rect(&h.state().rects, "button:updatesRestart"));
    click_id(&mut h, "button:updatesRestart");
    assert_eq!(h.state().actions, [updates_api::Action::RestartToUpdate]);

    h.state_mut().actions.clear();
    h.state_mut().model = updates_api::UpdateModel::new(update_info(), updates_api::UpdateStatus::UpToDate);
    h.run_steps(3);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert_eq!(h.state().actions, [updates_api::Action::Close]);

    h.state_mut().actions.clear();
    h.state_mut().model = updates_api::UpdateModel::new(update_info(), updates_api::UpdateStatus::Checking);
    h.run_steps(3);
    assert!(!has_rect(&h.state().rects, "button:updatesOk"));
    assert!(!has_rect(&h.state().rects, "button:updatesCheckAgain"));
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert_eq!(h.state().actions, [updates_api::Action::Close]);
}

struct UpdatesWebUi {
    message: Option<String>,
    closed: bool,
    pass: Pass,
    rects: Vec<(String, Rect)>,
    bounds: Rect,
}

impl HasRects for UpdatesWebUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
}

impl P19cState for UpdatesWebUi {
    fn pass_mut(&mut self) -> &mut Pass {
        &mut self.pass
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }
    fn set_rects(&mut self, rects: Vec<(String, Rect)>) {
        self.rects = rects;
    }
}

fn draw_updates_web(ui: &mut egui::Ui, state: &mut UpdatesWebUi) {
    let labels = Labels::default();
    let text = LabelsText(&labels);
    if updates_view::web_dialog(ui, state.message.as_deref(), &text) {
        state.closed = true;
    }
}

#[test]
fn updates_web_dialog_reports_unsupported_check_and_dismisses() {
    let mut h = p19c_harness(
        UpdatesWebUi {
            message: Some("Update check is not supported in the web browser.".into()),
            closed: false,
            pass: Pass::Real,
            rects: Vec::new(),
            bounds: Rect::NOTHING,
        },
        draw_updates_web,
        vec2(900.0, 600.0),
    );
    h.run_steps(4);
    assert!(has_rect(&h.state().rects, "button:updatesWebOk"));
    h.get_by_label("Update check is not supported in the web browser.");
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().rects.is_empty(), "{pass:?} published web update controls");
        assert!(!h.state().closed);
    }
    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    click_id(&mut h, "button:updatesWebOk");
    assert!(h.state().closed);

    let mut h = p19c_harness(
        UpdatesWebUi {
            message: Some("Update check is not supported in the web browser.".into()),
            closed: false,
            pass: Pass::Real,
            rects: Vec::new(),
            bounds: Rect::NOTHING,
        },
        draw_updates_web,
        vec2(900.0, 600.0),
    );
    h.run_steps(4);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.state().closed);
}

// --------------------------------------------------------------------------------- Keyboard shortcuts

struct KeymapUi {
    rows: Vec<keymap_api::BindingRow>,
    fixed: Vec<keymap_api::FixedKeyRow>,
    can_reset_all: bool,
    mac: bool,
    intents: Vec<keymap_api::Intent>,
    pass: Pass,
    rects: Vec<(String, Rect)>,
    bounds: Rect,
}

impl HasRects for KeymapUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
}

impl P19cState for KeymapUi {
    fn pass_mut(&mut self) -> &mut Pass {
        &mut self.pass
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }
    fn set_rects(&mut self, rects: Vec<(String, Rect)>) {
        self.rects = rects;
    }
}

fn draw_keymap(ui: &mut egui::Ui, state: &mut KeymapUi) {
    let labels = Labels::default();
    let text = LabelsText(&labels);
    let view = keymap_view::View { rows: &state.rows, fixed: &state.fixed, can_reset_all: state.can_reset_all, mac: state.mac, list_height: 400.0 };
    if let Some(intent) = keymap_view::body(ui, &text, view) {
        state.intents.push(intent);
    }
}

fn keymap_state() -> KeymapUi {
    KeymapUi {
        rows: vec![
            keymap_api::BindingRow {
                id: "view.survey".into(),
                label: "Survey view",
                default: Some("N"),
                shortcut: Some("N".into()),
                changed: false,
                recording: false,
            },
            keymap_api::BindingRow {
                id: "view.detail".into(),
                label: "Detail view",
                default: Some("D"),
                shortcut: None,
                changed: true,
                recording: false,
            },
            keymap_api::BindingRow {
                id: "panel.presets".into(),
                label: "Presets",
                default: Some("P"),
                shortcut: Some("P".into()),
                changed: true,
                recording: true,
            },
            keymap_api::BindingRow {
                id: "edit.redo".into(),
                label: "Redo",
                default: Some("Cmd+Shift+Z"),
                shortcut: Some("Cmd+Shift+Z".into()),
                changed: false,
                recording: false,
            },
        ],
        fixed: vec![
            keymap_api::FixedKeyRow { shortcut: "1".into(), label: "Rate ★", struck: false },
            keymap_api::FixedKeyRow { shortcut: "Shift+0".into(), label: "Clear rating and advance", struck: true },
        ],
        can_reset_all: true,
        mac: true,
        intents: Vec::new(),
        pass: Pass::Real,
        rects: Vec::new(),
        bounds: Rect::NOTHING,
    }
}

#[test]
fn keymap_editor_filters_records_clears_resets_and_stays_measurement_safe() {
    let mut h = p19c_harness(keymap_state(), draw_keymap, vec2(1100.0, 900.0));
    assert_p19c_passes_stable(
        &mut h,
        "Keyboard shortcuts",
        &[
            "field:shortcutsSearch",
            "check:shortcuts.showAll",
            "button:shortcutsResetAll",
            "button:shortcut-view.survey",
            "button:shortcutClear-view.survey",
            "button:shortcutReset-view.survey",
            "button:shortcut-panel.presets",
            "button:shortcut-edit.redo",
        ],
        |state| format!("{:?}|{:?}|{:?}|{}|{}", state.rows, state.fixed, state.intents, state.can_reset_all, state.mac),
    );
    assert!(!has_rect(&h.state().rects, "button:shortcut-view.detail"));
    h.get_by_label("⇧⌘Z");

    click_id(&mut h, "check:shortcuts.showAll");
    h.run_steps(2);
    assert!(has_rect(&h.state().rects, "button:shortcut-view.detail"));
    click_id(&mut h, "button:shortcut-view.detail");
    assert_eq!(h.state().intents, [keymap_api::Intent::StartRecording("view.detail".into())]);
    h.state_mut().intents.clear();
    h.state_mut().rows[1].recording = true;
    h.run_steps(2);
    click_id(&mut h, "button:shortcut-view.detail");
    assert_eq!(h.state().intents, [keymap_api::Intent::StopRecording]);
    h.state_mut().intents.clear();

    click_id(&mut h, "button:shortcutClear-view.survey");
    assert_eq!(h.state().intents, [keymap_api::Intent::Clear("view.survey".into())]);
    h.state_mut().intents.clear();
    click_id(&mut h, "button:shortcutReset-panel.presets");
    assert_eq!(h.state().intents, [keymap_api::Intent::Reset("panel.presets".into())]);
    h.state_mut().intents.clear();
    click_id(&mut h, "button:shortcutsResetAll");
    assert_eq!(h.state().intents, [keymap_api::Intent::ResetAll]);
    h.state_mut().intents.clear();

    let search = rect_at(&h.state().rects, "field:shortcutsSearch").center();
    replace_text_at(&mut h, search, "detail");
    h.run_steps(2);
    assert!(has_rect(&h.state().rects, "button:shortcut-view.detail"));
    assert!(!has_rect(&h.state().rects, "button:shortcut-view.survey"));
    let search = rect_at(&h.state().rects, "field:shortcutsSearch").center();
    replace_text_at(&mut h, search, "⇧⌘Z");
    h.run_steps(2);
    assert!(has_rect(&h.state().rects, "button:shortcut-edit.redo"));
    assert!(!has_rect(&h.state().rects, "button:shortcut-view.detail"));
}

// --------------------------------------------------------------------------------- Credits models table

struct CreditsUi {
    models: Vec<credits_api::Model>,
    total_commits: u64,
    pass: Pass,
    rects: Vec<(String, Rect)>,
    bounds: Rect,
}

impl HasRects for CreditsUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
}

impl P19cState for CreditsUi {
    fn pass_mut(&mut self) -> &mut Pass {
        &mut self.pass
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }
    fn set_rects(&mut self, rects: Vec<(String, Rect)>) {
        self.rects = rects;
    }
}

fn draw_credits(ui: &mut egui::Ui, state: &mut CreditsUi) {
    let labels = Labels::default();
    let text = LabelsText(&labels);
    credits_view::models(ui, &state.models, state.total_commits, &text);
}

#[test]
fn credits_model_table_renders_formatted_rows_and_empty_state() {
    let state = CreditsUi {
        models: vec![
            credits_api::Model { company: "Anthropic", model: "Claude", version: "4", commits: 1200, lines_added: 3000, lines_deleted: 500 },
            credits_api::Model { company: "OpenAI", model: "GPT", version: "5", commits: 800, lines_added: 1000, lines_deleted: 250 },
        ],
        total_commits: 2000,
        pass: Pass::Real,
        rects: Vec::new(),
        bounds: Rect::NOTHING,
    };
    let mut h = p19c_harness(state, draw_credits, vec2(1200.0, 700.0));
    assert_p19c_passes_stable(&mut h, "Credits models", &[], |state| format!("{:?}|{}", state.models, state.total_commits));
    for text in ["Company", "Model", "Version", "Commits", "% of all commits", "Lines +/−", "Claude", "1,200", "60%", "+3,000 / −500"] {
        h.get_by_label(text);
    }
    assert_eq!(h.query_all_by_label("Anthropic").count(), 2, "row and company cell");
    assert_eq!(h.query_all_by_label("OpenAI").count(), 2, "row and company cell");
    h.get_by_label("GPT");
    h.get_by_label("40%");

    h.state_mut().models.clear();
    h.run_steps(2);
    h.get_by_label("No model credits were built into this copy.");
    assert!(h.query_by_label("Company").is_none());
}

// --------------------------------------------------------------------------------- Keyword set

struct KeywordSetUi {
    draft: keyword_api::Draft,
    replacing: bool,
    blocked: bool,
    accepted: Option<keyword_api::Draft>,
    closed: bool,
    pass: Pass,
    rects: Vec<(String, Rect)>,
    bounds: Rect,
}

impl HasRects for KeywordSetUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
}

impl P19cState for KeywordSetUi {
    fn pass_mut(&mut self) -> &mut Pass {
        &mut self.pass
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }
    fn set_rects(&mut self, rects: Vec<(String, Rect)>) {
        self.rects = rects;
    }
}

fn draw_keyword_set(ui: &mut egui::Ui, state: &mut KeywordSetUi) {
    let labels = Labels::default();
    let text = LabelsText(&labels);
    if let Some(output) = keyword_view::show(ui, &mut state.draft, state.replacing, craft::theme::Mode::Dark, state.blocked, &text) {
        if let Some(accepted) = output.accepted {
            state.accepted = Some(accepted);
        }
        if output.closed {
            state.closed = true;
        }
    }
}

#[test]
fn keyword_set_form_edits_nine_equal_slots_and_closes_on_save_cancel_or_escape() {
    let mut h = p19c_harness(
        KeywordSetUi {
            draft: keyword_api::Draft::new("Weddings", &["ceremony".into(), "reception".into()], false),
            replacing: true,
            blocked: false,
            accepted: None,
            closed: false,
            pass: Pass::Real,
            rects: Vec::new(),
            bounds: Rect::NOTHING,
        },
        draw_keyword_set,
        vec2(1100.0, 900.0),
    );
    assert_p19c_passes_stable(
        &mut h,
        "Keyword set",
        &[
            "dialog:window",
            "field:keywordSetName",
            "field:keywordSetSlot:1",
            "field:keywordSetSlot:9",
            "check:keywordSetAsNew",
            "button:dialogOk",
            "button:dialogCancel",
        ],
        |state| format!("{:?}|{:?}|{}|{}", state.draft, state.accepted, state.replacing, state.closed),
    );
    let slots: Vec<Rect> = (1..=keyword_api::SLOT_COUNT).map(|index| rect_at(&h.state().rects, &format!("field:keywordSetSlot:{index}"))).collect();
    for slot in &slots {
        assert!(slot.width() >= 100.0, "{slot:?}");
        assert!((slot.width() - slots[0].width()).abs() < 1.0, "{slot:?} vs {:?}", slots[0]);
        assert!((slot.height() - slots[0].height()).abs() < 1.0, "{slot:?} vs {:?}", slots[0]);
    }

    let name = rect_at(&h.state().rects, "field:keywordSetName").center();
    replace_text_at(&mut h, name, "Ceremonies");
    h.run_steps(2);
    assert_eq!(h.state().draft.name, "Ceremonies");
    let slot = rect_at(&h.state().rects, "field:keywordSetSlot:3").center();
    replace_text_at(&mut h, slot, "harbour");
    h.run_steps(2);
    assert_eq!(h.state().draft.slots[2], "harbour");
    click_id(&mut h, "check:keywordSetAsNew");
    h.run_steps(2);
    assert!(h.state().draft.as_new);
    click_id(&mut h, "button:dialogOk");
    let accepted = h.state().accepted.clone().expect("Save returns the edited draft");
    assert_eq!(accepted.name, "Ceremonies");
    assert_eq!(accepted.slots.len(), keyword_api::SLOT_COUNT);
    assert_eq!(accepted.slots[2], "harbour");
    assert!(accepted.as_new && h.state().closed);

    h.state_mut().accepted = None;
    h.state_mut().closed = false;
    h.run_steps(2);
    click_id(&mut h, "button:dialogCancel");
    assert!(h.state().closed && h.state().accepted.is_none());

    h.state_mut().closed = false;
    h.state_mut().draft.as_new = false;
    h.run_steps(2);
    let slot = rect_at(&h.state().rects, "field:keywordSetSlot:2").center();
    replace_text_at(&mut h, slot, "discard this slot");
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.state().closed && h.state().accepted.is_none(), "Escape from a dirty slot cancels the whole dialog");

    h.state_mut().replacing = false;
    h.state_mut().closed = false;
    h.run_steps(2);
    assert!(!has_rect(&h.state().rects, "check:keywordSetAsNew"));
    h.state_mut().blocked = true;
    h.run_steps(2);
    click_id(&mut h, "button:dialogOk");
    assert!(h.state().accepted.is_none() && !h.state().closed, "a blocked dialog cannot submit");
}

// --------------------------------------------------------------------------------- Lightroom destination

struct LightroomUi {
    catalog: &'static str,
    library: &'static str,
    photos: usize,
    can_pick_folder: bool,
    draft: lightroom_api::Draft,
    intents: Vec<lightroom_api::Intent>,
    pass: Pass,
    rects: Vec<(String, Rect)>,
    bounds: Rect,
}

impl HasRects for LightroomUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
}

impl P19cState for LightroomUi {
    fn pass_mut(&mut self) -> &mut Pass {
        &mut self.pass
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }
    fn set_rects(&mut self, rects: Vec<(String, Rect)>) {
        self.rects = rects;
    }
}

fn draw_lightroom_destination(ui: &mut egui::Ui, state: &mut LightroomUi) {
    let labels = Labels::default();
    let text = LabelsText(&labels);
    let view = lightroom_view::View { catalog: state.catalog, library: state.library, photos: state.photos, can_pick_folder: state.can_pick_folder };
    if let Some(intent) = lightroom_view::body(ui, &mut state.draft, view, &text) {
        state.intents.push(intent);
    }
}

#[test]
fn lightroom_destination_dialog_edits_choices_disables_merge_only_controls_and_keeps_drafts() {
    let mut h = p19c_harness(
        LightroomUi {
            catalog: "/photos/Travel.lrcat",
            library: "Open library",
            photos: 7,
            can_pick_folder: true,
            draft: lightroom_api::Draft { new_library: true, name: "Travel".into(), location: "/initial".into(), dont_ask: false },
            intents: Vec::new(),
            pass: Pass::Real,
            rects: Vec::new(),
            bounds: Rect::NOTHING,
        },
        draw_lightroom_destination,
        vec2(1200.0, 900.0),
    );
    assert_p19c_passes_stable(
        &mut h,
        "Lightroom destination",
        &[
            "radio:lightroomDestination-open",
            "radio:lightroomDestination-new",
            "field:lightroomLibraryName",
            "field:lightroomLibraryLocation",
            "button:lightroomLibraryChoose",
            "check:lightroomDontAsk",
        ],
        |state| format!("{:?}|{:?}|{}|{}", state.draft, state.intents, state.photos, state.can_pick_folder),
    );
    h.get_by_label("Create a new library");
    h.get_by_label("Merge into the open library “Open library” (7 photos)");

    click_id(&mut h, "check:lightroomDontAsk");
    assert!(!h.state().draft.dont_ask, "the merge-only checkbox is disabled while creating a library");
    let name = rect_at(&h.state().rects, "field:lightroomLibraryName").center();
    replace_text_at(&mut h, name, "Summer proofs");
    h.run_steps(2);
    assert_eq!(h.state().draft.name, "Summer proofs");
    let location = rect_at(&h.state().rects, "field:lightroomLibraryLocation").center();
    replace_text_at(&mut h, location, "/typed/destination");
    h.run_steps(2);
    assert_eq!(h.state().draft.location, "/typed/destination");
    h.state_mut().intents.clear();
    click_id(&mut h, "button:lightroomLibraryChoose");
    assert_eq!(h.state().intents, [lightroom_api::Intent::ChooseFolder]);

    h.state_mut().intents.clear();
    click_id(&mut h, "radio:lightroomDestination-open");
    h.run_steps(2);
    assert!(!h.state().draft.new_library);
    click_id(&mut h, "button:lightroomLibraryChoose");
    assert!(h.state().intents.is_empty(), "merge mode disables the new-library picker");
    let disabled_name = rect_at(&h.state().rects, "field:lightroomLibraryName").center();
    replace_text_at(&mut h, disabled_name, "must not edit");
    assert_eq!(h.state().draft.name, "Summer proofs");

    click_id(&mut h, "check:lightroomDontAsk");
    assert!(h.state().draft.dont_ask);
    click_id(&mut h, "radio:lightroomDestination-new");
    h.run_steps(2);
    assert!(h.state().draft.new_library && h.state().draft.dont_ask, "switching to a new library remembers the merge preference");
    assert!(!h.state().draft.displayed_dont_ask());
    click_id(&mut h, "check:lightroomDontAsk");
    assert!(h.state().draft.dont_ask, "disabled checkbox must not erase the remembered setting");
    click_id(&mut h, "radio:lightroomDestination-open");
    h.run_steps(2);
    assert!(h.state().draft.displayed_dont_ask(), "switching back restores the remembered checkbox");

    h.state_mut().can_pick_folder = false;
    h.state_mut().photos = 1;
    h.run_steps(2);
    assert!(!has_rect(&h.state().rects, "button:lightroomLibraryChoose"));
    h.get_by_label("Merge into the open library “Open library” (1 photo)");
}

// --------------------------------------------------------------------------------- Import review

#[derive(Default)]
struct ImportTestHost {
    thumbnails: Vec<(usize, usize)>,
    retained: Vec<HashSet<u32>>,
}

impl import_view::Host for ImportTestHost {
    fn thumbnail(&mut self, index: usize, edge: usize) -> Option<(egui::TextureId, [usize; 2])> {
        self.thumbnails.push((index, edge));
        Some((egui::TextureId::User(17), [192, 128]))
    }

    fn retain_thumbnails(&mut self, visible: &HashSet<u32>) {
        self.retained.push(visible.clone());
    }
}

struct ImportUi {
    candidates: Vec<import_api::Candidate<'static>>,
    selection: import_api::Selection,
    draft: ImportDraft,
    scan_limited: bool,
    unreadable: usize,
    unsupported: usize,
    workspace: bool,
    thumb_size: f32,
    live_library: bool,
    source_summary: Option<SourceSummary>,
    sources_len: usize,
    source_joined: String,
    can_copy: bool,
    pick_folder: bool,
    albums: Vec<AlbumEntry>,
    presets: Vec<Entry<String>>,
    metadata: Vec<String>,
    recipe: Vec<Number<'static>>,
    folder_error: Option<String>,
    unknown_folder: Vec<String>,
    unknown_rename: Vec<String>,
    destination_example: Option<String>,
    backup_example: Option<String>,
    intents: Vec<import_api::Intent>,
    host: ImportTestHost,
    pass: Pass,
    rects: Vec<(String, Rect)>,
    used: Rect,
}

impl HasRects for ImportUi {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
}

fn import_ui() -> ImportUi {
    let candidates = vec![
        import_api::Candidate {
            path: "a.jpg",
            name: "a.jpg",
            format: "JPG",
            width: 6000,
            height: 4000,
            file_size: 2_500_000,
            captured: Some("2024-05-06T07:08:09"),
            ..Default::default()
        },
        import_api::Candidate { path: "b.jpg", name: "b.jpg", format: "JPG", duplicate: Some("path"), existing: Some(10), ..Default::default() },
        import_api::Candidate { path: "c.png", name: "c.png", format: "PNG", duplicate: Some("content"), ..Default::default() },
        import_api::Candidate {
            path: "d.png",
            name: "d.png",
            format: "PNG",
            duplicate: Some("path"),
            existing: Some(11),
            in_trash: true,
            ..Default::default()
        },
        import_api::Candidate {
            path: "bad.png",
            name: "bad.png",
            format: "PNG",
            error: Some("Permission denied (os error 13)"),
            ..Default::default()
        },
        import_api::Candidate { path: "browsed.png", name: "browsed.png", format: "PNG", local: true, existing: Some(12), ..Default::default() },
    ];
    let selection = import_api::Selection {
        checked: vec![true, false, false, true, false, true],
        trashed: vec![false, false, false, true, false, false],
        copy: false,
        move_files: false,
        on_deleted: "restore".into(),
        last_clicked: None,
    };
    ImportUi {
        candidates,
        selection,
        draft: ImportDraft { on_deleted: "restore".into(), ..Default::default() },
        scan_limited: true,
        unreadable: 2,
        unsupported: 1,
        workspace: true,
        thumb_size: import_api::THUMB_SIZE_DEFAULT,
        live_library: true,
        source_summary: Some(SourceSummary::Folder("Trip".into())),
        sources_len: 1,
        source_joined: "/photos/Trip".into(),
        can_copy: true,
        pick_folder: true,
        albums: vec![AlbumEntry { id: 1, name: "Trip Album".into(), parent: None, depth: 0, folder: false, smart: false, blocked: None }],
        presets: vec![Entry::new(String::new(), "None"), Entry::new("warm".into(), "Warm")],
        metadata: vec!["Copyright".into()],
        recipe: vec![Number { id: "light.exposure", label: "Exposure", min: -5.0, max: 5.0, default: 0.0, step: 0.1, decimals: 2 }],
        folder_error: None,
        unknown_folder: Vec::new(),
        unknown_rename: Vec::new(),
        destination_example: Some("/photos/out/2024/20240506/frame-1.jpg".into()),
        backup_example: Some("/backup/2024/20240506/frame-1.jpg".into()),
        intents: Vec::new(),
        host: ImportTestHost::default(),
        pass: Pass::Real,
        rects: Vec::new(),
        used: Rect::NOTHING,
    }
}

fn draw_import_review(ui: &mut egui::Ui, state: &mut ImportUi) {
    let _ = registry::take_registries(ui.ctx());
    let labels = Labels::default();
    let text = LabelsText(&labels);
    let ImportUi {
        candidates,
        selection,
        draft,
        scan_limited,
        unreadable,
        unsupported,
        workspace,
        thumb_size,
        live_library,
        source_summary,
        sources_len,
        source_joined,
        can_copy,
        pick_folder,
        albums,
        presets,
        metadata,
        recipe,
        folder_error,
        unknown_folder,
        unknown_rename,
        destination_example,
        backup_example,
        intents,
        host,
        pass,
        rects,
        used,
    } = state;
    let info = import_view::Info {
        workspace: *workspace,
        thumb_size: *thumb_size,
        live_library: *live_library,
        source_summary: source_summary.as_ref(),
        sources_len: *sources_len,
        source_joined,
        can_copy: *can_copy,
        pick_folder: *pick_folder,
        field_edges: None,
        albums,
        presets,
        metadata,
        recipe,
        folder_error: folder_error.as_deref(),
        unknown_folder,
        unknown_rename,
        destination_example: destination_example.as_deref(),
        backup_example: backup_example.as_deref(),
        help: template_help(),
    };
    let mut review = import_api::Review {
        candidates: candidates.as_slice(),
        selection: selection.clone(),
        draft: draft.clone(),
        scan_limited: *scan_limited,
        unreadable: *unreadable,
        unsupported: *unsupported,
    };
    let (produced, area) = match *pass {
        Pass::Real => {
            import_view::note_body_room(ui, ui.available_height());
            let produced = import_view::body(ui, &mut review, &info, &labels, &text, host);
            import_view::note_dialog_bottom(ui);
            (produced, ui.min_rect())
        }
        Pass::Sizing => {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
            import_view::note_body_room(&child, child.available_height());
            let produced = import_view::body(&mut child, &mut review, &info, &labels, &text, host);
            import_view::note_dialog_bottom(&child);
            (produced, child.min_rect())
        }
        Pass::Measure => {
            let ctx = ui.ctx().clone();
            let mut produced = Vec::new();
            craft::ui::runtime::measure::run(&ctx, || {
                import_view::note_body_room(ui, ui.available_height());
                produced = import_view::body(ui, &mut review, &info, &labels, &text, host);
                import_view::note_dialog_bottom(ui);
            });
            (produced, ui.min_rect())
        }
    };
    if *pass == Pass::Real {
        *selection = review.selection;
        *draft = review.draft;
        intents.extend(produced);
    }
    *used = area;
    *rects = registry::take_registries(ui.ctx()).0;
}

fn import_harness(state: ImportUi) -> Harness<'static, ImportUi> {
    Harness::builder()
        .with_context_setup(setup)
        .allow_missing_glyphs()
        .with_size(vec2(1300.0, 1100.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(draw_import_review, state)
}

fn import_painted_text(shape: &egui::Shape, out: &mut Vec<String>) {
    match shape {
        egui::Shape::Text(text) => out.push(text.galley.text().to_string()),
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| import_painted_text(shape, out)),
        _ => {}
    }
}

fn import_painted(h: &Harness<'_, ImportUi>) -> Vec<String> {
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        import_painted_text(&clipped.shape, &mut out);
    }
    out
}

fn import_shift_click(h: &mut Harness<'_, ImportUi>, at: Pos2) {
    let modifiers = Modifiers { shift: true, ..Modifiers::NONE };
    h.event(Event::ModifiersChanged(modifiers));
    h.event(Event::PointerMoved(at));
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers });
        h.run_steps(2);
    }
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(1);
}

fn import_snapshot(state: &ImportUi) -> String {
    format!("{:?}|{:?}|{:?}|{}|{}", state.selection, state.draft, state.intents, state.host.thumbnails.len(), state.host.retained.len())
}

#[test]
fn import_review_renders_counts_notes_badges_form_sections_and_type_controls() {
    let mut h = import_harness(import_ui());
    h.run_steps(3);
    let painted = import_painted(&h);
    for line in [
        "6 found · 3 selected",
        "· 1 already in the library",
        "· 1 identical copies",
        "· 1 in Recently Deleted",
        "Stopped at the scan limit: there may be more photos · 2 folders could not be read · 1 file skipped (not a supported photo type)",
        "Folder “Trip” (and its subfolders)",
        "In library",
        "Duplicate",
        "Will be restored",
        "Unreadable",
    ] {
        assert!(painted.iter().any(|text| text == line), "missing {line:?} in {painted:?}");
    }
    for id in [
        "label:importScanNote",
        "label:importSource",
        "label:importModeHelp",
        "button:importAll",
        "button:importNone",
        "button:importType:JPG",
        "button:importType:PNG",
        "slider:importThumbSize",
        "sliderValue:importThumbSize",
        "button:importAdd",
        "button:importCopy",
        "button:importMove",
        "albumPicker:import-album",
        "combo:importPreset",
        "combo:importMetadata",
        "field:importKeywords",
        "button:importRecipeToggle",
        "combo:importOnDeleted",
    ] {
        assert!(has_rect(&h.state().rects, id), "missing control {id}");
    }
    h.get_by_label("bad.png · Unreadable");
    h.get_by_label("b.jpg · Duplicate");
    h.get_by_label("c.png · Duplicate");

    let nodes = h.get_by_label("bad.png · Unreadable");
    nodes.hover();
    h.run_steps(60);
    let painted = import_painted(&h);
    assert!(painted.iter().any(|text| text.contains("Permission denied (os error 13)")), "unreadable tooltip missing: {painted:?}");

    h.state_mut().draft.keywords = "beach".into();
    h.run_steps(2);
    assert!(import_painted(&h).iter().any(|text| text == "Keywords and presets apply to new files only, not to photos already in Local"));

    click_id(&mut h, "button:importNone");
    h.run_steps(2);
    assert_eq!(h.state().selection.selected_count(&h.state().candidates), 0);
    assert!(import_painted(&h).iter().any(|text| text == "6 found · 0 selected"));
    click_id(&mut h, "button:importAll");
    h.run_steps(2);
    assert_eq!(h.state().selection.selected_paths(&h.state().candidates), ["a.jpg", "d.png", "browsed.png"]);

    click_id(&mut h, "button:importType:JPG");
    assert_eq!(h.state().selection.selected_paths(&h.state().candidates), ["d.png", "browsed.png"]);
    assert!(!h.state().selection.type_checked(&h.state().candidates, "JPG"));
    click_id(&mut h, "button:importType:JPG");
    assert_eq!(h.state().selection.selected_paths(&h.state().candidates), ["a.jpg", "d.png", "browsed.png"]);
    assert!(h.state().selection.type_checked(&h.state().candidates, "JPG"));

    let d_rect = rect_at(&h.state().rects, "import:3").center();
    click_at(&mut h, d_rect);
    h.run_steps(2);
    assert!(!h.state().selection.is_trashed(0), "fixture sanity");
    assert!(!h.state().selection.checked[3]);
    assert!(import_painted(&h).iter().any(|text| text == "In Recently Deleted"));

    click_id(&mut h, "button:importCopy");
    h.run_steps(2);
    assert!(h.state().selection.copy && h.state().draft.copy);
    assert_eq!(h.state().selection.selected_paths(&h.state().candidates), ["a.jpg"]);
    assert!(!import_painted(&h).iter().any(|text| text == "Keywords and presets apply to new files only, not to photos already in Local"));
    let d_copy_rect = rect_at(&h.state().rects, "import:3").center();
    click_at(&mut h, d_copy_rect);
    h.run_steps(2);
    assert_eq!(h.state().selection.selected_paths(&h.state().candidates), ["a.jpg", "d.png"], "copying still offers a photo in Recently Deleted");
    for id in ["button:importDest", "button:importBackup", "check:importDng", "field:importRename", "combo:importOrganize", "label:importBackup"] {
        assert!(has_rect(&h.state().rects, id), "missing copy control {id}");
    }
    let painted = import_painted(&h);
    assert!(painted.iter().any(|text| text == "Example: /photos/out/2024/20240506/frame-1.jpg"), "{painted:?}");
    assert!(painted.iter().any(|text| text == "Backup: /backup/2024/20240506/frame-1.jpg"), "{painted:?}");
    click_id(&mut h, "button:importDest");
    click_id(&mut h, "button:importBackup");
    assert!(h.state().intents.contains(&import_api::Intent::PickDestination));
    assert!(h.state().intents.contains(&import_api::Intent::PickBackup));
}

#[test]
fn import_review_shift_click_keeps_duplicates_unchanged_and_thumbnail_size_drives_host_edges() {
    let mut h = import_harness(import_ui());
    h.run_steps(3);
    let first = rect_at(&h.state().rects, "import:0").center();
    click_at(&mut h, first);
    h.run_steps(2);
    assert_eq!(h.state().selection.checked, [false, false, false, true, false, true]);
    let trashed = rect_at(&h.state().rects, "import:3").center();
    import_shift_click(&mut h, trashed);
    assert_eq!(h.state().selection.checked, [false, false, false, false, false, true], "the range skips non-importable duplicates");
    assert_eq!(h.state().selection.selected_paths(&h.state().candidates), ["browsed.png"]);
    import_shift_click(&mut h, first);
    assert_eq!(h.state().selection.checked, [true, false, false, true, false, true]);

    let old_edge = h.state().host.thumbnails.iter().map(|(_, edge)| *edge).max().unwrap();
    assert!(h.state().host.retained.iter().any(|visible| visible.contains(&0) && visible.contains(&3)));
    assert!(h.state().host.thumbnails.iter().any(|(index, _)| *index == 0));
    let field = rect_at(&h.state().rects, "sliderValue:importThumbSize").center();
    replace_text_at(&mut h, field, "240");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(h.state().intents.contains(&import_api::Intent::SetThumbSize(240.0)), "{:?}", h.state().intents);
    assert_eq!(h.state().selection.checked, [true, false, false, true, false, true], "changing size keeps the selection");
    h.state_mut().intents.clear();
    h.state_mut().host.thumbnails.clear();
    h.state_mut().thumb_size = 240.0;
    h.run_steps(3);
    let new_edge = h.state().host.thumbnails.iter().map(|(_, edge)| *edge).max().unwrap();
    assert!(new_edge > old_edge, "a larger thumbnail requests a sharper host preview: {old_edge} -> {new_edge}");
}

#[test]
fn import_review_sizing_and_measurement_passes_stay_pure() {
    let mut h = import_harness(import_ui());
    h.run_steps(3);
    assert!(has_rect(&h.state().rects, "import:0"));
    let before = import_snapshot(h.state());

    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        let used = h.state().used;
        assert!(used.is_finite() && used.width() > 0.0 && used.height() > 0.0, "{pass:?} must measure a real body");
        h.run_steps(1);
        assert_eq!(h.state().used, used, "{pass:?} layout was unstable across frames");
        assert!(h.state().rects.is_empty(), "{pass:?} published controls: {:?}", h.state().rects);
        assert_eq!(import_snapshot(h.state()), before, "{pass:?} changed the draft, selection, intents or host");
        assert_eq!(h.ctx.memory(|memory| memory.focused()), None, "{pass:?} took focus");
    }

    h.state_mut().pass = Pass::Real;
    h.run_steps(2);
    assert!(has_rect(&h.state().rects, "import:0"));
    assert!(has_rect(&h.state().rects, "button:importAll"));
}

mod p19d2_dialogs {
    use super::*;
    use craft::ui::runtime::overlay::CloseReason;
    use lightcraft_workspace_api::dialogs::common::{
        AllMetadataSnapshot, CapturePreview, CaptureTimeDraft, CaptureTimeSnapshot, ContactSheetDraft, KeywordTagDraft, LabelNamesDraft,
        LabelSetSnapshot, MetadataRow, NewAlbumDraft, WhatsNewBlock, welcome_pages,
    };
    use lightcraft_workspace_api::dialogs::shell::BACKDROP_SHOWN;
    use lightcraft_workspace_ui::dialogs::shell::{self, FooterSpec, ShellWidth};
    use lightcraft_workspace_ui::dialogs::{small, welcome, whats_new};

    #[derive(Clone, Debug, PartialEq)]
    struct ShellOutcome {
        real: bool,
        window: Rect,
    }

    impl Default for ShellOutcome {
        fn default() -> Self {
            Self { real: false, window: Rect::NOTHING }
        }
    }

    struct ShellUi {
        pass: Pass,
        draft: String,
        blocked: bool,
        closes: usize,
        confirms: usize,
        last: ShellOutcome,
        rects: Vec<(String, Rect)>,
        bounds: Rect,
    }

    impl ShellUi {
        fn new(blocked: bool) -> Self {
            Self {
                pass: Pass::Real,
                draft: "Ready".into(),
                blocked,
                closes: 0,
                confirms: 0,
                last: ShellOutcome::default(),
                rects: Vec::new(),
                bounds: Rect::NOTHING,
            }
        }
    }

    impl HasRects for ShellUi {
        fn rects(&self) -> &[(String, Rect)] {
            &self.rects
        }
    }

    impl P19cState for ShellUi {
        fn pass_mut(&mut self) -> &mut Pass {
            &mut self.pass
        }
        fn bounds(&self) -> Rect {
            self.bounds
        }
        fn set_bounds(&mut self, bounds: Rect) {
            self.bounds = bounds;
        }
        fn set_rects(&mut self, rects: Vec<(String, Rect)>) {
            self.rects = rects;
        }
    }

    fn draw_shell(ui: &mut egui::Ui, state: &mut ShellUi) {
        let can_confirm = !state.draft.trim().is_empty();
        let blocked = state.blocked;
        let options = shell::ShellOptions {
            id: egui::Id::unique("p19d2-shell-dialog"),
            title: "Create Test",
            width: ShellWidth::Auto { initial: 380.0 },
            settings: false,
            blocked,
            footer: vec![
                FooterSpec { label: "Cancel".into(), name: "button:dialogCancel".into(), enabled: true, primary: false },
                FooterSpec { label: "Create".into(), name: "button:dialogOk".into(), enabled: true, primary: true },
            ],
            ok: Some(1),
            primary: true,
            close_on_enter: false,
            fit_lists: false,
            resizable: None,
            dim: false,
            title_bar: None,
            keep_outside: true,
        };
        let output = shell::show(ui, options, |ui| {
            let confirm = shell::dialog_button(ui, "button:shellBody", "Body action");
            ui.label("Shell body");
            shell::BodyOutcome { can_confirm: Some(can_confirm), confirm, close: false }
        });
        let Some(output) = output else {
            state.last = ShellOutcome::default();
            return;
        };
        let decision = shell::resolve_dismiss(shell::DismissInput {
            blocked,
            close_outside: true,
            backdrop: false,
            popup_was_open: output.popup_was_open,
            escaped_field: false,
            escape_taken: false,
            closed: output.closed,
            can_confirm,
            picked: output.picked,
            ok_at: Some(1),
            informational: false,
            body_confirm: output.body.confirm,
            body_close: output.body.close,
        });
        if output.real {
            state.confirms += usize::from(decision.confirm);
            state.closes += usize::from(decision.close);
        }
        state.last = ShellOutcome { real: output.real, window: output.window_rect };
    }

    fn shell_snapshot(state: &ShellUi) -> String {
        format!("{}|{}", state.draft, state.blocked)
    }

    #[test]
    fn modal_shell_renders_controls_and_resolves_confirm_close_and_dismiss_policy() {
        let mut h = p19c_harness(ShellUi::new(false), draw_shell, vec2(900.0, 700.0));
        assert_p19c_passes_stable(
            &mut h,
            "modal shell",
            &["dialog:window", "button:dialogCancel", "button:dialogOk", "button:shellBody"],
            shell_snapshot,
        );
        let window = h.state().last.window;
        assert!(window.is_finite() && window.width() > 0.0 && window.height() > 0.0);
        assert!(h.state().last.real);

        click_id(&mut h, "button:dialogOk");
        assert_eq!(h.state().confirms, 1, "the footer OK resolves to confirm");
        assert_eq!(h.state().closes, 0);
        click_id(&mut h, "button:dialogCancel");
        assert_eq!(h.state().closes, 1, "the footer Cancel resolves to close");
        assert_eq!(h.state().confirms, 1);
        click_id(&mut h, "button:shellBody");
        assert_eq!(h.state().confirms, 2, "a body confirm contributes to confirmation");

        h.state_mut().blocked = true;
        h.run_steps(2);
        click_id(&mut h, "button:dialogOk");
        click_id(&mut h, "button:dialogCancel");
        assert_eq!((h.state().confirms, h.state().closes), (2, 1), "a blocked shell ignores confirm and close");

        let base = |blocked| shell::DismissInput {
            blocked,
            close_outside: false,
            backdrop: false,
            popup_was_open: false,
            escaped_field: false,
            escape_taken: false,
            closed: None,
            can_confirm: true,
            picked: None,
            ok_at: Some(1),
            informational: false,
            body_confirm: false,
            body_close: false,
        };
        assert!(shell::resolve_dismiss(shell::DismissInput { closed: Some(CloseReason::Escape), ..base(false) }).close);
        assert!(shell::resolve_dismiss(shell::DismissInput { closed: Some(CloseReason::Enter), ..base(false) }).confirm);
        assert_eq!(
            shell::resolve_dismiss(shell::DismissInput { closed: Some(CloseReason::Escape), popup_was_open: true, ..base(false) }),
            shell::DismissDecision::default(),
            "Escape closes a popup without closing the dialog"
        );
        assert_eq!(
            shell::resolve_dismiss(shell::DismissInput { closed: Some(CloseReason::Escape), escape_taken: true, ..base(false) }),
            shell::DismissDecision::default()
        );
        let informational = shell::resolve_dismiss(shell::DismissInput { picked: Some(0), ok_at: Some(0), informational: true, ..base(false) });
        assert!(informational.close && !informational.confirm, "an informational dialog's Close closes and never confirms");
        assert!(shell::resolve_dismiss(shell::DismissInput { close_outside: true, backdrop: true, ..base(false) }).close);
        assert_eq!(
            shell::resolve_dismiss(shell::DismissInput { close_outside: true, backdrop: true, blocked: true, ..base(false) }),
            shell::DismissDecision::default(),
            "blocking takes precedence over backdrop dismissal"
        );
    }

    #[test]
    fn backdrop_clicks_close_only_after_an_outside_press_on_a_shown_dialog() {
        let ctx = egui::Context::default();
        let window = Rect::from_min_size(egui::pos2(80.0, 80.0), vec2(400.0, 300.0));
        let title_bar = Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(1000.0, 40.0));
        let outside = egui::pos2(20.0, 20.0);
        let below_title = egui::pos2(20.0, 200.0);
        let inside = window.center();
        let shown = egui::Id::unique(BACKDROP_SHOWN);
        let raw = |events: Vec<Event>| egui::RawInput { events, ..Default::default() };
        let press = |at| {
            raw(vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
            ])
        };
        let release = |at| {
            raw(vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE },
            ])
        };
        let pass = |input: egui::RawInput, popup: bool| -> bool {
            let mut closed = false;
            let mut output = ctx.run_pass(input, |ctx| {
                closed = shell::clicked_backdrop(ctx, window, Some(title_bar), popup);
                if !closed {
                    let frame = ctx.cumulative_frame_nr();
                    ctx.data_mut(|data| data.insert_temp(shown, frame));
                }
            });
            output.textures_delta.clear();
            closed
        };

        let first = raw(vec![
            Event::PointerButton { pos: below_title, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
            Event::PointerButton { pos: below_title, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE },
        ]);
        assert!(!pass(first, false), "the frame a dialog opens cannot be closed by the click that opened it");

        assert!(!pass(press(inside), false));
        assert!(!pass(release(below_title), false), "a drag that starts inside the dialog does not close it");

        assert!(!pass(press(outside), false));
        assert!(!pass(release(outside), false), "a press in the title-bar band is a window drag");

        assert!(!pass(press(below_title), true));
        assert!(!pass(release(below_title), false), "an outside press while a popup is open belongs to the popup");

        assert!(!pass(press(below_title), false));
        assert!(pass(release(below_title), false), "press and release outside the window closes");
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum SmallView {
        NewAlbum,
        CaptureTime,
        LabelNames,
        AllMetadata,
        KeywordTag,
        ContactSheet,
        Welcome,
        WhatsNew,
    }

    struct SmallUi {
        view: SmallView,
        pass: Pass,
        album: NewAlbumDraft,
        album_submitted: bool,
        capture: CaptureTimeDraft,
        capture_snapshot: CaptureTimeSnapshot,
        labels: LabelNamesDraft,
        label_sets: Vec<LabelSetSnapshot>,
        label_escaped: bool,
        metadata: AllMetadataSnapshot,
        keyword: KeywordTagDraft,
        keyword_submitted: bool,
        keyword_observed: Vec<String>,
        contact: ContactSheetDraft,
        contact_selected: usize,
        welcome_page: usize,
        welcome_closed: bool,
        whats_new: Vec<WhatsNewBlock>,
        rects: Vec<(String, Rect)>,
        bounds: Rect,
    }

    impl SmallUi {
        fn new(view: SmallView) -> Self {
            Self {
                view,
                pass: Pass::Real,
                album: NewAlbumDraft { selected: 2, ..Default::default() },
                album_submitted: false,
                capture: CaptureTimeDraft { time: "2026-09-30 14:05:00".into(), ..Default::default() },
                capture_snapshot: CaptureTimeSnapshot {
                    selected: 2,
                    preview: Some(CapturePreview {
                        name: "LC1200.JPG".into(),
                        current: "2026-09-28T09:30:00".into(),
                        after: Some("2026-09-29T09:30:00".into()),
                        unreadable: false,
                    }),
                },
                labels: LabelNamesDraft::new(&[], ""),
                label_sets: vec![
                    LabelSetSnapshot { name: "Colors".into(), names: std::array::from_fn(|_| String::new()) },
                    LabelSetSnapshot { name: "Review".into(), names: ["Reject", "Needs Work", "Approved", "Retouch", "Print"].map(str::to_owned) },
                ],
                label_escaped: false,
                metadata: AllMetadataSnapshot {
                    title: "All Metadata".into(),
                    exif: vec![
                        MetadataRow { group: "Camera".into(), name: "Model".into(), value: "X100".into(), mixed: false },
                        MetadataRow { group: "Exposure".into(), name: "ISO".into(), value: "200".into(), mixed: false },
                    ],
                    xmp: vec![],
                    note: "No metadata found".into(),
                    search: String::new(),
                    selected_count: 0,
                },
                keyword: KeywordTagDraft { name: "Travel".into(), parent: Some("Places".into()), has_selection: true, ..Default::default() },
                keyword_submitted: false,
                keyword_observed: Vec::new(),
                contact: ContactSheetDraft::default(),
                contact_selected: 5,
                welcome_page: 0,
                welcome_closed: false,
                whats_new: vec![
                    WhatsNewBlock::Release("Unreleased".into()),
                    WhatsNewBlock::Change("First change".into()),
                    WhatsNewBlock::Bullet("A note in the release list.".into()),
                ],
                rects: Vec::new(),
                bounds: Rect::NOTHING,
            }
        }
    }

    impl HasRects for SmallUi {
        fn rects(&self) -> &[(String, Rect)] {
            &self.rects
        }
    }

    impl P19cState for SmallUi {
        fn pass_mut(&mut self) -> &mut Pass {
            &mut self.pass
        }
        fn bounds(&self) -> Rect {
            self.bounds
        }
        fn set_bounds(&mut self, bounds: Rect) {
            self.bounds = bounds;
        }
        fn set_rects(&mut self, rects: Vec<(String, Rect)>) {
            self.rects = rects;
        }
    }

    fn draw_small(ui: &mut egui::Ui, state: &mut SmallUi) {
        let labels = Labels::default();
        let text = LabelsText(&labels);
        let options = lightcraft_workspace_ui::text_field::Options::default();
        match state.view {
            SmallView::NewAlbum => {
                let submitted = small::new_album(ui, &mut state.album, &text);
                state.album_submitted |= submitted;
            }
            SmallView::CaptureTime => small::capture_time(ui, &mut state.capture, &state.capture_snapshot, &text, options),
            SmallView::LabelNames => {
                let sets = &state.label_sets;
                let escaped = small::label_names(ui, &mut state.labels, sets, &text);
                state.label_escaped |= escaped;
            }
            SmallView::AllMetadata => small::all_metadata(ui, &mut state.metadata, &text, options),
            SmallView::KeywordTag => {
                let draft = &mut state.keyword;
                let observed = &mut state.keyword_observed;
                let submitted = small::keyword_tag(ui, draft, &text, &mut |_ui, alias, _response| observed.push(alias.to_owned()));
                state.keyword_submitted |= submitted;
            }
            SmallView::ContactSheet => small::contact_sheet(ui, &mut state.contact, state.contact_selected, &text),
            SmallView::Welcome => {
                let closed = welcome::body(
                    ui,
                    welcome_pages(false),
                    &mut state.welcome_page,
                    "File › Import Photos…",
                    false,
                    &text,
                    welcome::Labels { next: "Next", start: "Get Started" },
                );
                state.welcome_closed |= closed;
            }
            SmallView::WhatsNew => whats_new::body(ui, &state.whats_new),
        }
    }

    fn small_snapshot(state: &SmallUi) -> String {
        format!(
            "{:?}|{}|{:?}|{}|{:?}|{}|{:?}|{:?}|{:?}|{}|{:?}|{}|{}|{:?}",
            state.album,
            state.album_submitted,
            state.capture,
            state.capture_snapshot.selected,
            state.labels,
            state.label_escaped,
            state.metadata,
            state.keyword,
            state.keyword_observed,
            state.keyword_submitted,
            state.contact,
            state.welcome_page,
            state.welcome_closed,
            state.whats_new,
        )
    }

    #[test]
    fn small_dialog_views_render_and_edit_their_drafts() {
        let mut album = p19c_harness(SmallUi::new(SmallView::NewAlbum), draw_small, vec2(900.0, 700.0));
        album.run_steps(3);
        let name = rect_at(&album.state().rects, "field:albumName").center();
        replace_text_at(&mut album, name, "Trip");
        album.run_steps(2);
        assert_eq!(album.state().album.name, "Trip");
        album.key_press(Key::Enter);
        album.run_steps(3);
        assert!(album.state().album_submitted, "Enter in the Name field confirms New Album");
        click_id(&mut album, "check:albumIncludeSelected");
        album.run_steps(2);
        assert!(album.state().album.include_selected);
        album.state_mut().album.folder = true;
        album.run_steps(2);
        assert!(!has_rect(&album.state().rects, "check:albumIncludeSelected"), "a folder cannot include selected photos");

        let mut capture = p19c_harness(SmallUi::new(SmallView::CaptureTime), draw_small, vec2(900.0, 700.0));
        capture.run_steps(3);
        assert!(has_rect(&capture.state().rects, "field:captureTime"));
        click_id(&mut capture, "captureTimeEach");
        capture.run_steps(2);
        assert!(capture.state().capture.each);
        click_id(&mut capture, "button:captureMode-1");
        capture.run_steps(2);
        assert_eq!(capture.state().capture.mode, "shift");
        for id in ["field:captureDays", "field:captureHours", "field:captureMinutes"] {
            assert!(has_rect(&capture.state().rects, id), "shift mode must publish {id}");
        }

        let mut labels = p19c_harness(SmallUi::new(SmallView::LabelNames), draw_small, vec2(900.0, 900.0));
        labels.run_steps(3);
        click_id(&mut labels, "button:labelSet-Review");
        labels.run_steps(2);
        assert_eq!(labels.state().labels.names[0], "Reject");
        assert_eq!(labels.state().labels.names[4], "Print");
        let red = rect_at(&labels.state().rects, "field:labelName-red").center();
        replace_text_at(&mut labels, red, "Keep");
        labels.run_steps(2);
        assert_eq!(labels.state().labels.names[0], "Keep");
        let save_as = rect_at(&labels.state().rects, "field:labelSetName").center();
        replace_text_at(&mut labels, save_as, "Studio");
        labels.run_steps(2);
        assert_eq!(labels.state().labels.save_as, "Studio");
        labels.key_press(Key::Escape);
        labels.run_steps(3);
        assert!(labels.state().label_escaped, "Escape from a label field closes the dialog");

        let mut metadata = p19c_harness(SmallUi::new(SmallView::AllMetadata), draw_small, vec2(900.0, 700.0));
        metadata.run_steps(3);
        let search = rect_at(&metadata.state().rects, "field:metadataSearch").center();
        replace_text_at(&mut metadata, search, "x100");
        metadata.run_steps(2);
        assert_eq!(metadata.state().metadata.search, "x100");

        let mut keyword = p19c_harness(SmallUi::new(SmallView::KeywordTag), draw_small, vec2(900.0, 900.0));
        keyword.run_steps(3);
        assert!(keyword.state().keyword_observed.iter().any(|alias| alias == "check:keywordIncludeOnExport"));
        click_id(&mut keyword, "check:keywordIncludeOnExport");
        keyword.run_steps(2);
        assert!(keyword.state().keyword.include_on_export);

        let mut tour = p19c_harness(SmallUi::new(SmallView::Welcome), draw_small, vec2(1000.0, 800.0));
        tour.run_steps(3);
        click_id(&mut tour, "button:welcomeNext");
        tour.run_steps(2);
        assert_eq!(tour.state().welcome_page, 1);
        click_id(&mut tour, "button:welcomeBack");
        tour.run_steps(2);
        assert_eq!(tour.state().welcome_page, 0);
        click_id(&mut tour, "button:welcomeSkip");
        tour.run_steps(2);
        assert!(tour.state().welcome_closed);
    }

    fn small_live_ids(view: SmallView) -> &'static [&'static str] {
        match view {
            SmallView::NewAlbum => &["field:albumName", "check:albumIncludeSelected"],
            SmallView::CaptureTime => &["button:captureMode-0", "field:captureTime", "captureTimeEach"],
            SmallView::LabelNames => &["button:labelSet-Review", "field:labelName-red", "field:labelSetName"],
            SmallView::AllMetadata => &["field:metadataSearch"],
            SmallView::KeywordTag => &["field:keywordTagName", "field:keywordSynonyms", "check:keywordIncludeOnExport"],
            SmallView::ContactSheet => &["combo:contactSheetPaper", "check:contactSheetLandscape", "field:contactSheetColumns"],
            SmallView::Welcome => &["button:welcomeBack", "button:welcomeSkip", "button:welcomeNext"],
            SmallView::WhatsNew => &[],
        }
    }

    #[test]
    fn migrated_dialog_views_keep_sizing_and_measurement_passes_pure_and_stable() {
        for view in [
            SmallView::NewAlbum,
            SmallView::CaptureTime,
            SmallView::LabelNames,
            SmallView::AllMetadata,
            SmallView::KeywordTag,
            SmallView::ContactSheet,
            SmallView::Welcome,
            SmallView::WhatsNew,
        ] {
            let mut h = p19c_harness(SmallUi::new(view), draw_small, vec2(1000.0, 1200.0));
            assert_p19c_passes_stable(&mut h, &format!("{view:?}"), small_live_ids(view), small_snapshot);
            assert!(h.state().bounds.height() > 0.0, "{view:?} must lay out a visible body");
            if view == SmallView::WhatsNew {
                h.get_by_label("First change");
            }
        }
    }
}
