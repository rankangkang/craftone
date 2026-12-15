use crate::{LightcraftApp, i18n, widgets};

/// Examples use batch order and the engine's actual template expansion, before
/// collision handling. Don't stat a network destination on every keystroke.
pub(crate) fn naming_examples(app: &mut LightcraftApp, ui: &mut egui::Ui, opts: &lightcraft_engine::export::ExportOptions) {
    let t = crate::theme::Tokens::get(ui.ctx());
    let ids = app.caches.photos.selected(&mut app.session, app.selection_seen.1);
    if ids.is_empty() {
        return;
    }
    ui.add_space(6.);
    widgets::divider(ui);
    ui.label(egui::RichText::new(i18n::tr("File names before conflict handling")).font(t.semibold(12.)));
    let names = lightcraft_workspace_runtime::delivery::examples(&app.session, opts, &ids);
    let mut duplicate = false;
    let mut seen = std::collections::HashSet::new();
    for name in names {
        let index = name.index;
        let label = lightcraft_workspace_ui::files::example(ui, t.text_label, &name);
        duplicate |= !seen.insert(name.destination);
        widgets::register_response(format!("exportNameExample:{index}"), label.rect, &label);
    }
    if duplicate {
        let warning = ui.colored_label(t.caution, i18n::tr("These examples include duplicate names. Add {seq} for a sequence number."));
        ui.ctx().accesskit_node_builder(warning.id, |node| node.set_live(egui::accesskit::Live::Polite));
    }
}

pub(crate) use lightcraft_workspace_runtime::delivery::ExportRows;
pub(crate) fn record_export(app: &mut LightcraftApp, result: serde_json::Value) {
    app.caches.export_rows.index(&result, app.ui.workflow.is_some());
    app.last_export_result = Some(result);
}

pub(crate) fn last_batch(app: &LightcraftApp, ui: &mut egui::Ui) {
    let Some(result) = app.last_export_result.as_ref() else { return };
    let t = crate::theme::Tokens::get(ui.ctx());
    if let Some(error) = result["error"].as_str() {
        ui.colored_label(t.caution, error);
        return;
    }
    if result["cancelled"] == true {
        ui.colored_label(t.caution, i18n::tr("Cancelled"));
    }
    if !result["applePhotos"].is_null() {
        ui.label(crate::export_task::apple_photos_note(&result["applePhotos"]));
    }
    let Some(files) = result["files"].as_array() else { return };
    let rows = &app.caches.export_rows;
    let id = ui.make_persistent_id(("last-export-filter", rows.batch));
    let first = rows.groups.iter().position(|g| !g.is_empty()).unwrap_or(0);
    let (mut selected, mut start) = ui.data(|d| d.get_temp::<(usize, usize)>(id)).unwrap_or((first, 0));
    ui.horizontal_wrapped(|ui| {
        for (i, name) in ["Errors", "Skipped", "Written"].iter().enumerate() {
            let count = rows.groups[i].len();
            let label = format!("{} {count}", i18n::tr(name));
            if count == 0 {
                ui.label(egui::RichText::new(label).font(t.font(12.)).color(t.text_dim));
            } else if widgets::text_button(ui, &format!("exportResult:{i}"), &label, selected == i).clicked() {
                selected = i;
                start = 0;
            }
        }
    });
    let indices = &rows.groups[selected];
    const PAGE: usize = 6;
    if indices.len() > PAGE {
        ui.horizontal_wrapped(|ui| {
            if crate::button::Button::new("Previous").small().enabled(start > 0).widget("exportResult:previous").show(ui).clicked() {
                start = start.saturating_sub(PAGE);
            }
            if crate::button::Button::new("Next").small().enabled(start + PAGE < indices.len()).widget("exportResult:next").show(ui).clicked() {
                start += PAGE;
            }
            let line = ui.label(format!("{}–{} / {}", start + 1, (start + PAGE).min(indices.len()), indices.len()));
            ui.ctx().accesskit_node_builder(line.id, |node| node.set_live(egui::accesskit::Live::Polite));
        });
    }
    ui.data_mut(|d| d.insert_temp(id, (selected, start)));
    for &idx in indices.iter().skip(start).take(PAGE) {
        let Some(output) = lightcraft_workspace_runtime::delivery::line(files, idx) else { continue };
        widgets::divider(ui);
        let line = lightcraft_workspace_ui::files::output(ui, output, i18n::tr("Export"));
        widgets::register_response(format!("exportResult:file:{idx}"), line.rect, &line);
    }
}

