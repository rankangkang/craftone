//! Session adapter for the Craftone photo workspace.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use lightcraft_engine::{
    Session,
    activity::TaskInfo,
    catalog::{Flag, RatingOp},
};
use lightcraft_workspace_api::{FilterKey, QuickFilter, Status};
use serde_json::{Value, json};

/// The existing activity popover still draws the task rows. Take its snapshot only once.
pub fn status(session: &mut Session) -> (Status, Vec<TaskInfo>) {
    let selected = session.selection.ids.len();
    let tasks = session.activity.list();
    let model = Status {
        selected,
        visible: session.visible_shared().1.len(),
        filtered_total: if session.filter == Default::default() { None } else { session.source_total() },
        dimensions: session.active().and_then(|id| session.catalog.photo(id)).map(|p| [p.width, p.height]),
        syncing: selected > 1 && session.auto_sync,
        has_tasks: !tasks.is_empty(),
    };
    (model, tasks)
}

pub fn quick_filters(session: &Session) -> [FilterKey; 3] {
    let f = &session.filter;
    [
        FilterKey { filter: QuickFilter::Picks, selected: f.flag == Some(Flag::Pick) },
        FilterKey { filter: QuickFilter::FourOrMore, selected: f.rating == 4 && f.rating_op == RatingOp::AtLeast },
        FilterKey { filter: QuickFilter::Unrated, selected: f.rating == 0 && f.rating_op == RatingOp::Exactly },
    ]
}

/// The host dispatches this through its normal library.filter route once, including
/// the existing follow-selection behaviour for a change to the visible results.
pub fn toggle_filter(key: FilterKey) -> Value {
    match key.filter {
        QuickFilter::Picks => json!({"flag":if key.selected {None} else {Some("pick")},"flags":[]}),
        QuickFilter::FourOrMore => json!({"rating":if key.selected {0} else {4},"ratingOp":"atLeast"}),
        QuickFilter::Unrated => json!({"rating":0,"ratingOp":if key.selected {"atLeast"} else {"exactly"}}),
    }
}

pub mod edit;
pub mod menu;
pub mod metadata;
pub mod photos;
pub mod preview;
pub mod review;
pub mod saved;
pub mod tools;
