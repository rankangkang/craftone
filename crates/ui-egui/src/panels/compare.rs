//! Culling views: **Compare** (the "select" and a "candidate" side by side or stacked, with synced zoom and
//! pan) and **Survey** (the selected photos tiled). Rating, flag and label keys act on the active
//! photo only here, and with Auto Advance on they move to the next candidate / photo.

use craft::ui::contract::{Props as _, Show as _};
use craft::ui::menu::MenuItem;
use egui::{Align2, Color32, Rect, pos2, vec2};
use lightcraft_catalog::{Flag, PhotoId};
use serde_json::{Value, json};

use crate::LightcraftApp;
use crate::icons::{Icon, paint};
use crate::render::Slot;
use crate::state::{ViewMode, Zoom};
use crate::theme::Tokens;
use crate::widgets::register;
use crate::workspace::review::{candidates, select};
use lightcraft_workspace_runtime::review;

pub mod survey;

#[cfg(test)]
#[path = "compare_external155_tests.rs"]
mod compare_external155_tests;

/// Most photos a survey shows.
pub const SURVEY_MAX: usize = 48;

/// Compare or Survey.
pub fn culling(app: &LightcraftApp) -> bool {
    matches!(app.ui.view, ViewMode::Compare | ViewMode::Survey)
}

/// The (select, candidate) pair, repaired or chosen if needed: the active photo against the next
/// selected photo, else against its neighbour in the view.
/// A photo that can be shown or pinned: in the catalog and not in Recently Deleted.
pub fn live(app: &LightcraftApp, id: PhotoId) -> bool {
    app.runtime().session().catalog.photo(id).is_some_and(|p| !p.deleted)
}

pub fn compare_pair(app: &mut LightcraftApp) -> Option<(PhotoId, PhotoId)> {
    let compare = app.ui.compare;
    let (a, b) = review::pair(app.runtime_mut().session_mut(), compare)?;
    app.ui.compare = Some((a.0, b.0));
    Some((a, b))
}

#[derive(Clone, Debug)]
pub struct StackTour {
    grid: ViewMode,
    pub(crate) group: review::Stack,
}

pub(crate) fn tour(app: &LightcraftApp) -> Option<&StackTour> {
    app.ui.stack_review.as_ref().filter(|t| app.ui.view == ViewMode::Compare && t.group.library == app.runtime().library_generation())
}

pub(crate) fn stack(app: &mut LightcraftApp, direction: i8) -> Result<Value, String> {
    let current = tour(app);
    if direction != 0 && current.is_none() {
        return Err("Start a stack comparison first".into());
    }
    let grid = current.map(|t| t.grid).unwrap_or(if app.ui.view == ViewMode::SquareGrid { ViewMode::SquareGrid } else { ViewMode::PhotoGrid });
    let from = current.and_then(|t| t.group.members.first().copied()).or_else(|| app.runtime().active_photo_id()).ok_or("Choose a stack")?;
    let group = review::Stack::load(app.runtime_mut().session_mut(), from, direction)?;
    let [a, b, ..] = group.members.as_ref() else { return Err("Choose a stack with at least two members".into()) };
    let (a, b) = (*a, *b);
    app.run("library.select", json!({"ids":[a,b],"active":b}))?;
    if let Some(w) = app.ui.workflow.as_mut() {
        w.review.scoped = false;
        w.review.saved = Default::default();
        w.review.offset = Default::default();
        w.review.zoom = [None, None];
        w.review.unlocked = false;
    }
    app.ui.view = ViewMode::Compare;
    app.ui.compare = Some((a.0, b.0));
    let result = json!({"select":a,"candidate":b,"stack":group.stack,"members":group.members.as_ref(),"next":group.next,"previous":group.previous});
    app.ui.stack_review = Some(StackTour { grid, group });
    Ok(result)
}

pub(crate) fn refresh_stack(app: &mut LightcraftApp) -> Result<(), String> {
    let Some(current) = crate::workspace::review::stack(app) else { return Ok(()) };
    let group = current.group.clone();
    let Some((a, b)) = app.ui.compare else { return Ok(()) };
    let Some((group, (left, right))) = group.refresh(app.runtime_mut().session_mut(), (PhotoId(a), PhotoId(b))) else {
        return finish_stack(app).map(|_| ());
    };
    if let Some(t) = app.ui.stack_review.as_mut() {
        t.group = group;
    }
    if (a, b) != (left.0, right.0) || !app.runtime().session().selection.contains(left) || !app.runtime().session().selection.contains(right) {
        let active = app.runtime().active_photo_id().filter(|&x| x == left || x == right).unwrap_or(right);
        select_pair(app, left, right, active)?;
    }
    Ok(())
}

pub(crate) fn finish_stack(app: &mut LightcraftApp) -> Result<Value, String> {
    let current = crate::workspace::review::stack(app).ok_or("No stack comparison in progress")?;
    let grid = current.grid;
    let target = current.group.clone().finish(app.runtime_mut().session_mut());
    app.run("library.select", json!({"ids":target.into_iter().collect::<Vec<_>>()}))?;
    app.ui.stack_review = None;
    app.ui.compare = None;
    crate::workspace::review::return_to_grid(app, grid);
    Ok(json!({"active":target}))
}

