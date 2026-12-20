//! Export dialog views: Classic and Craftone, variants, history, and group checklist.

use craft::behavior::Proposal;
use craft::ui::buttons::Button;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Entry, Props as _, Show as _, ShowContainer as _, Sizing};
use craft::ui::display::{Divider, Shade, Text};
use craft::ui::layout_components::Row;
use craft::ui::menu::Menu;
use craft::ui::pickers::Select;
use craft::ui::text::TextField as SdkTextField;
use egui::{Align, Layout, RichText, Sense, TextureId, Ui, Vec2, vec2};
use lightcraft_workspace_api::{
    dialogs::export::{
        self as api, ExportDraft, ExportFormat as F, ExportOptions, ExportPresetEntry, ExportRowStatus, ExportWorkspaceInfo, LastExportView,
        PreflightReview, Variant, VariantSet,
    },
    files::{NameExample, TemplateHelp},
};

use crate::form::measuring;
use crate::labels::Labels;
use crate::registry;
use crate::target::live;
use crate::theme::Tokens;

use super::controls;

pub use lightcraft_workspace_api::dialogs::export::LABEL_W;

pub const KEYS: &[&str] = &[
    "Preset",
    "Choose…",
    "Format",
    "JPEG",
    "PNG",
    "TIFF",
    "PSD",
    "WebP",
    "AVIF",
    "JPEG XL",
    "DNG",
    "Original files",
    "DNG of",
    "Raw data",
    "Rendered photo",
    "Raw photos as DNG, with the edits embedded. Size, color and output options don't apply.",
    "The original files, unchanged, each with an XMP sidecar holding its edits.",
    "Bit depth",
    "8-bit",
    "16-bit",
    "16-bit float",
    "10-bit",
    "32-bit float",
    "HDR output",
    "Photos edited in HDR: JPEG with an HDR gain map (looks right everywhere, brighter highlights on HDR displays), AVIF as 10-bit, PNG and JPEG XL as 16-bit Rec. 2020 PQ; TIFF needs 32-bit float",
    "HDR TIFF needs 32-bit float.",
    "HDR curve",
    "PQ",
    "HLG",
    "Color space: Rec. 2020 HLG (HDR AVIF)",
    "Color space: Rec. 2020 PQ (HDR AVIF)",
    "Color space: Rec. 2020 PQ, 16-bit (HDR PNG)",
    "Viewers that don't read the PNG cICP chunk show PQ values as sRGB: flat and washed out. For a picture that looks right everywhere, use JPEG (gain map).",
    "Color space: Rec. 2020 PQ (HDR JPEG XL)",
    "Color space: sRGB (AVIF)",
    "Color space",
    "sRGB",
    "P3",
    "Adobe RGB",
    "ProPhoto",
    "Rec.2020",
    "Lossy JPEG XL writes Adobe RGB and ProPhoto as Rec. 2020; choose Lossless to keep them.",
    "Lossless",
    "Mathematically lossless: every pixel is kept exactly (larger files)",
    "Effort",
    "Fast",
    "Normal",
    "Progressive",
    "Shows a coarse version first and refines it as the file loads",
    "Sharpen",
    "None",
    "Screen",
    "Matte",
    "Glossy",
    "Amount",
    "Low",
    "Standard",
    "High",
    "Metadata",
    "All",
    "No camera",
    "Copyright",
    "Remove location info",
    "Watermark",
    "Style",
    "Text",
    "Graphic",
    "Choose…",
    "Image",
    "logo.png",
    "Text direction",
    "Horizontal text",
    "Vertical text",
    "Position",
    "Rotate",
    "Shadow",
    "Insert photo information",
    "Insert…",
    "Caption",
    "Title",
    "Capture date",
    "Creator",
    "File name without extension",
    "File name with extension",
    "© Your Name",
    "Use photo tags",
    "Insert turns on photo tags. Tags appear in the image even when metadata is removed. Missing values are blank.",
    "Compression",
    "LZW",
    "ZIP",
    "Lossy",
    "Smallest",
    "Tags",
    "Show the template tags; click one to insert it",
    "File name",
    "Insert variable",
    "Album name (empty outside an album view)",
    "Export date (YYYYMMDD)",
    "Export time (HHMM)",
    "Subfolder",
    "none  ({album}, {date}, {hour})",
    "Export to",
    "Specific folder",
    "Same folder as original photo",
    "Folder",
    "If file exists",
    "Add number",
    "Overwrite",
    "Skip",
    "Add to Apple Photos",
    "Album",
    "none",
    "The first time, macOS asks whether Craftone may control Photos.",
    "Save preset",
    "Save",
    "Preset name",
    "Choose…",
    "Preset name",
    "File name",
    "Quality",
    "Limit file size (KB, 0 = off)",
    "Pixels",
    "Width (px)",
    "Height (px)",
    "Megapixels",
    "Percent",
    "Start number",
    "Resolution (ppi)",
    "Width (% of photo)",
    "Size (% of short edge)",
    "Opacity (%)",
    "Horizontal inset (% of short edge)",
    "Vertical inset (% of short edge)",
    "↖",
    "↑",
    "↗",
    "←",
    "•",
    "→",
    "↙",
    "↓",
    "↘",
    "Original Size",
    "Location",
    "File Format",
    "Size",
    "File Name",
    "Presets",
    "Check files",
    "Last export",
    "File names before conflict handling",
    "These examples include duplicate names. Add {seq} for a sequence number.",
    "Output set",
    "Load saved set…",
    "No saved output sets",
    "Set name",
    "Update output set",
    "Save output set",
    "Delete output set",
    "Output",
    "Remove output",
    "Full size",
    "Long edge",
    "Resize to",
    "Long Edge",
    "Short Edge",
    "Width",
    "Height",
    "Width & Height",
    "Dimensions",
    "Percentage",
    "Don't enlarge",
    "Quality",
    "Remove location information",
    "Add output",
    "Add at least one output",
    "Each output needs a different subfolder",
    "Choose JPEG, PNG or TIFF for each output",
    "Give each output a single, valid subfolder name",
    "This format cannot preserve the requested color space",
    "Verify existing files and export missing or changed outputs with new names. The original destination must be connected.",
    "No resumable exports in this library.",
    "Some export records could not be read.",
    "Cancelled",
    "No final report. Verify files to continue.",
    "Verify and resume",
    "Refresh",
    "Names and source availability only",
    "All",
    "Renumber",
    "Overwrite",
    "Skip",
    "Errors",
    "Will write",
    "New",
    "Error",
    "Errors",
    "Skipped",
    "Written",
    "Previous",
    "Next",
    "Export",
    "Loading preview…",
    "Preview unavailable",
    "Cut",
    "Copy",
    "Paste",
    "Select All",
    api::SUBFOLDER_NO_ALBUM_TO_FOLDER,
    api::SUBFOLDER_NO_ALBUM_TO_ORIGINALS,
    api::SUBFOLDER_NO_ALBUM_PART,
    api::SUBFOLDER_ALBUM_NAME_EMPTY_TO_FOLDER,
    api::SUBFOLDER_ALBUM_NAME_EMPTY_TO_ORIGINALS,
    api::SUBFOLDER_ALBUM_NAME_EMPTY_PART,
    api::TIFF_LZW_NOTE,
    api::TIFF_LZW_NOTE_16,
    "Unknown tag{s} {} stay{} as typed (see Tags)",
    "The Tags button lists placeholders for the template, such as {date} or {seq}. Each file is renamed on disk along with its XMP sidecar; a name that is taken gets -1, -2…",
    "Profile",
    "Treatment",
    "White Balance",
    "Light",
    "Tone Curve",
    "Color",
    "Color Mixer",
    "Color Grading",
    "Effects",
    "Vignette",
    "Grain",
    "Detail",
    "Optics",
    "Geometry",
    "Crop",
    "Masking",
    "Remove",
    "Red Eye",
    "Lens Blur",
    "Channel Mixer",
    "Calibration",
    "Convert Negative",
    "Negative Measurement",
];

pub const FORMAT_KEYS: &[&str] = &[
    "{n} photo{}",
    "Output {n}",
    "{time} · {photos} photos · {total} files",
    "Last run · {written} written · {verified} verified · {failed} failed",
];

