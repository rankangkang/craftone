//! Import Review body: source and scan summary, candidate grid, selection, badges and the complete
//! options form. The host supplies thumbnails and handles the returned intents.

use std::collections::HashSet;

use craft::ui::contract::Entry;
use egui::{Align, Layout, Rect, RichText, TextureId, Ui, pos2, vec2};
use lightcraft_workspace_api::{
    dialogs::import::{self as api, Intent, Review, ScanNote, SourceLabel},
    files::{AlbumEntry, Number, SourceSummary, TemplateHelp},
};

use crate::files::{self as grid, Navigation};
use crate::form::{self, measuring, register};
use crate::labels::Labels;
use crate::text::{FormatArg, Text};
use crate::theme::Tokens;

pub const KEYS: &[&str] = &[
    "Check All",
    "Check the files of this type",
    "Duplicate",
    "File types:",
    "Files with the same content as another file in this import: only the first is imported.",
    "In Recently Deleted",
    "In library",
    "Stopped at the scan limit: there may be more photos",
    "Thumbnail size",
    "Uncheck All",
    "Uncheck the files of this type",
    "Unreadable",
    "Will be replaced",
    "Will be restored",
];

pub const FORMAT_KEYS: &[&str] = &[
    "Folder “{}” (and its subfolders)",
    "{f} folders (and their subfolders)",
    "{n} file{} skipped (not a supported photo type)",
    "{n} folder{} could not be read",
    "{n} found · {sel} selected",
    "{} files",
    "{} files and {f} folder{}",
    "{} item{}",
    "· {dups} already in the library",
    "· {in_source} identical copies",
    "· {trashed} in Recently Deleted",
];

const GRID_BOTTOM: &str = "import-grid-bottom";
const CONTENT_BOTTOM: &str = "import-content-bottom";
const BODY_ROOM: &str = "lc-import-body-room";

/// Thumbnail access supplied by the host: the renderer stays outside this crate.
pub trait Host {
    fn thumbnail(&mut self, _index: usize, _edge: usize) -> Option<(TextureId, [usize; 2])> {
        None
    }
    fn retain_thumbnails(&mut self, _visible: &HashSet<u32>) {}
}

struct NoHost;

impl Host for NoHost {}

struct CellContext<'a> {
    workspace: bool,
    measuring_now: bool,
    text: &'a dyn Text,
    host: &'a mut dyn Host,
}

pub struct Info<'a> {
    pub workspace: bool,
    pub thumb_size: f32,
    pub live_library: bool,
    pub source_summary: Option<&'a SourceSummary>,
    pub sources_len: usize,
    pub source_joined: &'a str,
    pub can_copy: bool,
    pub pick_folder: bool,
    pub field_edges: Option<crate::text_field::Edges>,
    pub albums: &'a [AlbumEntry],
    pub presets: &'a [Entry<String>],
    pub metadata: &'a [String],
    pub recipe: &'a [Number<'a>],
    pub folder_error: Option<&'a str>,
    pub unknown_folder: &'a [String],
    pub unknown_rename: &'a [String],
    pub destination_example: Option<&'a str>,
    pub backup_example: Option<&'a str>,
    pub help: &'a TemplateHelp,
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// The one line that says what the scan left out.
pub fn scan_note_text(note: &ScanNote, text: &(impl Text + ?Sized)) -> String {
    let mut parts: Vec<String> = Vec::new();
    if note.limited {
        parts.push(text.label("Stopped at the scan limit: there may be more photos").to_owned());
    }
    if note.unreadable > 0 {
        parts.push(
            text.format(
                "{n} folder{} could not be read",
                &[("", FormatArg::Text(plural(note.unreadable))), ("n", FormatArg::Count(note.unreadable))],
            ),
        );
    }
    if note.unsupported > 0 {
        parts.push(text.format(
            "{n} file{} skipped (not a supported photo type)",
            &[("", FormatArg::Text(plural(note.unsupported))), ("n", FormatArg::Count(note.unsupported))],
        ));
    }
    parts.join(" · ")
}

/// The import source in a few words.
pub fn source_summary_text(summary: &SourceSummary, text: &(impl Text + ?Sized)) -> String {
    match api::source_summary(summary) {
        SourceLabel::Folder(name) => text.format("Folder “{}” (and its subfolders)", &[("", FormatArg::Text(&name))]),
        SourceLabel::File(name) => name,
        SourceLabel::Files(n) => text.format("{} files", &[("", FormatArg::Count(n))]),
        SourceLabel::Folders(n) => text.format("{f} folders (and their subfolders)", &[("f", FormatArg::Count(n))]),
        SourceLabel::FilesAndFolders { files, folders } => text.format(
            "{} files and {f} folder{}",
            &[("", FormatArg::Count(files)), ("", FormatArg::Text(plural(folders))), ("f", FormatArg::Count(folders))],
        ),
    }
}