fn stack_controls(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let Some(current) = tour(app) else { return };
    let labels = ["Previous Stack", "Next Stack", "Finish Stack Comparison"].map(crate::i18n::tr);
    if let Some(action) = paired::stack_controls(ui, labels, current.group.previous, current.group.next)
        && let Err(e) = apply(app, action)
    {
        app.toast_error(ui.ctx(), e);
    }
}

use lightcraft_workspace_api::ReviewAction;
use lightcraft_workspace_ui::compare::{self as paired, Transform};
pub(crate) fn apply(app: &mut LightcraftApp, action: ReviewAction) -> Result<(), String> {
    match action {
        ReviewAction::Activate(photo) => {
            let id = lightcraft_workspace_runtime::photos::resolve(app.runtime().session(), photo)?;
            let (left, right) = compare_pair(app).ok_or("No pair")?;
            if id != left && id != right {
                return Err("Choose a photo in this pair".into());
            }
            select_pair(app, left, right, id)
        }
        _ => app.run(command_id(action), json!({})).map(|_| ()),
    }
}
pub(crate) fn command_id(action: ReviewAction) -> &'static str {
    use ReviewAction::*;
    match action {
        PreviousStack => "compare.previousStack",
        NextStack => "compare.nextStack",
        FinishStack => "compare.finishStack",
        Scope => "workspace.compareScope",
        Link => "workspace.compareLink",
        Fit => "view.zoomFit",
        ActualSize => "view.zoom100",
        Swap => "compare.swap",
        Promote => "compare.makeSelect",
        Activate(_) => "compare.set",
    }
}

/// Enter Compare with the current selection (the active photo becomes the select).
pub fn enter_compare(app: &mut LightcraftApp) -> Result<Value, String> {
    app.ui.stack_review = None;
    let scoped = app.runtime().session().selection.ids.len() > 1;
    if let Some(w) = app.ui.workflow.as_mut() {
        w.review.scoped = scoped;
        w.review.saved = Default::default();
        w.review.offset = Default::default();
        w.review.zoom = [None, None];
        w.review.unlocked = false;
    }
    app.ui.compare = None;
    let (a, b) = compare_pair(app).ok_or("Compare needs at least two photos")?;
    app.ui.view = ViewMode::Compare;
    // the candidate is active: rating/flag keys judge it against the select
    select_pair(app, a, b, b)?;
    Ok(json!({"select": a.0, "candidate": b.0}))
}

fn select_pair(app: &mut LightcraftApp, a: PhotoId, b: PhotoId, active: PhotoId) -> Result<(), String> {
    let next = review::selection(app.runtime().session(), (a, b), active, crate::workspace::review::scoped(app));
    select(app, next)?;
    app.ui.compare = Some((a.0, b.0));
    Ok(())
}

/// Move the candidate `d` photos through the view (skipping the select); it becomes active.
pub fn compare_step(app: &mut LightcraftApp, d: isize) -> Result<Value, String> {
    let (sel, cand) = compare_pair(app).ok_or("nothing to compare")?;
    let Some(next) = review::step(&candidates(app), (sel, cand), d) else { return Ok(Value::Null) };
    select_pair(app, sel, next, next)?;
    Ok(json!({"candidate":next}))
}

pub fn swap(app: &mut LightcraftApp) -> Result<Value, String> {
    let (a, b) = compare_pair(app).ok_or("nothing to compare")?;
    let active = app.runtime().active_photo_id().unwrap_or(b);
    if let Some(w) = app.ui.workflow.as_mut() {
        w.review.offset.swap(0, 1);
        w.review.zoom.swap(0, 1);
    }
    select_pair(app, b, a, active)?;
    Ok(Value::Null)
}

/// Show photo `id` on one side of the pair: `side` "select" or "candidate", else the side that is
/// active (the one the Edit panel and the rating keys act on). A photo already on the other side
/// swaps the two. The photo becomes the active one, so what is edited is always on screen.
pub fn set_photo(app: &mut LightcraftApp, id: PhotoId, side: Option<&str>) -> Result<Value, String> {
    if crate::workspace::review::stack(app).is_some_and(|t| !t.group.members.contains(&id)) {
        return Err("Choose a member of this stack or finish stack comparison".into());
    }
    if app.runtime().session().catalog.photo(id).is_none_or(|p| p.deleted) {
        return Err(format!("no photo {}", id.0));
    }
    let (sel, cand) = compare_pair(app).ok_or("nothing to compare")?;
    let to_select = match side {
        Some("select") => true,
        Some("candidate") => false,
        Some(other) => return Err(format!("unknown side `{other}` (select or candidate)")),
        None => app.runtime().active_photo_id() == Some(sel),
    };
    use lightcraft_workspace_api::Side;
    if crate::workspace::review::scoped(app) && !app.runtime().session().selection.contains(id) {
        return Err("Choose a selected photo".into());
    }
    let (a, b) = review::replace((sel, cand), id, if to_select { Side::Reference } else { Side::Candidate });
    select_pair(app, a, b, id)?;
    Ok(json!({"select": a.0, "candidate": b.0}))
}

