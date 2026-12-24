use super::LightcraftApp;
use crate::state::Dialog;
use crate::theme::Tokens;
use lightcraft_workspace_ui::dialogs::rename as view;
use lightcraft_workspace_ui::labels::Labels;
use std::sync::Arc;

pub(super) use lightcraft_workspace_api::dialogs::rename::{PersonRenamePlan, RENAME_PREVIEW_ROWS};

fn field_edges(ui: &egui::Ui) -> Option<lightcraft_workspace_ui::text_field::Edges> {
    crate::workspace::in_workspace(ui.ctx()).then(|| {
        let t = crate::theme::Tokens::get(ui.ctx());
        lightcraft_workspace_ui::text_field::Edges { accent: t.accent, dim: t.text_dim, border: t.button_border, divider: t.divider }
    })
}

fn labels(ctx: &egui::Context) -> Arc<Labels> {
    type Cached = (crate::i18n::Locale, Arc<Labels>);
    let language = crate::i18n::language();
    let key = egui::Id::unique("workspace-rename-labels");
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
        ("… and {more} more", crate::i18n::tr_format!("… and {more} more", more = "{more}")),
        (
            "Renames {n} face{} across the library. The files are not changed.",
            crate::i18n::tr_format!("Renames {n} face{} across the library. The files are not changed.", "{0}", n = "{n}"),
        ),
        (
            "“{to}” is already a person. Combining them makes one person; Undo separates them again.",
            crate::i18n::tr_format!("“{to}” is already a person. Combining them makes one person; Undo separates them again.", to = "{to}"),
        ),
        (
            "Renames “{from}” on {n} photo{} (keywords below it too). Use | for levels, e.g. Travel|Italy. An existing name merges the two.",
            crate::i18n::tr_format!(
                "Renames “{from}” on {n} photo{} (keywords below it too). Use | for levels, e.g. Travel|Italy. An existing name merges the two.",
                "{0}",
                from = "{from}",
                n = "{n}"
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

/// The Rename dialog's preview: its first rows (`None` while being planned) and how many files
/// are renamed. Which names are taken is checked on disk, which can block on a slow drive, so the
/// rows are planned on a worker thread, and only when the template, start number, photos or
/// catalog change — never once per frame.
pub(crate) fn rename_preview(
    app: &mut LightcraftApp,
    ctx: &egui::Context,
    template: &str,
    start: usize,
) -> (Option<Vec<lightcraft_engine::rename::RenamePlan>>, usize) {
    use std::hash::{Hash, Hasher};
    type Rows = std::sync::Arc<std::sync::Mutex<Option<Vec<lightcraft_engine::rename::RenamePlan>>>>;
    let session = app.runtime().session();
    let ids = session.selected();
    let photos = lightcraft_engine::rename::rename_photos(&session.catalog, &ids);
    let total = photos.len();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (template, start, session.catalog.revision, &ids).hash(&mut h);
    let key = h.finish();
    let id = egui::Id::unique("rename-preview-rows");
    let read = |rows: &Rows| rows.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    if let Some((k, rows)) = ctx.data(|d| d.get_temp::<(u64, Rows)>(id))
        && k == key
    {
        return (read(&rows), total);
    }
    let rows: Rows = Default::default();
    let first: Vec<_> = photos.into_iter().take(RENAME_PREVIEW_ROWS).collect();
    let (out, template, repaint) = (rows.clone(), template.to_string(), ctx.clone());
    let exists = app.runtime().session().media.availability.probe();
    let work = move || {
        let plans = lightcraft_engine::rename::plan_rename_photos(&first, &template, start, &|f| exists(f));
        *out.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(plans);
        repaint.request_repaint();
    };
    #[cfg(not(target_arch = "wasm32"))]
    if let Err(e) = std::thread::Builder::new().name("lc-rename-preview".into()).spawn(work) {
        log::warn!("rename preview: {e}");
    }
    #[cfg(target_arch = "wasm32")]
    work();
    ctx.data_mut(|d| d.insert_temp(id, (key, rows.clone())));
    (read(&rows), total)
}

/// What renaming `from` to `to` would do, using the same rules as `faces.renamePerson`.
pub(super) fn person_rename_plan(cat: &lightcraft_catalog::Catalog, from: &str, to: &str) -> PersonRenamePlan {
    lightcraft_workspace_runtime::dialogs::rename::person_plan(cat, from, to)
}

/// The body of the Rename dialog.
pub(super) fn rename_body(app: &mut LightcraftApp, ui: &mut egui::Ui, _t: &Tokens, dlg: &mut Dialog) {
    let Dialog::Rename { template, start } = dlg else { return };
    let measuring = ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx());
    let n = app.runtime().session().selected().len();
    let (preview, total) = if measuring {
        let session = app.runtime().session();
        let ids = session.selected();
        (None, lightcraft_engine::rename::rename_photos(&session.catalog, &ids).len())
    } else {
        rename_preview(app, ui.ctx(), template, *start as usize)
    };
    let rows = preview.as_deref().map(lightcraft_workspace_runtime::dialogs::rename::preview_rows);
    let unknown = lightcraft_workspace_runtime::intake::unknown_tokens(template);
    let help = lightcraft_workspace_runtime::intake::template_help();
    let labels = labels(ui.ctx());
    let mut draft_template = template.clone();
    let mut draft_start = *start;
    let info = view::Body { selected: n, total, preview: rows.as_deref(), help, unknown: &unknown, field_edges: field_edges(ui) };
    view::body(ui, &labels, &mut draft_template, &mut draft_start, info);
    if !measuring {
        *template = draft_template;
        *start = draft_start;
    }
}

/// The body of the RenamePerson dialog.
pub(super) fn rename_person_body(app: &mut LightcraftApp, ui: &mut egui::Ui, _t: &Tokens, confirm: &mut bool, dlg: &mut Dialog) {
    let Dialog::RenamePerson { from, to, merge } = dlg else { return };
    let measuring = ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx());
    let labels = labels(ui.ctx());
    let mut draft_to = to.clone();
    let mut draft_merge = *merge;
    let catalog = &app.runtime().session().catalog;
    let outcome = view::person_body(ui, &labels, field_edges(ui), &mut draft_to, &mut draft_merge, |draft| {
        lightcraft_workspace_runtime::dialogs::rename::person_plan(catalog, from, draft)
    });
    if !measuring {
        *to = draft_to;
        *merge = draft_merge;
    }
    if outcome.submitted && outcome.plan.block.is_none() && (!outcome.plan.needs_merge || draft_merge) {
        *confirm = true;
    }
}

/// The body of the RenameKeyword dialog.
pub(super) fn rename_keyword_body(app: &mut LightcraftApp, ui: &mut egui::Ui, _t: &Tokens, confirm: &mut bool, dlg: &mut Dialog) {
    let Dialog::RenameKeyword { from, to } = dlg else { return };
    let measuring = ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx());
    let (runtime, caches) = app.split_runtime_caches();
    let n = caches.dialog_count(&runtime.session().catalog, ("renameKeyword", from.as_str()), || {
        lightcraft_workspace_runtime::dialogs::rename::keyword_count(&runtime.session().catalog, from)
    });
    let labels = labels(ui.ctx());
    let mut draft = to.clone();
    let submitted = view::keyword_body(ui, &labels, field_edges(ui), &mut draft, from, n);
    if !measuring {
        *to = draft;
    }
    if submitted {
        *confirm = true;
    }
}

#[cfg(test)]
#[path = "rename_wave110_tests.rs"]
mod rename_wave110_tests;

#[cfg(test)]
#[path = "rename_preview_flow_tests.rs"]
mod rename_preview_flow_tests;
