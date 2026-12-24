//! Session adapter for the Craftone photo workspace.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use lightcraft_engine::{
    Session,
    activity::TaskInfo,
    catalog::{Flag, RatingOp},
};
use lightcraft_workspace_api::{
    FilterKey, QuickFilter, Status,
    activity::{Cancel, Task, Unit},
};
use serde_json::{Value, json};

pub mod runtime;
pub use runtime::{HostProfile, WorkspaceRuntime};

pub fn task(info: TaskInfo) -> Task {
    use lightcraft_engine::activity::Unit as EngineUnit;
    let unit = match info.unit {
        EngineUnit::Count => Unit::Count,
        EngineUnit::Percent => Unit::Percent,
        EngineUnit::Bytes => Unit::Bytes,
    };
    Task {
        id: info.id,
        label: info.label,
        detail: info.detail,
        unit,
        done: info.done,
        total: info.total,
        waiting: info.waiting,
        age_ms: info.age_ms,
        cancellable: info.cancellable,
        cancelling: info.cancelling,
    }
}

pub fn cancel(session: &mut Session, request: Cancel) -> Result<(), String> {
    if session.library_generation() != request.library {
        return Err("The library changed before cancellation".into());
    }
    session.execute("activity.cancel", &json!({"id":request.id})).map(|_| ()).map_err(|e| e.to_string())
}

/// Capture the task list once for the status line and its SDK popup.
pub fn status(session: &mut Session) -> (Status, Vec<Task>) {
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
    (model, tasks.into_iter().map(task).collect())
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

pub mod catalog_import;
pub mod delivery;
pub mod edit;
pub mod folders;
pub mod host;
pub mod intake;
pub mod jobs;
pub mod keyword_list;
pub mod maintenance;
pub mod menu;
pub mod merge;
pub mod metadata;
pub mod negative;
pub mod photos;
pub mod preview;
pub mod render;
pub mod review;
pub mod saved;
pub mod scan;
pub mod sidebar;
pub mod tools;
pub mod worker;

pub mod lifecycle;
pub mod people;
pub mod places;
pub mod presets;
pub mod printing;
pub mod slides;

pub mod locations;
pub mod print_view;
pub mod tracks;

pub mod map_view;

pub mod tiles;

pub mod curve;

pub mod dialogs;

pub mod denoise;

pub mod optics;

pub mod aidefringe;

pub mod lens_blur;

pub mod mixer;

pub mod grading;

pub mod header;

pub mod white_balance;

pub mod light;

pub mod zones;

pub mod color;

pub mod channel_mixer;

pub mod editor;

pub mod bottombar;
pub mod bursts;
pub mod chips;
pub mod crop;
pub mod detail;
pub mod empty_library;
pub mod filterbar;
pub mod histogram;
pub mod keywords;
pub mod library_problem;
pub mod mask_effects;
pub mod masking;
pub mod notices;
pub mod pixel_values;
pub mod red_eye;
pub mod remove;
pub mod scopes;
pub mod settings;
pub mod strip;
pub mod tool_overlay;
pub mod topbar;