/// A ⌘/Ctrl-click (`range: false`, toggles the photo) or Shift-click (`range: true`, extends
/// from the active photo) on the filmstrip in Compare: the selection changes as it does in the
/// grid, but the two photos shown stay selected and the active one stays active, so the photo the
/// rating keys act on is still on screen (#744). A plain click is [`set_photo`].
pub fn select_with_modifier(app: &mut LightcraftApp, id: PhotoId, range: bool) -> Result<Value, String> {
    if app.runtime().session().catalog.photo(id).is_none_or(|p| p.deleted) {
        return Err(format!("no photo {}", id.0));
    }
    let (sel, cand) = compare_pair(app).ok_or("nothing to compare")?;
    let order = candidates(app);
    if (crate::workspace::review::scoped(app) || crate::workspace::review::stack(app).is_some()) && !order.contains(&id) {
        return Err("Choose a photo in this group".into());
    }
    select(app, review::modify(app.runtime().session(), (sel, cand), id, range, &order))
}

/// The candidate becomes the select; the next photo becomes the candidate.
pub fn make_select(app: &mut LightcraftApp) -> Result<Value, String> {
    let (_, b) = compare_pair(app).ok_or("nothing to compare")?;
    let vis = candidates(app);
    let next = review::neighbour(&vis, b).ok_or("no next photo")?;
    if let Some(w) = app.ui.workflow.as_mut() {
        w.review.offset[0] = w.review.offset[1];
        w.review.zoom[0] = w.review.zoom[1];
    }
    select_pair(app, b, next, next)?;
    Ok(json!({"select": b.0, "candidate": next.0}))
}

/// The photos a survey shows: the selection (in view order), or the active photo alone.
pub fn survey_photos(app: &mut LightcraftApp) -> Vec<PhotoId> {
    let epoch = app.selection_seen.1;
    let (runtime, caches) = app.split_runtime_caches();
    review::survey(runtime.session_mut(), &mut caches.photos, epoch, SURVEY_MAX)
}

pub fn survey_step(app: &mut LightcraftApp, d: isize) -> Result<Value, String> {
    if crate::workspace::review::stack(app).is_some() {
        return compare_step(app, d);
    }
    let v = if crate::workspace::review::developing_group(app) { crate::workspace::review::view(app, true).ids } else { survey_photos(app).into() };
    if v.is_empty() {
        return Ok(Value::Null);
    }
    let i = app.runtime().active_photo_id().and_then(|a| v.iter().position(|id| *id == a)).unwrap_or(0);
    let active = v[i.saturating_add_signed(d).min(v.len() - 1)];
    app.run("library.select", json!({"ids":app.runtime().session().selection.ids,"active":active}))?;
    Ok(json!({"active":active}))
}

/// After rating/flagging with Auto Advance: next candidate (Compare), next photo in the survey,
/// else the next photo in the view. `was` is the active photo before the rating: a rating that took
/// it out of the view made the photo after it active already, and that is the next one (#2312).
pub fn advance(app: &mut LightcraftApp, was: Option<PhotoId>) {
    let _ = match app.ui.view {
        ViewMode::Compare => compare_step(app, 1),
        ViewMode::Survey => survey_step(app, 1),
        _ if app.runtime().active_photo_id() != was => Ok(Value::Null),
        _ if crate::workspace::review::developing_group(app) => survey_step(app, 1),
        _ => app.runtime_mut().execute("library.next", &json!({})).map_err(|e| e.to_string()),
    };
}

/// In the culling views, point a photo command at the active photo only (not the whole selection).
pub fn target_active(app: &LightcraftApp, params: &mut Value) {
    if (culling(app) || (app.ui.presentation().workspace_controls && !crate::workspace::review::grid_batch(app)))
        && params.get("ids").is_none()
        && let Some(a) = app.runtime().active_photo_id()
    {
        params["ids"] = json!([a.0]);
    }
}

fn area_and_filmstrip(app: &mut LightcraftApp, ui: &mut egui::Ui) -> Rect {
    crate::workspace::pinned(app, ui, app.ui.filmstrip)
}

/// Ask for the render of a tile (about `want` pixels on its long edge).
fn request_tile_renders(app: &mut LightcraftApp, id: PhotoId, slot: Slot, want: usize, aspect: f32) {
    let (rw, rh) = if aspect >= 1.0 { (want, (want as f32 / aspect) as usize) } else { ((want as f32 * aspect) as usize, want) };
    if let Some(job) = app.runtime_mut().session_mut().render_job(id, rw.max(8), rh.max(8), false, true) {
        app.renderer.request(slot, job, 60);
    }
    request_thumb(app, id);
}

