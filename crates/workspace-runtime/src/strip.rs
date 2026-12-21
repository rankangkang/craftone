//! Tool strip snapshots and registered-command adaptation.

use lightcraft_engine::Session;
use lightcraft_workspace_api::strip::{Action, DockOperation, DockPanel, RightPanel, Snapshot, Target};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

/// Host-owned docking facts shown by the tool strip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub right: RightPanel,
    pub presets: bool,
    pub locked: bool,
}

pub fn snapshot(session: &Session, state: State) -> Snapshot {
    Snapshot {
        library: session.library_generation(),
        has_photo: session.active().is_some(),
        right: state.right,
        presets: state.presets,
        locked: state.locked,
    }
}

fn check_library(session: &Session, snapshot: &Snapshot) -> Result<(), String> {
    if session.library_generation() != snapshot.library { Err("The library changed before the tool strip action".into()) } else { Ok(()) }
}

fn panel_command(target: Target) -> &'static str {
    match target {
        Target::Presets => "panel.presets",
        Target::Edit => "panel.edit",
        Target::Crop => "panel.crop",
        Target::Remove => "panel.remove",
        Target::Masking => "panel.masking",
        Target::RedEye => "panel.redeye",
        Target::Versions => "panel.versions",
        Target::Activity => "panel.activity",
        Target::Keywords => "panel.keywords",
        Target::Info => "panel.info",
    }
}

/// Validate one typed tool-strip intent and map it to an existing registered command.
pub fn command(session: &Session, snapshot: &Snapshot, action: &Action) -> Result<Command, String> {
    check_library(session, snapshot)?;
    Ok(match action {
        Action::Open(target) => {
            if !snapshot.target_enabled(*target) {
                return Err("Select a photo to open this panel".into());
            }
            (panel_command(*target), json!({}))
        }
        Action::About => ("app.about", json!({})),
        Action::Dock(dock) => {
            let menu = snapshot.dock_menu(dock.panel);
            if !menu.open {
                return Err("That panel is not open".into());
            }
            if snapshot.locked {
                return Err("Unlock the workspace to close panels".into());
            }
            match dock.operation {
                DockOperation::Close => ("ui.dock", json!({"operation": "close", "panel": dock.panel.id()})),
                DockOperation::Move => {
                    if dock.target != Some(menu.target) || !menu.target_open {
                        return Err("Move to a panel group that is already open".into());
                    }
                    ("ui.dock", json!({"operation": "move", "panel": dock.panel.id(), "target": menu.target.id(), "zone": "center"}))
                }
            }
        }
    })
}

pub fn dock_action(panel: DockPanel, operation: DockOperation, target: Option<DockPanel>) -> Action {
    Action::Dock(lightcraft_workspace_api::strip::DockAction { panel, operation, target })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_engine::Session;
    use lightcraft_workspace_api::strip::DockAction;

    #[test]
    fn snapshot_tracks_photo_panel_and_lock_state() {
        let mut session = Session::new();
        let empty = snapshot(&session, State::default());
        assert!(!empty.has_photo);
        session = Session::with_demo();
        let ready = snapshot(&session, State { right: RightPanel::Edit, presets: true, locked: true });
        assert!(ready.has_photo);
        assert!(ready.top_buttons()[1].active);
    }

    #[test]
    fn panel_and_about_actions_map_to_registered_commands() {
        let session = Session::with_demo();
        let snapshot = snapshot(&session, State::default());
        assert_eq!(command(&session, &snapshot, &Action::Open(Target::Crop)).ok(), Some(("panel.crop", json!({}))));
        assert_eq!(command(&session, &snapshot, &Action::Open(Target::Info)).ok(), Some(("panel.info", json!({}))));
        assert_eq!(command(&session, &snapshot, &Action::Open(Target::Activity)).ok(), Some(("panel.activity", json!({}))));
        assert_eq!(command(&session, &snapshot, &Action::About).ok(), Some(("app.about", json!({}))));
    }

    #[test]
    fn dock_actions_validate_open_groups_and_lock_and_reject_stale_libraries() {
        let session = Session::with_demo();
        let open = snapshot(&session, State { right: RightPanel::Edit, presets: true, locked: false });
        assert_eq!(
            command(&session, &open, &Action::Dock(DockAction { panel: DockPanel::Presets, operation: DockOperation::Close, target: None })).ok(),
            Some(("ui.dock", json!({"operation": "close", "panel": "presets"})))
        );
        assert_eq!(
            command(
                &session,
                &open,
                &Action::Dock(DockAction { panel: DockPanel::Presets, operation: DockOperation::Move, target: Some(DockPanel::Tools) })
            )
            .ok(),
            Some(("ui.dock", json!({"operation": "move", "panel": "presets", "target": "tools", "zone": "center"})))
        );
        let locked = snapshot(&session, State { right: RightPanel::Edit, presets: true, locked: true });
        assert!(
            command(&session, &locked, &Action::Dock(DockAction { panel: DockPanel::Tools, operation: DockOperation::Close, target: None })).is_err()
        );
        let mut stale = open;
        stale.library = stale.library.wrapping_add(1);
        assert!(command(&session, &stale, &Action::About).is_err());
    }
}