/// Note the room the review dialog's body has (`room` points from where `ui` starts), for
/// [`api::grid_height`].
pub fn note_body_room(ui: &Ui, room: f32) {
    let measuring_now = measuring(ui);
    let top = ui.cursor().top();
    let seen = egui::Id::unique((BODY_ROOM, "seen"));
    let ctx = ui.ctx();
    if !measuring_now {
        let clip = ui.clip_rect();
        let visible = (clip.bottom() - top.max(clip.top())).floor();
        if visible.is_finite() && visible > 0.0 && ctx.data(|m| m.get_temp::<f32>(seen)).is_none_or(|kept| (kept - visible).abs() > 0.5) {
            ctx.data_mut(|m| m.insert_temp(seen, visible));
            ctx.request_repaint();
        }
    }
    let room = ctx.data(|m| m.get_temp::<f32>(seen)).unwrap_or(room);
    ctx.data_mut(|m| m.insert_temp(egui::Id::unique((BODY_ROOM, measuring_now)), (top, room)));
}

/// Remember where the review dialog's content ends this frame (after its buttons), for
/// [`api::grid_height`] on the next.
pub fn note_dialog_bottom(ui: &Ui) {
    if measuring(ui) {
        return;
    }
    let y = ui.min_rect().bottom();
    let ctx = ui.ctx();
    let Some(grid) = ctx.data(|m| m.get_temp::<f32>(egui::Id::unique((GRID_BOTTOM, false)))) else { return };
    let below = y - grid;
    let key = egui::Id::unique(CONTENT_BOTTOM);
    if ctx.data(|m| m.get_temp::<f32>(key)).is_none_or(|kept| (kept - below).abs() > 0.5) {
        ctx.data_mut(|m| m.insert_temp(key, below));
        ctx.request_repaint();
    }
}

/// The review dialog body: scan header, candidate grid and options. Returns host intents from the
/// live pass; measurement passes never register, submit state or call the host.
pub fn body(ui: &mut Ui, review: &mut Review<'_>, info: &Info<'_>, labels: &Labels, text: &dyn Text, host: &mut dyn Host) -> Vec<Intent> {
    let real_height = egui::Id::unique("lc-import-body-height");
    let top = ui.cursor().top();
    if measuring(ui) {
        let mut speculative = review.clone();
        let mut silent = NoHost;
        ui.scope_builder(egui::UiBuilder::new().disabled(), |ui| {
            body_inner(ui, &mut speculative, info, labels, text, &mut silent);
        });
        let took = ui.min_rect().bottom() - top;
        if let Some(height) = ui.ctx().data(|m| m.get_temp::<f32>(real_height)).filter(|height| *height > took) {
            ui.allocate_space(vec2(0.0, height - took));
        }
        return Vec::new();
    }
    let intents = body_inner(ui, review, info, labels, text, host);
    let took = ui.min_rect().bottom() - top;
    if ui.ctx().data(|m| m.get_temp::<f32>(real_height)).is_none_or(|height| (height - took).abs() > 0.5) {
        ui.ctx().data_mut(|m| m.insert_temp(real_height, took));
        ui.ctx().request_repaint();
    }
    intents
}

fn body_inner(ui: &mut Ui, review: &mut Review<'_>, info: &Info<'_>, labels: &Labels, text: &dyn Text, host: &mut dyn Host) -> Vec<Intent> {
    let t = Tokens::get(ui.ctx());
    let mut intents = Vec::new();
    header(ui, &t, text, review);
    if let Some(note) = review.scan_note() {
        let r = ui.label(RichText::new(scan_note_text(&note, text)).color(t.caution).small());
        register(ui, "label:importScanNote", r.rect);
    }
    file_types(ui, &t, text, review);
    thumb_size_slider(ui, text, info.thumb_size, &mut intents);
    if info.workspace && ui.available_width() >= 790.0 {
        let height = (ui.ctx().content_rect().height() * 0.53).clamp(225.0, 490.0);
        let side = (ui.available_width() * 0.40).clamp(325.0, 415.0);
        let main = ui.available_width() - side - 14.0;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(main, height), Layout::top_down(Align::Min), |ui| {
                candidate_grid(ui, review, info, text, host, Some(height));
            });
            ui.separator();
            ui.allocate_ui_with_layout(vec2(side, height), Layout::top_down(Align::Min), |ui| {
                egui::ScrollArea::both()
                    .id_salt("import-inspector")
                    .auto_shrink([false, false])
                    .max_width(side)
                    .max_height(height)
                    .show(ui, |ui| import_options(ui, review, info, labels, text, &mut intents));
            });
        });
    } else {
        candidate_grid(ui, review, info, text, host, None);
        import_options(ui, review, info, labels, text, &mut intents);
    }
    intents
}