/// Ask for the thumbnail a tile shows until its render is there.
pub(crate) fn request_thumb(app: &mut LightcraftApp, id: PhotoId) {
    let Some(photo) = app.runtime().session().catalog.photo(id).cloned() else { return };
    let bucket = lightcraft_engine::media::thumb_bucket(256);
    // (a thumbnail already failed at this size is not asked again: asking would replace the filmstrip's failure with the same one)
    if app.renderer.thumb_failed_as_is(&photo, bucket) {
        return;
    }
    // A thumbnail already shown, or one on its way at another size (the filmstrip's, 512 px on a 2x
    // display), is a stand-in good enough for the tile until its render is there. Asking for 256 px
    // regardless replaced the filmstrip's request, which asked again once the 256 px one arrived,
    // so both sizes were rendered every frame.
    let shown = app.renderer.thumb(id).is_some();
    if app.renderer.thumb_current(&photo, bucket, 30) || app.renderer.thumb_pending_other_bucket(&photo, bucket, if shown { 0 } else { 30 }) {
        return;
    }
    if let Some(job) = app.runtime_mut().session_mut().thumb_job(id, 256) {
        // recorded as the grid records its own, so a failure here is held for this size like the grid's
        app.renderer.remember_thumb(&photo, bucket, job.key, false, 30);
        app.renderer.request(Slot::Thumb(id), job, 30);
    }
}

/// Survey always fits; interactive panes use the mode after this frame's zoom gesture.
fn tile_texture_zoom(app: &mut LightcraftApp, slot: Slot, zoom: Zoom) -> Zoom {
    let zoom = if matches!(app.ui.view, ViewMode::Compare | ViewMode::Reference) { app.ui.zoom } else { zoom };
    app.renderer.set_texture_zoom(slot, zoom);
    if let Slot::Compare(i) = slot {
        app.renderer.set_texture_zoom(Slot::CompareRegion(i), zoom);
    }
    zoom
}

/// The photo's frame as shown: cropped, rotated and lens-corrected.
fn frame_of(photo: &lightcraft_catalog::Photo) -> lightcraft_pipeline::geometry::Frame {
    lightcraft_pipeline::geometry::Frame::with_lens(
        photo.width.max(1) as usize,
        photo.height.max(1) as usize,
        &photo.develop,
        true,
        photo.embedded_lens.as_deref(),
    )
}

