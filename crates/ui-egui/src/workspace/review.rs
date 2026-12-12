//! Transient state for a single review session. Never persist photo ids in preferences.
use crate::{LightcraftApp, state::ViewMode};
use lightcraft_catalog::{ColorLabel, Flag, PhotoId};
use serde_json::{Value, json};

#[derive(Clone, Debug, Default)]
pub(crate) struct Review {
    pub(crate) scoped: bool,
    order: Option<ReviewOrder>,
    pub(crate) saved: Vec<PhotoId>,
    pub(crate) unlocked: bool,
    pub(crate) zoom: [Option<crate::state::Zoom>; 2],
    pub(crate) offset: [(f32, f32); 2],
    pub(crate) restore_view: Option<(PhotoId, crate::state::Zoom, (f32, f32))>,
    pub(crate) shelves: Option<(bool, crate::state::RightPanel)>,
}

#[derive(Clone, Debug)]
struct ReviewOrder {
    library: u64,
    generation: u64,
    selected: Vec<PhotoId>,
    photos: std::sync::Arc<[PhotoId]>,
}

/// Navigation, the visible position and the strip use the same source order.
/// A pointer move should not scan a six-figure catalog again.
pub(crate) fn candidates(app: &mut LightcraftApp) -> std::sync::Arc<[PhotoId]> {
    if let Some(tour) = crate::panels::compare::tour(app) {
        return tour
            .group
            .members
            .iter()
            .copied()
            .filter(|id| app.session.catalog.stack_of(*id).is_some_and(|s| s.id == tour.group.stack) && crate::panels::compare::live(app, *id))
            .collect();
    }
    let (generation, visible) = app.session.visible_shared();
    let Some(w) = app.ui.workflow.as_mut().filter(|w| w.review.scoped) else { return visible };
    let library = app.session.library_generation();
    let selected = &app.session.selection.ids;
    if let Some(order) = &w.review.order
        && order.library == library
        && order.generation == generation
        && order.selected == *selected
    {
        return order.photos.clone();
    }
    let group: std::collections::HashSet<_> = selected.iter().copied().collect();
    let photos: std::sync::Arc<[PhotoId]> = visible.iter().copied().filter(|id| group.contains(id)).collect();
    w.review.order = Some(ReviewOrder { library, generation, selected: selected.clone(), photos: photos.clone() });
    photos
}

pub(crate) fn grid_batch(app: &LightcraftApp) -> bool {
    matches!(app.ui.view, ViewMode::PhotoGrid | ViewMode::SquareGrid) && !app.ui.fullscreen
}

pub(crate) fn marks(app: &LightcraftApp) -> Option<(u8, Flag, Option<ColorLabel>, bool)> {
    let photo = app.session.catalog.photo(app.session.active()?)?;
    let (mut rating, mut flag, mut label) = (photo.rating, photo.flag, photo.label);
    let mut mixed = false;
    if app.ui.workflow.is_some() && grid_batch(app) {
        for id in &app.session.selection.ids {
            if let Some(other) = app.session.catalog.photo(*id) {
                if other.rating != photo.rating {
                    rating = 0;
                    mixed = true;
                }
                if other.flag != photo.flag {
                    flag = Flag::None;
                    mixed = true;
                }
                if other.label != photo.label {
                    label = None;
                    mixed = true;
                }
            }
        }
    }
    Some((rating, flag, label, mixed))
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
    let mut saved = w.review.saved.clone();
    let (ids, left, right) = if scope {
        let visible = app.session.visible_cloned();
        let available: std::collections::HashSet<_> = visible.into_iter().collect();
        saved.retain(|id| available.contains(id));
        if saved.len() < 2 {
            saved = app.session.selection.ids.clone();
        }
        let left = saved.iter().find(|id| id.0 == a).copied().or_else(|| saved.first().copied()).ok_or("No photo")?;
        let right = saved
            .iter()
            .find(|id| id.0 == b && **id != left)
            .or_else(|| saved.iter().find(|id| **id != left))
            .copied()
            .ok_or("Select at least two photos")?;
        (saved.clone(), left.0, right.0)
    } else {
        saved = app.session.selection.ids.clone();
        (vec![PhotoId(a), PhotoId(b)], a, b)
    };
    app.run("library.select", json!({"ids":ids,"active":right}))?;
    app.ui.compare = Some((left, right));
    if let Some(w) = app.ui.workflow.as_mut() {
        w.review.scoped = scope;
        w.review.saved = saved;
    }
    Ok(json!({"scoped":scope}))
}

pub(crate) fn drop_candidate(app: &mut LightcraftApp) -> Result<Value, String> {
    let mut ids = app.session.selection.ids.clone();
    if app.ui.view != ViewMode::Survey || ids.len() < 2 {
        return Err("Select at least two photos".into());
    }
    let current = app.session.active().ok_or("No photo")?;
    let shown = crate::panels::compare::survey_photos(app);
    let index = shown.iter().position(|x| *x == current).unwrap_or(0);
    let next = shown.get(index + 1).or_else(|| shown.get(index.saturating_sub(1))).copied();
    ids.retain(|id| *id != current);
    app.run("library.select", json!({"ids":ids,"active":next.filter(|id|ids.contains(id)).or_else(||ids.first().copied())}))
}

/// Develop borrows a candidate group only when entered from a scoped review.
/// An explicit single selection in the filmstrip ends that navigation scope.
pub(crate) fn developing_group(app: &LightcraftApp) -> bool {
    app.ui.workflow.as_ref().is_some_and(|w| {
        w.mode == super::Mode::Develop && (w.other.view == ViewMode::Survey || (w.other.view == ViewMode::Compare && w.review.scoped))
    }) && app.session.selection.ids.len() > 1
        && app.ui.view == ViewMode::Detail
}