fn header(ui: &mut Ui, t: &Tokens, text: &dyn Text, review: &mut Review<'_>) {
    let n = review.candidates.len();
    let (dups, in_source, trashed) = review.dup_counts();
    let sel = review.selection.selected_count(review.candidates);
    ui.horizontal_wrapped(|ui| {
        let total = ui.label(
            RichText::new(text.format("{n} found · {sel} selected", &[("n", FormatArg::Count(n)), ("sel", FormatArg::Count(sel))])).color(t.text),
        );
        ui.ctx().accesskit_node_builder(total.id, |node| node.set_live(egui::accesskit::Live::Polite));
        if dups > 0 {
            ui.label(RichText::new(text.format("· {dups} already in the library", &[("dups", FormatArg::Count(dups))])).color(t.text_dim));
        }
        if in_source > 0 {
            ui.label(RichText::new(text.format("· {in_source} identical copies", &[("in_source", FormatArg::Count(in_source))])).color(t.text_dim))
                .on_hover_text(text.label("Files with the same content as another file in this import: only the first is imported."));
        }
        if trashed > 0 {
            ui.label(RichText::new(text.format("· {trashed} in Recently Deleted", &[("trashed", FormatArg::Count(trashed))])).color(t.text_dim));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if form::button(ui, "importNone", text.label("Uncheck All"), false).clicked() {
                review.selection.uncheck_all();
            }
            if form::button(ui, "importAll", text.label("Check All"), false).clicked() {
                review.selection.check_all(review.candidates);
            }
        });
    });
}

fn file_types(ui: &mut Ui, t: &Tokens, text: &dyn Text, review: &mut Review<'_>) {
    let types = api::file_types(review.candidates);
    if types.len() <= 1 {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(text.label("File types:")).color(t.text_dim));
        for (ty, count) in &types {
            let on = review.selection.type_checked(review.candidates, ty);
            let r = form::button(ui, &format!("importType:{ty}"), &format!("{ty} · {count}"), on).on_hover_text(text.label(if on {
                "Uncheck the files of this type"
            } else {
                "Check the files of this type"
            }));
            if r.clicked() {
                review.selection.check_type(review.candidates, ty, !on);
            }
        }
    });
}

fn thumb_size_slider(ui: &mut Ui, text: &dyn Text, current: f32, intents: &mut Vec<Intent>) {
    let spec = Number {
        id: "importThumbSize",
        label: text.label("Thumbnail size"),
        min: f64::from(api::THUMB_SIZE_MIN),
        max: f64::from(api::THUMB_SIZE_MAX),
        default: f64::from(api::THUMB_SIZE_DEFAULT),
        step: 1.0,
        decimals: 0,
    };
    if let Some(size) = form::number(ui, &spec, f64::from(api::thumb_size(current))) {
        intents.push(Intent::SetThumbSize(api::thumb_size(spec.clamp(size) as f32)));
    }
}

fn candidate_grid(ui: &mut Ui, review: &mut Review<'_>, info: &Info<'_>, text: &dyn Text, host: &mut dyn Host, height: Option<f32>) {
    let cell = api::thumb_size(info.thumb_size).min(ui.available_width().max(1.0));
    let avail = ui.available_width();
    let cols = ((avail + 6.0) / (cell + 6.0)).floor().max(1.0) as usize;
    let rows = review.candidates.len().div_ceil(cols);
    let below = ui.ctx().data(|m| m.get_temp::<f32>(egui::Id::unique(CONTENT_BOTTOM)));
    let room =
        ui.ctx().data(|m| m.get_temp::<(f32, f32)>(egui::Id::unique((BODY_ROOM, measuring(ui))))).map(|(top, room)| top + room - ui.cursor().top());
    let available = room.map_or_else(|| ui.available_height(), |room| room - ui.spacing().item_spacing.y);
    let grid_h = height.unwrap_or_else(|| api::grid_height(available, below.unwrap_or(api::DEFAULT_BELOW_GRID), cell + 26.0));
    let measuring_now = measuring(ui);
    let mut visible = HashSet::new();
    let target = if measuring_now {
        None
    } else {
        match grid::grid_keys(ui, review.candidates.len(), cols) {
            Some(Navigation::All) => {
                review.selection.check_all(review.candidates);
                None
            }
            Some(Navigation::Focus(i)) => Some(i),
            None => None,
        }
    };
    let mut scroll = egui::ScrollArea::vertical().id_salt("import-grid").max_height(grid_h).auto_shrink([false, false]);
    let pitch = cell + 26.;
    if let Some(i) = target {
        let offset = (i / cols) as f32 * pitch;
        if i == 0 || i + 1 == review.candidates.len() {
            scroll = scroll.vertical_scroll_offset(offset);
        }
    }
    let grid = scroll.show_viewport(ui, |ui, viewport| {
        let (area, _) = ui.allocate_exact_size(vec2(avail, rows as f32 * (cell + 26.0)), egui::Sense::hover());
        let window = viewport.expand(cell);
        let first = (window.top() / pitch).floor().max(0.) as usize * cols;
        let end = (((window.bottom() / pitch).ceil() as usize) * cols).min(review.candidates.len());
        let extra = target.filter(|i| !(first..end).contains(i));
        for i in (first..end).chain(extra) {
            let (c, r) = (i % cols, i / cols);
            let local = Rect::from_min_size(pos2(c as f32 * (cell + 6.0), r as f32 * (cell + 26.0)), vec2(cell, cell + 20.0));
            if target != Some(i) && !local.intersects(window) {
                continue;
            }
            let Ok(slot) = u32::try_from(i) else { continue };
            visible.insert(slot);
            let rect = local.translate(area.min.to_vec2());
            let mut cell = CellContext { workspace: info.workspace, measuring_now, text, host: &mut *host };
            candidate_cell(ui, review, i, rect, &mut cell);
            if target == Some(i) {
                ui.scroll_to_rect_animation(rect, None, egui::style::ScrollAnimation::none());
            }
        }
    });
    if !measuring_now {
        host.retain_thumbnails(&visible);
    }
    ui.ctx().data_mut(|m| m.insert_temp(egui::Id::unique((GRID_BOTTOM, measuring_now)), grid.inner_rect.bottom()));
    ui.add_space(4.0);
}