fn photo_tile(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    id: PhotoId,
    slot: Slot,
    area: Rect,
    label: &str,
    zoom: Zoom,
) -> (Rect, Rect, super::detail::host::HostOutput) {
    let t = Tokens::get(ui.ctx());
    let ppp = ui.ctx().pixels_per_point();
    // The pane is a control over a painted photo: it clicks (select, double-click zoom), drags (pan) and takes the
    // menu. It is a Tab stop, as it was: a context menu opened from a target the keyboard cannot reach would not hand
    // its Escape back to the menu.
    let resp = super::detail::host::target(
        ui,
        ("cull-tile", slot_index(slot), id.0),
        area,
        super::detail::host::Target::new(app.runtime().session().catalog.photo(id).map(|p| p.file_name.clone()).unwrap_or_default()).drag(),
    );
    let Some(photo) = app.runtime().session().catalog.photo(id).cloned() else { return (area, area, resp) };
    let caption_h = survey::CAPTION_H;
    let img_area = Rect::from_min_max(area.min, pos2(area.right(), area.bottom() - caption_h));
    let frame = frame_of(&photo);
    let aspect = frame.aspect() as f32;
    let native = super::detail::output_px(&frame);
    let mut img = super::detail::fit_rect(img_area, aspect, zoom, native, ppp, app.ui.pan);
    if matches!(app.ui.view, ViewMode::Compare | ViewMode::Reference) {
        if super::detail::navigate_gesture(app, ui, &resp, img_area, img, native) {
            img = super::detail::fit_rect(img_area, aspect, app.ui.zoom, native, ppp, app.ui.pan);
            // a pinch changes the zoom every frame: no new windows until it is quiet
            app.compare_hold_until = ui.input(|i| i.time) + crate::region::HOLD_SECS;
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(crate::region::HOLD_SECS));
        } else if resp.dragged() {
            super::detail::pan_image(app, img_area, img, resp.drag_delta());
        }
    }
    let zoom = tile_texture_zoom(app, slot, zoom);
    let texture_side = super::detail::texture_side(ui.ctx());
    let want =
        (img.width().max(img.height()).min(img_area.width().max(img_area.height()) * 4.0) * ppp).min(2560.0_f32.min(texture_side as f32)) as usize;
    // a gliding survey tile asks for its render once it has landed, not one per size it passes on
    // the way, and for its thumbnail (one size) meanwhile; tiles that stay put render as usual
    if app.ui.view != ViewMode::Survey || !app.survey_motion.gliding(id, ui.input(|i| i.time)) {
        request_tile_renders(app, id, slot, want, aspect);
    }
    super::grid::request_thumb(app, id, super::detail::film_thumb_edge(ppp), 30);
    // zoomed past what that render holds (1:1 to check focus): the part on screen as a window, as
    // in the loupe. Compare and Reference only; Survey tiles are fit views.
    let pane = match slot {
        Slot::Compare(i) if i < WINDOW_PANES && matches!(app.ui.view, ViewMode::Compare | ViewMode::Reference) => Some(i),
        _ => None,
    };
    let shown_aspect = app.renderer.textures.get(&slot).filter(|x| x.photo == id).map(|t| t.size[0].max(1) as f32 / t.size[1].max(1) as f32);
    let window = pane.and_then(|i| {
        let tile = TileView {
            pane: i,
            id,
            img,
            visible: img_area,
            aspect,
            native_long: native[0].max(native[1]),
            whole_edge: want,
            ppp,
            texture_side,
            now: ui.input(|i| i.time),
        };
        let plain = shown_aspect.is_none_or(|a| crate::region::same_aspect(a, aspect));
        let view = if plain { request_window(app, &tile) } else { None };
        app.compare_windows[i as usize] = view;
        if view.is_none() {
            app.compare_tiles.retain(|(p, _), _| *p != i);
            app.renderer.release(Slot::CompareRegion(i));
        }
        view.map(|_| i)
    });
    let p = ui.painter_at(img_area);
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let mut display = img;
    if let Some(tex) = app.renderer.textures.get(&slot).filter(|x| x.photo == id) {
        let texture_aspect = tex.size[0].max(1) as f32 / tex.size[1].max(1) as f32;
        display = super::detail::fit_rect(img_area, texture_aspect, zoom, native, ppp, app.ui.pan);
        p.image(tex.id(), display, uv, Color32::WHITE);
        if let Some(i) = window {
            draw_window(&p, app, i, id, photo.develop.hash64(), img);
        }
    } else if let Some(tex) = app.renderer.textures.get(&Slot::Thumb(id)) {
        let texture_aspect = tex.size[0].max(1) as f32 / tex.size[1].max(1) as f32;
        display = super::detail::fit_rect(img_area, texture_aspect, zoom, native, ppp, app.ui.pan);
        p.image(tex.id(), display, uv, Color32::WHITE);
    } else {
        p.rect_filled(img.intersect(img_area), 0.0, t.skeleton);
    }
    if photo.flag == Flag::Reject {
        p.rect_filled(display, 0.0, Color32::from_black_alpha(110));
    }
    let grid = app.ui.view == ViewMode::Survey && app.ui.composition_grid;
    super::detail::composition_grid(&p, &t, grid.then_some(display));
    if app.ui.settings.focus_point {
        super::detail::draw_focus_point(&p, display, &photo, &format!("compare:focusPoint:{}", id.0));
    }
    let active = app.runtime().session().selection.active == Some(id);
    if active {
        super::grid::selection_ring(&p, &t, display.intersect(img_area.shrink(3.0)), lightcraft_engine::SelectionState::Active);
    }
    // Compare and Reference are where sharpness is judged: as in the loupe, say when what is on
    // screen isn't the render on its way (a thumbnail, the last render after an edit, a magnified
    // frame under its window), or when that render failed
    if matches!(app.ui.view, ViewMode::Compare | ViewMode::Reference) {
        let i = slot_index(slot);
        let r = &app.renderer;
        let mine = |s: Slot| r.textures.get(&s).filter(|t| t.photo == id).map(|t| t.key);
        let waits = |s: Slot| r.is_pending(s) && !r.retrying(s);
        // a slider drag on this photo: Compare has no drafts, so its render can't keep up until the drag ends
        let dragging = app.runtime().session().interaction.is_some() && app.runtime().session().selection.active == Some(id);
        let coming = (waits(slot) && !dragging) || (window.is_some() && waits(Slot::CompareRegion(i)));
        let keys = [mine(slot), mine(Slot::CompareRegion(i)), None, None];
        let now = ui.input(|i| i.time);
        // (the wait belongs to the photo in the pane: one moved in starts its own)
        let rendering = ui.ctx().data_mut(|d| {
            let (photo, wait) = d.get_temp_mut_or(egui::Id::unique(("compare-rendering", i)), (id, None));
            if *photo != id {
                (*photo, *wait) = (id, None);
            }
            super::detail::rendering_overdue(wait, keys, coming, now)
        });
        let failed = (!rendering && mine(slot).is_none() && (!r.is_pending(slot) || r.retrying(slot))).then(|| r.failure_of(slot, id)).flatten();
        let over = display.intersect(img_area);
        let over = if over.is_positive() { over } else { img_area };
        if let Some(e) = failed {
            super::detail::failed_pill(ui, app, &photo, img_area, over, None, &format!("compare:renderFailed:{i}"), e);
        } else if rendering {
            super::detail::loupe_pill(ui, img_area, over, None, &format!("compare:rendering:{i}"), crate::i18n::tr("Rendering…"), false);
        }
    }
    let epoch = app.selection_seen.1;
    {
        let (runtime, caches) = app.split_runtime_caches();
        if let Some(row) = caches.photos.row(runtime.session(), epoch, id) {
            let style = crate::workspace::sheet::palette(ui, &t);
            let caption = paired::caption(ui, &style, row, crate::i18n::tr(label), area, img, display);
            let pt = ui.painter();
            for (r, filled) in caption.stars.into_iter().flatten() {
                crate::rating::paint_star(pt, r, filled, if filled { t.star } else { t.icon.gamma_multiply(0.6) });
            }
            if let Some((r, flag)) = caption.flag {
                let pick = flag == lightcraft_workspace_api::Flag::Pick;
                paint(pt, r, if pick { Icon::FlagPickFilled } else { Icon::FlagReject }, if pick { t.pick } else { t.reject });
            }
            if let (Some(l), Some(lr)) = (photo.label, caption.label) {
                pt.circle_filled(lr.center(), 5.0, super::grid::label_color(l));
                register(ui, format!("cull:{}:label", id.0), lr);
            }
        }
    }
    register(ui, format!("cull:{}", id.0), display);
    // The frame rect the window was requested in (`img`) and the texture's rect (`display`): they
    // differ when the texture's aspect differs from the frame's. The first is the window's
    // reference, the second is the photo as painted.
    (img, display, resp)
}

