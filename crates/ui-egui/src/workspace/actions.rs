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
            let active = app.runtime().active_photo_id();
            let compare = app.ui.compare;
            let review = &mut app.ui.workflow.as_mut()?.review;
            if review.unlocked {
                let side = usize::from(compare.is_some_and(|(_, b)| active.is_some_and(|p| p.0 == b)));
                if let Some(zoom) = review.zoom[side] {
                    app.ui.zoom = zoom;
                }
                review.zoom = [None, None];
            }
            review.unlocked = !review.unlocked;
            Ok(json!({"linked":!review.unlocked}))
        }
        "workspace.syncSelection" => match app.runtime().active_photo_id().filter(|_| app.runtime().session().selection.ids.len() > 1) {
            Some(source) => {
                let (groups, selection, generation) = {
                    let session = app.runtime().session();
                    let groups = session
                        .copy_groups
                        .iter()
                        .filter_map(|g| serde_json::to_value(g).ok().and_then(|v| v.as_str().map(str::to_string)))
                        .collect();
                    (groups, session.selection.ids.clone(), session.library_generation())
                };
                app.ui.replace_local_edits = false;
                app.ui.dialog = Some(Dialog::SyncSelection { groups, source, selection, generation });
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
                    lightcraft_workspace_runtime::photos::command(
                        app.runtime_mut().session_mut(),
                        order,
                        lightcraft_workspace_api::Request::Step { forward },
                    )
                    .and_then(|(cmd, params)| app.run(cmd, params))
                }
            }
        }
        _ => return None,
    })
}

/// One decision per click or key. Advancing twice skips the next matching
/// photo when the engine has already removed the rated photo from a filter.
pub(crate) fn mark(app: &mut LightcraftApp, id: &str, params: Value, advance: bool) -> Result<(), String> {
    mark_result(app, id, params, advance).map(|_| ())
}

pub(crate) fn mark_result(app: &mut LightcraftApp, id: &str, mut params: Value, advance: bool) -> Result<Value, String> {
    compare::target_active(app, &mut params);
    let was = app.runtime().active_photo_id();
    let advance = advance || app.ui.auto_advance || params.get("advance").and_then(Value::as_bool).unwrap_or(false);
    if let Some(o) = params.as_object_mut() {
        o.remove("advance");
    }
    let before = app.runtime_mut().session_mut().visible_shared();
    let result = app.run(id, params)?;
    let after = app.runtime_mut().session_mut().visible_shared();
    if super::review::stack(app).is_some() {
        compare::refresh_stack(app)?;
    } else if before.0 != after.0 && was.is_some_and(|id| !after.1.contains(&id)) {
        reconcile(app, Some(&before.1))?;
    }
    if advance && was.is_some() && was == app.runtime().active_photo_id() {
        app.run("workspace.next", json!({}))?;
    }
    Ok(result)
}

pub(crate) fn follow_results(app: &mut LightcraftApp) -> Result<(), String> {
    if super::review::stack(app).is_some() {
        return compare::refresh_stack(app);
    }
    reconcile(app, None)
}

fn reconcile(app: &mut LightcraftApp, before: Option<&[lightcraft_catalog::PhotoId]>) -> Result<(), String> {
    use lightcraft_catalog::PhotoId;
    let comparing = app.ui.view == ViewMode::Compare;
    let pair = app.ui.compare.filter(|_| comparing).map(|(a, b)| (PhotoId(a), PhotoId(b)));
    let scoped = comparing && super::review::scoped(app);
    let result = lightcraft_workspace_runtime::review::follow(app.runtime_mut().session_mut(), pair, scoped, before);
    if let Some(selection) = result.selection {
        super::review::select(app, selection)?;
    }
    if comparing {
        app.ui.compare = result.pair.map(|(a, b)| (a.0, b.0));
        if result.pair.is_none() {
            app.ui.view = if result.empty { ViewMode::SquareGrid } else { ViewMode::Detail };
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
    } else if app.runtime().filters_off() || (!extend && !toggle) {
        groups = vec![page];
    } else if groups.contains(&page) && (extend || groups.len() == 1) {
        groups.retain(|g| *g != page);
    } else if extend {
        groups.push(page);
    } else {
        groups = vec![page];
    }
    let off = groups.is_empty();
    if off != app.runtime().filters_off() {
        app.run("library.toggleFilters", json!({}))?;
    }
    app.ui.focus_search = page == FilterPage::Text && groups.contains(&page);
    if let Some(w) = app.ui.workflow.as_mut() {
        w.filter_groups = groups;
    }
    app.ui.filter_bar = true;
    Ok(json!({"enabled":!off,"page":id}))
}
