//! Bursts display model, drag targets and pure drop placement.
use std::collections::HashMap;
use std::sync::Arc;

/// The bursts shown, by the view's generation (which follows every catalog change).
pub type Shown = Arc<Vec<(u32, Vec<u64>)>>;

/// Every burst of the library: its number -> its photos, pick first.
pub type All = Arc<HashMap<u32, Vec<u64>>>;

/// A target slot after every photo of the burst, including those out of view.
pub const LAST: usize = usize::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    None,
    Pick,
    Reject,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    None,
    Selected,
    Active,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhotoInfo {
    pub id: u64,
    pub file_name: String,
    pub pick: bool,
    pub flag: Flag,
    pub selection: Selection,
    pub focus: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Burst { group: u32, slot: usize, before: bool },
    New,
    Nowhere,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destination {
    Burst { group: u32, index: Option<usize> },
    New,
    Nowhere,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hint {
    RunOne,
    RunMany,
    Merge,
    MakePick,
    PutFirst,
    MoveHere,
    MoveToBurst,
    NewBurst,
    OutOfBurst,
}

impl Hint {
    pub const fn text(self) -> &'static str {
        match self {
            Self::RunOne => "Run Assisted Culling on it first",
            Self::RunMany => "Run Assisted Culling on these photos first",
            Self::Merge => "Merge into this burst",
            Self::MakePick => "Make it the pick",
            Self::PutFirst => "Put first: the first is the pick",
            Self::MoveHere => "Move here",
            Self::MoveToBurst => "Move to this burst",
            Self::NewBurst => "New burst",
            Self::OutOfBurst => "Take out of its burst",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub destination: Destination,
    pub hint: Hint,
    pub refused: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drag {
    pub ids: Vec<u64>,
    pub scored: bool,
    pub from_group: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Select(u64),
    StartDrag(Vec<u64>),
    Drop { ids: Vec<u64>, target: Target },
    EndDrag,
}

/// Resolve where a drop under the pointer would put the dragged photos, with the hint it shows.
pub fn plan(all: &All, shown: &Shown, ids: &[u64], from_group: Option<u32>, scored: bool, target: Target) -> Plan {
    if !scored {
        return Plan { destination: Destination::Nowhere, hint: if ids.len() == 1 { Hint::RunOne } else { Hint::RunMany }, refused: true };
    }
    let (destination, hint) = match target {
        Target::Burst { group, slot, before } => {
            let members = shown.iter().find(|(n, _)| *n == group).map(|(_, m)| m.as_slice()).unwrap_or(&[]);
            let rest: Vec<u64> = all.get(&group).map(|m| m.iter().copied().filter(|p| !ids.contains(p)).collect()).unwrap_or_default();
            let at = |m: &u64| rest.iter().position(|p| p == m);
            let next = members.get(slot..).and_then(|after| after.iter().find(|m| !ids.contains(m)));
            let index = if slot == LAST {
                rest.len()
            } else if let Some(i) = next.filter(|_| before).and_then(at) {
                i
            } else {
                members[..slot.min(members.len())]
                    .iter()
                    .rev()
                    .find(|m| !ids.contains(m))
                    .and_then(|m| rest.iter().position(|p| p == m))
                    .map_or(0, |i| i + 1)
            };
            let whole = from_group
                .filter(|n| *n != group)
                .and_then(|n| all.get(&n))
                .is_some_and(|m| m.len() > 1 && m.len() == ids.len() && m.iter().all(|p| ids.contains(p)));
            let hint = if whole {
                Hint::Merge
            } else if index == 0 && slot < members.len() {
                if ids.len() == 1 { Hint::MakePick } else { Hint::PutFirst }
            } else if ids.iter().all(|id| members.contains(id)) {
                Hint::MoveHere
            } else {
                Hint::MoveToBurst
            };
            let index = (index < rest.len()).then_some(index);
            (Destination::Burst { group, index }, hint)
        }
        Target::New => (Destination::New, Hint::NewBurst),
        Target::Nowhere => (Destination::Nowhere, Hint::OutOfBurst),
    };
    Plan { destination, hint, refused: false }
}
