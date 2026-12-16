use egui::pos2;
use serde_json::json;

use super::controls::{self, button, register};
use super::{ImportDialog, LightcraftApp, Rect, Sense, Slot, Tokens, vec2};
use lightcraft_workspace_ui::files::{self, Navigation};

/// The review dialog's first size (points). It can be resized; the photo grid takes the height.
pub(crate) const DIALOG_SIZE: [f32; 2] = [960.0, 720.0];

/// Memory keys: where the photo grid ended in a run, and the height the dialog's content (its buttons) took below it.
const GRID_BOTTOM: &str = "import-grid-bottom";

const CONTENT_BOTTOM: &str = "import-content-bottom";

/// Room below the grid before it has been measured (more than the options and buttons take).
pub(super) const DEFAULT_BELOW_GRID: f32 = 360.0;

pub(crate) const THUMB_SIZE_MIN: f32 = 80.0;
pub(crate) const THUMB_SIZE_MAX: f32 = 320.0;
pub(crate) const THUMB_SIZE_DEFAULT: f32 = 116.0;

/// Bound values from saved preferences and the control channel before laying out the grid.
pub(crate) fn thumb_size(size: f32) -> f32 {
    if size.is_finite() { size.clamp(THUMB_SIZE_MIN, THUMB_SIZE_MAX) } else { THUMB_SIZE_DEFAULT }
}

/// A few physical-pixel sizes avoid decoding on every point of a slider drag. The engine caps
/// candidate previews at 1024 pixels; this covers the largest tile at up to 3× display density.
pub(crate) fn thumb_edge(size: f32, pixels_per_point: f32) -> usize {
    let scale = if pixels_per_point.is_finite() && pixels_per_point > 0.0 { pixels_per_point } else { 1.0 };
    let pixels = (thumb_size(size) - 8.0) * scale;
    [192, 384, 512, 768, 1024].into_iter().find(|edge| *edge as f32 >= pixels).unwrap_or(1024)
}

/// Use the shared control contract for pointer, keyboard, exact-value entry and reset interactions.
fn thumb_size_slider(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    use lightcraft_develop::controls::{ControlSpec, Section, Track};
    const SIZE: ControlSpec = ControlSpec {
        id: "importThumbSize",
        label: "Thumbnail size",
        section: Section::Light,
        min: THUMB_SIZE_MIN as f64,
        max: THUMB_SIZE_MAX as f64,
        default: THUMB_SIZE_DEFAULT as f64,
        step: 1.0,
        decimals: 0,
        track: Track::Plain,
    };
    if let Some(size) = controls::number(ui, &SIZE, f64::from(thumb_size(app.ui.import_thumb_size))) {
        let _ = app.run("view.importThumbSize", json!({"size": SIZE.clamp(size)}));
    }
}

/// Height of the photo grid: what is `available` once `below` (options and buttons) is left free,
/// in whole points so the window never grows by a fraction each frame, and at least one `row`.
pub(crate) fn grid_height(available: f32, below: f32, row: f32) -> f32 {
    let h = (available - below.max(0.0)).floor();
    if h.is_finite() { h.max(row) } else { (DIALOG_SIZE[1] - DEFAULT_BELOW_GRID).max(row) }
}

/// Where the review dialog's body starts and the height it has to show, for the photo grid this frame.
const BODY_ROOM: &str = "lc-import-body-room";

/// Note the room the review dialog's body has (`room` points from where `ui` starts), for [`grid_height`].
///
/// Noted in every run of the body, measuring ones too: each run places the body elsewhere, and the grid reads where its
/// own run's body starts.
///
/// A real run measures the room itself: the height of the body's visible part (its clip), which the dialog's own
/// chrome and the window's size decide; `room` stands in until a real run has measured it. A measuring run uses the
/// real run's room, so both size the grid alike. A room that changed asks for another frame.
pub(crate) fn note_body_room(ui: &egui::Ui, room: f32) {
    let measuring = controls::measuring(ui);
    let top = ui.cursor().top();
    let seen = egui::Id::unique((BODY_ROOM, "seen"));
    let ctx = ui.ctx();
    if !measuring {
        let clip = ui.clip_rect();
        let visible = (clip.bottom() - top.max(clip.top())).floor();
        if visible.is_finite() && visible > 0.0 && ctx.data(|m| m.get_temp::<f32>(seen)).is_none_or(|kept| (kept - visible).abs() > 0.5) {
            ctx.data_mut(|m| m.insert_temp(seen, visible));
            ctx.request_repaint();
        }
    }
    let room = ctx.data(|m| m.get_temp::<f32>(seen)).unwrap_or(room);
    ctx.data_mut(|m| m.insert_temp(egui::Id::unique((BODY_ROOM, measuring)), (top, room)));
}

