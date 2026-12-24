//! Shared Tool Overlay snapshot validation and command mapping.
use std::sync::Arc;

use lightcraft_engine::Session;
use lightcraft_workspace_api::{
    PhotoRef,
    tool_overlay::{Action, Mode, Options},
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub owner: Option<PhotoRef>,
    pub masking: bool,
    pub mask_pins: bool,
    pub mode: Mode,
}

struct Snapshot {
    state: State,
    library: u64,
    revision: u64,
    active: Option<PhotoRef>,
    view: Arc<Options>,
}

/// Bounded single-snapshot cache for the shared Tool Overlay preference.
#[derive(Default)]
pub struct Cache {
    snapshot: Option<Snapshot>,
}

impl Cache {
    pub fn read(&mut self, s: &Session, state: State) -> Option<Arc<Options>> {
        let active = s.active().map(|id| crate::photos::key(s, id));
        let library = s.library_generation();
        let revision = s.catalog.revision;
        if let Some(owner) = state.owner {
            crate::photos::resolve(s, owner).ok()?;
        }
        if let Some(old) = &self.snapshot
            && old.state == state
            && old.library == library
            && old.revision == revision
            && old.active == active
        {
            return Some(old.view.clone());
        }
        let view = Arc::new(read(s, state)?);
        self.snapshot = Some(Snapshot { state, library, revision, active, view: view.clone() });
        Some(view)
    }
}

/// Uncached read for adapters and tests.
pub fn read(s: &Session, state: State) -> Option<Options> {
    let active = s.active().map(|id| crate::photos::key(s, id));
    if state.owner != active {
        return None;
    }
    if let Some(owner) = state.owner {
        crate::photos::resolve(s, owner).ok()?;
    }
    Some(Options { owner: state.owner, masking: state.masking, mask_pins: state.mask_pins, mode: state.mode })
}

/// Map an explicit pick to the registered view command. The host still checks the current panel
/// and pin state before executing it so a captured row cannot target the other parent.
pub fn commands(s: &Session, action: &Action) -> Result<Vec<Command>, String> {
    let id = crate::photos::resolve(s, action.photo)?;
    if s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    if action.masking && !action.mask_pins {
        return Err("The editing target has changed".into());
    }
    Ok(vec![("view.toolOverlay", json!({"mode": action.mode.name()}))])
}
