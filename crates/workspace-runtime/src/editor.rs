//! Editor entry rows (Curve, Color Mixer, Color Grading) and active-target validation.
use lightcraft_engine::{Session, catalog::PhotoId};
use lightcraft_workspace_api::{
    PhotoRef,
    editor::{Action, Editor, Row},
};
use serde_json::Value;

pub type Command = (&'static str, Value);

/// Host-owned placement state for one editor entry row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub open: bool,
    pub side: bool,
    pub dockable: bool,
}

/// Build one editor entry row from the current photo and host placement state.
pub fn read(s: &Session, photo: PhotoRef, editor: Editor, state: State) -> Option<Row> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let settings = s.develop_of(id)?;
    let bw = editor == Editor::Mixer && crate::mixer::is_bw(&settings);
    Some(Row { photo, editor, bw, open: state.open, side: state.side, dockable: state.dockable })
}

fn active_photo(s: &Session, photo: PhotoRef) -> Result<PhotoId, String> {
    let id = crate::photos::resolve(s, photo)?;
    if s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    Ok(id)
}

/// Editor rows only change host placement; the photo must still be the active target.
pub fn command(s: &Session, action: &Action) -> Result<Option<Command>, String> {
    let photo = match action {
        Action::Toggle { photo, .. } | Action::ToggleDock { photo, .. } => *photo,
    };
    active_photo(s, photo)?;
    Ok(None)
}
