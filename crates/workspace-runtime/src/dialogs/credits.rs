//! Credits ordering, model-table rows and summary text facade.

use lightcraft_workspace_api::dialogs::credits::{Contributor, Model, ModelRow, NameMode, SortKey};

pub fn sorted(list: &[Contributor], mode: NameMode, key: SortKey, ascending: bool) -> Vec<&Contributor> {
    lightcraft_workspace_api::dialogs::credits::sorted(list, mode, key, ascending)
}

pub fn model_rows(models: &[Model], total_commits: u64) -> Vec<ModelRow> {
    lightcraft_workspace_api::dialogs::credits::model_rows(models, total_commits)
}

pub fn summary(person: &Contributor) -> String {
    person.summary()
}
