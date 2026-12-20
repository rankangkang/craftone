//! Keyword-set draft validation against the session and `keyword.saveSet` payload construction.

use lightcraft_engine::Session;
use lightcraft_workspace_api::dialogs::keyword_set::{self as api, NameError};
use serde_json::{Value, json};

pub fn existing_names(session: &Session) -> Vec<String> {
    session.keyword_sets.iter().map(|set| set.name.clone()).collect()
}

/// Validate `draft` against the live keyword sets and build the registered command.
pub fn save_command(session: &Session, draft: &api::Draft, replaces: Option<&str>) -> Result<(&'static str, Value), NameError> {
    let existing = existing_names(session);
    let plan = api::validate(draft, &existing, replaces)?;
    let mut params = json!({"name": plan.name, "keywords": plan.slots});
    match plan.replace {
        Some(old) => params["replace"] = json!(old),
        None => params["new"] = json!(true),
    }
    Ok(("keyword.saveSet", params))
}
