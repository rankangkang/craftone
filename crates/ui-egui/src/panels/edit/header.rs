//! Thin adapter between the Edit panel session and the independent header and top strips.
use std::sync::Arc;

use lightcraft_catalog::PhotoId;
use lightcraft_workspace_api::{
    PhotoRef,
    header::{Action, QUICK_ROWS, QuickView},
};
use lightcraft_workspace_runtime::{header as runtime, photos};
use lightcraft_workspace_ui::{basic, header as view, labels::Labels};

use crate::LightcraftApp;
use crate::state::ViewMode;

fn quick_view(view: ViewMode) -> Option<QuickView> {
    match view {
        ViewMode::PhotoGrid => Some(QuickView::PhotoGrid),
        ViewMode::SquareGrid => Some(QuickView::SquareGrid),
        _ => None,
    }
}

fn quick_owner(app: &LightcraftApp) -> u64 {
    runtime::quick_owner(app.runtime().session(), std::mem::discriminant(&app.ui.view))
}

fn keys() -> impl Iterator<Item = &'static str> {
    view::KEYS
        .iter()
        .copied()
        .chain(basic::KEYS.iter().copied())
        .chain(QUICK_ROWS.iter().map(|row| row.label))
        .chain(lightcraft_develop::controls::in_section(lightcraft_develop::Section::Profile).map(|spec| spec.label))
}

fn words(ctx: &egui::Context) -> Arc<Labels> {
    super::basic::words(ctx, "workspace-header-words", keys())
}

fn quick_tips() -> [[String; 4]; 9] {
    std::array::from_fn(|index| {
        let row = QUICK_ROWS[index];
        let label = crate::i18n::tr(row.label);
        [-row.big, -row.small, row.small, row.big]
            .map(|delta| crate::i18n::tr_format!("{label} {d:+} on every selected photo", d = delta, label = label))
    })
}

fn apply(app: &mut LightcraftApp, ui: &egui::Ui, action: &Action, view: Option<QuickView>, owner: u64) {
    let command = runtime::command(app.runtime().session(), action, view, Some(owner));
    match command {
        Ok((id, params)) => {
            if let Err(error) = app.run(id, params) {
                app.toast_error(ui.ctx(), error);
            }
        }
        Err(error) => app.ui.status = error,
    }
}

/// Draw the camera line, header, preview-only and Auto Sync notices, Quick Develop, the profile picker,
/// Profile Amount and Camera Local Tone Mapping. Returns the photo whose explicit Reset was clicked so
/// the caller can run it after pending numeric drafts have committed.
pub(super) fn head(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) -> Option<PhotoRef> {
    let photo = photos::key(app.runtime().session(), id);
    let view_mode = quick_view(app.ui.view);
    let owner = quick_owner(app);
    let state = runtime::State { workspace_controls: app.ui.presentation().workspace_controls, quick_view: view_mode, quick_owner: Some(owner) };
    let model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.header.read(runtime.session(), photo, state)
    }?;
    let ctx = ui.ctx().clone();
    let text = words(&ctx);
    let reset_tip = super::sliders::reset_tip(&app.ui.settings.keymap, ctx.os() == egui::os::OperatingSystem::Mac);
    let preview_body = model.preview_only.as_deref().map(crate::widgets::preview_only_explanation).unwrap_or_default();
    let empty_tips: [[String; 4]; 9] = std::array::from_fn(|_| std::array::from_fn(|_| String::new()));
    let tips = if model.quick.is_some() { quick_tips() } else { empty_tips };
    let view_text = view::Text { reset_tip: &reset_tip, preview_body: &preview_body, quick_tips: &tips };

    let mut reset = None;
    for action in view::show(ui, &model, &view_text, &text) {
        if matches!(action, Action::Reset { .. }) {
            reset = Some(model.photo);
        } else {
            apply(app, ui, &action, view_mode, owner);
        }
    }
    if let Some(action) = view::preview_only(ui, &model, &view_text, &text) {
        match action {
            Action::Reload { .. } => super::sliders::reload_preview_only(app, &ctx, id),
            other => apply(app, ui, &other, view_mode, owner),
        }
    }
    if let Some(quick) = &model.quick {
        for action in view::quick_develop(ui, quick, &view_text, &text) {
            apply(app, ui, &action, view_mode, owner);
        }
    }
    if let Some(action) = view::auto_sync(ui, &model, &text) {
        apply(app, ui, &action, view_mode, owner);
    }
    crate::widgets::divider(ui);
    crate::panels::profiles::picker(app, ui, id);
    let scope = crate::workspace::parameter_scope(ui, egui::Id::unique(photo));
    let (placed, actions) = view::profile(ui, &model, scope, &text, crate::widgets::text_field::options(&ctx));
    if let (Some(placed), Some(scalar)) = (placed, model.profile_amount.as_ref()) {
        super::basic::apply_placed(app, ui, model.photo, scalar, placed, &text);
    }
    for action in actions {
        apply(app, ui, &action, view_mode, owner);
    }
    crate::widgets::divider(ui);
    reset
}

/// Run a deferred explicit Reset after the rest of the panel has committed its pending drafts.
pub(super) fn reset(app: &mut LightcraftApp, ui: &egui::Ui, photo: PhotoRef) {
    let action = Action::Reset { photo };
    let command = runtime::command(app.runtime().session(), &action, quick_view(app.ui.view), Some(quick_owner(app)));
    match command {
        Ok((id, params)) => {
            if let Err(error) = app.run(id, params) {
                app.toast_error(ui.ctx(), error);
            }
        }
        Err(error) => app.ui.status = error,
    }
}
