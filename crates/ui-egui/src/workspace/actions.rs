//! Review commands are presentation choices. They operate on the live session through
//! the same registered selection and photo commands as external clients.
use super::{Mode, switch};
use crate::{
    LightcraftApp,
    panels::compare,
    state::{Dialog, ViewMode},
};
use serde_json::{Value, json};

pub(crate) fn command(app: &mut LightcraftApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    Some(match id {
        "workspace.focusReview" if super::mode(&app.ui) == Some(Mode::Library) => {
            let w = app.ui.workflow.as_mut()?;
            if let Some((left, right)) = w.review.shelves.take() {
                app.ui.left_panel = left;
                app.ui.right = right;
                w.navigation.room_for_pair = false;
                w.navigation.compact = false;
            } else {
                let left = app.ui.left_panel || w.shelf_was_open;
                let right = if w.folded_info { crate::state::RightPanel::Info } else { app.ui.right };
                w.shelf_was_open = false;
                w.folded_info = false;
                w.review.shelves = Some((left, right));
                app.ui.left_panel = false;
                app.ui.right = crate::state::RightPanel::None;
            }
            Ok(json!({"focused":w.review.shelves.is_some()}))
        }
        "workspace.compareScope" => super::review::change_scope(app),
        "workspace.removeCandidate" => super::review::drop_candidate(app),
        "workspace.compareLink" => {
            let review = &mut app.ui.workflow.as_mut()?.review;
            if review.unlocked {
                let side = usize::from(app.ui.compare.is_some_and(|(_, b)| app.session.active().is_some_and(|p| p.0 == b)));
                if let Some(zoom) = review.zoom[side] {
                    app.ui.zoom = zoom;
                }
                review.zoom = [None, None];
            }
            review.unlocked = !review.unlocked;
            Ok(json!({"linked":!review.unlocked}))
        }
        "workspace.syncSelection" => match app.session.active().filter(|_| app.session.selection.ids.len() > 1) {
            Some(source) => {
                let groups = app
                    .session
                    .copy_groups
                    .iter()
                    .filter_map(|g| serde_json::to_value(g).ok().and_then(|v| v.as_str().map(str::to_string)))
                    .collect();
                app.ui.replace_local_edits = false;
                app.ui.dialog = Some(Dialog::SyncSelection {
                    groups,
                    source,
                    selection: app.session.selection.ids.clone(),
                    generation: app.session.library_generation(),
                });
                Ok(Value::Null)
            }
            None => Err(crate::i18n::tr("Select at least two photos").into()),
        },
        "workspace.filterText" | "workspace.filterProperties" | "workspace.filterMetadata" | "workspace.filterOff" => {
            select_filter_page(app, id, params["extend"] == true, params["toggle"] == true)
        }
        "workspace.topBar" | "workspace.bottomBar" => {
            let w = app.ui.workflow.as_mut()?;
            let hidden = if id == "workspace.topBar" { &mut w.bars.top_hidden } else { &mut w.bars.bottom_hidden };
            *hidden = !*hidden;
            Ok(json!({"open":!*hidden}))
        }
        "workspace.filmstrip" => crate::workspace::toggle_strip(app),
        "workspace.library" => switch(app, Mode::Library),
        "workspace.loupe" => switch(app, Mode::Library).and_then(|_| app.run("view.detail", json!({}))),
        "workspace.develop" | "workspace.editActive" => switch(app, Mode::Develop),

        "workspace.arrange" => {
            let w = app.ui.workflow.as_mut()?;
            w.navigation.arrange = !w.navigation.arrange;
            Ok(json!({"arrange":w.navigation.arrange}))
        }
        "workspace.next" | "workspace.previous" => {
            let forward = id == "workspace.next";
            let step = if forward { 1 } else { -1 };
            match app.ui.view {
                ViewMode::Compare => compare::compare_step(app, step),
                ViewMode::Survey => compare::survey_step(app, step),
                _ if super::review::developing_group(app) => compare::survey_step(app, step),
                _ => {
                    let order = super::review::view(app, false).model;
                    lightcraft_workspace_runtime::photos::command(&mut app.session, order, lightcraft_workspace_api::Request::Step { forward })
                        .and_then(|(cmd, p)| app.run(cmd, p))
                }
            }
        }
        _ => return None,
    })
}