#[derive(Clone, Debug, PartialEq)]
pub enum WatermarkPreview {
    None,
    Measure { height: f32 },
    Loading { detail: Option<String> },
    Unavailable { detail: String },
    Image { texture: TextureId, size: Vec2, label: String },
}

#[derive(Clone, Debug)]
pub enum PreflightState {
    Loading,
    Error { message: String, key: u64 },
    Ready { review: PreflightReview, key: u64 },
}

pub struct ExportInfo<'a> {
    pub selected_count: usize,
    pub folder_picker: bool,
    pub graphic_picker: bool,
    pub subfolder_warning: Option<&'a str>,
    pub template_help: &'a TemplateHelp,
    pub unknown_tokens: &'a [String],
    pub workspace: ExportWorkspaceInfo,
    pub field_edges: Option<crate::text_field::Edges>,
}

pub trait ExportHost {
    fn presets(&self) -> Vec<ExportPresetEntry> {
        Vec::new()
    }
    fn load_preset(&mut self, _name: &str) -> Option<ExportOptions> {
        None
    }
    fn pick_folder(&mut self) -> Option<String> {
        None
    }
    fn pick_graphic(&mut self) -> Option<String> {
        None
    }
    fn save_preset(&mut self, _name: &str, _draft: &ExportDraft) -> bool {
        false
    }
    fn save_output_set(&mut self, _name: &str, _variants: &[Variant], _replace: bool) -> bool {
        false
    }
    fn delete_output_set(&mut self, _name: &str) -> bool {
        false
    }
    fn naming_examples(&mut self, _draft: &ExportDraft) -> Vec<NameExample> {
        Vec::new()
    }
    fn preflight(&mut self, _ui: &Ui, _draft: &ExportDraft) -> PreflightState {
        PreflightState::Loading
    }
    fn refresh_preflight(&mut self) {}
    fn last_export(&mut self) -> Option<LastExportView> {
        None
    }
    fn watermark_preview(&mut self, _ui: &mut Ui, _options: &ExportOptions, _resize: Option<api::Resize>) -> WatermarkPreview {
        WatermarkPreview::None
    }
}

fn plural(n: usize) -> String {
    if n == 1 { String::new() } else { "s".into() }
}

fn text_options<'a>(labels: &'a Labels, edges: Option<crate::text_field::Edges>) -> crate::text_field::Options<'a> {
    crate::text_field::Options { menu: [labels.text("Cut"), labels.text("Copy"), labels.text("Paste"), labels.text("Select All")], edges }
}

fn divider(ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let width = ui.available_width();
    let (_, rect) = ui.allocate_space(vec2(width, 1.0));
    ui.painter().rect_filled(rect, 0.0, t.divider);
}

/// Classic Export body.
pub fn body(ui: &mut Ui, labels: &Labels, draft_out: &mut ExportDraft, info: &ExportInfo<'_>, host: &mut dyn ExportHost) {
    if craft::ui::runtime::measure::active(ui.ctx()) {
        ui.disable();
    }
    let measuring_now = measuring(ui);
    let mut local = draft_out.clone();
    let draft = &mut local;
    let t = Tokens::get(ui.ctx());
    let n = info.selected_count;
    let summary = labels.format("{n} photo{}", &[("n", n.to_string()), ("", plural(n))]);
    ui.label(RichText::new(summary).color(t.text_dim));
    export_preset_row(ui, labels, draft, host);
    ui.add_space(4.0);
    export_format_rows(ui, labels, &t, &mut draft.options);
    export_color_rows(ui, labels, &t, &mut draft.options);
    export_quality_rows(ui, labels, &mut draft.options, &mut draft.limit_kb);
    if draft.options.format.is_rendered() {
        export_size(ui, labels, &mut draft.full_size, &mut draft.resize, &mut draft.options.ppi);
        export_output_rows(ui, labels, &mut draft.options, (!draft.full_size).then_some(draft.resize), info, host);
    } else {
        controls::check(ui, "check:exportRemoveLocation", labels.text("Remove location info"), &mut draft.options.remove_location);
    }
    ui.add_space(4.0);
    export_naming_rows(ui, labels, &mut draft.options, info);
    export_destination_rows(ui, labels, &t, &mut draft.options, &mut draft.dir, info, host);
    export_save_preset_row(ui, labels, draft, host);
    if !measuring_now {
        *draft_out = local;
    }
}

fn export_preset_row(ui: &mut Ui, labels: &Labels, draft: &mut ExportDraft, host: &mut dyn ExportHost) {
    controls::field(ui, labels.text("Preset"), |ui| {
        if measuring(ui) {
            ui.allocate_space(vec2(220.0, 24.0));
            return;
        }
        let presets = host.presets();
        let (rect, _) = ui.allocate_exact_size(vec2(220.0_f32.min(ui.available_width().max(1.0)), 24.0), Sense::hover());
        let face = crate::menu_field::menu_field(ui, rect, "exportPreset", labels.text("Preset"), labels.text("Choose…"));
        controls::register(ui, "combo:exportPreset", &face);
        let mut chosen = None;
        let menu = Menu::new(labels.text("Preset").to_owned()).id_salt(("lc-dropdown-menu", "combo:exportPreset")).values();
        menu.opened_by(&face, craft::ui::contract::Trigger::Click).show(ui, |ui, _| {
            let mut builtin = true;
            for (at, preset) in presets.iter().enumerate() {
                if builtin && !preset.builtin {
                    let _ = Divider::horizontal().show(ui);
                }
                builtin = preset.builtin;
                let note = preset.lzw_note.map(|note| labels.text(note));
                if crate::menus::menu_row(ui, ("exportPreset", at), None, &preset.label, note, false, true) {
                    chosen = Some(preset.name.clone());
                }
            }
        });
        if let Some(name) = chosen
            && let Some(options) = host.load_preset(&name)
        {
            draft.full_size = options.resize.is_none();
            draft.resize = options.resize.unwrap_or_default();
            draft.limit_kb = options.limit_kb.unwrap_or(0);
            draft.options = options;
        }
    });
}

fn export_format_rows(ui: &mut Ui, labels: &Labels, t: &Tokens, opts: &mut ExportOptions) {
    let before = opts.format;
    let mut shown = if opts.format == F::RenderedDng { F::Dng } else { opts.format };
    controls::choice_menu(
        ui,
        labels,
        "Format",
        "exportFormat",
        &[
            (F::Jpeg, "JPEG", "jpeg"),
            (F::Png, "PNG", "png"),
            (F::Tiff, "TIFF", "tiff"),
            (F::Psd, "PSD", "psd"),
            (F::Webp, "WebP", "webp"),
            (F::Avif, "AVIF", "avif"),
            (F::Jxl, "JPEG XL", "jxl"),
            (F::Dng, "DNG", "dng"),
            (F::Original, "Original files", "original"),
        ],
        &mut shown,
    );
    if shown != opts.format && !(shown == F::Dng && opts.format == F::RenderedDng) {
        opts.format = shown;
    }
    if matches!(opts.format, F::Dng | F::RenderedDng) {
        controls::choices(ui, labels, "DNG of", "exportDngKind", &[(F::Dng, "Raw data"), (F::RenderedDng, "Rendered photo")], &mut opts.format);
    }
    if !opts.format.is_rendered() {
        let note = if opts.format == F::Dng {
            labels.text("Raw photos as DNG, with the edits embedded. Size, color and output options don't apply.")
        } else {
            labels.text("The original files, unchanged, each with an XMP sidecar holding its edits.")
        };
        ui.label(RichText::new(note).color(t.text_dim));
    }
    if opts.format != before {
        opts.bit_depth = None;
    }
    let rendered = opts.format.is_rendered();
    let depths = ExportOptions::bit_depths(opts.format);
    if rendered && depths.len() > 1 {
        let mut depth = opts.bit_depth.filter(|depth| depths.iter().any(|candidate| candidate.0 == *depth)).unwrap_or(depths[0].0);
        controls::choices(ui, labels, "Bit depth", "exportBitDepth", depths, &mut depth);
        if !measuring(ui) {
            opts.bit_depth = Some(depth);
        }
    }
}

