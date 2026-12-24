//! Filter-chip snapshots and removal command mapping.

use lightcraft_engine::{FilterChip, Session, catalog::Catalog};
use lightcraft_workspace_api::chips::{Chip, Intent, Snapshot};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

pub fn snapshot(session: &Session) -> Snapshot {
    snapshot_with(session, |chip, _, _| chip.label.clone())
}

/// Build chips while letting the host localize generated labels from the active filter and catalog.
pub fn snapshot_with(session: &Session, mut localize: impl FnMut(&FilterChip, &lightcraft_engine::catalog::Filter, &Catalog) -> String) -> Snapshot {
    let raw = lightcraft_engine::filter_chips(&session.filter, &session.catalog);
    snapshot_from(session, &raw, &mut localize)
}

/// Build snapshot from an already-computed chip list while the host localizes generated labels.
pub fn snapshot_from(
    session: &Session,
    raw: &[FilterChip],
    mut localize: impl FnMut(&FilterChip, &lightcraft_engine::catalog::Filter, &Catalog) -> String,
) -> Snapshot {
    let chips = raw
        .iter()
        .enumerate()
        .map(|(id, chip)| Chip {
            id,
            label: localize(chip, &session.filter, &session.catalog),
            clear_patch: crate::filterbar::patch_from_json(&chip.clear),
        })
        .collect();
    Snapshot { library: session.library_generation(), chips }
}

/// Validate a chip removal/clear intent and map it to its registered command.
pub fn command(session: &Session, snapshot: &Snapshot, intent: &Intent) -> Result<Command, String> {
    let library = match intent {
        Intent::Remove { library, .. } | Intent::ClearAll { library } => *library,
    };
    if session.library_generation() != snapshot.library || library != snapshot.library {
        return Err("The library changed before the filter-chip action".into());
    }
    Ok(match intent {
        Intent::Remove { id, .. } => {
            let chip = snapshot.chips.iter().find(|chip| chip.id == *id).ok_or("That filter chip is no longer present")?;
            ("library.filter", crate::filterbar::patch_to_json(&chip.clear_patch))
        }
        Intent::ClearAll { .. } => ("library.clearFilter", json!({})),
    })
}

pub fn clears_text(snapshot: &Snapshot, intent: &Intent) -> bool {
    match intent {
        Intent::Remove { id, .. } => snapshot.chips.iter().find(|chip| chip.id == *id).is_some_and(|chip| chip.clear_patch.clears_text()),
        Intent::ClearAll { .. } => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_engine::Session;
    use serde_json::json;

    #[test]
    fn remove_and_clear_map_to_registered_commands_and_reject_a_stale_generation() {
        let mut session = Session::with_demo();
        session.execute("library.filter", &json!({"rating": 4})).unwrap();
        let model = snapshot(&session);
        assert_eq!(model.chips.len(), 1);
        let remove = Intent::Remove { library: model.library, id: 0 };
        assert_eq!(command(&session, &model, &remove).ok(), Some(("library.filter", json!({"rating": 0, "ratingOp": "atLeast"}))));
        assert_eq!(command(&session, &model, &Intent::ClearAll { library: model.library }).ok(), Some(("library.clearFilter", json!({}))));
        assert!(command(&session, &model, &Intent::Remove { library: model.library.wrapping_add(1), id: 0 }).is_err());
        assert!(command(&session, &model, &Intent::Remove { library: model.library, id: 9 }).is_err());
    }
}
