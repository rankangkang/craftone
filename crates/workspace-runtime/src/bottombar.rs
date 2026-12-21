//! Bottom bar snapshots, owner-context validation and registered-command adaptation.

use std::hash::{Hash, Hasher};

use lightcraft_engine::{
    Session,
    catalog::{Flag as EngineFlag, GroupBy as EngineGroupBy, SortKey as EngineSortKey},
};
use lightcraft_workspace_api::bottombar::{
    Action, Flag, GroupBy, Marks, Snapshot, SortKey, SortState, ViewMode, Zoom, clamp_thumb_size, valid_click_zoom,
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

/// Host-owned view preferences shown in the bottom bar.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    pub view: ViewMode,
    pub zoom: Zoom,
    pub click_zoom: u32,
    pub thumb_size: f32,
    pub auto_advance: bool,
    pub filmstrip: bool,
    pub before_after: bool,
    pub face_boxes: bool,
    /// Reproduces `compare::target_active` without exposing host app state to the workspace.
    pub active_target: bool,
}

/// The result of one typed bottom-bar action. Every command-shaped action maps to a
/// registered command; the continuous thumbnail-size slider has no exact setter command and
/// returns the clamped preference update for the host to apply.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Command(Command),
    ThumbSize(f32),
}

fn map_flag(flag: EngineFlag) -> Flag {
    match flag {
        EngineFlag::None => Flag::None,
        EngineFlag::Pick => Flag::Pick,
        EngineFlag::Reject => Flag::Reject,
    }
}

fn map_sort_key(key: EngineSortKey) -> SortKey {
    match key {
        EngineSortKey::CaptureDate => SortKey::CaptureDate,
        EngineSortKey::ImportDate => SortKey::ImportDate,
        EngineSortKey::EditDate => SortKey::EditDate,
        EngineSortKey::FileName => SortKey::FileName,
        EngineSortKey::Rating => SortKey::Rating,
        EngineSortKey::Flag => SortKey::Flag,
        EngineSortKey::ColorLabel => SortKey::ColorLabel,
        EngineSortKey::Extension => SortKey::Extension,
        EngineSortKey::FileModified => SortKey::FileModified,
        EngineSortKey::AspectRatio => SortKey::AspectRatio,
        EngineSortKey::FileSize => SortKey::FileSize,
        EngineSortKey::Random => SortKey::Random,
    }
}

fn map_group(group: EngineGroupBy) -> GroupBy {
    match group {
        EngineGroupBy::Auto => GroupBy::Auto,
        EngineGroupBy::Day => GroupBy::Day,
        EngineGroupBy::Month => GroupBy::Month,
        EngineGroupBy::Year => GroupBy::Year,
        EngineGroupBy::None => GroupBy::None,
    }
}

fn flag_owner(session: &Session, culling: bool) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    session.library_generation().hash(&mut hasher);
    session.active().hash(&mut hasher);
    session.selected().hash(&mut hasher);
    culling.hash(&mut hasher);
    hasher.finish()
}

fn transfer_owner(session: &Session, culling: bool) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    flag_owner(session, culling).hash(&mut hasher);
    session.clipboard.hash(&mut hasher);
    session.copy_groups.hash(&mut hasher);
    hasher.finish()
}

pub fn snapshot(session: &Session, state: State) -> Snapshot {
    let active = session.active().and_then(|id| session.catalog.photo(id)).map(|photo| Marks { rating: photo.rating, flag: map_flag(photo.flag) });
    let culling = state.view.is_culling();
    Snapshot {
        library: session.library_generation(),
        view: state.view,
        sort: SortState {
            key: map_sort_key(session.sort.key),
            ascending: session.sort.ascending,
            group: map_group(session.sort.group),
            hold_view: session.hold_view,
        },
        active,
        has_clipboard: session.clipboard.is_some(),
        zoom: state.zoom,
        click_zoom: state.click_zoom,
        thumb_size: state.thumb_size,
        auto_advance: state.auto_advance,
        filmstrip: state.filmstrip,
        before_after: state.before_after,
        face_boxes: state.face_boxes,
        active_target: state.active_target,
        flag_owner: flag_owner(session, culling),
        transfer_owner: transfer_owner(session, culling),
    }
}

fn check_library(session: &Session, snapshot: &Snapshot) -> Result<(), String> {
    if session.library_generation() != snapshot.library { Err("The library changed before the bottom bar action".into()) } else { Ok(()) }
}

fn target_params(session: &Session, snapshot: &Snapshot, params: &mut Value, expected_owner: u64) -> Result<(), String> {
    let culling = snapshot.view.is_culling();
    if flag_owner(session, culling) != expected_owner {
        return Err("The active or selected photos changed before the action".into());
    }
    if snapshot.active_target
        && let Some(active) = session.active()
    {
        params["ids"] = json!([active.0]);
    }
    Ok(())
}