pub(crate) fn export_pages(ui: &mut egui::Ui, has_result: bool, mut form: impl FnMut(&mut egui::Ui, usize)) {
    let wide = ui.ctx().content_rect().width() >= 820.;
    let t = crate::theme::Tokens::get(ui.ctx());
    let id = egui::Id::unique("workspace-export-page");
    let mut page = ui.data(|d| d.get_temp::<usize>(id)).unwrap_or(0);
    let frame = ui.ctx().cumulative_frame_nr();
    let last = ui.data_mut(|d| {
        let previous = d.get_temp::<u64>(id.with("last-frame"));
        d.insert_temp(id.with("last-frame"), frame);
        previous
    });
    if page == 6 && (!has_result || last.is_none_or(|n| frame.saturating_sub(n) > 1)) {
        page = 0;
    }
    let pages = |ui: &mut egui::Ui, page: &mut usize| {
        for (idx, label) in [
            (0, "Location"),
            (1, "File Format"),
            (2, "Size"),
            (3, "File Name"),
            (4, "Presets"),
            #[cfg(not(target_arch = "wasm32"))]
            (5, "Check files"),
            (6, "Last export"),
        ] {
            if idx == 6 && !has_result {
                continue;
            }
            let button =
                if wide { super::material::page_row(ui, label, *page == idx) } else { ui.selectable_label(*page == idx, crate::i18n::tr(label)) };
            crate::widgets::register_response(format!("workspace:exportPage:{idx}"), button.rect, &button);
            if idx == 6 {
                widgets::register_response("workspace:lastExport", button.rect, &button);
            }
            if button.clicked() {
                *page = idx;
            }
        }
    };
    if wide {
        let height = (ui.ctx().content_rect().height() - 246.).clamp(205., 318.);
        ui.horizontal_top(|ui| {
            egui::Frame::NONE.fill(t.inset).inner_margin(8).show(ui, |ui| {
                ui.set_width(134.);
                ui.set_min_height(height - 16.);
                ui.vertical(|ui| pages(ui, &mut page));
            });
            ui.add_space(8.);
            ui.vertical(|ui| {
                ui.set_min_height(height);
                if page == 5 {
                    // The file check owns its list scroll. Keep its filters visible.
                    ui.set_height(height);
                    ui.push_id(page, |ui| form(ui, page));
                } else {
                    egui::ScrollArea::vertical().id_salt(("export-scroll", page)).max_height(height).auto_shrink([false, false]).show(ui, |ui| {
                        ui.push_id(page, |ui| form(ui, page));
                    });
                }
            });
        });
    } else {
        ui.horizontal_wrapped(|ui| pages(ui, &mut page));
        form(ui, page);
    }
    ui.data_mut(|d| d.insert_temp(id, page));
}

#[cfg(not(target_arch = "wasm32"))]
use lightcraft_workspace_api::files::{CheckedFile, Placement};
#[cfg(not(target_arch = "wasm32"))]
use lightcraft_workspace_runtime::delivery::FileReview;