fn candidate_cell(ui: &mut Ui, review: &mut Review<'_>, i: usize, rect: Rect, cx: &mut CellContext<'_>) {
    let Some(c) = review.candidates.get(i).copied() else { return };
    let t = Tokens::get(ui.ctx());
    let palette = crate::theme::palette(ui, &t);
    let img = Rect::from_min_size(rect.min, vec2(rect.width(), rect.width()));
    let ok = review.selection.importable(review.candidates, i);
    let on = review.selection.checked.get(i).copied().unwrap_or(false) && ok;
    if !cx.measuring_now {
        register(ui, format!("import:{i}"), img);
    }
    let badge = api::badge(c, on, review.selection.copy, &review.selection.on_deleted).map(|badge| cx.text.label(badge.label_key()));
    let label = if c.error.is_some() {
        format!("{} · {}", c.name, cx.text.label("Unreadable"))
    } else if !ok {
        format!("{} · {}", c.name, cx.text.label("Duplicate"))
    } else {
        c.name.to_string()
    };
    let tip = api::candidate_tip(&c);
    let texture = if cx.measuring_now { None } else { cx.host.thumbnail(i, api::thumb_edge(img.width(), ui.ctx().pixels_per_point())) };
    let item = grid::Candidate { index: i, name: c.name, label: &label, tip: &tip, badge, enabled: ok, checked: on, texture };
    if let Some(shift) = grid::candidate(ui, &palette, item, rect, cx.workspace, cx.measuring_now) {
        review.selection.click(review.candidates, i, shift);
    }
}

fn import_options(ui: &mut Ui, review: &mut Review<'_>, info: &Info<'_>, labels: &Labels, text: &dyn Text, intents: &mut Vec<Intent>) {
    if !info.live_library {
        return;
    }
    let source_text = if info.sources_len == 0 {
        None
    } else if let Some(summary) = info.source_summary {
        Some(source_summary_text(summary, text))
    } else {
        Some(text.format("{} item{}", &[("", FormatArg::Count(info.sources_len)), ("", FormatArg::Text(plural(info.sources_len)))]))
    };
    let source = source_text.as_deref().map(|summary| (summary, info.source_joined));
    let has_options = api::has_options(&review.draft.keywords, &review.draft.preset, &review.draft.metadata_preset);
    let options_info = crate::import::Info {
        source,
        can_copy: info.can_copy,
        pick_folder: info.pick_folder,
        field_edges: info.field_edges,
        skip_browsed: review.selection.options_skip_browsed(review.candidates, has_options),
        has_deleted: review.selection.trashed.iter().any(|t| *t),
        albums: info.albums,
        presets: info.presets,
        metadata: info.metadata,
        recipe: info.recipe,
        folder_error: info.folder_error,
        unknown_folder: info.unknown_folder,
        unknown_rename: info.unknown_rename,
        destination_example: info.destination_example,
        backup_example: info.backup_example,
        help: info.help,
    };
    let actions = crate::import::show(ui, &mut review.draft, &options_info, labels);
    if !measuring(ui) {
        review.selection.sync_draft(review.candidates, &mut review.draft);
        for action in actions {
            intents.push(match action {
                crate::import::Action::PickDestination => Intent::PickDestination,
                crate::import::Action::PickBackup => Intent::PickBackup,
                crate::import::Action::SaveRecipe => Intent::SaveRecipe,
            });
        }
    }
}