/// Panes that get window renders: Compare's Select and Candidate, Reference's two sides.
const WINDOW_PANES: u8 = 2;

/// One pane of Compare or Reference, as [`request_window`] needs it.
struct TileView {
    pane: u8,
    id: PhotoId,
    /// The rect the photo is drawn in (the zoomed frame).
    img: Rect,
    /// The area whose pixels are on screen.
    visible: Rect,
    aspect: f32,
    /// The photo's own long edge as shown.
    native_long: usize,
    /// Long edge of the pane's whole-frame render.
    whole_edge: usize,
    ppp: f32,
    texture_side: usize,
    /// The frame's time (s).
    now: f64,
}

/// Ask for the window of a pane's frame that is on screen, once the view is zoomed past what the
/// pane's whole-frame render holds (issue #323): cut from a frame of at most the photo's own pixels
/// (beyond 100 % the GPU magnifies it) and drawn over the whole-frame render. Remembers it so its
/// texture can be drawn where it belongs. `None`: no window is wanted (or possible): the pane shows
/// its whole-frame render alone, as before windows.
///
/// While a pinch or scroll runs, and while the photo is being edited (a slider drag in Reference
/// view), the window there is stays: a new one per frame would render the photo's own pixels each
/// time. It is drawn magnified or with the old value until the gesture is quiet.
fn request_window(app: &mut LightcraftApp, v: &TileView) -> Option<crate::region::RegionView> {
    let drawn_long = v.img.width().max(v.img.height()) * v.ppp;
    let frame_edge = app.ui.settings.window_frame_edge(drawn_long, v.native_long);
    if frame_edge as f32 <= v.whole_edge as f32 * crate::region::WINDOW_RATIO {
        return None;
    }
    let editing = app.runtime().session().interaction.is_some() && app.runtime().active_photo_id() == Some(v.id);
    if app.compare_hold_until > v.now || editing {
        return app.compare_windows[v.pane as usize].filter(|w| w.photo == v.id);
    }
    let (fw, fh) =
        if v.aspect >= 1.0 { (frame_edge as f32, frame_edge as f32 / v.aspect) } else { (frame_edge as f32 * v.aspect, frame_edge as f32) };
    let (fw, fh) = (fw.round().max(1.0) as usize, fh.round().max(1.0) as usize);
    // what is on screen, in pixels of the window's frame (the drawn frame, scaled)
    let to_px = v.ppp * frame_edge as f32 / drawn_long.max(1.0);
    let visible = (
        to_px * (v.visible.left() - v.img.left()),
        to_px * (v.visible.top() - v.img.top()),
        to_px * (v.visible.right() - v.img.left()),
        to_px * (v.visible.bottom() - v.img.top()),
    );
    let win = crate::region::window_for(fw, fh, visible, crate::region::max_span(v.texture_side))?;
    // refused: what the window reads (a spot's source, an Auto Mask stroke) is too far for one
    // render; the pane keeps its whole-frame render
    let job = app.runtime_mut().session_mut().region_job(v.id, fw, fh, win, true)?;
    // keyed as the renderer keys the texture (a display profile changes the key)
    let job = app.renderer.job_for(Slot::CompareRegion(v.pane), job);
    let look = job.settings.hash64();
    let view = crate::region::RegionView { photo: v.id, before: false, key: job.key, full: (fw, fh), window: win, settings: look };
    // windows of other photos, looks and zooms of this pane can't be drawn any more
    app.compare_tiles.retain(|(p, _), t| *p != v.pane || t.is_current(v.id, (fw, fh), look, false));
    app.compare_tiles.insert((v.pane, job.key), view);
    // after both panes' whole-frame renders (60): those are what a step to the next photo shows first
    app.renderer.request(Slot::CompareRegion(v.pane), job, 58);
    Some(view)
}