fn export_color_rows(ui: &mut Ui, labels: &Labels, t: &Tokens, opts: &mut ExportOptions) {
    use api::HdrCurve as H;
    let rendered = opts.format.is_rendered();
    if matches!(opts.format, F::Jpeg | F::Tiff | F::Avif | F::Png | F::Jxl) {
        let tip = labels.text(
            "Photos edited in HDR: JPEG with an HDR gain map (looks right everywhere, brighter highlights on HDR displays), AVIF as 10-bit, PNG and JPEG XL as 16-bit Rec. 2020 PQ; TIFF needs 32-bit float",
        );
        controls::check(ui, "check:exportHdr", labels.text("HDR output"), &mut opts.hdr).on_hover_text(tip);
        if opts.hdr && !opts.hdr_output() {
            ui.label(RichText::new(labels.text("HDR TIFF needs 32-bit float.")).color(t.text_dim));
        }
        if opts.hdr && opts.format == F::Avif {
            controls::choices(ui, labels, "HDR curve", "exportHdrCurve", &[(H::Pq, "PQ"), (H::Hlg, "HLG")], &mut opts.hdr_transfer);
        }
    }
    if !rendered {
    } else if opts.format == F::Avif && opts.hdr {
        let key = if opts.hdr_transfer == H::Hlg { "Color space: Rec. 2020 HLG (HDR AVIF)" } else { "Color space: Rec. 2020 PQ (HDR AVIF)" };
        ui.label(RichText::new(labels.text(key)).color(t.text_dim));
    } else if opts.format == F::Png && opts.hdr {
        ui.label(RichText::new(labels.text("Color space: Rec. 2020 PQ, 16-bit (HDR PNG)")).color(t.text_dim)).on_hover_text(labels.text(
            "Viewers that don't read the PNG cICP chunk show PQ values as sRGB: flat and washed out. For a picture that looks right everywhere, use JPEG (gain map).",
        ));
    } else if opts.format == F::Jxl && opts.hdr {
        ui.label(RichText::new(labels.text("Color space: Rec. 2020 PQ (HDR JPEG XL)")).color(t.text_dim));
    } else if opts.format == F::Avif {
        ui.label(RichText::new(labels.text("Color space: sRGB (AVIF)")).color(t.text_dim));
    } else {
        use api::OutputSpace as C;
        controls::choice_combo(
            ui,
            labels,
            "Color space",
            "exportColorSpace",
            &[
                (C::Srgb, "sRGB", "srgb"),
                (C::DisplayP3, "P3", "p3"),
                (C::AdobeRgb, "Adobe RGB", "adobeRgb"),
                (C::ProPhoto, "ProPhoto", "proPhoto"),
                (C::Rec2020, "Rec.2020", "rec2020"),
            ],
            &mut opts.color_space,
        );
        if opts.effective_space() != opts.color_space {
            ui.label(
                RichText::new(labels.text("Lossy JPEG XL writes Adobe RGB and ProPhoto as Rec. 2020; choose Lossless to keep them."))
                    .color(t.text_dim),
            );
        }
    }
}

fn export_quality_rows(ui: &mut Ui, labels: &Labels, opts: &mut ExportOptions, limit_kb: &mut u32) {
    if opts.format == F::Jxl {
        controls::check(ui, "check:exportJxlLossless", labels.text("Lossless"), &mut opts.jxl_lossless)
            .on_hover_text(labels.text("Mathematically lossless: every pixel is kept exactly (larger files)"));
    }
    if matches!(opts.format, F::Jpeg | F::Avif) || (opts.format == F::Jxl && !opts.jxl_lossless) {
        let mut quality = opts.quality as f64;
        if controls::num(ui, labels, &api::QUALITY, &mut quality) {
            opts.quality = quality as u8;
        }
    }
    if opts.format == F::Jxl {
        use api::JxlEffort as E;
        controls::choices(ui, labels, "Effort", "exportJxlEffort", &[(E::Fast, "Fast"), (E::Normal, "Normal")], &mut opts.jxl_effort);
        controls::check(ui, "check:exportJxlProgressive", labels.text("Progressive"), &mut opts.jxl_progressive)
            .on_hover_text(labels.text("Shows a coarse version first and refines it as the file loads"));
    }
    if opts.format == F::Jpeg {
        let mut limit = *limit_kb as f64;
        if controls::num(ui, labels, &api::LIMIT_KB, &mut limit) {
            *limit_kb = limit as u32;
        }
    }
}

fn export_output_rows(
    ui: &mut Ui,
    labels: &Labels,
    opts: &mut ExportOptions,
    resize: Option<api::Resize>,
    info: &ExportInfo<'_>,
    host: &mut dyn ExportHost,
) {
    use api::{MetadataPolicy as M, SharpenAmount as A, SharpenFor as S};
    controls::choice_combo(
        ui,
        labels,
        "Sharpen",
        "exportSharpen",
        &[(S::None, "None", "none"), (S::Screen, "Screen", "screen"), (S::Matte, "Matte", "matte"), (S::Glossy, "Glossy", "glossy")],
        &mut opts.sharpen,
    );
    if opts.sharpen != S::None {
        controls::choice_menu(
            ui,
            labels,
            "Amount",
            "exportSharpenAmount",
            &[(A::Low, "Low", "low"), (A::Standard, "Standard", "standard"), (A::High, "High", "high")],
            &mut opts.sharpen_amount,
        );
    }
    controls::choice_menu(
        ui,
        labels,
        "Metadata",
        "exportMetadata",
        &[(M::All, "All", "all"), (M::AllExceptCamera, "No camera", "noCamera"), (M::Copyright, "Copyright", "copyright"), (M::None, "None", "none")],
        &mut opts.metadata,
    );
    if !matches!(opts.metadata, M::None | M::Copyright) {
        controls::check(ui, "check:exportRemoveLocation", labels.text("Remove location info"), &mut opts.remove_location);
    }
    export_watermark(ui, labels, opts, resize, info, host);
}

fn export_watermark(
    ui: &mut Ui,
    labels: &Labels,
    opts: &mut ExportOptions,
    resize: Option<api::Resize>,
    info: &ExportInfo<'_>,
    host: &mut dyn ExportHost,
) {
    let mut watermark = opts.watermark.is_some();
    if controls::check(ui, "check:exportWatermark", labels.text("Watermark"), &mut watermark).changed() {
        opts.watermark = watermark.then(|| api::Watermark { text: "© ".into(), ..Default::default() });
    }
    let shown_watermark = opts.watermark.clone();
    if shown_watermark.is_some() {
        let preview = host.watermark_preview(ui, opts, resize);
        watermark_preview_widget(ui, labels, &preview);
    }
    if let Some(wm) = &mut opts.watermark {
        let mut graphic = !wm.image.is_empty() || ui.data(|data| data.get_temp::<bool>(egui::Id::unique("wm-graphic"))).unwrap_or(false);
        let before = graphic;
        controls::choices(ui, labels, "Style", "exportWmStyle", &[(false, "Text"), (true, "Graphic")], &mut graphic);
        if graphic != before {
            ui.data_mut(|data| data.insert_temp(egui::Id::unique("wm-graphic"), graphic));
            if !graphic {
                wm.image.clear();
            }
        }
        if graphic {
            controls::field(ui, labels.text("Graphic"), |ui| {
                controls::trailing_button_row(ui, |ui| {
                    let picked = if info.graphic_picker {
                        let clicked = controls::button(ui, "exportWmChoose", labels.text("Choose…"), true);
                        (!measuring(ui) && clicked).then(|| host.pick_graphic()).flatten()
                    } else {
                        None
                    };
                    if let Some(path) = picked {
                        wm.image = path;
                    }
                    controls::text(ui, "field:exportWmImage", labels.text("Image"), &mut wm.image, labels.text("logo.png"));
                });
            });
            let mut width = wm.image_width as f64 * 100.0;
            if controls::num(ui, labels, &api::WM_IMAGE_WIDTH, &mut width) {
                wm.image_width = (width / 100.0) as f32;
            }
        } else {
            let horizontal = labels.text("Horizontal text").to_owned();
            let vertical = labels.text("Vertical text").to_owned();
            controls::choices(
                ui,
                labels,
                "Text direction",
                "exportWmOrientation",
                &[(false, horizontal.as_str()), (true, vertical.as_str())],
                &mut wm.vertical,
            );
            watermark_text(ui, labels, wm);
        }
        controls::choices(ui, labels, "Position", "exportWmAnchor", &api::WM_POSITIONS, &mut wm.anchor);
        controls::choices(ui, labels, "Rotate", "exportWmRotation", &[(0u16, "0°"), (90, "90°"), (180, "180°"), (270, "270°")], &mut wm.rotation);
        let mut size = wm.size as f64 * 100.0;
        if !graphic && controls::num(ui, labels, &api::WM_SIZE, &mut size) {
            wm.size = (size / 100.0) as f32;
        }
        let mut opacity = wm.opacity as f64 * 100.0;
        if controls::num(ui, labels, &api::WM_OPACITY, &mut opacity) {
            wm.opacity = (opacity / 100.0) as f32;
        }
        use api::WatermarkAnchor as P;
        let across = !matches!(wm.anchor, P::Top | P::Center | P::Bottom);
        let mut x = wm.inset_x as f64 * 100.0;
        if ui.add_enabled_ui(across, |ui| controls::num(ui, labels, &api::WM_INSET_X, &mut x)).inner {
            wm.inset_x = (x / 100.0) as f32;
        }
        let down = !matches!(wm.anchor, P::Left | P::Center | P::Right);
        let mut y = wm.inset_y as f64 * 100.0;
        if ui.add_enabled_ui(down, |ui| controls::num(ui, labels, &api::WM_INSET_Y, &mut y)).inner {
            wm.inset_y = (y / 100.0) as f32;
        }
        if !graphic {
            controls::check(ui, "check:exportWmShadow", labels.text("Shadow"), &mut wm.shadow);
        }
    }
    if opts.watermark != shown_watermark {
        ui.ctx().request_repaint();
    }
}

