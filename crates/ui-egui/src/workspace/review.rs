//! Transient state for a single review session. Never persist photo ids in preferences.
use crate::{LightcraftApp, state::ViewMode};
use lightcraft_catalog::PhotoId;
use lightcraft_workspace_runtime::{photos, review};
use serde_json::{Value, json};

#[derive(Clone, Debug, Default)]
pub(crate) struct Review {
    pub(crate) scoped: bool,
    pub(crate) saved: review::SavedScope,
    pub(crate) unlocked: bool,
    pub(crate) zoom: [Option<crate::state::Zoom>; 2],
    pub(crate) offset: [(f32, f32); 2],
    pub(crate) restore_view: Option<(PhotoId, crate::state::Zoom, (f32, f32))>,
    pub(crate) shelves: Option<(bool, crate::state::RightPanel)>,
}

/// Develop can temporarily occupy the canvas without ending a stack tour.
/// The stack buttons themselves are still available only in Compare.
pub(crate) fn stack(app: &LightcraftApp) -> Option<&crate::panels::compare::StackTour> {
    let borrowed = app.ui.view == ViewMode::Detail
        && app.ui.workflow.as_ref().is_some_and(|w| w.mode == super::Mode::Develop && w.other.view == ViewMode::Compare);
    app.ui.stack_review.as_ref().filter(|t| (app.ui.view == ViewMode::Compare || borrowed) && t.group.library == app.session.library_generation())
}

pub(crate) fn return_to_grid(app: &mut LightcraftApp, grid: ViewMode) {
    if let Some(w) = app.ui.workflow.as_mut().filter(|w| w.mode == super::Mode::Develop && w.other.view == ViewMode::Compare) {
        w.other.view = grid;
    } else {
        app.ui.view = grid;
    }
}

pub(crate) fn view(app: &mut LightcraftApp, restricted: bool) -> photos::View {
    if let Some(tour) = stack(app) {
        let mut members = tour.group.members.clone();
        if restricted && scoped(app) {
            members = app.caches.photos.restrict(&app.session, app.selection_seen.1, members);
        }
        let generation = app.session.visible_shared().0;
        return app.caches.photos.order(&app.session, generation, members);
    }
    app.caches.photos.view(&mut app.session, app.selection_seen.1, restricted)
}

pub(crate) fn candidates(app: &mut LightcraftApp) -> std::sync::Arc<[PhotoId]> {
    view(app, scoped(app)).ids
}

pub(crate) fn select(app: &mut LightcraftApp, selection: lightcraft_engine::Selection) -> Result<Value, String> {
    if selection.ids.is_empty() && selection.active.is_none() {
        let order = view(app, false).model;
        let (cmd, p) = photos::command(&mut app.session, order, lightcraft_workspace_api::Request::None)?;
        return app.run(cmd, p);
    }
    app.run("library.select", json!({"ids":selection.ids,"active":selection.active}))
}

pub(crate) fn grid_batch(app: &LightcraftApp) -> bool {
    matches!(app.ui.view, ViewMode::PhotoGrid | ViewMode::SquareGrid) && !app.ui.fullscreen
}

pub(crate) fn marks(app: &mut LightcraftApp) -> Option<lightcraft_workspace_api::Marks> {
    let batch = super::mode(&app.ui).is_some() && grid_batch(app);
    app.caches.photos.summary(&app.session, app.selection_seen.1, batch)
}

pub(crate) fn scoped(app: &LightcraftApp) -> bool {
    app.ui.workflow.as_ref().is_some_and(|w| w.review.scoped)
}

pub(crate) fn change_scope(app: &mut LightcraftApp) -> Result<Value, String> {
    if app.ui.view != ViewMode::Compare {
        return Err("Open Compare first".into());
    }
    let (a, b) = app.ui.compare.ok_or("No pair")?;
    let w = app.ui.workflow.as_ref().ok_or("No workspace")?;
    let scope = !w.review.scoped;
    let group = stack(app).map(|t| t.group.members.clone());
    let (selection, (left, right), saved) = review::toggle_scope(&mut app.session, (PhotoId(a), PhotoId(b)), scope, &w.review.saved, group)?;
    select(app, selection)?;
    app.ui.compare = Some((left.0, right.0));
    if let Some(w) = app.ui.workflow.as_mut() {
        w.review.scoped = scope;
        w.review.saved = saved;
    }
    Ok(json!({"scoped":scope}))
}

pub(crate) fn drop_candidate(app: &mut LightcraftApp) -> Result<Value, String> {
    if app.ui.view != ViewMode::Survey || app.session.selection.ids.len() < 2 {
        return Err("Select at least two photos".into());
    }
    let shown = crate::panels::compare::survey_photos(app);
    select(app, review::drop_candidate(&app.session, &shown)?)
}

/// Develop borrows a candidate group only when entered from a scoped review.
/// An explicit single selection in the filmstrip ends that navigation scope.
pub(crate) fn developing_group(app: &LightcraftApp) -> bool {
    if app.ui.view == ViewMode::Detail && stack(app).is_some() {
        return true;
    }
    app.ui.workflow.as_ref().is_some_and(|w| {
        w.mode == super::Mode::Develop && (w.other.view == ViewMode::Survey || (w.other.view == ViewMode::Compare && w.review.scoped))
    }) && app.session.selection.ids.len() > 1
        && app.ui.view == ViewMode::Detail
}
