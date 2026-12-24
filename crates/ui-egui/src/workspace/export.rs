use crate::LightcraftApp;

pub(crate) use lightcraft_workspace_runtime::delivery::ExportRows;

pub(crate) fn record_export(app: &mut LightcraftApp, result: serde_json::Value) {
    app.caches.export_rows.index(&result, app.ui.workflow.is_some());
    app.last_export_result = Some(result);
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use lightcraft_workspace_api::dialogs::export::PreflightReview;
    use lightcraft_workspace_api::files::{CheckedFile, Placement};

    #[test]
    fn a_filtered_file_check_keeps_source_order_and_counts_writes_once() {
        let rows = [Placement::Renumber, Placement::Skip, Placement::Write, Placement::Replace, Placement::Error("offline".into()), Placement::Skip]
            .into_iter()
            .enumerate()
            .map(|(n, action)| CheckedFile { source_name: n.to_string(), path: String::new(), action })
            .collect();
        let report = PreflightReview::new(rows);
        assert_eq!(
            report.writes(),
            report.rows.iter().filter(|r| matches!(r.action, Placement::Write | Placement::Renumber | Placement::Replace)).count()
        );
        let skipped = report.skipped.iter().map(|&i| &report.rows[i].source_name).collect::<Vec<_>>();
        assert_eq!(skipped, report.rows.iter().filter(|r| r.action == Placement::Skip).map(|r| &r.source_name).collect::<Vec<_>>());
    }
}