fn watermark_text(ui: &mut Ui, labels: &Labels, wm: &mut api::Watermark) {
    let entries = [
        ("{caption}", "Caption"),
        ("{title}", "Title"),
        ("{date}", "Capture date"),
        ("{creator}", "Creator"),
        ("{copyright}", "Copyright"),
        ("{filename}", "File name without extension"),
        ("{file}", "File name with extension"),
    ]
    .map(|(tag, label)| Entry::new(tag, labels.text(label).to_owned()).stepped(false).description(tag));
    controls::field(ui, labels.text("Text"), |ui| {
        let height = 48.0;
        ui.allocate_ui_with_layout(vec2(ui.available_width(), height), Layout::right_to_left(Align::Center), |ui| {
            let mut chosen = "";
            let (rect, _) = ui.allocate_exact_size(vec2(90.0, 24.0), Sense::hover());
            let shown = Select::new(labels.text("Insert photo information").to_owned(), Bind::bound(&mut chosen), &entries)
                .id_salt("exportWmTags")
                .placeholder(labels.text("Insert…").to_owned())
                .show_at(ui, rect);
            controls::register(ui, "combo:exportWmTags", &shown.response);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(1.0), height), Sense::hover());
            let mut text = wm.text.clone();
            let mut field = SdkTextField::new(labels.text("Text").to_owned(), Bind::bound(&mut text))
                .id_salt("export-watermark-text")
                .lines(2)
                .limit(None)
                .placeholder(labels.text("© Your Name").to_owned());
            if !measuring(ui) && ui.is_enabled() && !chosen.is_empty() {
                wm.photo_tags = true;
                field = field.replace_selection(chosen);
            }
            let shown = field.show_at(ui, rect);
            if !measuring(ui) {
                wm.text = text;
            }
            controls::register(ui, "field:exportWmText", &shown.response);
        });
    });
    controls::check(ui, "check:exportWmPhotoTags", labels.text("Use photo tags"), &mut wm.photo_tags);
    Text::new(
        labels.text("Insert turns on photo tags. Tags appear in the image even when metadata is removed. Missing values are blank.").to_owned(),
    )
    .shade(Shade::Muted)
    .show(ui);
}

pub fn watermark_preview_widget(ui: &mut Ui, labels: &Labels, preview: &WatermarkPreview) {
    let t = Tokens::get(ui.ctx());
    match preview {
        WatermarkPreview::None => {}
        WatermarkPreview::Measure { height } => {
            ui.allocate_space(vec2(ui.available_width(), *height));
        }
        WatermarkPreview::Loading { detail } => {
            let response = ui
                .horizontal(|ui| {
                    crate::progress::spinner(ui, 12.0);
                    ui.label(RichText::new(labels.text("Loading preview…")).color(t.text_dim))
                })
                .inner;
            if let Some(detail) = detail {
                response.on_hover_text(detail);
            }
        }
        WatermarkPreview::Unavailable { detail } => {
            let response = ui.horizontal(|ui| ui.label(RichText::new(labels.text("Preview unavailable")).color(t.text_dim))).inner;
            response.on_hover_text(detail);
        }
        WatermarkPreview::Image { texture, size, label } => {
            let scale = ui.available_width() / size.x.max(1.0);
            let response = ui.vertical_centered(|ui| ui.add(egui::Image::new((*texture, *size * scale)))).inner;
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, label));
            controls::register(ui, "image:exportWatermarkPreview", &response);
        }
    }
}

fn export_naming_rows(ui: &mut Ui, labels: &Labels, opts: &mut ExportOptions, info: &ExportInfo<'_>) {
    if opts.format == F::Png {
        use api::PngCompression as Z;
        controls::choices(
            ui,
            labels,
            "Compression",
            "exportPngCompression",
            &[(Z::None, "None"), (Z::Fast, "Fast"), (Z::Default, "Normal"), (Z::Best, "Smallest")],
            &mut opts.png_compression,
        );
    }
    if opts.format == F::Tiff {
        use api::TiffCompression as Z;
        controls::choices(
            ui,
            labels,
            "Compression",
            "exportTiffCompression",
            &[(Z::None, "None"), (Z::Lzw, "LZW"), (Z::Deflate, "ZIP")],
            &mut opts.tiff_compression,
        );
        if let Some(note) = api::tiff_lzw_note(opts) {
            let t = Tokens::get(ui.ctx());
            let response = ui.label(RichText::new(labels.text(note)).color(t.text_dim));
            controls::register(ui, "note:exportTiffLzw", &response);
        }
    }
    if opts.format == F::Dng {
        use api::DngCompression as Z;
        controls::choices(
            ui,
            labels,
            "Compression",
            "exportDngCompression",
            &[(Z::Lossless, "Lossless"), (Z::Deflate, "ZIP"), (Z::Uncompressed, "None"), (Z::Lossy, "Lossy")],
            &mut opts.dng_compression,
        );
    }
    let naming_id = egui::Id::unique("export-naming");
    let tags_open = controls::field(ui, labels.text("File name"), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let tags = Button::new(labels.text("Tags").to_owned()).measure_in(ui, Proposal::Ideal).x.ceil();
        let width = (ui.available_width() - tags - 2.0 * ui.spacing().item_spacing.x).floor().max(80.0);
        if measuring(ui) {
            ui.allocate_space(vec2(width, 24.0));
        } else {
            let response = ui.add(
                egui::TextEdit::singleline(&mut opts.naming)
                    .id(naming_id)
                    .hint_text("{name}-{seq}  ·  {date}  ·  {title}  ·  {folder}")
                    .desired_width(width),
            );
            ui.ctx().accesskit_node_builder(response.id, |node| node.set_label(labels.text("File name").to_owned()));
            controls::register(ui, "field:exportNaming", &response);
        }
        naming_tags(ui, labels)
    });
    if tags_open {
        let key = egui::Id::unique("export-tag-help-height");
        if measuring(ui) {
            let height = ui.ctx().data(|data| data.get_temp::<f32>(key)).unwrap_or(170.0);
            ui.allocate_space(vec2(ui.available_width(), height));
        } else {
            let top = ui.cursor().top();
            crate::template::tag_help(ui, "exportNaming", &mut opts.naming, naming_id, info.template_help, labels);
            let height = (ui.cursor().top() - top).max(0.0);
            ui.ctx().data_mut(|data| data.insert_temp(key, height));
        }
    }
    crate::template::unknown_tags_warning(ui, info.unknown_tokens, labels);
    if opts.naming.contains("{seq") {
        let mut value = opts.start_number as f64;
        if controls::num(ui, labels, &api::START_NUMBER, &mut value) {
            opts.start_number = value as u32;
        }
    }
}

