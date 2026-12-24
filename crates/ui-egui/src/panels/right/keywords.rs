//! Host adapter for the Keywording box at the top of the Keywords panel.
//!
//! The display model lives in `lightcraft-workspace-api`, the catalog calculations and command
//! mapping in `lightcraft-workspace-runtime`, and the engine-free surface in
//! `lightcraft-workspace-ui`. This module supplies the host's session caches, translations,
//! dialogs, toasts and the scroll hold for the Keyword List below the box.

use std::sync::Arc;

use egui::Rect;
use lightcraft_catalog::PhotoId;
use lightcraft_workspace_api::keywords::{self as kw_api, Action, Change, Model, Offers, Owner, View};
use lightcraft_workspace_runtime::keywords as kw_runtime;
use lightcraft_workspace_ui::{keywords as kw_view, labels::Labels};
use serde_json::json;

use super::HOLD;
use crate::LightcraftApp;

fn words(ctx: &egui::Context) -> Arc<Labels> {
    type Cached = (crate::i18n::Locale, Arc<Labels>);
    let language = crate::i18n::language();
    let id = egui::Id::unique("workspace-keywords-words");
    if let Some((_, text)) = ctx.data(|data| data.get_temp::<Cached>(id)).filter(|(old, _)| *old == language) {
        return text;
    }
    let text = Arc::new(Labels::new(kw_view::KEYS.iter().map(|key| {
        let value = match *key {
            "On {have} of {of} selected photos" => {
                crate::i18n::tr_format!("On {have} of {of} selected photos", have = "{have}", of = "{of}")
            }
            "Remove “{name}”" => crate::i18n::tr_format!("Remove “{name}”", name = "{name}"),
            "Keywords of {n} selected photos" => crate::i18n::tr_format!("Keywords of {n} selected photos", n = "{n}"),
            "+{n} more" => crate::i18n::tr_format!("+{n} more", n = "{n}"),
            "Delete “{current}”" => crate::i18n::tr_format!("Delete “{current}”", current = "{current}"),
            "Keywords you add appear here; {first}–{last} apply them." => {
                crate::i18n::tr_format!("Keywords you add appear here; {first}–{last} apply them.", first = "{first}", last = "{last}")
            }
            "Keyword slot {n}, empty" => crate::i18n::tr_format!("Keyword slot {n}, empty", n = "{n}"),
            "A keyword name can't end with an asterisk: “{name}”" => {
                crate::i18n::tr_format!("A keyword name can't end with an asterisk: “{name}”", name = "{name}")
            }
            "Create the keyword “{name}”" => crate::i18n::tr_format!("Create the keyword “{name}”", name = "{name}"),
            "new, inside {parent}" => crate::i18n::tr_format!("new, inside {parent}", parent = "{parent}"),
            other => crate::i18n::tr(other).to_owned(),
        };
        (*key, value)
    })));
    ctx.data_mut(|data| data.insert_temp(id, (language, text.clone())));
    text
}

fn view_of(view: crate::state::KeywordingView) -> View {
    match view {
        crate::state::KeywordingView::Enter => View::Enter,
        crate::state::KeywordingView::Keywords => View::Keywords,
        crate::state::KeywordingView::Containing => View::Containing,
        crate::state::KeywordingView::WillExport => View::WillExport,
    }
}

fn state_view(view: View) -> crate::state::KeywordingView {
    match view {
        View::Enter => crate::state::KeywordingView::Enter,
        View::Keywords => crate::state::KeywordingView::Keywords,
        View::Containing => crate::state::KeywordingView::Containing,
        View::WillExport => crate::state::KeywordingView::WillExport,
    }
}

fn current_owner(app: &mut LightcraftApp) -> Owner {
    let changes = app.selection_changes();
    kw_runtime::owner(app.runtime().session(), changes)
}

