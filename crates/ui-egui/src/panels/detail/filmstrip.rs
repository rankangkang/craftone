use super::{Color32, LightcraftApp, PhotoId, Pos2, Rect, Sense, Slot, Stroke, StrokeKind, Tokens, pos2, register, vec2};

/// Size of the Navigator mini map (points).
const NAV_W: f32 = 180.0;

/// The Navigator: while zoomed in, a mini map of the photo at the canvas' bottom right with the
/// visible region outlined; click or drag on it to pan. Returns the area it covers.
pub(super) fn navigator(app: &mut LightcraftApp, ui: &mut egui::Ui, canvas: Rect, img: Rect, id: PhotoId) -> Option<Rect> {
    let zoomed = img.width() > canvas.width() + 1.0 || img.height() > canvas.height() + 1.0;
    if !app.ui.navigator || !zoomed || app.ui.fullscreen || crate::workspace::shelf_map_visible(ui.ctx(), id) {
        return None;
    }
    let tex = app.renderer.thumb(id).or_else(|| app.renderer.textures.get(&Slot::Main).filter(|t| t.photo == id));
    let aspect = img.width() / img.height().max(1.0);
    let (w, h) = if aspect >= 1.0 { (NAV_W, NAV_W / aspect) } else { (NAV_W * aspect, NAV_W) };
    let frame = Rect::from_min_size(pos2(canvas.right() - w - 16.0, canvas.bottom() - h - 16.0), vec2(w, h));
    let p = ui.painter_at(canvas);
    p.rect_filled(frame.expand(5.0), 4.0, Color32::from_black_alpha(190));
    match tex {
        Some(t) => p.image(t.id(), frame, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE),
        None => p.rect_filled(frame, 0.0, Tokens::get(ui.ctx()).skeleton),
    };
    // the visible part of the photo, in normalized image coordinates
    let vis = canvas.intersect(img);
    let n = |q: Pos2| pos2((q.x - img.left()) / img.width(), (q.y - img.top()) / img.height());
    let (a, b) = (n(vis.min), n(vis.max));
    let to_nav = |q: Pos2| pos2(frame.left() + q.x * frame.width(), frame.top() + q.y * frame.height());
    let view = Rect::from_min_max(to_nav(a), to_nav(b));
    p.rect_stroke(view, 0.0, Stroke::new(1.5, Color32::WHITE), StrokeKind::Inside);
    p.rect_stroke(view.expand(1.5), 0.0, Stroke::new(1.0, Color32::from_black_alpha(160)), StrokeKind::Outside);
    register(ui, "canvas:navigator", frame);
    let resp = ui.interact(frame.expand(5.0), egui::Id::unique("navigator"), Sense::click_and_drag());
    crate::widgets::announce(&resp, crate::i18n::tr("Navigator"));
    if (resp.clicked() || resp.dragged())
        && let Some(q) = resp.interact_pointer_pos()
    {
        // centre the view on the point under the pointer
        let u = ((q.x - frame.left()) / frame.width()).clamp(0.0, 1.0);
        let v = ((q.y - frame.top()) / frame.height()).clamp(0.0, 1.0);
        app.ui.pan = (u, v);
    }
    Some(frame.expand(5.0))
}

// ------------------------------------------------------------------------ filmstrip