fn naming_tags(ui: &mut Ui, labels: &Labels) -> bool {
    let key = egui::Id::unique(("exportNaming", "tags-open"));
    let mut open = ui.ctx().data(|data| data.get_temp::<bool>(key)).unwrap_or(false);
    let shown = Button::new(labels.text("Tags").to_owned()).id_salt("export-naming-tags").selected(open).show(ui);
    controls::register(ui, "button:exportNamingTags", &shown.response);
    if !measuring(ui) && shown.clicked() {
        open = !open;
        ui.ctx().data_mut(|data| data.insert_temp(key, open));
    }
    open
}

fn export_destination_rows(
    ui: &mut Ui,
    labels: &Labels,
    t: &Tokens,
    opts: &mut ExportOptions,
    dir: &mut String,
    info: &ExportInfo<'_>,
    host: &mut dyn ExportHost,
) {
    use api::DestinationMode as D;
    if !cfg!(target_arch = "wasm32") || opts.destination_mode != D::SpecificFolder {
        controls::choices(
            ui,
            labels,
            "Export to",
            "exportDestinationMode",
            &[(D::SpecificFolder, "Specific folder"), (D::SameAsOriginal, "Same folder as original photo")],
            &mut opts.destination_mode,
        );
    }
    if opts.destination_mode == D::SpecificFolder {
        controls::field(ui, labels.text("Folder"), |ui| {
            controls::trailing_button_row(ui, |ui| {
                let picked = if info.folder_picker {
                    let clicked = controls::button(ui, "exportChooseFolder", labels.text("Choose…"), true);
                    (!measuring(ui) && clicked).then(|| host.pick_folder()).flatten()
                } else {
                    None
                };
                if let Some(path) = picked {
                    *dir = path;
                }
                controls::text(ui, "field:exportFolder", labels.text("Folder"), dir, "");
            });
        });
    }
    let subfolder_widget = "field:exportSubfolder";
    let subfolder_id = crate::text_field::id(subfolder_widget);
    controls::field(ui, labels.text("Subfolder"), |ui| {
        controls::trailing_button_row(ui, |ui| {
            let entries = [
                Entry::new("{album}", "{album}").stepped(false).description(labels.text("Album name (empty outside an album view)").to_owned()),
                Entry::new("{date}", "{date}").stepped(false).description(labels.text("Export date (YYYYMMDD)").to_owned()),
                Entry::new("{hour}", "{hour}").stepped(false).description(labels.text("Export time (HHMM)").to_owned()),
            ];
            let mut chosen = "";
            let (rect, _) = ui.allocate_exact_size(vec2(90.0, 24.0), Sense::hover());
            let shown = Select::new(labels.text("Insert variable").to_owned(), Bind::bound(&mut chosen), &entries)
                .id_salt("exportSubfolderTags")
                .placeholder(labels.text("Insert…").to_owned())
                .show_at(ui, rect);
            controls::register(ui, "combo:exportSubfolderTags", &shown.response);
            if !measuring(ui) && ui.is_enabled() && !chosen.is_empty() {
                crate::template::insert_at_cursor(ui.ctx(), subfolder_id, &mut opts.subfolder, chosen);
            }
            crate::template::template_field(
                ui,
                subfolder_widget,
                labels.text("Subfolder"),
                &mut opts.subfolder,
                subfolder_id,
                labels.text("none  ({album}, {date}, {hour})"),
                ui.available_width(),
            );
        });
    });
    export_subfolder_warning_row(ui, labels, t, opts, info);
    use api::Conflict as K;
    controls::choices(
        ui,
        labels,
        "If file exists",
        "exportConflict",
        &[(K::Unique, "Add number"), (K::Overwrite, "Overwrite"), (K::Skip, "Skip")],
        &mut opts.conflict,
    );
    export_apple_photos_rows(ui, labels, t, opts);
}

fn export_subfolder_warning_row(ui: &mut Ui, labels: &Labels, t: &Tokens, opts: &ExportOptions, info: &ExportInfo<'_>) {
    if opts.subfolder.trim().is_empty() {
        return;
    }
    let warning = labels.text(info.subfolder_warning.unwrap_or_default());
    let width = ui.available_width();
    let font = egui::FontSelection::Default.resolve(ui.style());
    let tallest = api::SUBFOLDER_ALBUM_WARNINGS
        .iter()
        .map(|warning| ui.painter().layout(labels.text(warning).to_owned(), font.clone(), t.caution, width).size().y)
        .fold(0.0, f32::max);
    ui.allocate_ui(vec2(width, tallest), |ui| {
        ui.set_min_height(tallest);
        let label = egui::Label::new(RichText::new(warning).color(t.caution)).wrap().selectable(!warning.is_empty());
        let shown = ui.add(label);
        if live(ui) {
            ui.ctx().accesskit_node_builder(shown.id, |node| node.set_live(egui::accesskit::Live::Polite));
        }
    });
}

#[cfg(target_os = "macos")]
fn export_apple_photos_rows(ui: &mut Ui, labels: &Labels, t: &Tokens, opts: &mut ExportOptions) {
    controls::check(ui, "exportAddToPhotos", labels.text("Add to Apple Photos"), &mut opts.add_to_photos);
    if opts.add_to_photos {
        controls::field(ui, labels.text("Album"), |ui| {
            controls::text(ui, "field:exportPhotosAlbum", labels.text("Album"), &mut opts.photos_album, labels.text("none"));
        });
        ui.label(RichText::new(labels.text("The first time, macOS asks whether Craftone may control Photos.")).size(11.0).color(t.text_dim));
    }
}

#[cfg(not(target_os = "macos"))]
fn export_apple_photos_rows(ui: &mut Ui, _labels: &Labels, _t: &Tokens, opts: &mut ExportOptions) {
    if !measuring(ui) {
        opts.add_to_photos = false;
    }
}

fn export_save_preset_row(ui: &mut Ui, labels: &Labels, draft: &mut ExportDraft, host: &mut dyn ExportHost) {
    ui.add_space(4.0);
    controls::field(ui, labels.text("Save preset"), |ui| {
        controls::trailing_button_row(ui, |ui| {
            let named = !draft.preset_name.trim().is_empty();
            if !measuring(ui) && controls::button(ui, "exportSavePreset", labels.text("Save"), named) {
                let name = draft.preset_name.trim().to_owned();
                if host.save_preset(&name, draft) {
                    draft.preset_name.clear();
                }
            }
            controls::text(ui, "field:exportPresetName", labels.text("Preset name"), &mut draft.preset_name, labels.text("Preset name"));
        });
    });
}

/// Image sizing: full size, or a resize mode and its value(s), don't enlarge, ppi.
pub fn export_size(ui: &mut Ui, labels: &Labels, full_out: &mut bool, resize_out: &mut api::Resize, ppi_out: &mut u16) {
    let measuring_now = measuring(ui);
    let mut full = *full_out;
    let mut resize = *resize_out;
    let mut ppi = *ppi_out;
    use api::ResizeMode as R;
    const MODES: [(R, &str, &str); 8] = [
        (R::LongEdge, "Long Edge", "longEdge"),
        (R::ShortEdge, "Short Edge", "shortEdge"),
        (R::Width, "Width", "width"),
        (R::Height, "Height", "height"),
        (R::WidthHeight, "Width & Height", "widthHeight"),
        (R::Dimensions, "Dimensions", "dimensions"),
        (R::Megapixels, "Megapixels", "megapixels"),
        (R::Percent, "Percentage", "percent"),
    ];
    controls::check(ui, "check:exportFullSize", labels.text("Full size"), &mut full);
    if !full {
        let before = resize.mode;
        controls::choice_combo(ui, labels, "Resize to", "exportResizeMode", &MODES, &mut resize.mode);
        if resize.mode != before {
            resize.value = match resize.mode {
                R::Megapixels => 12.0,
                R::Percent => 50.0,
                _ if matches!(before, R::Megapixels | R::Percent) => 2048.0,
                _ => resize.value,
            };
            if matches!(resize.mode, R::Dimensions | R::WidthHeight) && resize.height == 0 {
                resize.height = resize.value as u32;
            }
        }
        let mut value = resize.value as f64;
        let spec = match resize.mode {
            R::Megapixels => &api::SIZE_MP,
            R::Percent => &api::SIZE_PCT,
            R::Dimensions | R::WidthHeight => &api::SIZE_W,
            _ => &api::SIZE_PX,
        };
        if controls::num(ui, labels, spec, &mut value) {
            resize.value = value as f32;
        }
        if matches!(resize.mode, R::Dimensions | R::WidthHeight) {
            let mut height = resize.height as f64;
            if controls::num(ui, labels, &api::SIZE_H, &mut height) {
                resize.height = height as u32;
            }
        }
        controls::check(ui, "check:exportDontEnlarge", labels.text("Don't enlarge"), &mut resize.dont_enlarge);
    }
    let mut value = ppi as f64;
    if controls::num(ui, labels, &api::PPI, &mut value) {
        ppi = value as u16;
    }
    if !measuring_now {
        *full_out = full;
        *resize_out = resize;
        *ppi_out = ppi;
    }
}