/// Remember where the review dialog's content ends this frame (after its buttons), for
/// [`grid_height`] on the next.
///
/// Noted in the framework's measuring run too: the run that lays the body out for the view comes after it in the same
/// pass, so the grid there leaves room for rows that appeared this pass (a Copy's destination) instead of a frame
/// later, which moved everything below the grid between two frames.
///
/// What it keeps is the height below the grid, from a real run only: a measuring run stands in for a few rows with rows
/// of another height and reserves the real body's height (`body`), so its bottom says nothing about the rows. Both
/// kinds of run then size the grid alike. A height that changed asks for another frame, so the grid follows it before
/// the review counts as settled.
pub(crate) fn note_dialog_bottom(ui: &egui::Ui) {
    if controls::measuring(ui) {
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

/// Skipped candidates: (already in the library, identical copies within the source, in Recently
/// Deleted). Files of photos in Recently Deleted are not "already in the library", and a file with
/// the same bytes as one earlier in the list (no library photo) is a copy in the source.
pub(super) fn dup_counts(d: &ImportDialog) -> (usize, usize, usize) {
    let trashed = d.trashed.iter().filter(|t| **t).count();
    // (a copy of a browsed photo that copying brings in, because it leaves the browsed one out, is neither)
    let twins = (0..d.candidates.len()).filter(|i| d.is_copy_twin(*i)).count();
    let in_source = d.candidates.iter().filter(|c| c.duplicate.as_deref() == Some("content") && c.existing.is_none()).count() - twins;
    // (a browsed photo isn't offered while copying: it counts as already there)
    let browsed = if d.copy { (0..d.candidates.len()).filter(|i| d.is_browsed(*i)).count() } else { 0 };
    let dups = (d.candidates.iter().filter(|c| c.duplicate.is_some()).count() + browsed).saturating_sub(trashed + twins).saturating_sub(in_source);
    (dups, in_source, trashed)
}

/// The one line that says what the scan left out, for the review's header: a folder walk that
/// stopped at its limit, folders it couldn't read, files that are not a supported photo type.
/// `None` when it left nothing out (the review then shows no line at all).
pub(crate) fn scan_note(d: &ImportDialog) -> Option<String> {
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    let mut parts: Vec<String> = Vec::new();
    if d.scan_limited {
        parts.push(crate::i18n::tr("Stopped at the scan limit: there may be more photos").to_string());
    }
    if d.unreadable > 0 {
        parts.push(crate::i18n::tr_format!("{n} folder{} could not be read", plural(d.unreadable), n = d.unreadable));
    }
    if d.unsupported > 0 {
        parts.push(crate::i18n::tr_format!("{n} file{} skipped (not a supported photo type)", plural(d.unsupported), n = d.unsupported));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// The dialog body: options, then the candidate grid.
pub fn body(app: &mut LightcraftApp, ui: &mut egui::Ui, d: &mut ImportDialog) {
    // The height the body took in its last real run: a measuring run stands in for a few rows (the album picker, the
    // source summary) with rows of another height, so it reserves at least that height, or the dialog would measure
    // its body shorter than it lays out and the last rows of an opened recipe could not be scrolled to.
    let real_height = egui::Id::unique("lc-import-body-height");
    let top = ui.cursor().top();
    if controls::measuring(ui) {
        // Keep speculative disabled state on a child, never on the caller's real Ui.
        // Controls suppress input in this pass; only the small options draft needs a speculative copy.
        ui.scope_builder(egui::UiBuilder::new().disabled(), |ui| body_inner(app, ui, d));
        let took = ui.min_rect().bottom() - top;
        if let Some(height) = ui.ctx().data(|m| m.get_temp::<f32>(real_height)).filter(|height| *height > took) {
            ui.allocate_space(vec2(0.0, height - took));
        }
    } else {
        body_inner(app, ui, d);
        let took = ui.min_rect().bottom() - top;
        if ui.ctx().data(|m| m.get_temp::<f32>(real_height)).is_none_or(|height| (height - took).abs() > 0.5) {
            ui.ctx().data_mut(|m| m.insert_temp(real_height, took));
            ui.ctx().request_repaint();
        }
    }
}

/// The import review's preset choices: None (""), then the presets under their group headings. Kept until the presets
/// or the language change, since a library can hold thousands of presets.
fn preset_entries(app: &mut LightcraftApp, ui: &egui::Ui) -> std::sync::Arc<Vec<craft::ui::contract::Entry<String>>> {
    use craft::ui::contract::Entry;
    use std::sync::Arc;
    type Cached = (u64, u64, crate::i18n::Locale, Arc<Vec<Entry<String>>>);
    let presets = app.import_presets();
    let generation = presets.generation;
    let library = presets.library;
    let language = crate::i18n::language();
    let cache = egui::Id::unique("import-preset-entries");
    if let Some((_, _, _, entries)) =
        ui.data(|data| data.get_temp::<Cached>(cache)).filter(|(lib, old, locale, _)| *lib == library && *old == generation && *locale == language)
    {
        return entries;
    }
    let mut entries = vec![Entry::new(String::new(), crate::i18n::tr("None").to_owned())];
    let mut group = None;
    for preset in &presets.entries {
        if group != Some(preset.group.as_str()) {
            group = Some(preset.group.as_str());
            entries.push(Entry::heading(crate::i18n::builtin_label(&preset.group, preset.builtin).to_owned()));
        }
        entries.push(Entry::new(preset.id.clone(), crate::i18n::builtin_label(&preset.name, preset.builtin).to_owned()));
    }
    let entries = Arc::new(entries);
    ui.data_mut(|data| data.insert_temp(cache, (library, generation, language, Arc::clone(&entries))));
    entries
}

fn body_inner(app: &mut LightcraftApp, ui: &mut egui::Ui, d: &mut ImportDialog) {
    let t = Tokens::get(ui.ctx());
    let n = d.candidates.len();
    let (dups, in_source, trashed) = dup_counts(d);
    let sel = d.selected_count();
    ui.horizontal_wrapped(|ui| {
        let total = ui.label(egui::RichText::new(crate::i18n::tr_format!("{n} found · {sel} selected", n = n, sel = sel)).color(t.text));
        ui.ctx().accesskit_node_builder(total.id, |node| node.set_live(egui::accesskit::Live::Polite));
        if dups > 0 {
            ui.label(egui::RichText::new(crate::i18n::tr_format!("· {dups} already in the library", dups = dups)).color(t.text_dim));
        }
        if in_source > 0 {
            ui.label(egui::RichText::new(crate::i18n::tr_format!("· {in_source} identical copies", in_source = in_source)).color(t.text_dim))
                .on_hover_text(crate::i18n::tr("Files with the same content as another file in this import: only the first is imported."));
        }
        if trashed > 0 {
            ui.label(egui::RichText::new(crate::i18n::tr_format!("· {trashed} in Recently Deleted", trashed = trashed)).color(t.text_dim));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if button(ui, "importNone", crate::i18n::tr("Uncheck All"), false).clicked() {
                d.checked.iter_mut().for_each(|c| *c = false);
            }
            if button(ui, "importAll", crate::i18n::tr("Check All"), false).clicked() {
                if d.checked.len() < n {
                    d.checked.resize(n, false);
                }
                for i in 0..n {
                    d.checked[i] = d.checked_by_default(i);
                }
            }
        });
    });
    // what the scan left out, when it left something out
    if let Some(note) = scan_note(d) {
        let r = ui.label(egui::RichText::new(note).color(t.caution).small());
        register(ui, "label:importScanNote", r.rect);
    }
    // with more than one file type: a toggle per type checks or unchecks all of its files
    let types = d.file_types();
    if types.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(crate::i18n::tr("File types:")).color(t.text_dim));
            for (ty, count) in &types {
                let on = d.type_checked(ty);
                let r = button(ui, &format!("importType:{ty}"), &format!("{ty} · {count}"), on).on_hover_text(crate::i18n::tr(if on {
                    "Uncheck the files of this type"
                } else {
                    "Check the files of this type"
                }));
                if r.clicked() {
                    d.check_type(ty, !on);
                }
            }
        });
    }
    thumb_size_slider(app, ui);
    if app.ui.workflow.is_some() && ui.available_width() >= 790.0 {
        let height = (ui.ctx().content_rect().height() * 0.53).clamp(225.0, 490.0);
        let side = (ui.available_width() * 0.40).clamp(325.0, 415.0);
        let main = ui.available_width() - side - 14.0;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(main, height), egui::Layout::top_down(egui::Align::Min), |ui| candidate_grid(app, ui, d, Some(height)));
            ui.separator();
            ui.allocate_ui_with_layout(vec2(side, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                egui::ScrollArea::both()
                    .id_salt("import-inspector")
                    .auto_shrink([false, false])
                    .max_width(side)
                    .max_height(height)
                    .show(ui, |ui| import_options(app, ui, d));
            });
        });
    } else {
        candidate_grid(app, ui, d, None);
        import_options(app, ui, d);
    }
}

