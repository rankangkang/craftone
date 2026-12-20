//! Catalog-typed compatibility wrappers over the pure move engine in `lightcraft-workspace-api`.

use lightcraft_catalog::RuleSet;
use lightcraft_workspace_api::dialogs::rules_editor::rules_move as api;
use lightcraft_workspace_runtime::dialogs::rules_editor as runtime;

pub use lightcraft_workspace_api::dialogs::rules_editor::rules_move::{Dir, MAX_GROUP_DEPTH, Refusal, Verdict};

/// What moving the row at `from` to the place `dest` would do.
pub fn judge(rs: &RuleSet, from: &[usize], dest: &[usize]) -> Verdict {
    api::judge(&runtime::rule_set_to_api(rs), from, dest)
}

/// Moves the row at `from` to `dest` and returns where the row is now.
pub fn move_node(rs: &mut RuleSet, from: &[usize], dest: &[usize]) -> Option<Vec<usize>> {
    let mut draft = runtime::rule_set_to_api(rs);
    let at = api::move_node(&mut draft, from, dest)?;
    *rs = runtime::rule_set_from_api(&draft);
    Some(at)
}

/// The place an arrow key sends the row at `from` to, if there is one.
pub fn key_dest(rs: &RuleSet, from: &[usize], dir: Dir) -> Option<Vec<usize>> {
    api::key_dest(&runtime::rule_set_to_api(rs), from, dir)
}
