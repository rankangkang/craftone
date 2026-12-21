//! Adapt SDK surfaces and the common renderer to the shared workspace cells.
use crate::{
    LightcraftApp,
    panels::{compare, grid},
    theme::Tokens,
};
use lightcraft_workspace_api::{Order, Request, SelectionMode};
use lightcraft_workspace_runtime::photos;
use lightcraft_workspace_ui::{Palette, sheet::Action};
use serde_json::json;

pub(crate) fn palette(ui: &egui::Ui, t: &Tokens) -> Palette {
    lightcraft_workspace_ui::theme::palette(ui, t)
}

pub(crate) fn dispatch(app: &mut LightcraftApp, order: Order, action: Action, film: bool) -> Result<(), String> {
    let compare = film && (app.ui.view == crate::state::ViewMode::Compare || super::review::stack(app).is_some());
    match action {
        Action::Select(request) => {
            let (cmd, params) = photos::command(app.runtime_mut().session_mut(), order, request)?;
            if compare && let Request::Select(photo, mode) = request {
                let id = photos::resolve(app.runtime().session(), photo)?;
                if mode == SelectionMode::Replace {
                    app.run("compare.set", json!({"id":id}))?;
                } else {
                    compare::select_with_modifier(app, id, mode == SelectionMode::Range)?;
                }
            } else {
                app.run(cmd, params)?;
            }
        }
        Action::Open(photo) => {
            let (cmd, params) = photos::command(app.runtime_mut().session_mut(), order, Request::Select(photo, SelectionMode::Replace))?;
            if order.active != Some(photo) || order.selected != 1 {
                app.run(cmd, params)?;
            }
            app.run("view.detail", json!({}))?;
        }
        Action::Drag(photo) => {
            let id = photos::resolve(app.runtime().session(), photo)?;
            if compare && !app.runtime().session().selection.contains(id) {
                app.ui.dragging_photos = Some(vec![id.0]);
            } else {
                grid::begin_photo_drag(app, id);
            }
        }
        Action::Paint(photo) => {
            let id = photos::resolve(app.runtime().session(), photo)?;
            if let Some(k) = app.ui.keyword_painter.clone() {
                let has = app.runtime().session().catalog.photo(id).is_some_and(|p| p.meta.keywords.iter().any(|x| x.eq_ignore_ascii_case(&k)));
                let key = if has { "removeKeywords" } else { "addKeywords" };
                app.run("photo.setMeta", json!({"ids":[id],key:[k]}))?;
            }
        }
    }
    Ok(())
}