/// Two columns of settings-group checkboxes plus All / None.
pub fn group_checklist(ui: &mut Ui, labels: &Labels, tag: &str, groups: &mut Vec<String>) {
    let is_measuring = measuring(ui);
    let enabled = ui.is_enabled();
    ui.columns(2, |cols| {
        for (index, group) in api::SETTINGS_GROUPS.iter().enumerate() {
            let current = groups.iter().any(|key| key == group.key);
            let item = || {
                Checkbox::new(Bind::given(current))
                    .id_salt(("settings-group-checklist", tag, group.key))
                    .label(labels.text(group.label).to_owned())
                    .sizing(Sizing::FillWidth)
            };
            let column = &mut cols[index % 2];
            if is_measuring {
                let child = column.new_child(egui::UiBuilder::new().max_rect(column.available_rect_before_wrap()).sizing_pass().invisible());
                let size = Row::new().measure_in(&child, Proposal::Ideal, |ui, _| item().show(ui));
                column.allocate_exact_size(size, Sense::hover());
                continue;
            }
            let out = item().show(column);
            registry::register_response(format!("{tag}:{}", group.key), out.response.interact_rect, &out.response);
            if let Some(&on) = out.events.committed()
                && enabled
                && on != current
            {
                if on {
                    groups.push(group.key.to_owned());
                } else {
                    groups.retain(|key| key != group.key);
                }
            }
        }
    });
    ui.horizontal(|ui| {
        let all = Button::new(labels.text("All").to_owned()).id_salt(("settings-group-checklist-action", tag, "all")).show(ui);
        if !is_measuring {
            registry::register_response(format!("{tag}:all"), all.response.rect, &all.response);
        }
        if !is_measuring && enabled && all.clicked() {
            *groups = api::SETTINGS_GROUPS.iter().map(|group| group.key.to_owned()).collect();
        }
        let none = Button::new(labels.text("None").to_owned()).id_salt(("settings-group-checklist-action", tag, "none")).show(ui);
        if !is_measuring {
            registry::register_response(format!("{tag}:none"), none.response.rect, &none.response);
        }
        if !is_measuring && enabled && none.clicked() {
            groups.clear();
        }
    });
}

/// Craftone export page shell.
pub fn workspace(ui: &mut Ui, labels: &Labels, draft_out: &mut ExportDraft, info: &ExportInfo<'_>, host: &mut dyn ExportHost) {
    let measuring_now = measuring(ui);
    let mut local = draft_out.clone();
    let draft = &mut local;
    let t = Tokens::get(ui.ctx());
    let width = (ui.ctx().content_rect().width() - 74.).clamp(220., 800.);
    ui.set_min_width(width);
    ui.horizontal(|ui| {
        ui.label(RichText::new(info.workspace.summary.as_str()).font(t.semibold(15.)));
        ui.separator();
        ui.label(info.workspace.extension.as_str());
        if let Some((w, h)) = info.workspace.output_size {
            ui.separator();
            ui.label(format!("{w} × {h}"));
        }
        if let Some(name) = &info.workspace.file_name {
            ui.separator();
            ui.add(egui::Label::new(name.as_str()).truncate()).on_hover_text(name.as_str());
        }
    });
    ui.separator();
    if let Some(warning) = &info.workspace.preview_only {
        ui.colored_label(t.caution, warning.as_str());
    }
    export_pages(ui, labels, info.workspace.has_last_export, |ui, page| {
        workspace_export_page(ui, labels, &t, draft, info, host, page);
    });
    if !measuring_now {
        *draft_out = local;
    }
}

fn export_pages(ui: &mut Ui, labels: &Labels, has_result: bool, mut form: impl FnMut(&mut Ui, usize)) {
    let wide = ui.ctx().content_rect().width() >= 820.;
    let t = Tokens::get(ui.ctx());
    let id = egui::Id::unique("workspace-export-page");
    let mut page = ui.data(|data| data.get_temp::<usize>(id)).unwrap_or(0);
    let is_measuring = measuring(ui);
    if !is_measuring {
        let frame = ui.ctx().cumulative_frame_nr();
        let last = ui.data_mut(|data| {
            let previous = data.get_temp::<u64>(id.with("last-frame"));
            data.insert_temp(id.with("last-frame"), frame);
            previous
        });
        if page == 6 && (!has_result || last.is_none_or(|previous| frame.saturating_sub(previous) > 1)) {
            page = 0;
        }
    } else if page == 6 && !has_result {
        page = 0;
    }
    let pages = |ui: &mut Ui, page: &mut usize| {
        for (index, label) in [
            (0, "Location"),
            (1, "File Format"),
            (2, "Size"),
            (3, "File Name"),
            (4, "Presets"),
            #[cfg(not(target_arch = "wasm32"))]
            (5, "Check files"),
            (6, "Last export"),
        ] {
            if index == 6 && !has_result {
                continue;
            }
            let button = if wide {
                crate::material::page_row(ui, labels.text(label), *page == index)
            } else {
                ui.selectable_label(*page == index, labels.text(label))
            };
            controls::register(ui, format!("workspace:exportPage:{index}"), &button);
            if index == 6 {
                controls::register(ui, "workspace:lastExport", &button);
            }
            if !measuring(ui) && button.clicked() {
                *page = index;
            }
        }
    };
    if wide {
        let height = (ui.ctx().content_rect().height() - 246.).clamp(205., 318.);
        ui.horizontal_top(|ui| {
            egui::Frame::NONE.fill(t.inset).inner_margin(8).show(ui, |ui| {
                ui.set_width(134.);
                ui.set_min_height(height - 16.);
                ui.vertical(|ui| pages(ui, &mut page));
            });
            ui.add_space(8.);
            ui.vertical(|ui| {
                ui.set_min_height(height);
                if page == 5 {
                    ui.set_height(height);
                    ui.push_id(page, |ui| form(ui, page));
                } else {
                    egui::ScrollArea::vertical().id_salt(("export-scroll", page)).max_height(height).auto_shrink([false, false]).show(ui, |ui| {
                        ui.push_id(page, |ui| form(ui, page));
                    });
                }
            });
        });
    } else {
        ui.horizontal_wrapped(|ui| pages(ui, &mut page));
        form(ui, page);
    }
    if !is_measuring {
        ui.data_mut(|data| data.insert_temp(id, page));
    }
}

fn workspace_export_page(
    ui: &mut Ui,
    labels: &Labels,
    t: &Tokens,
    draft: &mut ExportDraft,
    info: &ExportInfo<'_>,
    host: &mut dyn ExportHost,
    page: usize,
) {
    match page {
        0 => export_destination_rows(ui, labels, t, &mut draft.options, &mut draft.dir, info, host),
        1 => {
            export_format_rows(ui, labels, t, &mut draft.options);
            export_color_rows(ui, labels, t, &mut draft.options);
            export_quality_rows(ui, labels, &mut draft.options, &mut draft.limit_kb);
        }
        2 if draft.options.format.is_rendered() => {
            export_size(ui, labels, &mut draft.full_size, &mut draft.resize, &mut draft.options.ppi);
            export_output_rows(ui, labels, &mut draft.options, (!draft.full_size).then_some(draft.resize), info, host);
        }
        2 => {
            ui.label(labels.text("Original Size"));
        }
        3 => {
            export_naming_rows(ui, labels, &mut draft.options, info);
            naming_examples(ui, labels, t, draft, host);
        }
        #[cfg(not(target_arch = "wasm32"))]
        5 => preflight(ui, labels, t, draft, host),
        6 => last_batch(ui, labels, t, host),
        _ => {
            export_preset_row(ui, labels, draft, host);
            export_save_preset_row(ui, labels, draft, host);
        }
    }
}

