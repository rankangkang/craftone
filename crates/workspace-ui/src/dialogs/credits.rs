//! The Models credits table: AI models that helped, and their share of the work.

use std::borrow::Cow;

use craft::behavior::{ColumnKey, ColumnWidth, keyed};
use craft::ui::contract::{ColumnSpec, Props as _, SelectMode, ShowCollection as _};
use craft::ui::list::ListRow;
use craft::ui::table::Table;
use egui::Ui;
use lightcraft_workspace_api::dialogs::credits::{self as api, Model};

use crate::text::Text;

const COMPANY: ColumnKey = ColumnKey::new("company");
const MODEL: ColumnKey = ColumnKey::new("model");
const VERSION: ColumnKey = ColumnKey::new("version");
const COMMITS: ColumnKey = ColumnKey::new("commits");
const SHARE: ColumnKey = ColumnKey::new("share");
const LINES: ColumnKey = ColumnKey::new("lines");

/// About ▸ Models: AI models credited in Co-Authored-By trailers.
pub fn models(ui: &mut Ui, models: &[Model], total_commits: u64, text: &impl Text) {
    if crate::form::measuring(ui) {
        return;
    }
    if models.is_empty() {
        ui.label(text.label("No model credits were built into this copy."));
        return;
    }
    let rows = api::model_rows(models, total_commits);
    let columns = vec![
        ColumnSpec::new(COMPANY, text.label("Company").to_owned(), ColumnWidth::fill(1.0)).resizable(),
        ColumnSpec::new(MODEL, text.label("Model").to_owned(), ColumnWidth::fill(2.0)).resizable(),
        ColumnSpec::new(VERSION, text.label("Version").to_owned(), ColumnWidth::Content).resizable(),
        ColumnSpec::new(COMMITS, text.label("Commits").to_owned(), ColumnWidth::Content).resizable().numeric(),
        ColumnSpec::new(SHARE, text.label("% of all commits").to_owned(), ColumnWidth::Content).resizable().numeric(),
        ColumnSpec::new(LINES, text.label("Lines +/−").to_owned(), ColumnWidth::Content).resizable().numeric(),
    ];
    let order: Vec<usize> = (0..rows.len()).collect();
    let source = keyed(&order[..], |at: &usize| *at).with_text(|at| Cow::Owned(rows[*at].company.clone()));
    let _ = Table::<usize>::new("Model credits", columns).id_salt("credits_models").select(SelectMode::None).striped(true).rows_stamp(0).show_items(
        ui,
        &source,
        &mut |key, icx| {
            let model = &rows[*key];
            ListRow::new(model.company.clone())
                .cells(icx.cells())
                .striped(icx.row.striped)
                .cell(MODEL, model.model.clone())
                .cell(VERSION, model.version.clone())
                .cell(COMMITS, model.commits.clone())
                .cell(SHARE, model.share.clone())
                .cell(LINES, model.lines.clone())
        },
    );
}