fn model(app: &mut LightcraftApp, ui: &egui::Ui) -> Model {
    let selection = app.runtime().session().selected();
    let owner = current_owner(app);
    let selection_key = crate::key_of(&selection);
    let view = view_of(app.ui.keywording_view);
    let grouped = app.ui.settings.keyword_chips == crate::state::KeywordChips::Grouped;
    let (chips, groups, names, selected_photos, sets, have, suggestions) = {
        let (runtime, caches) = app.split_runtime_caches();
        let catalog = &runtime.session().catalog;
        let chips = caches.keyword_chips(catalog, &selection);
        let have: Vec<String> = chips.iter().filter(|c| c.on_all()).map(|c| c.path.clone()).collect();
        let groups = if grouped { caches.keyword_groups(catalog, &selection) } else { Arc::new(Vec::new()) };
        let names = match view {
            View::Containing => caches.keyword_names(catalog, &selection, false),
            View::WillExport => caches.keyword_names(catalog, &selection, true),
            _ => Arc::new(Vec::new()),
        };
        let selected_photos = caches.selected_photos(catalog, &selection);
        let sets = kw_runtime::keyword_sets(runtime.session());
        let suggestions = caches.suggestions(catalog, &have, "", 12);
        (chips, groups, names, selected_photos, sets, have, suggestions)
    };
    Model {
        owner,
        selection_key,
        chips,
        groups,
        names,
        sets,
        suggestions,
        have,
        selected_photos,
        view,
        layout: if grouped { kw_api::Layout::Grouped } else { kw_api::Layout::Paths },
        show_all: app.ui.keyword_chips_all == Some(selection_key),
        painting: app.ui.keyword_painter.clone(),
        painter_text: app.ui.keyword_painter_text.clone(),
        focus_keywords: app.ui.focus_keywords,
        workspace: crate::workspace::in_workspace(ui.ctx()),
    }
}

struct Host<'a> {
    app: &'a mut LightcraftApp,
}

impl kw_view::Host for Host<'_> {
    fn completions(&mut self, current: &[String], typed: &str) -> Offers {
        let (runtime, caches) = self.app.split_runtime_caches();
        (*caches.completions(&runtime.session().catalog, current, typed)).clone()
    }

    fn typed_before(&mut self, text: &str) -> Vec<String> {
        kw_runtime::typed_before(&self.app.runtime().session().catalog, text)
    }

    fn typed_names(&mut self, text: &str) -> Vec<String> {
        kw_runtime::typed_names(&self.app.runtime().session().catalog, text)
    }

    fn add_keywords(&mut self, ctx: &egui::Context, owner: &Owner, ids: &[u64], keywords: &[String]) -> bool {
        let change = Change::AddMany { owner: owner.clone(), ids: ids.into(), keywords: keywords.to_vec() };
        let commands = match kw_runtime::commands(self.app.runtime().session(), &change) {
            Ok(commands) => commands,
            Err(error) => {
                self.app.toast_error(ctx, error);
                return false;
            }
        };
        for (id, params) in commands {
            if let Err(error) = self.app.run(id, params) {
                self.app.toast_error(ctx, error);
                return false;
            }
        }
        true
    }

    fn parse_enter(&mut self, start: &[kw_api::Chip], text: &str) -> Result<kw_api::Entered, String> {
        kw_runtime::entered(&self.app.runtime().session().catalog, start, text)
    }

    fn apply_enter(&mut self, ctx: &egui::Context, owner: &Owner, ids: &[u64], entered: &kw_api::Entered) -> bool {
        let change = Change::Enter { owner: owner.clone(), ids: ids.into(), add: entered.add.clone(), remove: entered.remove.clone() };
        let commands = match kw_runtime::commands(self.app.runtime().session(), &change) {
            Ok(commands) => commands,
            Err(error) => {
                self.app.toast_error(ctx, error);
                return false;
            }
        };
        let mut last = Ok(());
        for (id, params) in commands {
            last = self.app.run_typed(id, params).map(|_| ());
            if last.is_err() {
                break;
            }
        }
        match last {
            Ok(()) => true,
            Err(error) => {
                let applied = error.kind == crate::ErrorKind::NotSaved;
                self.app.toast_error(ctx, error.message);
                applied
            }
        }
    }

    fn error(&mut self, ctx: &egui::Context, message: &str) {
        self.app.toast_error(ctx, message.to_owned());
    }
}