/// Draw pane `pane`'s window texture over its whole-frame render (`display`), if it shows this
/// photo with its current look (any look of it while it is being edited). A window made at another
/// zoom is drawn at its place in the frame, magnified or shrunk, until the new one arrives.
fn draw_window(p: &egui::Painter, app: &LightcraftApp, pane: u8, id: PhotoId, look: u64, display: Rect) {
    let Some(tex) = app.renderer.textures.get(&Slot::CompareRegion(pane)).filter(|t| t.photo == id) else { return };
    let editing = app.runtime().session().interaction.is_some() && app.runtime().active_photo_id() == Some(id);
    let Some(tile) = app.compare_tiles.get(&(pane, tex.key)).filter(|t| t.photo == id && (editing || t.settings == look)) else {
        return;
    };
    let (fw, fh) = (tile.full.0.max(1) as f32, tile.full.1.max(1) as f32);
    let at = display.min + vec2(tile.window.x as f32 / fw * display.width(), tile.window.y as f32 / fh * display.height());
    let dst = Rect::from_min_size(at, vec2(tile.window.w as f32 / fw * display.width(), tile.window.h as f32 / fh * display.height()));
    p.image(tex.id(), dst, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

/// Per frame, before the central view is shown: Compare and Reference keep two photos' originals
/// decoded (their windows are cut from both); other views keep one and free the panes' windows.
/// The Detail view's photo keeps its original even over the memory budget (a zoomed 64 MP raw);
/// other views free the Detail view's windows (while one is shown the GPU copy of its original stays).
pub fn prepare(app: &mut LightcraftApp) {
    let shown = if app.ui.view == ViewMode::Detail { app.runtime().active_photo_id() } else { None };
    app.runtime_mut().session_mut().media.set_on_screen(shown);
    if app.ui.view != ViewMode::Detail {
        app.region_view = None;
        app.region_before_view = None;
        app.region_tiles.clear();
        app.renderer.release(Slot::Region);
        app.renderer.release(Slot::RegionBefore);
    }
    // Reference with no live pin draws no panes: release them as other views do.
    let reference_shown = app.ui.reference.is_some_and(|r| live(app, PhotoId(r)));
    if app.ui.view == ViewMode::Compare || (app.ui.view == ViewMode::Reference && reference_shown) {
        app.runtime_mut().session_mut().media.set_full_capacity(WINDOW_PANES as usize);
        return;
    }
    if app.ui.view == ViewMode::Reference {
        // the reference (pane 0) and the active photo beside it (pane 1)
        app.renderer.release(Slot::Compare(0));
        app.renderer.release(Slot::Compare(1));
    }
    app.runtime_mut().session_mut().media.set_full_capacity(1);
    for i in 0..WINDOW_PANES {
        if app.compare_windows[i as usize].take().is_some() || app.renderer.textures.contains_key(&Slot::CompareRegion(i)) {
            app.renderer.release(Slot::CompareRegion(i));
        }
    }
    app.compare_tiles.clear();
}

fn slot_index(s: Slot) -> u8 {
    match s {
        Slot::Compare(i) => i,
        _ => 255,
    }
}

/// Keep automation on the actual SDK response; measuring a popup must not publish hits or act.
fn compare_action(ui: &mut egui::Ui, id: &'static str, label: &'static str) -> bool {
    let shown = MenuItem::new(crate::i18n::tr(label).to_owned()).id_salt(id).enabled(ui.is_enabled()).show(ui);
    if ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx()) {
        return false;
    }
    crate::widgets::register_response(id, shown.response.rect, &shown.response);
    // Running a row closes the SDK menu, by pointer or by key.
    shown.ran
}

pub fn show_compare(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    stack_controls(app, ui);
    if app.ui.view != ViewMode::Compare {
        return;
    }
    let canvas = area_and_filmstrip(app, ui);
    let Some((sel, cand)) = compare_pair(app) else {
        super::empty_message(ui, canvas, "Nothing to compare", "Select two photos, then choose View → Compare (Shift+C)");
        return;
    };
    let [left, right] = paired::panes(canvas, app.ui.compare_top_bottom);
    let panes = [(sel, left, "Select", 0u8), (cand, right, "Candidate", 1u8)];
    for (id, r, label, i) in panes {
        // Resolve the two view transforms only while painting this pane. A drag
        // changes the shared centre when linked and the local offset otherwise.
        let pane = i as usize;
        let shared = Transform { pan: app.ui.pan, zoom: app.ui.zoom };
        if let Some(w) = &app.ui.workflow {
            let transform = shared.pane(w.review.offset[pane], w.review.zoom[pane]);
            (app.ui.pan, app.ui.zoom) = (transform.pan, transform.zoom);
        }
        let zoom = app.ui.zoom;
        let label = if app.ui.presentation().workspace_controls && pane == 0 { "Reference photo" } else { label };
        let (img, _, resp) = photo_tile(app, ui, id, Slot::Compare(i), r, label, zoom);
        if i == 1 {
            app.image_rect = Some(img);
        }
        if let Some(action) = paired::activate(resp.clicked(), lightcraft_workspace_runtime::photos::key(app.runtime().session(), id))
            && let Err(e) = apply(app, action)
        {
            app.toast_error(ui.ctx(), e);
        }
        if resp.double_clicked() {
            app.ui.zoom = if app.ui.zoom == Zoom::Fit { Zoom::Percent(100.0) } else { Zoom::Fit };
        }
        if let Some(w) = &mut app.ui.workflow {
            let current = Transform { pan: app.ui.pan, zoom: app.ui.zoom };
            let result = shared.finish(current, &mut w.review.offset[pane], &mut w.review.zoom[pane], w.review.unlocked);
            (app.ui.pan, app.ui.zoom) = (result.pan, result.zoom);
        }
        super::detail::host::context_menu(ui, &resp, crate::i18n::tr("Compare"), |ui| {
            if compare_action(ui, "compare:swap", "Swap") {
                let _ = apply(app, ReviewAction::Swap);
            }
            if compare_action(ui, "compare:makeSelect", "Make Candidate the Select") {
                let _ = apply(app, ReviewAction::Promote);
            }
            let label = if app.ui.compare_top_bottom { "Compare Side by Side" } else { "Compare Top and Bottom" };
            if compare_action(ui, "compare:topBottom", label) {
                let _ = app.run("compare.topBottom", json!({}));
            }
            craft::ui::display::Divider::horizontal().show(ui);
            super::grid::context_menu(app, ui, id);
        });
    }
    paired::divider(ui, canvas, Tokens::get(ui.ctx()).divider, app.ui.compare_top_bottom);
}

pub fn show_survey(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    let canvas = area_and_filmstrip(app, ui);
    let photos = survey_photos(app);
    if photos.is_empty() {
        super::empty_message(ui, canvas, "Nothing to survey", "Select photos, then choose View → Survey (N)");
        return;
    }
    let area = canvas.shrink(14.0);
    let aspects: Vec<f32> = photos.iter().map(|id| app.runtime().session().catalog.photo(*id).map_or(1.5, |p| frame_of(p).aspect() as f32)).collect();
    let cells = survey::cells(&aspects, area);
    let now = ui.input(|i| i.time);
    let placed = app.survey_motion.place(&photos, &cells, area, ui.ctx().cumulative_frame_nr(), now);
    let (slots, freed) = app.survey_motion.assign_slots(&photos);
    for s in freed {
        app.renderer.release(Slot::Compare(s));
    }
    if app.survey_motion.moving(now) {
        ui.ctx().request_repaint();
    }
    for ((id, cell), slot) in photos.iter().zip(placed).zip(slots) {
        // (Survey tiles are fit views with no windows: what counts is the photo as painted)
        let (_, img, resp) = photo_tile(app, ui, *id, Slot::Compare(slot), cell.shrink(survey::GAP), "", Zoom::Fit);
        if app.runtime().session().selection.active == Some(*id) {
            app.image_rect = Some(img);
        }
        // ⌘/Ctrl-click removes the photo from the survey (deselects it), as the × does
        if resp.double_clicked() {
            let _ = app.run("library.select", json!({"ids":[id.0]}));
            app.ui.view = ViewMode::Detail;
        } else if resp.clicked() && ui.input(|i| i.modifiers.command) {
            if photos.len() > 1 {
                let _ = app.run("library.select", json!({"ids": [id.0], "mode": "toggle"}));
            }
        } else if resp.clicked() {
            let _ = app.run("library.select", json!({"ids":app.runtime().session().selection.ids,"active":id}));
        }
        // remove from the survey (deselect) on hover; the × stays while the pointer is on it, where
        // the tile has lost its hover to the × (tied to `hovered()`, it vanished before a click landed)
        if resp.contains_pointer() && photos.len() > 1 {
            let xr = Rect::from_min_size(pos2(img.right() - 26.0, img.top() + 6.0), vec2(20.0, 20.0));
            let xresp = super::detail::host::target(
                ui,
                ("survey-x", id.0),
                xr,
                super::detail::host::Target::new(crate::i18n::tr("Remove from survey")).tooltip(crate::i18n::tr("Remove from survey")),
            );
            ui.painter().circle_filled(xr.center(), 10.0, Color32::from_black_alpha(if xresp.hovered() { 230 } else { 160 }));
            paint(ui.painter(), xr.shrink(4.0), Icon::Close, t.text);
            if xresp.clicked() {
                let _ = app.run("library.select", json!({"ids": [id.0], "mode": "toggle"}));
            }
        }
        super::detail::host::context_menu(ui, &resp, crate::i18n::tr("Photo"), |ui| super::grid::context_menu(app, ui, *id));
    }
    let n = photos.len();
    let msg = if app.runtime().session().selection.ids.len() > SURVEY_MAX {
        crate::i18n::tr_format!("Showing {n} of {}", app.runtime().session().selection.ids.len(), n = n)
    } else {
        String::new()
    };
    if !msg.is_empty() {
        ui.painter().text(pos2(canvas.right() - 16.0, canvas.top() + 10.0), Align2::RIGHT_TOP, msg, t.font(12.0), t.text_dim);
    }
}

/// Reference view: the reference photo (left, fixed) beside the active photo (right) — the one
/// the Edit panel works on, so a look can be matched by eye.
pub fn show_reference(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let canvas = area_and_filmstrip(app, ui);
    let reference = app.ui.reference.map(PhotoId).filter(|r| live(app, *r));
    let (Some(r), Some(active)) = (reference, app.runtime().active_photo_id()) else {
        super::empty_message(ui, canvas, "No reference photo", "Right-click a photo → Set as Reference Photo, then View → Reference View (Shift+R)");
        return;
    };
    let [left, right] = paired::panes(canvas, false);
    let zoom = app.ui.zoom;
    let (_, _, lresp) = photo_tile(app, ui, r, Slot::Compare(0), left, "Reference", zoom);
    let (img, _, _) = photo_tile(app, ui, active, Slot::Compare(1), right, "Active", zoom);
    app.image_rect = Some(img);
    super::detail::host::context_menu(ui, &lresp, crate::i18n::tr("Reference"), |ui| {
        if compare_action(ui, "compare:clearReference", "Clear Reference") {
            app.ui.reference = None;
            app.ui.view = ViewMode::Detail;
        }
    });
    paired::divider(ui, canvas, Tokens::get(ui.ctx()).divider, false);
}