fn naming_examples(ui: &mut Ui, labels: &Labels, t: &Tokens, draft: &ExportDraft, host: &mut dyn ExportHost) {
    if measuring(ui) {
        return;
    }
    let names = host.naming_examples(draft);
    if names.is_empty() {
        return;
    }
    ui.add_space(6.);
    divider(ui);
    ui.label(RichText::new(labels.text("File names before conflict handling")).font(t.semibold(12.)));
    let mut duplicate = false;
    let mut seen = std::collections::HashSet::new();
    for name in names {
        let index = name.index;
        let label = crate::files::example(ui, t.text_label, &name);
        duplicate |= !seen.insert(name.destination);
        controls::register(ui, format!("exportNameExample:{index}"), &label);
    }
    if duplicate {
        let warning = ui.colored_label(t.caution, labels.text("These examples include duplicate names. Add {seq} for a sequence number."));
        if live(ui) {
            ui.ctx().accesskit_node_builder(warning.id, |node| node.set_live(egui::accesskit::Live::Polite));
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn preflight(ui: &mut Ui, labels: &Labels, t: &Tokens, draft: &ExportDraft, host: &mut dyn ExportHost) {
    let refresh = ui
        .horizontal(|ui| {
            let refresh = crate::text_button::show(ui, "refreshCheck", labels.text("Refresh"), false).clicked();
            ui.label(labels.text("Names and source availability only"));
            refresh
        })
        .inner;
    if refresh && !measuring(ui) {
        host.refresh_preflight();
    }
    let state = if measuring(ui) { PreflightState::Loading } else { host.preflight(ui, draft) };
    match state {
        PreflightState::Loading => {
            crate::progress::spinner(ui, 16.0);
        }
        PreflightState::Error { message, .. } => {
            ui.colored_label(t.caution, message);
        }
        PreflightState::Ready { review, key } => show_review(ui, labels, t, &review, key),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn show_review(ui: &mut Ui, labels: &Labels, t: &Tokens, review: &PreflightReview, key: u64) {
    let filters = [
        ("All", None),
        ("Renumber", Some(&review.numbered)),
        ("Overwrite", Some(&review.replaced)),
        ("Skip", Some(&review.skipped)),
        ("Errors", Some(&review.errors)),
    ];
    let id = ui.make_persistent_id("check-filter");
    let mut active = ui.data(|data| data.get_temp::<usize>(id)).unwrap_or(0);
    if filters.get(active).is_none_or(|(_, items)| items.is_some_and(Vec::is_empty)) {
        active = 0;
    }
    let summary = format!("{} {}", labels.text("Will write"), review.writes());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        let label = ui.label(RichText::new(summary).font(t.semibold(12.)).color(t.text));
        if live(ui) {
            ui.ctx().accesskit_node_builder(label.id, |node| node.set_live(egui::accesskit::Live::Polite));
        }
        for (index, (name, items)) in filters.iter().enumerate() {
            let count = items.map_or(review.rows.len(), Vec::len);
            let text = format!("{} {count}", labels.text(name));
            if count == 0 {
                ui.label(RichText::new(text).font(t.font(11.5)).color(t.text_dim));
            } else if crate::text_button::show(ui, &format!("checkFilter:{index}"), &text, index == active).clicked() && !measuring(ui) {
                active = index;
            }
        }
    });
    if !measuring(ui) {
        ui.data_mut(|data| data.insert_temp(id, active));
    }
    divider(ui);
    let indices = filters[active].1;
    let count = indices.map_or(review.rows.len(), Vec::len);
    let height = ui.available_height().clamp(80., 290.);
    ui.spacing_mut().item_spacing.y = 0.;
    egui::ScrollArea::vertical().id_salt(("checked-files", key, active)).max_height(height).auto_shrink([false, false]).show_rows(
        ui,
        28.,
        count,
        |ui, range| {
            for index in range {
                let at = indices.map_or(index, |order| order[index]);
                checked_row(ui, labels, t, &review.rows[at], at);
            }
        },
    );
}

#[cfg(not(target_arch = "wasm32"))]
fn checked_row(ui: &mut Ui, labels: &Labels, t: &Tokens, row: &lightcraft_workspace_api::files::CheckedFile, index: usize) {
    let names = [labels.text("New"), labels.text("Skip"), labels.text("Overwrite"), labels.text("Renumber"), labels.text("Error")];
    let error = if let lightcraft_workspace_api::files::Placement::Error(error) = &row.action { Some(labels.text(error)) } else { None };
    let line = crate::files::checked_row(ui, &crate::theme::palette(ui, t), row, names, error);
    controls::register(ui, format!("exportCheck:{index}"), &line);
}

fn last_batch(ui: &mut Ui, labels: &Labels, t: &Tokens, host: &mut dyn ExportHost) {
    if measuring(ui) {
        return;
    }
    let Some(view) = host.last_export() else { return };
    if let Some(error) = &view.error {
        ui.colored_label(t.caution, error);
        return;
    }
    if view.cancelled {
        ui.colored_label(t.caution, labels.text("Cancelled"));
    }
    if let Some(note) = &view.apple_photos_note {
        ui.label(note);
    }
    if !view.files {
        return;
    }
    let id = ui.make_persistent_id(("last-export-filter", view.batch));
    let first = view.groups.iter().position(|group| !group.is_empty()).unwrap_or(0);
    let (mut selected, mut start) = ui.data(|data| data.get_temp::<(usize, usize)>(id)).unwrap_or((first, 0));
    ui.horizontal_wrapped(|ui| {
        for (index, name) in ["Errors", "Skipped", "Written"].iter().enumerate() {
            let count = view.groups[index].len();
            let label = format!("{} {count}", labels.text(name));
            if count == 0 {
                ui.label(RichText::new(label).font(t.font(12.)).color(t.text_dim));
            } else if crate::text_button::show(ui, &format!("exportResult:{index}"), &label, selected == index).clicked() && !measuring(ui) {
                selected = index;
                start = 0;
            }
        }
    });
    let indices = &view.groups[selected];
    const PAGE: usize = 6;
    if indices.len() > PAGE {
        ui.horizontal_wrapped(|ui| {
            let previous = Button::new(labels.text("Previous").to_owned())
                .id_salt(("export-result-previous", view.batch))
                .size(craft::theme::ControlSize::Sm)
                .enabled(start > 0)
                .show(ui);
            controls::register(ui, "exportResult:previous", &previous.response);
            let next = Button::new(labels.text("Next").to_owned())
                .id_salt(("export-result-next", view.batch))
                .size(craft::theme::ControlSize::Sm)
                .enabled(start + PAGE < indices.len())
                .show(ui);
            controls::register(ui, "exportResult:next", &next.response);
            if !measuring(ui) && previous.clicked() {
                start = start.saturating_sub(PAGE);
            }
            if !measuring(ui) && next.clicked() {
                start += PAGE;
            }
            let line = ui.label(format!("{}–{} / {}", start + 1, (start + PAGE).min(indices.len()), indices.len()));
            if live(ui) {
                ui.ctx().accesskit_node_builder(line.id, |node| node.set_live(egui::accesskit::Live::Polite));
            }
        });
    }
    if !measuring(ui) {
        ui.data_mut(|data| data.insert_temp(id, (selected, start)));
    }
    for &index in indices.iter().skip(start).take(PAGE) {
        let Some(row) = view.rows.iter().find(|row| row.index == index) else { continue };
        divider(ui);
        let line = match row.status {
            ExportRowStatus::Error => {
                let name = row.name.as_deref().unwrap_or_else(|| labels.text("Export"));
                let message = row.error.as_deref().unwrap_or_default();
                ui.add(egui::Label::new(format!("{name} — {message}")).wrap())
            }
            ExportRowStatus::Skipped | ExportRowStatus::Written => ui.add(egui::Label::new(&row.path).wrap()),
        };
        controls::register(ui, format!("exportResult:file:{index}"), &line);
    }
}

/// Output sets and per-output settings for Export Multiple Sizes and Formats.
pub fn variants(
    ui: &mut Ui,
    labels: &Labels,
    draft_out: &mut api::ExportVariantsDraft,
    sets: &[VariantSet],
    variant_error: Option<&str>,
    info: &ExportInfo<'_>,
    host: &mut dyn ExportHost,
) {
    let measuring_now = measuring(ui);
    let mut local = draft_out.clone();
    let draft = &mut local;
    output_sets(ui, labels, draft, sets, info.field_edges, host);
    controls::field(ui, labels.text("Folder"), |ui| {
        controls::trailing_button_row(ui, |ui| {
            let clicked = ui.button(labels.text("Choose…")).clicked();
            if info.folder_picker
                && !measuring(ui)
                && clicked
                && let Some(path) = host.pick_folder()
            {
                draft.dir = path;
            }
            let shown = crate::text_field::TextField::singleline("field:variantsFolder", &mut draft.dir)
                .label(labels.text("Folder"))
                .width(ui.available_width())
                .show(ui, text_options(labels, info.field_edges));
            controls::register(ui, "field:variantsFolder", &shown.response);
        });
    });
    let mut remove = None;
    let len = draft.variants.len();
    for (index, variant) in draft.variants.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            ui.separator();
            ui.horizontal(|ui| {
                ui.strong(labels.format("Output {n}", &[("n", (index + 1).to_string())]));
                if len > 1 && ui.button(labels.text("Remove output")).clicked() && !measuring(ui) {
                    remove = Some(index);
                }
            });
            controls::field(ui, labels.text("Subfolder"), |ui| {
                let shown = crate::text_field::TextField::singleline(&format!("field:outputFolder:{index}"), &mut variant.subfolder)
                    .label(labels.text("Subfolder"))
                    .width(ui.available_width())
                    .show(ui, text_options(labels, info.field_edges));
                controls::register(ui, format!("field:outputFolder:{index}"), &shown.response);
            });
            controls::choice_combo(
                ui,
                labels,
                "Format",
                &format!("variantFormat{index}"),
                &[(F::Jpeg, "JPEG", "jpeg"), (F::Png, "PNG", "png"), (F::Tiff, "TIFF", "tiff")],
                &mut variant.format,
            );
            controls::choice_combo(
                ui,
                labels,
                "Color space",
                &format!("variantSpace{index}"),
                &[
                    (api::OutputSpace::Srgb, "sRGB", "srgb"),
                    (api::OutputSpace::DisplayP3, "P3", "p3"),
                    (api::OutputSpace::AdobeRgb, "Adobe RGB", "adobeRgb"),
                    (api::OutputSpace::ProPhoto, "ProPhoto", "proPhoto"),
                    (api::OutputSpace::Rec2020, "Rec.2020", "rec2020"),
                ],
                &mut variant.color_space,
            );
            ui.horizontal(|ui| {
                let mut full = variant.long_edge == 0;
                if ui.checkbox(&mut full, labels.text("Full size")).changed() && !measuring(ui) {
                    variant.long_edge = if full { 0 } else { 1600 };
                }
                if !full {
                    let label = ui.label(labels.text("Long edge"));
                    let mut edge = variant.long_edge;
                    ui.add(egui::DragValue::new(&mut edge).range(1..=100_000).suffix(" px")).labelled_by(label.id);
                    if !measuring(ui) {
                        variant.long_edge = edge;
                    }
                }
            });
            if variant.format == F::Jpeg {
                let mut quality = variant.quality;
                ui.add(egui::Slider::new(&mut quality, 1..=100).text(labels.text("Quality")));
                if !measuring(ui) {
                    variant.quality = quality;
                }
            }
            let mut remove_location = variant.remove_location;
            ui.checkbox(&mut remove_location, labels.text("Remove location information"));
            if !measuring(ui) {
                variant.remove_location = remove_location;
            }
        });
    }
    if !measuring(ui)
        && let Some(index) = remove
    {
        draft.variants.remove(index);
    }
    if !measuring(ui) && ui.button(labels.text("Add output")).clicked() {
        let mut n = draft.variants.len() + 1;
        while draft.variants.iter().any(|variant| variant.subfolder.eq_ignore_ascii_case(&format!("Output-{n}"))) {
            n += 1;
        }
        draft.variants.push(Variant { subfolder: format!("Output-{n}"), ..Default::default() });
    }
    if let Some(message) = variant_error {
        ui.label(labels.text(message));
    }
    if !measuring_now {
        *draft_out = local;
    }
}