/// One decision per click or key. Advancing twice skips the next matching
/// photo when the engine has already removed the rated photo from a filter.
pub(crate) fn mark(app: &mut LightcraftApp, id: &str, mut params: Value, advance: bool) -> Result<(), String> {
    compare::target_active(app, &mut params);
    let was = app.session.active();
    app.run(id, params)?;
    if app.ui.view == ViewMode::Compare && app.session.filter != Default::default() {
        follow_results(app)?;
    }
    if (advance || app.ui.auto_advance) && was == app.session.active() {
        app.run("workspace.next", json!({}))?;
    }
    Ok(())
}

/// The engine also supports editing by ID outside a filter. In the interactive
/// workspace, never leave hidden photos armed for a rating or a batch edit.
pub(crate) fn follow_results(app: &mut LightcraftApp) -> Result<(), String> {
    if compare::tour(app).is_some() {
        return compare::refresh_stack(app);
    }
    let (_, visible) = app.session.visible_shared();
    let old = app.session.active();
    let mut selected = app.session.selection.ids.clone();
    if selected.len() > 1 {
        let available: std::collections::HashSet<_> = visible.iter().copied().collect();
        selected.retain(|id| available.contains(id));
    } else {
        selected.retain(|id| visible.contains(id));
    }
    if selected.is_empty()
        && let Some(first) = visible.first()
    {
        selected.push(*first);
    }
    let active = old.filter(|id| selected.contains(id)).or_else(|| selected.first().copied());
    if active != old || selected != app.session.selection.ids {
        app.run("library.select", json!({"ids":selected,"active":active}))?;
    }
    if app.ui.view == ViewMode::Compare {
        if super::review::scoped(app) {
            if selected.len() < 2 {
                app.ui.compare = None;
                app.ui.view = if selected.is_empty() { ViewMode::SquareGrid } else { ViewMode::Detail };
            } else if let Some((a, b)) = app.ui.compare {
                let first = selected.iter().find(|p| p.0 == a).copied().unwrap_or(selected[0]);
                if let Some(second) = selected.iter().find(|p| p.0 == b && **p != first).or_else(|| selected.iter().find(|p| **p != first)) {
                    app.ui.compare = Some((first.0, second.0));
                    if a != first.0 || b != second.0 {
                        app.run("library.select", json!({"ids":selected,"active":second}))?;
                    }
                }
            }
        } else if visible.len() < 2 {
            app.ui.compare = None;
            app.ui.view = if visible.is_empty() { ViewMode::SquareGrid } else { ViewMode::Detail };
        } else if let Some((left, right)) = app.ui.compare
            && !(visible.contains(&lightcraft_catalog::PhotoId(left)) && visible.contains(&lightcraft_catalog::PhotoId(right)))
        {
            let reference = visible.iter().find(|p| p.0 == left && Some(**p) != active).or_else(|| visible.iter().find(|p| Some(**p) != active));
            if let (Some(reference), Some(candidate)) = (reference, active) {
                app.run("library.select", json!({"ids":[reference,candidate],"active":candidate}))?;
                app.ui.compare = Some((reference.0, candidate.0));
            }
        }
    }
    Ok(())
}

fn select_filter_page(app: &mut LightcraftApp, id: &str, extend: bool, toggle: bool) -> Result<Value, String> {
    use super::FilterPage;
    if super::mode(&app.ui) != Some(Mode::Library) || !matches!(app.ui.view, ViewMode::PhotoGrid | ViewMode::SquareGrid) {
        return Err(crate::i18n::tr("Open the photo grid first").into());
    }
    let page = match id {
        "workspace.filterProperties" => FilterPage::Properties,
        "workspace.filterMetadata" => FilterPage::Metadata,
        "workspace.filterOff" => FilterPage::Off,
        _ => FilterPage::Text,
    };
    let mut groups = app.ui.workflow.as_ref().map(|w| w.filter_groups.clone()).unwrap_or_default();
    if page == FilterPage::Off {
        groups.clear();
    } else if app.session.filters_off() || (!extend && !toggle) {
        groups = vec![page];
    } else if groups.contains(&page) && (extend || groups.len() == 1) {
        groups.retain(|g| *g != page);
    } else if extend {
        groups.push(page);
    } else {
        groups = vec![page];
    }
    let off = groups.is_empty();
    if off != app.session.filters_off() {
        app.run("library.toggleFilters", json!({}))?;
    }
    app.ui.focus_search = page == FilterPage::Text && groups.contains(&page);
    if let Some(w) = app.ui.workflow.as_mut() {
        w.filter_groups = groups;
    }
    app.ui.filter_bar = true;
    Ok(json!({"enabled":!off,"page":id}))
}
