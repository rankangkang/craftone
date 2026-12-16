//! Print assembly: typed view data, platform pickers and one registered submission.
use crate::{LightcraftApp, theme::Tokens};
use lightcraft_workspace_api::printing::{self as p, Operation, TemplateIntent as T};
use lightcraft_workspace_ui::{form::measuring, labels::Labels, print_view as view};
#[cfg(test)]
use p::Unit;
pub use view::State as PrintUi;
pub use view::{Drag, FolderEdit, SaveFolder};
#[cfg(test)]
use view::{fmt_len, paper_label, trim};
#[cfg(test)]
fn current_paper(name: &str) -> &str {
    lightcraft_workspace_runtime::print_view::canonical_paper(name)
}
fn labels(ctx: &egui::Context) -> std::sync::Arc<Labels> {
    use std::sync::Arc;
    type Cached = (crate::i18n::Locale, Arc<Labels>);
    let language = crate::i18n::language();
    let id = egui::Id::unique("workspace-print-labels");
    if let Some((_, labels)) = ctx.data(|d| d.get_temp::<Cached>(id)).filter(|(old, _)| *old == language) {
        return labels;
    }
    let words = view::KEYS.iter().chain(lightcraft_workspace_ui::template_browser::KEYS).copied().chain(["Cut", "Copy", "Paste", "Select All"]);
    let formats = [
        ("{n} photo{}", crate::i18n::tr_format!("{n} photo{}", "{0}", n = "{n}")),
        ("Delete “{name}”?", crate::i18n::tr_format!("Delete “{name}”?", name = "{name}")),
    ];
    let labels = Arc::new(Labels::new(words.map(|key| (key, crate::i18n::tr(key).to_owned())).chain(formats)));
    ctx.data_mut(|d| d.insert_temp(id, (language, Arc::clone(&labels))));
    labels
}
pub fn body(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) -> bool {
    let ctx = ui.ctx().clone();
    let mut state = std::mem::take(&mut app.ui.print);
    let model = app.print_view(state.page);
    let templates = app.print_templates();
    let words = labels(&ctx);
    let floating = crate::docking::floating_rects(&ctx);
    let info = view::Info {
        templates: &templates,
        can_import: app.services.pick_print_templates.is_some(),
        can_export: app.services.save_print_template.is_some(),
        can_profile: app.services.pick_display_profile.is_some(),
        floating: &floating,
        field_edges: crate::text_field::options(&ctx).edges,
    };
    let shown = view::show(ui, t, &mut state, &model, &info, &words);
    let resolved = shown
        .pictures
        .iter()
        .map(|picture| {
            let (image, texture) = app.print_image(&picture.query, !measuring(ui));
            picture.resolve(image.as_ref(), texture)
        })
        .collect::<Vec<_>>();
    for overlay in &shown.overlays {
        overlay.resolve(&resolved)
    }
    apply(app, ui, model.key, &mut state, shown.actions);
    app.ui.print = state;
    false
}
fn apply(app: &mut LightcraftApp, ui: &egui::Ui, key: p::Key, state: &mut PrintUi, actions: Vec<Operation>) {
    let ctx = ui.ctx().clone();
    if !measuring(ui) {
        for operation in actions {
            match operation {
                Operation::Template(action) => browser(app, &ctx, key, state, action),
                Operation::PickProfile => {
                    if let Some(path) = app.services.pick_display_profile.as_mut().and_then(|pick| pick().into_iter().next()) {
                        submit(app, &ctx, key, state, Operation::Change(p::Change::ProfileFile(path)));
                    }
                }
                other => submit(app, &ctx, key, state, other),
            }
        }
    }
}
#[cfg(test)]
use egui::{Rect, vec2};
#[cfg(test)]
use serde_json::{Value, json};
#[cfg(test)]
use view::SETTINGS_W;
#[cfg(test)]
fn settings(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, state: &mut PrintUi) {
    let model = app.print_view(state.page);
    let templates = app.print_templates();
    let words = labels(ui.ctx());
    let floating = crate::docking::floating_rects(ui.ctx());
    let info = view::Info {
        templates: &templates,
        can_import: app.services.pick_print_templates.is_some(),
        can_export: app.services.save_print_template.is_some(),
        can_profile: app.services.pick_display_profile.is_some(),
        floating: &floating,
        field_edges: crate::text_field::options(ui.ctx()).edges,
    };
    let mut shown = view::Output::default();
    view::settings(&mut shown, ui, t, state, &model, &info, &words);
    apply(app, ui, model.key, state, shown.actions);
}
fn submit(app: &mut LightcraftApp, ctx: &egui::Context, key: p::Key, state: &mut PrintUi, operation: Operation) {
    let add = matches!(operation, Operation::AddCell { .. });
    let page = matches!(operation, Operation::NewPage);
    match app.print_operation(p::Request { key, operation }) {
        Ok(result) => {
            if add {
                state.selected = result.cell;
                state.page = result.page.unwrap_or(0);
            }
            if page {
                state.page = result.page.unwrap_or(0);
            }
        }
        Err(e) => app.toast(ctx, e),
    }
}
fn template(app: &mut LightcraftApp, ctx: &egui::Context, key: p::Key, action: T, path: Option<&str>) -> Option<p::TemplateResult> {
    match app.print_browser(key, action, path) {
        Ok(r) => Some(r),
        Err(e) => {
            app.toast(ctx, e);
            None
        }
    }
}
fn browser(app: &mut LightcraftApp, ctx: &egui::Context, key: p::Key, state: &mut PrintUi, action: T) {
    match &action {
        T::Import { .. } => {
            let paths = app.services.pick_print_templates.as_mut().map(|pick| pick()).unwrap_or_default();
            for path in paths {
                if let Some(r) = template(app, ctx, key, action.clone(), Some(&path)) {
                    app.toast(ctx, crate::i18n::tr_format!("Imported {name}", name = r.name.as_deref().unwrap_or_default()));
                }
            }
        }
        T::Export { name } => {
            let file = lightcraft_workspace_runtime::printing::template_file(name);
            if let Some(path) = app.services.save_print_template.as_mut().and_then(|save| save(&file))
                && let Some(r) = template(app, ctx, key, action.clone(), Some(&path))
            {
                app.toast(ctx, crate::i18n::tr_format!("Exported to {path}", path = r.path.as_deref().unwrap_or_default()));
            }
        }
        T::Move { name, folder } => {
            if let Some(r) = template(app, ctx, key, action.clone(), None)
                && r.moved
            {
                let label = folder.as_deref().unwrap_or_else(|| crate::i18n::tr("User Templates"));
                app.toast(ctx, crate::i18n::tr_format!("Moved {name} to {folder}", name = name, folder = label));
            }
        }
        T::CreateFolder(_) | T::RenameFolder { .. } => {
            if let Some(r) = template(app, ctx, key, action.clone(), None) {
                let from = match &action {
                    T::RenameFolder { from, .. } => Some(from.as_str()),
                    _ => None,
                };
                let mut browser = state.take_browser();
                lightcraft_workspace_ui::template_browser::folder_saved(&mut browser, from, r.name.as_deref());
                state.restore_browser(browser);
            }
        }
        T::DeleteFolder(name) => {
            if template(app, ctx, key, action.clone(), None).is_some() {
                let mut browser = state.take_browser();
                lightcraft_workspace_ui::template_browser::folder_deleted(&mut browser, name);
                state.restore_browser(browser);
            }
        }
        T::Apply(_) => {
            template(app, ctx, key, action, None);
            state.page = 0;
            state.selected = None;
        }
        _ => {
            template(app, ctx, key, action, None);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_read_in_the_ruler_unit() {
        assert_eq!(fmt_len(1.0, Unit::Inches), "1.00 in");
        assert_eq!(fmt_len(1.0, Unit::Millimeters), "25.4 mm");
        assert_eq!(fmt_len(1.0, Unit::Points), "72 pt");
        assert_eq!(trim(4.0), "4");
        assert_eq!(trim(2.5), "2.5");
        assert_eq!(paper_label("a4"), "A4");
        assert_eq!(paper_label("4x6"), "4 × 6 in");
        // The Japanese photo and postcard papers show their customary name and metric size.
        assert_eq!(paper_label("l"), "L判 (89 × 127 mm)");
        assert_eq!(paper_label("postcard"), "はがき (100 × 148 mm)");
        assert_eq!(paper_label("double-postcard"), "往復はがき (148 × 200 mm)");
        assert_eq!(paper_label("6cut"), "六切 (203 × 254 mm)");
        assert_eq!(paper_label("4cut"), "四切 (254 × 305 mm)");
        // The selector resolves an alias stored by print.set to the canonical option.
        assert_eq!(current_paper("はがき"), "postcard");
        assert_eq!(current_paper("L判"), "l");
        assert_eq!(current_paper("Custom"), "custom");
        assert_eq!(paper_label(current_paper("はがき")), "はがき (100 × 148 mm)");
        assert_eq!(paper_label(current_paper("a4")), "A4");
    }
}

#[cfg(test)]
#[path = "print_view_wave110_tests.rs"]
mod wave110_tests;

#[cfg(test)]
#[path = "print_template_flow_tests.rs"]
mod print_template_flow_tests;