fn output_sets(
    ui: &mut Ui,
    labels: &Labels,
    draft: &mut api::ExportVariantsDraft,
    sets: &[VariantSet],
    field_edges: Option<crate::text_field::Edges>,
    host: &mut dyn ExportHost,
) {
    controls::field(ui, labels.text("Output set"), |ui| {
        let label = labels.text("Load saved set…");
        crate::menus::dropdown_menu(ui, "combo:outputSet", labels.text("Output set"), label, None, |ui| {
            if sets.is_empty() {
                crate::menus::menu_row(ui, "empty", None, labels.text("No saved output sets"), None, false, false);
            }
            for set in sets {
                if crate::menus::menu_row(ui, &set.name, None, &set.name, None, draft.set_name == set.name, true) {
                    draft.set_name.clone_from(&set.name);
                    draft.variants.clone_from(&set.variants);
                }
            }
        });
    });
    controls::field(ui, labels.text("Set name"), |ui| {
        let shown = crate::text_field::TextField::singleline("field:outputSetName", &mut draft.set_name)
            .label(labels.text("Set name"))
            .width(ui.available_width())
            .show(ui, text_options(labels, field_edges));
        controls::register(ui, "field:outputSetName", &shown.response);
    });
    let exists = sets.iter().any(|set| set.name.eq_ignore_ascii_case(draft.set_name.trim()));
    ui.horizontal_wrapped(|ui| {
        let label = labels.text(if exists { "Update output set" } else { "Save output set" });
        if ui.add_enabled(!draft.set_name.trim().is_empty(), egui::Button::new(label)).clicked() && !measuring(ui) {
            let name = draft.set_name.trim().to_owned();
            host.save_output_set(&name, &draft.variants, exists);
        }
        if exists && ui.button(labels.text("Delete output set")).clicked() && !measuring(ui) {
            let name = draft.set_name.clone();
            if host.delete_output_set(&name) {
                draft.set_name.clear();
            }
        }
    });
    ui.separator();
}

/// Resumable exports, grouped from the engine's history result.
pub fn history(ui: &mut Ui, labels: &Labels, history: &api::ExportHistory, running: bool, on_resume: &mut dyn FnMut(&api::ExportJob)) {
    ui.label(labels.text("Verify existing files and export missing or changed outputs with new names. The original destination must be connected."));
    if history.jobs.is_empty() {
        ui.label(labels.text("No resumable exports in this library."));
    }
    if history.unreadable > 0 {
        ui.label(labels.text("Some export records could not be read."));
    }
    for job in &history.jobs {
        ui.push_id(job.id.as_str(), |ui| {
            ui.separator();
            let line = labels.format(
                "{time} · {photos} photos · {total} files",
                &[("time", job.created.clone()), ("photos", job.photos.to_string()), ("total", job.total.to_string())],
            );
            ui.strong(line);
            ui.label(&job.dir);
            if let Some(last) = &job.last {
                let line = labels.format(
                    "Last run · {written} written · {verified} verified · {failed} failed",
                    &[("written", last.written.to_string()), ("verified", last.verified.to_string()), ("failed", last.failed.to_string())],
                );
                ui.label(line);
                if last.cancelled {
                    ui.label(labels.text("Cancelled"));
                }
            } else {
                ui.label(labels.text("No final report. Verify files to continue."));
            }
            let enabled = !running;
            if ui.add_enabled(enabled, egui::Button::new(labels.text("Verify and resume"))).clicked() && !measuring(ui) {
                on_resume(job);
            }
        });
    }
}