use crate::workspace::sheet::{dispatch, palette};
#[cfg(test)]
pub(super) use lightcraft_workspace_ui::film::film_label;
pub(crate) use lightcraft_workspace_ui::film::film_thumb_edge;
use lightcraft_workspace_ui::{film, sheet};
/// Draw the horizontal filmstrip in `r`: selectable thumbnail cells with names and format when
/// film names are on (else only under the pointer or with the keyboard focus), badges when film
/// badges are on, and stack counts, following the active photo and scrolling sideways with the
/// wheel. Clicks select: Command toggles and Shift extends
/// the range; in Compare they adjust the pair's selection, and a plain click replaces the active
/// side.
pub(crate) fn filmstrip(app: &mut LightcraftApp, ui: &mut egui::Ui, r: Rect) {
    let t = Tokens::get(ui.ctx());
    let workspace = app.ui.presentation().workspace_controls;
    let style = palette(ui, &t);
    film::background(ui, r, &style, workspace);
    let scoped = (app.ui.view == crate::state::ViewMode::Compare && crate::workspace::review::scoped(app))
        || crate::workspace::review::developing_group(app)
        || crate::panels::compare::tour(app).is_some();
    let view = crate::workspace::review::view(app, scoped);
    let order = view.model;
    let ppp = ui.ctx().pixels_per_point();
    if order.len == 0 {
        let why =
            if app.runtime().session().filter != Default::default() { "No photos match the filters (View → Clear Filters)" } else { "No photos" };
        // a label, not painted text, so a screen reader reads the reason; the region keeps the strip navigable
        let mut empty = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::centered_and_justified(egui::Direction::TopDown)));
        crate::widgets::announce_region(&empty, egui::accesskit::Role::Region, crate::i18n::tr("Filmstrip"));
        empty.add(egui::Label::new(egui::RichText::new(why).font(t.font(12.5)).color(t.text_dim)).selectable(false));
        return;
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(0.0, 4.0))));
    crate::widgets::announce_region(&child, egui::accesskit::Role::Region, crate::i18n::tr("Filmstrip"));
    // a vertical mouse wheel scrolls the strip sideways (horizontal trackpad scrolls still work)
    child.style_mut().always_scroll_the_only_direction = true;
    // only a new active photo (or the strip appearing) scrolls it; see `sheet::follow_active`
    let follow = sheet::follow_active(
        child.ctx(),
        egui::Id::unique(("film-follow-active", scoped)),
        order.active,
        lightcraft_workspace_runtime::photos::source(app.runtime().session()),
    );
    // a wheel notch scrolls a third of its width; see `sheet::wheel_step`
    register(ui, "filmstrip", child.max_rect());
    let wheel = sheet::wheel_step(&child, crate::theme::WHEEL_STRIP_SHARE, child.max_rect(), child.max_rect().width(), true);
    let epoch = app.selection_seen.1;
    film::scroll(scoped).show_viewport(&mut child, |ui, vp| {
        let window = film::window(ui, vp, r, order, follow, wheel);
        app.film_scroll = Some(vp.left());
        app.film_hover = None;
        let mut pointer = false;
        for i in window.range.clone() {
            let id = &view.ids[i];
            let (cr, visible) = window.cell(i);
            let Some((key, name, format, copy, selected, active, marks)) = ({
                let (runtime, caches) = app.split_runtime_caches();
                caches.photos.row(runtime.session(), epoch, *id).map(|row| {
                    (row.key, row.name.to_owned(), row.format.to_owned(), row.copy.map(str::to_owned), row.selected, row.active, row.marks)
                })
            }) else {
                continue;
            };
            let row = lightcraft_workspace_api::Photo { key, name: &name, format: &format, copy: copy.as_deref(), selected, active, marks };
            let key = row.key;
            let failure = app.renderer.thumb(*id).is_none().then(|| app.renderer.thumb_failure(*id)).flatten();
            let name = row.name;
            let caption = match failure {
                Some(e) if crate::thumb::online_only(e) => film_spoken_online_only(name),
                _ => film_spoken(name, failure.is_some()),
            };
            let resp = film::target(ui, cr, row, &caption);
            // the Map view pulses the pin of the hovered (or keyboard-focused) photo
            if resp.hovered() {
                app.film_hover = Some(id.0);
                pointer = true;
            } else if resp.has_focus() && !pointer {
                app.film_hover = Some(id.0);
            }
            if let Some(w) = app.ui.workflow.as_mut() {
                w.navigation.strip.focus(&resp, row.active, visible);
            }
            crate::widgets::register_response(format!("film:{}", id.0), cr, &resp);
            let p = ui.painter();
            let state = if row.active {
                lightcraft_engine::SelectionState::Active
            } else if row.selected {
                lightcraft_engine::SelectionState::Selected
            } else {
                lightcraft_engine::SelectionState::NotSelected
            };
            let stock = (!workspace).then(|| {
                let selected = row.selected;
                let base = if selected {
                    t.cell_selected
                } else if resp.hovered() {
                    t.cell_selected.gamma_multiply(0.6)
                } else {
                    t.canvas
                };
                crate::theme::label_background(base, row.marks.label.map(lightcraft_workspace_runtime::photos::color), selected)
            });
            let names = app.ui.settings.film_names || resp.contains_pointer() || resp.has_focus();
            let img_area = film::mount(ui, &style, &resp, row, names, stock);
            super::super::second::thumbnail(app, *id, &resp);
            crate::panels::grid::request_thumb(app, *id, film_thumb_edge(ppp), 8);
            let mut badge = None;
            if let Some(photo) = app.runtime().session().catalog.photo(*id).cloned() {
                let tex = app.renderer.thumb(*id).map(|t| (t.id(), t.size));
                let ph = crate::thumb::placeholder_rect(img_area, crate::panels::grid::photo_aspect(Some(&photo)));
                let photo_rect = sheet::image(p, img_area, tex, ph, t.skeleton);
                if !workspace {
                    crate::panels::grid::selection_ring(p, &t, photo_rect, state);
                }
                let failure = if tex.is_none() { app.renderer.failure(Slot::Thumb(*id)).map(str::to_owned) } else { None };
                let stack = app.runtime().session().catalog.stack_of(*id).map(|st| (st.id, st.position(*id).unwrap_or(0)));
                let overlay = crate::thumb::Thumb {
                    surface: crate::thumb::Surface::Film,
                    photo: &photo,
                    rect: if workspace { cr.shrink(2.) } else { photo_rect },
                    stack,
                    marks: app.ui.settings.film_badges,
                    extras: app.ui.settings.film_badges,
                    hot: false,
                    failure,
                    surround: true,
                };
                if workspace && names {
                    sheet::ordinal_label(ui, &style, overlay.rect, i + 1, crate::thumb::decision_width(&overlay));
                }
                badge = crate::thumb::overlay(app, ui, &overlay);
            }
            if let Some(action) = sheet::interaction(ui, &resp, key, sheet::Input::Film)
                && let Err(e) = dispatch(app, order, action, true)
            {
                app.toast_error(ui.ctx(), e);
            }
            // the same photo actions as the grid and loupe (Restore / Delete Permanently in Recently Deleted)
            super::host::context_menu_with_badge(ui, &resp, badge.as_ref(), crate::i18n::tr("Photo"), |ui| {
                crate::panels::grid::context_menu(app, ui, *id);
            });
        }
    });
}

/// What a screen reader says for a filmstrip thumbnail: the file, and why there is no picture
/// when the thumbnail failed (the painted `!` has no name of its own). The name is empty when the
/// catalog no longer has the photo (or its file name is blank); the reason then stands alone.
pub(crate) fn film_spoken(file_name: &str, failed: bool) -> String {
    match (file_name.is_empty(), failed) {
        (_, false) => file_name.to_string(),
        (true, true) => crate::i18n::tr("This photo can't be opened").to_string(),
        (false, true) => format!("{file_name}, {}", crate::i18n::tr("This photo can't be opened")),
    }
}

pub(crate) fn film_spoken_online_only(file_name: &str) -> String {
    let hint = crate::i18n::tr("Online only · no preview kept");
    if file_name.is_empty() { hint.to_string() } else { format!("{file_name}, {hint}") }
}