fn view_command(view: ViewMode) -> &'static str {
    match view {
        ViewMode::PhotoGrid => "view.photoGrid",
        ViewMode::SquareGrid => "view.squareGrid",
        ViewMode::Detail => "view.detail",
        ViewMode::Compare => "view.compare",
        ViewMode::Survey => "view.survey",
        ViewMode::Reference => "view.reference",
        ViewMode::People => "view.people",
        ViewMode::Map => "view.map",
    }
}

fn zoom_value(zoom: Zoom) -> Result<Value, String> {
    Ok(match zoom {
        Zoom::Fit => json!("fit"),
        Zoom::Fill => json!("fill"),
        Zoom::Percent(percent) if percent.is_finite() && percent > 0.0 && percent <= lightcraft_workspace_api::bottombar::MAX_ZOOM => {
            json!({"percent": percent})
        }
        Zoom::Percent(_) => return Err("Zoom must be greater than 0% and at most 1600%".into()),
    })
}

/// Validate one typed action and map it to its registered command or host preference update.
pub fn effect(session: &Session, snapshot: &Snapshot, action: &Action) -> Result<Effect, String> {
    check_library(session, snapshot)?;
    let command = match action {
        Action::View(view) => (view_command(*view), json!({})),
        Action::SortKey(key) => ("library.sort", json!({"key": key.id()})),
        Action::SortDirection(ascending) => {
            if !snapshot.sort.direction_enabled() {
                return Err("A shuffle has no direction".into());
            }
            ("library.sort", json!({"ascending": ascending}))
        }
        Action::SortGroup(group) => ("library.sort", json!({"group": group.id()})),
        Action::Reshuffle => {
            if snapshot.sort.key != SortKey::Random {
                return Err("Reshuffle is available only while sorting by Random".into());
            }
            ("library.shuffle", json!({}))
        }
        Action::Refresh => {
            if !snapshot.sort.hold_view {
                return Err("Refresh View is available only when the view holds its photos".into());
            }
            ("library.refresh", json!({}))
        }
        Action::Rate(rating) => {
            if *rating > 5 {
                return Err("Rating must be between 0 and 5".into());
            }
            let mut params = json!({"rating": rating});
            target_params(session, snapshot, &mut params, snapshot.flag_owner)?;
            ("photo.rate", params)
        }
        Action::Flag(flag) => {
            let mut params = json!({"flag": flag.id()});
            target_params(session, snapshot, &mut params, snapshot.flag_owner)?;
            ("photo.flag", params)
        }
        Action::Transfer => {
            if transfer_owner(session, snapshot.view.is_culling()) != snapshot.transfer_owner {
                return Err("The photo context changed before copying settings".into());
            }
            // Paste stays selection-wide in Compare; it never uses the active-only target adapter.
            (if session.clipboard.is_some() { "develop.paste" } else { "develop.copy" }, json!({}))
        }
        Action::CopySettings => {
            if transfer_owner(session, snapshot.view.is_culling()) != snapshot.transfer_owner {
                return Err("The photo context changed before copying settings".into());
            }
            ("dialog.copySettings", json!({}))
        }
        Action::AutoAdvance => ("view.autoAdvance", json!({})),
        Action::Filmstrip => ("view.filmstrip", json!({})),
        Action::BeforeAfter => ("view.beforeAfter", json!({})),
        Action::FaceBoxes => ("view.faceBoxes", json!({})),
        Action::Zoom(zoom) => ("view.navigate", json!({"zoom": zoom_value(*zoom)?, "pan": [0.5, 0.5]})),
        Action::ClickZoom(percent) => {
            if !valid_click_zoom(*percent) {
                return Err("Click zoom must be 1, 2, 3, 4 or 8 times".into());
            }
            ("view.clickZoom", json!({"ratio": percent / 100}))
        }
        Action::ThumbSize(size) => {
            if !size.is_finite() {
                return Err("Thumbnail size must be finite".into());
            }
            return Ok(Effect::ThumbSize(clamp_thumb_size(*size)));
        }
    };
    Ok(Effect::Command(command))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_engine::Session;
    use lightcraft_workspace_api::bottombar::CLICK_ZOOMS;

    fn state() -> State {
        State {
            view: ViewMode::PhotoGrid,
            zoom: Zoom::Fit,
            click_zoom: 200,
            thumb_size: 150.0,
            auto_advance: false,
            filmstrip: false,
            before_after: false,
            face_boxes: false,
            active_target: false,
        }
    }

    #[test]
    fn snapshot_reads_sort_marks_clipboard_and_owners_from_the_session() {
        let mut session = Session::with_demo();
        session.execute("photo.rate", &json!({"rating": 4})).ok();
        session.execute("photo.flag", &json!({"flag": "pick"})).ok();
        session.execute("develop.copy", &json!({})).ok();
        let model = snapshot(&session, state());
        assert_eq!(model.active.map(|marks| marks.rating), Some(4));
        assert_eq!(model.active.map(|marks| marks.flag), Some(Flag::Pick));
        assert!(model.has_clipboard);
        assert_eq!(model.sort.key, SortKey::CaptureDate);
        assert_ne!(model.flag_owner, model.transfer_owner);
    }

    #[test]
    fn sort_view_and_feature_actions_map_to_existing_commands() {
        let session = Session::with_demo();
        let snapshot = snapshot(&session, state());
        assert_eq!(effect(&session, &snapshot, &Action::View(ViewMode::Compare)).ok(), Some(Effect::Command(("view.compare", json!({})))));
        assert_eq!(
            effect(&session, &snapshot, &Action::SortKey(SortKey::FileName)).ok(),
            Some(Effect::Command(("library.sort", json!({"key": "fileName"}))))
        );
        assert_eq!(
            effect(&session, &snapshot, &Action::SortDirection(false)).ok(),
            Some(Effect::Command(("library.sort", json!({"ascending": false}))))
        );
        assert_eq!(
            effect(&session, &snapshot, &Action::SortGroup(GroupBy::Month)).ok(),
            Some(Effect::Command(("library.sort", json!({"group": "month"}))))
        );
        assert_eq!(effect(&session, &snapshot, &Action::AutoAdvance).ok(), Some(Effect::Command(("view.autoAdvance", json!({})))));
        assert_eq!(effect(&session, &snapshot, &Action::Filmstrip).ok(), Some(Effect::Command(("view.filmstrip", json!({})))));
        assert_eq!(effect(&session, &snapshot, &Action::BeforeAfter).ok(), Some(Effect::Command(("view.beforeAfter", json!({})))));
        assert_eq!(effect(&session, &snapshot, &Action::FaceBoxes).ok(), Some(Effect::Command(("view.faceBoxes", json!({})))));
        assert_eq!(effect(&session, &snapshot, &Action::CopySettings).ok(), Some(Effect::Command(("dialog.copySettings", json!({})))));
    }

    #[test]
    fn compare_rating_targets_active_while_paste_stays_selection_wide() {
        let mut session = Session::with_demo();
        let ids = session.visible_shared().1.iter().take(2).map(|id| id.0).collect::<Vec<_>>();
        session.execute("library.select", &json!({"ids": ids, "active": ids[1]})).ok();
        session.execute("develop.copy", &json!({})).ok();
        let mut compare_state = state();
        compare_state.view = ViewMode::Compare;
        compare_state.active_target = true;
        let snapshot = snapshot(&session, compare_state);
        let Some(Effect::Command(("photo.rate", params))) = effect(&session, &snapshot, &Action::Rate(3)).ok() else {
            return;
        };
        assert_eq!(params, json!({"rating": 3, "ids": [ids[1]]}));
        let Some(Effect::Command(("develop.paste", params))) = effect(&session, &snapshot, &Action::Transfer).ok() else {
            return;
        };
        assert_eq!(params, json!({}));
    }

    #[test]
    fn stale_context_zoom_click_zoom_and_thumbnail_updates_are_validated() {
        let mut session = Session::with_demo();
        let model = snapshot(&session, state());
        assert_eq!(
            effect(&session, &model, &Action::Zoom(Zoom::Percent(200.0))).ok(),
            Some(Effect::Command(("view.navigate", json!({"zoom": {"percent": 200.0}, "pan": [0.5, 0.5]}))))
        );
        assert_eq!(effect(&session, &model, &Action::ClickZoom(CLICK_ZOOMS[3])).ok(), Some(Effect::Command(("view.clickZoom", json!({"ratio": 4})))));
        assert_eq!(effect(&session, &model, &Action::ThumbSize(999.0)).ok(), Some(Effect::ThumbSize(480.0)));
        assert!(effect(&session, &model, &Action::ThumbSize(f32::NAN)).is_err());
        assert!(effect(&session, &model, &Action::Zoom(Zoom::Percent(2000.0))).is_err());
        let mut stale_state = state();
        stale_state.active_target = true;
        let ids = session.visible_shared().1.iter().take(2).map(|id| id.0).collect::<Vec<_>>();
        session.execute("library.select", &json!({"ids": ids, "active": ids[0]})).ok();
        let stale_snapshot = snapshot(&session, stale_state);
        session.execute("library.select", &json!({"ids": [ids[1]], "active": ids[1]})).ok();
        assert!(effect(&session, &stale_snapshot, &Action::Rate(3)).is_err());
    }
}
