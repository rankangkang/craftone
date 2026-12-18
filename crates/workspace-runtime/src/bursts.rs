//! Burst grouping cache, photo display adaptation and `photo.moveToBurst` command mapping.
use std::collections::{HashMap, HashSet};

use lightcraft_engine::{
    SelectionState, Session,
    catalog::{self, PhotoId},
};
use lightcraft_workspace_api::bursts::{self as api, Action, All, Drag, Flag, PhotoInfo, Selection, Shown, Target};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

/// Bounded per-view cache for the Bursts panel.
#[derive(Default)]
pub struct Cache {
    shown: Option<(u64, Shown)>,
    all: Option<(u64, All)>,
}

impl Cache {
    /// The shown bursts and the whole-library index, both reused for the same view generation.
    pub fn read(&mut self, s: &mut Session) -> (Shown, All) {
        let (generation, ids) = s.visible_shared();
        if let (Some((sg, shown)), Some((ag, all))) = (&self.shown, &self.all)
            && *sg == generation
            && *ag == generation
        {
            return (shown.clone(), all.clone());
        }
        let cat = &s.catalog;
        let mut anchors: Vec<PhotoId> = Vec::with_capacity(ids.len());
        for id in ids.iter() {
            anchors.push(*id);
            if let Some(st) = cat.stack_of(*id) {
                anchors.extend(st.photos.iter().copied().filter(|p| p != id));
            }
        }
        let scope: HashSet<PhotoId> = anchors.iter().copied().collect();
        let shown: Shown = std::sync::Arc::new(
            cat.bursts_among(&anchors, Some(&scope)).into_iter().map(|(g, photos)| (g, photos.into_iter().map(|p| p.0).collect())).collect(),
        );
        let all: All = std::sync::Arc::new(
            cat.burst_index().into_iter().map(|(g, photos)| (g, photos.into_iter().map(|p| p.0).collect())).collect::<HashMap<_, _>>(),
        );
        self.shown = Some((generation, shown.clone()));
        self.all = Some((generation, all.clone()));
        (shown, all)
    }
}

fn flag(flag: catalog::Flag) -> Flag {
    match flag {
        catalog::Flag::None => Flag::None,
        catalog::Flag::Pick => Flag::Pick,
        catalog::Flag::Reject => Flag::Reject,
    }
}

fn selection(state: SelectionState) -> Selection {
    match state {
        SelectionState::NotSelected => Selection::None,
        SelectionState::Selected => Selection::Selected,
        SelectionState::Active => Selection::Active,
    }
}

/// What one burst cell shows, read from the session at paint time so selection changes need not
/// rebuild the grouping cache.
pub fn photo(s: &Session, id: u64) -> Option<PhotoInfo> {
    let photo = s.catalog.photo(PhotoId(id))?;
    Some(PhotoInfo {
        id,
        file_name: photo.file_name.clone(),
        pick: photo.analysis.is_some_and(|a| a.best),
        flag: flag(photo.flag),
        selection: selection(s.selection.state_of(PhotoId(id))),
        focus: photo.analysis.map(|a| a.sharpness.round() as i32).unwrap_or_default(),
    })
}

/// The host's dragged photos expressed as the Bursts view's pure drag state.
pub fn drag(s: &Session, ids: &[u64]) -> Drag {
    let scored = ids.iter().all(|id| s.catalog.photo(PhotoId(*id)).is_some_and(|p| p.analysis.is_some()));
    let from_group = ids.first().and_then(|id| s.catalog.photo(PhotoId(*id))).and_then(|p| p.analysis).and_then(|a| a.group);
    Drag { ids: ids.to_vec(), scored, from_group }
}

/// The pure drop plan for the current session's dragged photos.
pub fn drop_plan(s: &Session, all: &All, shown: &Shown, ids: &[u64], target: Target) -> Result<api::Plan, String> {
    if ids.is_empty() {
        return Err("No photo selected".into());
    }
    for id in ids {
        if s.catalog.photo(PhotoId(*id)).is_none() {
            return Err("The photo changed before the drop".into());
        }
    }
    let scored = ids.iter().all(|id| s.catalog.photo(PhotoId(*id)).is_some_and(|p| p.analysis.is_some()));
    let from_group = ids.first().and_then(|id| s.catalog.photo(PhotoId(*id))).and_then(|p| p.analysis).and_then(|a| a.group);
    Ok(api::plan(all, shown, ids, from_group, scored, target))
}

/// Map a typed Bursts action to its registered command.
pub fn commands(s: &Session, action: &Action, all: &All, shown: &Shown) -> Result<Vec<Command>, String> {
    match action {
        Action::Select(id) => {
            if s.catalog.photo(PhotoId(*id)).is_none() {
                return Err("The photo changed before the command".into());
            }
            Ok(vec![("library.select", json!({"ids": [id]}))])
        }
        Action::StartDrag(_) | Action::EndDrag => Ok(Vec::new()),
        Action::Drop { ids, target } => {
            let plan = drop_plan(s, all, shown, ids, *target)?;
            if plan.refused {
                return Err("Only photos Assisted Culling scored can be in a burst: run Photo → Assisted Culling… on them first".into());
            }
            let mut params = json!({"ids": ids});
            match plan.destination {
                api::Destination::Burst { group, index } => {
                    params["burst"] = json!(group);
                    params["index"] = match index {
                        Some(index) => json!(index),
                        None => Value::Null,
                    };
                }
                api::Destination::New => params["burst"] = json!("new"),
                api::Destination::Nowhere => params["burst"] = Value::Null,
            }
            Ok(vec![("photo.moveToBurst", params)])
        }
    }
}