fn apply(app: &mut LightcraftApp, ctx: &egui::Context, output: kw_view::Output) {
    for action in output.actions {
        match action {
            Action::View(view) => app.ui.keywording_view = state_view(view),
            Action::ChipsAll(all) => app.ui.keyword_chips_all = all,
            Action::ConsumeFocus => app.ui.focus_keywords = None,
            Action::PainterText(text) => app.ui.keyword_painter_text = text,
            Action::ShowPhotos { path } => {
                crate::panels::left::browse_all_photos(app, true);
                let _ = app.run("library.filter", json!({"keyword": path}));
            }
            Action::EditKeyword { path } => {
                app.ui.dialog = Some(crate::panels::keyword_list::edit_dialog(app, &path));
            }
            Action::EditSet { replaces, name, slots } => {
                app.ui.dialog = Some(crate::state::Dialog::KeywordSet { replaces, name, slots, as_new: false });
            }
            Action::SaveSet => {
                app.ui.dialog = Some(crate::state::Dialog::TextPrompt {
                    title: "Save Keyword Set".into(),
                    hint: "Set name".into(),
                    value: String::new(),
                    command: "keyword.saveSet".into(),
                    params: json!({}),
                    key: "name".into(),
                    scope: None,
                });
            }
        }
    }
    for change in output.changes {
        let paint = matches!(change, Change::Paint { .. });
        let (remove, have, path) = match &change {
            Change::Remove { have, path, .. } => (true, *have, Some(path.clone())),
            _ => (false, 0, None),
        };
        match kw_runtime::commands(app.runtime().session(), &change) {
            Ok(commands) => {
                let mut ok = true;
                for (id, params) in commands {
                    if paint {
                        let _ = app.run(id, params);
                    } else if let Err(error) = app.run(id, params) {
                        app.toast_error(ctx, error);
                        ok = false;
                    }
                }
                if ok
                    && remove
                    && have > 1
                    && let Some(path) = path
                {
                    let name = path.replace('|', " › ");
                    let message = crate::i18n::tr_format!("Removed “{name}” from {n} photos. Edit → Undo puts it back.", name = name, n = have);
                    app.toast_for(ctx, message, 6.0);
                }
            }
            Err(error) => {
                if !paint {
                    app.toast_error(ctx, error);
                }
            }
        }
    }
}

/// Keep the Keyword List where it is on screen when the Keywords box above it grows or shrinks.
/// Its measurements are not the real pass's, so sizing and measuring runs don't record them.
fn hold_list_in_place(ui: &mut egui::Ui, top: f32) {
    if ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx()) {
        return;
    }
    let height = ui.cursor().top() - top;
    let key = egui::Id::unique("kw-box-height");
    let pass = ui.ctx().cumulative_pass_nr();
    let before = ui.data(|d| d.get_temp::<(f32, u64)>(key)).filter(|&(_, drawn)| drawn.checked_add(1) == Some(pass)).map(|(h, _)| h);
    ui.data_mut(|d| d.insert_temp(key, (height, pass)));
    let Some(before) = before else { return };
    let grew = height - before;
    if !grew.is_finite() || grew.abs() < 0.5 || top >= ui.clip_rect().top() - 0.5 {
        return;
    }
    let old_box = Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=top + before).intersect(ui.clip_rect());
    let on_box = ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| old_box.contains(p));
    let typing = kw_view::field_focused(ui.ctx()) || crate::text_field::focused(ui.ctx(), kw_view::ENTER_FIELD);
    if on_box || typing {
        return;
    }
    ui.data_mut(|d| d.insert_temp(egui::Id::unique(HOLD), (grew, pass)));
    ui.ctx().request_discard("the Keyword List holds its place");
}

fn keywording(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let model = model(app, ui);
    let ctx = ui.ctx().clone();
    let text = words(&ctx);
    let options = crate::text_field::options(&ctx);
    let output = {
        let mut host = Host { app };
        kw_view::panel(ui, &model, &mut host, &text, options)
    };
    apply(app, &ctx, output);
}

pub(super) fn keywords(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    // (the box is the selection's: the active photo only says that there is one)
    if app.runtime().session().catalog.photo(id).is_none() {
        return;
    }
    let top = ui.cursor().top();
    if super::fold_header(app, ui, "keywording", "Keywords") {
        keywording(app, ui);
    } else if kw_view::has_pending_enter_draft(ui.ctx()) {
        // a folded box applies the Enter Keywords edit it held, as leaving the box does
        let ctx = ui.ctx().clone();
        let text = words(&ctx);
        let owner = current_owner(app);
        let mut host = Host { app };
        kw_view::leave_enter(&ctx, &mut host, &owner, &text);
    }
    hold_list_in_place(ui, top);
    crate::panels::keyword_list::show(app, ui);
}

/// Gives up an Enter Keywords edit once the selection or the library differs from the one it was
/// started on, whether its box is drawn or not.
pub(crate) fn forget_stale_enter_keywords(app: &mut LightcraftApp, ctx: &egui::Context) {
    if !kw_view::has_enter_draft(ctx) {
        return;
    }
    let owner = current_owner(app);
    kw_view::forget_stale_enter_keywords(ctx, &owner);
}

#[cfg(test)]
#[path = "keyword_suggestions_flow_tests.rs"]
mod keyword_suggestions_flow_tests;
