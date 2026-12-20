//! Headless Core Dialog views: Export, Slideshow Export, Rename (photo/person/keyword), and Auto-Cull.

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::dialogs::{
    cull::CullSettings,
    export as api, merge as merge_api,
    rename::{BLOCK_EMPTY, PersonRenamePlan, RenamePreviewRow},
    rules_editor as rules_api,
    slideshow_export::{ExportSettings, Format},
};
use lightcraft_workspace_api::files::{CheckedFile, NameExample, Placement, TemplateHelp, TemplateToken};
use lightcraft_workspace_ui::album_picker::AlbumEntry;
use lightcraft_workspace_ui::dialogs::{cull, export, merge as merge_view, rename, rules_editor as rules_view, slideshow_export};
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