#[cfg(not(target_arch = "wasm32"))]
fn show_review(review: &FileReview, ui: &mut egui::Ui, key: egui::Id) {
    let t = crate::theme::Tokens::get(ui.ctx());
    let filters = [
        ("All", None),
        ("Renumber", Some(&review.numbered)),
        ("Overwrite", Some(&review.replaced)),
        ("Skip", Some(&review.skipped)),
        ("Errors", Some(&review.errors)),
    ];
    let id = ui.make_persistent_id("check-filter");
    let mut active = ui.data(|d| d.get_temp::<usize>(id)).unwrap_or(0);
    if filters.get(active).is_none_or(|(_, items)| items.is_some_and(Vec::is_empty)) {
        active = 0;
    }
    let summary = format!("{} {}", i18n::tr("Will write"), review.writes());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        let r = ui.label(egui::RichText::new(summary).font(t.semibold(12.)).color(t.text));
        ui.ctx().accesskit_node_builder(r.id, |node| node.set_live(egui::accesskit::Live::Polite));
        for (i, (name, items)) in filters.iter().enumerate() {
            let count = items.map_or(review.rows.len(), Vec::len);
            let text = format!("{} {count}", i18n::tr(name));
            if count == 0 {
                ui.label(egui::RichText::new(text).font(t.font(11.5)).color(t.text_dim));
            } else if widgets::text_button(ui, &format!("checkFilter:{i}"), &text, i == active).clicked() {
                active = i;
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(id, active));
    widgets::divider(ui);
    let indices = filters[active].1;
    let count = indices.map_or(review.rows.len(), Vec::len);
    let height = ui.available_height().clamp(80., 290.);
    ui.spacing_mut().item_spacing.y = 0.;
    egui::ScrollArea::vertical().id_salt(("checked-files", key, active)).max_height(height).auto_shrink([false, false]).show_rows(
        ui,
        28.,
        count,
        |ui, range| {
            for i in range {
                let at = indices.map_or(i, |order| order[i]);
                checked_row(ui, &review.rows[at], at, &t);
            }
        },
    );
}
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn preflight(app: &mut LightcraftApp, ui: &mut egui::Ui, opts: &lightcraft_engine::export::ExportOptions, dir: &str) {
    use lightcraft_workspace_runtime::delivery::ReviewResult as Results;
    let cache = ui.make_persistent_id("file-check");
    let key = egui::Id::unique((
        app.session.library_generation(),
        app.session.catalog.revision,
        format!("{:?}", app.session.source),
        app.selection_seen.1,
        app.session.visible_shared().0,
        opts.to_json().to_string(),
        dir,
    ));
    let frame = ui.ctx().cumulative_frame_nr();
    let stored = ui.data_mut(|d| {
        let last = cache.with("last-check");
        let prior = d.get_temp::<u64>(last);
        d.insert_temp(last, frame);
        d.get_temp::<(egui::Id, Results)>(cache).filter(|_| prior.is_some_and(|n| frame.saturating_sub(n) <= 1))
    });
    let refresh = ui
        .horizontal(|ui| {
            let refresh = crate::widgets::text_button(ui, "refreshCheck", i18n::tr("Refresh"), false).clicked();
            ui.label(i18n::tr("Names and source availability only"));
            refresh
        })
        .inner;
    let result = if let Some((_, result)) = stored.filter(|(id, _)| *id == key && !refresh) {
        result
    } else {
        let result = lightcraft_workspace_runtime::delivery::preflight(&mut app.session, opts, dir, crate::tasks::waker(ui.ctx()));
        ui.data_mut(|d| d.insert_temp(cache, (key, result.clone())));
        result
    };
    let Some(rows) = result.get() else {
        ui.spinner();
        return;
    };
    let t = crate::theme::Tokens::get(ui.ctx());
    let rows = match rows {
        Ok(rows) => rows,
        Err(err) => {
            ui.colored_label(t.caution, err);
            return;
        }
    };
    show_review(rows, ui, key);
}

#[cfg(not(target_arch = "wasm32"))]
fn checked_row(ui: &mut egui::Ui, row: &CheckedFile, index: usize, t: &crate::theme::Tokens) {
    let labels = ["New", "Skip", "Overwrite", "Renumber", "Error"].map(i18n::tr);
    let error = if let Placement::Error(e) = &row.action { Some(i18n::tr(e)) } else { None };
    let line = lightcraft_workspace_ui::files::checked_row(ui, &super::sheet::palette(ui, t), row, labels, error);
    widgets::register_response(format!("exportCheck:{index}"), line.rect, &line);
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::{CheckedFile, FileReview, Placement};

    #[test]
    fn a_filtered_file_check_keeps_source_order_and_counts_writes_once() {
        let rows = [Placement::Renumber, Placement::Skip, Placement::Write, Placement::Replace, Placement::Error("offline".into()), Placement::Skip]
            .into_iter()
            .enumerate()
            .map(|(n, action)| CheckedFile { source_name: n.to_string(), path: String::new(), action })
            .collect();
        let report = FileReview::new(rows);
        assert_eq!(
            report.writes(),
            report.rows.iter().filter(|r| matches!(r.action, Placement::Write | Placement::Renumber | Placement::Replace)).count()
        );
        let skipped = report.skipped.iter().map(|&i| &report.rows[i].source_name).collect::<Vec<_>>();
        assert_eq!(skipped, report.rows.iter().filter(|r| r.action == Placement::Skip).map(|r| &r.source_name).collect::<Vec<_>>());
    }
}