fn candidate_grid(app: &mut LightcraftApp, ui: &mut egui::Ui, d: &mut ImportDialog, height: Option<f32>) {
    // candidate grid
    let cell = thumb_size(app.ui.import_thumb_size).min(ui.available_width().max(1.0));
    let avail = ui.available_width();
    let cols = ((avail + 6.0) / (cell + 6.0)).floor().max(1.0) as usize;
    let rows = d.candidates.len().div_ceil(cols);
    // as tall as the window leaves after the options and buttons below it (measured last frame),
    // so resizing the dialog resizes the grid
    let below = ui.ctx().data(|m| m.get_temp::<f32>(egui::Id::unique(CONTENT_BOTTOM)));
    // the room left in the dialog's body below this point ([`note_body_room`]), else what the ui has
    let room = ui
        .ctx()
        .data(|m| m.get_temp::<(f32, f32)>(egui::Id::unique((BODY_ROOM, controls::measuring(ui)))))
        .map(|(top, room)| top + room - ui.cursor().top());
    // (the room alone: a measuring run's ui may offer less height than the real run's, and the grid must be as tall
    // in both, or the body measures shorter than it lays out and its last rows can't be scrolled to)
    // (less one row gap: the body's content counts the gap after its last row, and a body a gap too tall scrolls)
    let available = room.map_or_else(|| ui.available_height(), |room| room - ui.spacing().item_spacing.y);
    let grid_h = height.unwrap_or_else(|| grid_height(available, below.unwrap_or(DEFAULT_BELOW_GRID), cell + 26.0));
    let mut visible = std::collections::HashSet::new();
    let target = if controls::measuring(ui) {
        None
    } else {
        match files::grid_keys(ui, d.candidates.len(), cols) {
            Some(Navigation::All) => {
                d.check_all();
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
        if i == 0 || i + 1 == d.candidates.len() {
            scroll = scroll.vertical_scroll_offset(offset);
        }
    }
    let grid = scroll.show_viewport(ui, |ui, viewport| {
        let (area, _) = ui.allocate_exact_size(vec2(avail, rows as f32 * (cell + 26.0)), Sense::hover());
        let window = viewport.expand(cell);
        let first = (window.top() / pitch).floor().max(0.) as usize * cols;
        let end = (((window.bottom() / pitch).ceil() as usize) * cols).min(d.candidates.len());
        // A keyboard jump can address a tile just outside the overscan.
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
            candidate_cell(app, ui, d, i, rect);
            if target == Some(i) {
                ui.scroll_to_rect_animation(rect, None, egui::style::ScrollAnimation::none());
            }
        }
    });
    if !controls::measuring(ui) {
        app.renderer.retain_imports(&visible);
    }
    // (in a measuring run too: see `note_dialog_bottom`)
    ui.ctx().data_mut(|m| m.insert_temp(egui::Id::unique((GRID_BOTTOM, controls::measuring(ui))), grid.inner_rect.bottom()));
    ui.add_space(4.0);
}

fn import_options(app: &mut LightcraftApp, ui: &mut egui::Ui, d: &mut ImportDialog) {
    use lightcraft_workspace_api::files::{ImportDraft, SaveImportRecipe};
    use lightcraft_workspace_runtime::intake;
    use lightcraft_workspace_ui::import::{self as view, Action};
    // Models are prepared before the form borrows its one draft. Photos and candidates stay put.
    let library = app.current_library_id();
    if d.library.is_some_and(|old| old != library) {
        return;
    }
    let joined = d.sources.join("\n");
    let source = if d.sources.is_empty() {
        None
    } else {
        Some(
            (!controls::measuring(ui))
                .then(|| {
                    crate::panels::left::fs_cached(ui, "import-source", &joined, f64::INFINITY, |s| {
                        inspect_sources(&s.split('\n').map(str::to_string).collect::<Vec<_>>())
                    })
                })
                .flatten()
                .map(|s| display_source(&s))
                .unwrap_or_else(|| crate::i18n::tr_format!("{} item{}", d.sources.len(), if d.sources.len() == 1 { "" } else { "s" })),
        )
    };
    let presets = preset_entries(app, ui);
    let album_key = egui::Id::unique("import-album-choices");
    let mut cache = ui.data(|data| data.get_temp::<intake::AlbumChoices>(album_key)).unwrap_or_default();
    let albums = cache.read(&app.session);
    ui.data_mut(|data| data.insert_temp(album_key, cache));
    let metadata = app.session.metadata_presets.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    let folder_error = intake::folder_error(&d.folder_template);
    let unknown_folder = intake::unknown_tokens(&d.folder_template);
    let unknown_rename = intake::unknown_tokens(&d.rename);
    let destination = d.copy.then(|| example_destination(app, d)).flatten();
    let backup = destination.as_ref().and_then(|_| example_backup(app, d));
    let info = view::Info {
        source: source.as_deref().map(|summary| (summary, joined.as_str())),
        can_copy: app.session.library.as_ref().is_some_and(|l| l.on_disk) || app.services.pick_folder.is_some(),
        pick_folder: app.services.pick_folder.is_some(),
        field_edges: crate::text_field::options(ui.ctx()).edges,
        skip_browsed: d.options_skip_browsed(),
        has_deleted: d.trashed.iter().any(|t| *t),
        albums: &albums,
        presets: &presets,
        metadata: &metadata,
        recipe: intake::recipe_controls(),
        folder_error: folder_error.as_deref(),
        unknown_folder: &unknown_folder,
        unknown_rename: &unknown_rename,
        destination_example: destination.as_deref(),
        backup_example: backup.as_deref(),
        help: intake::template_help(),
    };
    let labels = super::tags::labels(ui.ctx());
    let mut draft = ImportDraft {
        copy: d.copy,
        move_files: d.move_files,
        dng: d.dng,
        album: d.album,
        new_album: std::mem::take(&mut d.new_album),
        preset: std::mem::take(&mut d.preset),
        metadata_preset: std::mem::take(&mut d.metadata_preset),
        recipe: std::mem::take(&mut d.recipe),
        recipe_name: std::mem::take(&mut d.recipe_name),
        keywords: std::mem::take(&mut d.keywords),
        destination: std::mem::take(&mut d.destination),
        backup: std::mem::take(&mut d.backup),
        organize: std::mem::take(&mut d.organize),
        folder_template: std::mem::take(&mut d.folder_template),
        rename: std::mem::take(&mut d.rename),
        on_deleted: std::mem::take(&mut d.on_deleted),
    };
    let old_deleted = draft.on_deleted.clone();
    let measuring = controls::measuring(ui);
    let actions = if measuring { view::show(ui, &mut draft.clone(), &info, &labels) } else { view::show(ui, &mut draft, &info, &labels) };
    // Apply mode transitions through the existing candidate policy, once after rendering.
    if measuring {
        d.copy = draft.copy;
        d.move_files = draft.move_files;
    } else {
        d.set_transfer(draft.copy, draft.move_files);
    }
    d.dng = draft.dng;
    d.album = draft.album;
    d.new_album = draft.new_album;
    d.preset = draft.preset;
    d.metadata_preset = draft.metadata_preset;
    d.recipe = draft.recipe;
    d.recipe_name = draft.recipe_name;
    d.keywords = draft.keywords;
    d.destination = draft.destination;
    d.backup = draft.backup;
    d.organize = draft.organize;
    d.folder_template = draft.folder_template;
    d.rename = draft.rename;
    d.on_deleted = old_deleted;
    if !measuring {
        d.set_on_deleted(&draft.on_deleted);
    }
    if controls::measuring(ui) {
        return;
    }
    for action in actions {
        if app.current_library_id() != library {
            break;
        }
        match action {
            Action::PickDestination | Action::PickBackup => {
                if let Some(path) = app.services.pick_folder.as_mut().and_then(|pick| pick())
                    && app.current_library_id() == library
                {
                    match action {
                        Action::PickDestination => d.destination = path,
                        _ => d.backup = path,
                    }
                }
            }
            Action::SaveRecipe => {
                let command = intake::recipe_command(&app.session, SaveImportRecipe { library, name: &d.recipe_name, recipe: &d.recipe });
                match command.and_then(|(id, params)| app.run(id, params)) {
                    Ok(_) => app.toast(ui.ctx(), crate::i18n::tr("Saved as a preset")),
                    Err(e) => app.toast_error(ui.ctx(), e),
                }
            }
        }
    }
}
#[cfg(test)]
pub(super) use lightcraft_workspace_runtime::intake::{RECIPE_CONTROLS, recipe_items};
#[cfg(test)]
pub(super) fn note_recipe_value(recipe: &mut std::collections::BTreeMap<String, f64>, spec: &lightcraft_develop::controls::ControlSpec, value: f64) {
    lightcraft_workspace_ui::import::note_recipe_value(recipe, spec.id, spec.default, value)
}

/// A cell's tooltip: path, size, format and capture time, after, for an unreadable file, the error
/// the scan hit (issue #3342), so "Unreadable" says why. The error comes first, without the path a
/// scan error starts with: a tooltip doesn't scroll, so what a deep path pushes past the window's
/// edge is lost.
pub(super) fn candidate_tip(c: &super::ImportCandidate) -> String {
    let reason = |e: &'_ str| e.strip_prefix(c.path.as_str()).and_then(|r| r.strip_prefix(':')).map(str::to_owned).unwrap_or_else(|| e.to_owned());
    let error = c.error.as_deref().map(reason);
    let error = error.as_deref().map(str::trim).filter(|e| !e.is_empty());
    format!(
        "{}{}\n{} × {} · {} · {:.1} MB{}",
        error.map(|e| format!("{e}\n")).unwrap_or_default(),
        c.path,
        c.width,
        c.height,
        c.format,
        c.file_size as f64 / 1e6,
        c.captured.as_deref().map(|d| format!("\n{}", d.replace('T', " "))).unwrap_or_default()
    )
}

/// Draw one import-dialog candidate cell: register `import:{i}`, request the cell's thumbnail,
/// paint the selection checkbox, and label duplicates, unreadable or trashed files. A click on an
/// importable cell toggles it (Shift extends the range); `rect` is the full cell and the thumbnail
/// uses its width as height.
fn candidate_cell(app: &mut LightcraftApp, ui: &mut egui::Ui, d: &mut ImportDialog, i: usize, rect: Rect) {
    let t = Tokens::get(ui.ctx());
    let Some(c) = d.candidates.get(i).cloned() else { return };
    let Ok(slot_index) = u32::try_from(i) else { return };
    let ok = d.importable(i);
    let img = Rect::from_min_size(rect.min, vec2(rect.width(), rect.width()));
    let on = d.checked.get(i).copied().unwrap_or(false) && ok;
    let measuring = controls::measuring(ui);
    if !measuring {
        register(ui, format!("import:{i}"), img);
        let edge = thumb_edge(img.width(), ui.ctx().pixels_per_point());
        app.renderer.import_preview(&mut app.session, &c, slot_index, edge);
    }
    let in_trash = c.existing.is_some_and(|id| app.session.catalog.photo(lightcraft_catalog::PhotoId(id)).is_some_and(|p| p.deleted));
    let badge = match (&c.duplicate, &c.error) {
        // checked with "Leave them", the file goes without `onDeleted`: the engine restores it
        (Some(_), _) if in_trash && on => Some(if d.on_deleted == "fresh" { "Will be replaced" } else { "Will be restored" }),
        (Some(_), _) if d.is_copy_twin(i) => None,
        (Some(_), _) if in_trash => Some("In Recently Deleted"),
        (Some(r), _) if r == "path" => Some("In library"),
        (Some(_), _) => Some("Duplicate"),
        (None, None) if d.copy && d.is_browsed(i) => Some("In library"),
        (None, Some(_)) => Some("Unreadable"),
        _ => None,
    };
    let label = if c.error.is_some() {
        format!("{} · {}", c.name, crate::i18n::tr("Unreadable"))
    } else if !ok {
        format!("{} · {}", c.name, crate::i18n::tr("Duplicate"))
    } else {
        c.name.clone()
    };
    let item = files::Candidate {
        index: i,
        name: &c.name,
        label: &label,
        tip: &candidate_tip(&c),
        badge: badge.map(crate::i18n::tr),
        enabled: ok,
        checked: on,
        texture: app.renderer.textures.get(&Slot::Import(slot_index)).map(|tex| (tex.id(), tex.size)),
    };
    if let Some(shift) = files::candidate(ui, &crate::workspace::sheet::palette(ui, &t), item, rect, app.ui.workflow.is_some(), measuring) {
        d.click(i, shift);
    }
}

/// The folder template the Custom choice starts with (`2026/20260114/`).
pub use lightcraft_workspace_ui::import::DEFAULT_FOLDER_TEMPLATE;

/// Where the first selected photo would be copied to (destination, folders, name), for the
/// dialog's example line; `None` without a photo or with an unusable folder template.
pub fn example_destination(app: &LightcraftApp, d: &ImportDialog) -> Option<String> {
    let root = lightcraft_workspace_runtime::intake::destination_root(&app.session, &d.destination);
    example_under(app, d, root)
}

/// Where the backup of that photo would go: the same folders and name, in the backup folder.
pub fn example_backup(app: &LightcraftApp, d: &ImportDialog) -> Option<String> {
    let root = d.backup.trim().trim_end_matches(['/', '\\']);
    if root.is_empty() {
        return None;
    }
    example_under(app, d, root.to_string())
}

/// The first selected photo's folders and name as the import gives them, under `root`.
fn example_under(app: &LightcraftApp, d: &ImportDialog, root: String) -> Option<String> {
    let c = d.candidates.iter().zip(&d.checked).enumerate().find(|(i, (_, on))| **on && d.importable(*i)).map(|(_, (c, _))| c)?;
    lightcraft_workspace_runtime::intake::name_preview(
        &app.session,
        lightcraft_workspace_api::files::NamePreview {
            library: app.current_library_id(),
            path: &c.path,
            name: &c.name,
            format: &c.format,
            captured: c.captured.as_deref(),
            destination: &d.destination,
            organize: &d.organize,
            folder_template: &d.folder_template,
            rename: &d.rename,
        },
        root,
    )
}

/// The import source in a few words: a folder's name, a file's name, or "N files and folders".
pub fn source_summary(sources: &[String]) -> String {
    display_source(&inspect_sources(sources))
}

use lightcraft_workspace_api::files::SourceSummary;

fn display_source(summary: &SourceSummary) -> String {
    match summary {
        SourceSummary::Folder(name) => crate::i18n::tr_format!("Folder “{}” (and its subfolders)", name),
        SourceSummary::File(name) => name.clone(),
        SourceSummary::Many { files, folders } => match (files, folders) {
            (_, 0) => crate::i18n::tr_format!("{} files", files),
            (0, f) => crate::i18n::tr_format!("{f} folders (and their subfolders)", f = f),
            (_, f) => crate::i18n::tr_format!("{} files and {f} folder{}", files, if *f == 1 { "" } else { "s" }, f = f),
        },
    }
}

use lightcraft_workspace_runtime::intake::inspect_sources;

#[cfg(test)]
#[path = "recipe_controls_flow_tests.rs"]
mod recipe_controls_flow_tests;
