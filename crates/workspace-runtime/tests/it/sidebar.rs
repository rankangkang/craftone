//! Sidebar snapshots, registered-command mapping and library-generation ownership.
use lightcraft_engine::{
    LibrarySource, Session,
    catalog::{Flag, Op, Photo, PhotoId, Source},
};
use lightcraft_workspace_api::sidebar::{KeywordMenuAction, SourceCounts, SourceKind, keyword_tip};
use lightcraft_workspace_runtime::sidebar::{self as runtime, KeywordPlan};
use serde_json::{Value, json};

fn add(session: &mut Session, flag: Flag, deleted: bool, local: bool, captured: Option<&str>, keywords: &[&str]) -> PhotoId {
    let id = session.catalog.alloc_photo_id();
    let mut photo = Photo::new(id, Source::Demo { scene: id.0 as u32 }, &format!("Sidebar {}.jpg", id.0), "JPEG", 8, 6, "2026-01-01T00:00:00Z");
    photo.flag = flag;
    photo.deleted = deleted;
    photo.local = local;
    photo.captured = captured.map(str::to_owned);
    photo.meta.keywords = keywords.iter().map(|keyword| (*keyword).to_owned()).collect();
    session.commit("Sidebar fixture", Op::AddPhoto { photo: Box::new(photo) }).unwrap();
    id
}

fn sidebar_session() -> (Session, PhotoId, PhotoId, PhotoId) {
    let mut session = Session::new();
    let first = add(&mut session, Flag::Pick, false, false, Some("2026-04-02T10:00:00Z"), &["Places|Harbour", "Keep-1"]);
    let second = add(&mut session, Flag::None, false, false, Some("2026-03-14T10:00:00Z"), &["Places|Harbour|Night", "Keep-2"]);
    let third = add(&mut session, Flag::None, false, false, Some("2025-03-14T10:00:00Z"), &["Keep-1"]);
    add(&mut session, Flag::Pick, true, false, Some("2025-03-14T10:00:00Z"), &["Deleted"]);
    add(&mut session, Flag::Pick, false, true, Some("2024-02-20T10:00:00Z"), &["Local"]);
    (session, first, second, third)
}

#[test]
fn library_sources_snapshot_counts_selection_and_registered_commands_follow_the_session() {
    let (mut session, _, _, _) = sidebar_session();
    let counts = runtime::library_counts(&session.catalog);
    assert_eq!(counts, SourceCounts { total: 3, picks: 1, deleted: 1, missing: 0 });

    let with_missing = SourceCounts { missing: 2, ..counts };
    let snapshot = runtime::sources(&session, with_missing, true);
    assert_eq!(snapshot.library, session.library_generation());
    assert_eq!(snapshot.selected, Some(SourceKind::All));
    assert_eq!(
        snapshot.rows.iter().map(|row| row.kind).collect::<Vec<_>>(),
        [SourceKind::All, SourceKind::RecentlyAdded, SourceKind::Picks, SourceKind::Missing, SourceKind::RecentlyDeleted,]
    );
    assert_eq!(snapshot.count(SourceKind::All), Some(3));
    assert_eq!(snapshot.count(SourceKind::Picks), Some(1));
    assert_eq!(snapshot.count(SourceKind::Missing), Some(2));
    assert_eq!(snapshot.count(SourceKind::RecentlyDeleted), Some(1));
    assert!(!snapshot.shows_kde_note(), "the KDE note belongs only to the open Missing Photos source");

    session.source = LibrarySource::Missing;
    let selected = runtime::sources(&session, SourceCounts { missing: 0, ..counts }, true);
    assert_eq!(selected.selected, Some(SourceKind::Missing));
    assert_eq!(selected.count(SourceKind::Missing), Some(0), "the active source stays listed");
    assert!(!selected.shows_kde_note());
    let kde = runtime::sources(&session, with_missing, true);
    assert!(kde.shows_kde_note());
    assert!(!runtime::sources(&session, with_missing, false).shows_kde_note());

    session.source = LibrarySource::RecentlyDeleted;
    let without_missing = runtime::sources(&session, counts, false);
    assert!(!without_missing.rows.iter().any(|row| row.kind == SourceKind::Missing));
    for (kind, expected) in [
        (SourceKind::All, LibrarySource::All),
        (SourceKind::RecentlyAdded, LibrarySource::RecentlyAdded),
        (SourceKind::Picks, LibrarySource::Picks),
        (SourceKind::Missing, LibrarySource::Missing),
        (SourceKind::RecentlyDeleted, LibrarySource::RecentlyDeleted),
    ] {
        let (command, params) = runtime::source_command(&session, &without_missing, kind).unwrap();
        assert_eq!(command, "library.source");
        assert_eq!(params, json!({"kind": kind.id()}));
        session.execute(command, &params).unwrap();
        assert_eq!(session.source, expected);
    }

    assert!(runtime::is_kde_session_mount("/run/user/1000/kio-fuse-ABC123/smb/nas/photo.jpg"));
    assert!(!runtime::is_kde_session_mount("/mnt/nas/kio-fuse-ABC123/photo.jpg"));
    assert!(!runtime::is_kde_session_mount("/run/user/test/kio-fuse-ABC123/photo.jpg"));
    let gone = ["/a".to_owned(), "/b".to_owned(), "/c".to_owned()];
    let listed = ["/b".to_owned(), "/c".to_owned()];
    assert_eq!(runtime::still_listed(&gone, &listed), ["/b", "/c"]);
}

#[test]
fn date_tree_selection_and_clear_commands_preserve_source_and_history() {
    let (mut session, _, _, _) = sidebar_session();
    let groups = session.catalog.date_groups();
    assert_eq!(groups.iter().map(|group| group.year.as_str()).collect::<Vec<_>>(), ["2026", "2025"]);
    assert_eq!(groups.iter().map(|group| group.count).collect::<Vec<_>>(), [2, 1]);
    let model = runtime::date_groups(&groups);
    assert_eq!(model[0].months, vec![("2026-04".into(), 1), ("2026-03".into(), 1)]);
    assert_eq!(model[0].days, vec![("2026-04-02".into(), 1), ("2026-03-14".into(), 1)]);

    let snapshot = runtime::dates(&session, model);
    assert_eq!(snapshot.library, session.library_generation());
    assert_eq!(snapshot.selected, None);
    assert!(snapshot.contains("2026-03-14"));
    assert!(!snapshot.contains("2024"));
    assert!(runtime::browse_all_command(&session, true).is_none(), "All Photos is already shown");
    assert!(runtime::browse_all_command(&session, false).is_none());

    session.source = LibrarySource::RecentlyDeleted;
    let browse = runtime::browse_all_command(&session, true).unwrap();
    assert_eq!(browse, ("library.source", json!({"kind": "all"})));
    let commands = runtime::date_commands(&session, &snapshot, "2026-03").unwrap();
    assert_eq!(commands, vec![("library.source", json!({"kind": "all"})), ("library.filter", json!({"date": "2026-03"})),]);
    let commits = session.commits();
    for (command, params) in commands {
        session.execute(command, &params).unwrap();
    }
    assert_eq!(session.source, LibrarySource::All);
    assert_eq!(session.filter.date.as_deref(), Some("2026-03"));
    assert_eq!(session.commits(), commits, "date browsing never edits photos or history");

    let album = session.execute("album.create", &json!({"name": "Date fixture"})).unwrap()["id"].as_u64().unwrap();
    session.execute("library.source", &json!({"kind": "album", "id": album})).unwrap();
    session.execute("library.filter", &json!({"date": "2026-03"})).unwrap();
    let selected = runtime::dates(&session, runtime::date_groups(&session.catalog.date_groups()));
    assert_eq!(selected.selected.as_deref(), Some("2026-03"));
    let clear = runtime::date_commands(&session, &selected, "2026-03").unwrap();
    assert_eq!(clear, vec![("library.filter", json!({"date": Value::Null}))]);
    for (command, params) in clear {
        session.execute(command, &params).unwrap();
    }
    assert!(session.filter.date.is_none());
    assert!(matches!(session.source, LibrarySource::Album(_)), "clearing a date does not reset the source");
    assert!(runtime::date_commands(&session, &selected, "2024").is_err());
}

#[test]
fn keyword_tree_tooltips_selection_and_context_menu_map_to_registered_commands() {
    let (mut session, first, second, _) = sidebar_session();
    let tree = session.catalog.keyword_tree();
    let nodes = runtime::keyword_nodes(&tree);
    let places = nodes.iter().find(|node| node.path == "Places").expect("Places root");
    let harbour = places.children.iter().find(|node| node.path == "Places|Harbour").expect("Harbour child");
    let night = harbour.children.iter().find(|node| node.path == "Places|Harbour|Night").expect("Night leaf");
    assert_eq!((places.count, harbour.count, night.count), (2, 2, 1));
    assert!(night.children.is_empty());

    let tip = keyword_tip("Places|Harbour\r\nNight", true);
    assert!(!tip.contains(['\r', '\n']));
    assert!(tip.ends_with("(includes the keywords below it)"));

    session.filter.keyword = Some("places|harbour".into());
    let snapshot = runtime::keywords(&session, nodes.clone());
    assert_eq!(snapshot.find("PLACES|HARBOUR"), Some("Places|Harbour"));
    let clear = runtime::keyword_commands(&session, &snapshot, "PLACES|HARBOUR").unwrap();
    assert_eq!(clear, vec![("library.filter", json!({"keyword": Value::Null}))]);
    for (command, params) in clear {
        session.execute(command, &params).unwrap();
    }
    assert!(session.filter.keyword.is_none());

    session.execute("library.source", &json!({"kind": "recentlyDeleted"})).unwrap();
    let snapshot = runtime::keywords(&session, nodes.clone());
    let choose = runtime::keyword_commands(&session, &snapshot, "places|harbour|night").unwrap();
    assert_eq!(choose, vec![("library.source", json!({"kind": "all"})), ("library.filter", json!({"keyword": "Places|Harbour|Night"})),]);
    for (command, params) in choose {
        session.execute(command, &params).unwrap();
    }
    assert_eq!(session.source, LibrarySource::All);
    assert_eq!(session.filter.keyword.as_deref(), Some("Places|Harbour|Night"));
    let visible = session.visible();
    assert!(visible.contains(&second) && !visible.contains(&first), "only the Night photo matches");

    session.execute("library.select", &json!({"ids": [first.0], "active": first.0})).unwrap();
    let snapshot = runtime::keywords(&session, nodes);
    let add = runtime::keyword_menu(&session, &snapshot, &KeywordMenuAction::AddToSelected("PLACES|HARBOUR|NIGHT".into())).unwrap();
    assert_eq!(add, KeywordPlan::Commands(vec![("photo.setMeta", json!({"addKeywords": ["Places|Harbour|Night"]}))]));
    assert_eq!(
        runtime::keyword_menu(&session, &snapshot, &KeywordMenuAction::RemoveFromSelected("Places|Harbour".into())).unwrap(),
        KeywordPlan::Commands(vec![("photo.setMeta", json!({"removeKeywords": ["Places|Harbour"]}))])
    );
    assert_eq!(
        runtime::keyword_menu(&session, &snapshot, &KeywordMenuAction::Rename("places|harbour".into())).unwrap(),
        KeywordPlan::Rename { from: "Places|Harbour".into(), to: "Places|Harbour".into() }
    );
    assert_eq!(
        runtime::keyword_menu(&session, &snapshot, &KeywordMenuAction::Merge("places|harbour".into())).unwrap(),
        KeywordPlan::Merge { from: vec!["Places|Harbour".into()], into: String::new() }
    );
    assert_eq!(
        runtime::keyword_menu(&session, &snapshot, &KeywordMenuAction::Delete("places|harbour".into())).unwrap(),
        KeywordPlan::Commands(vec![("keyword.delete", json!({"keyword": "Places|Harbour"}))])
    );
    assert!(runtime::keyword_menu(&session, &snapshot, &KeywordMenuAction::Delete("No such keyword".into())).is_err());

    let KeywordPlan::Commands(commands) = add else {
        panic!("the add action maps to commands");
    };
    for (command, params) in commands {
        session.execute(command, &params).unwrap();
    }
    assert!(session.catalog.photo(first).unwrap().meta.keywords.iter().any(|keyword| keyword == "Places|Harbour|Night"));

    session.execute("library.select", &json!({"ids": []})).unwrap();
    assert!(runtime::keyword_menu(&session, &snapshot, &KeywordMenuAction::AddToSelected("Places".into())).is_err());
    assert!(runtime::keyword_menu(&session, &snapshot, &KeywordMenuAction::RemoveFromSelected("Places".into())).is_err());
}

#[test]
fn stale_library_generations_cannot_drive_sidebar_commands() {
    let (first, _, _, _) = sidebar_session();
    let (other, _, _, _) = sidebar_session();
    assert_ne!(first.library_generation(), other.library_generation());

    let source = runtime::sources(&first, runtime::library_counts(&first.catalog), false);
    assert!(runtime::source_command(&other, &source, SourceKind::Picks).unwrap_err().contains("library"));

    let dates = runtime::dates(&first, runtime::date_groups(&first.catalog.date_groups()));
    let date_key = dates.groups[0].year.clone();
    assert!(runtime::date_commands(&other, &dates, &date_key).unwrap_err().contains("library"));

    let keywords = runtime::keywords(&first, runtime::keyword_nodes(&first.catalog.keyword_tree()));
    let path = keywords.nodes[0].path.clone();
    assert!(runtime::keyword_commands(&other, &keywords, &path).unwrap_err().contains("library"));
    assert!(runtime::keyword_menu(&other, &keywords, &KeywordMenuAction::Delete(path)).unwrap_err().contains("library"));
}

fn file_photo(session: &mut Session, path: &str, local: bool) -> PhotoId {
    let id = session.catalog.alloc_photo_id();
    let name = path.rsplit('/').next().unwrap_or(path);
    let mut photo = Photo::new(id, Source::File { path: path.into() }, name, "JPEG", 60, 40, "2026-01-01T00:00:00Z");
    photo.local = local;
    session.commit("Sidebar file fixture", Op::AddPhoto { photo: Box::new(photo) }).unwrap();
    id
}

fn album(session: &mut Session, params: Value) -> u64 {
    session.execute("album.create", &params).unwrap()["id"].as_u64().unwrap()
}

// ---------------------------------------------------------------------------------------------
// Albums

struct AlbumFixture {
    session: Session,
    first: PhotoId,
    second: PhotoId,
    third: PhotoId,
    local: u64,
    folder: u64,
    inner: u64,
    alps: u64,
    beach: u64,
    coast: u64,
    archive: u64,
    empty: u64,
    picks: u64,
    broken: u64,
    quick: u64,
}

fn album_fixture() -> AlbumFixture {
    let (mut session, first, second, third) = sidebar_session();
    let local = add(&mut session, Flag::None, false, true, Some("2024-02-20T10:00:00Z"), &[]).0;
    let folder = album(&mut session, json!({"name": "Trips", "folder": true}));
    let inner = album(&mut session, json!({"name": "Europe", "folder": true, "parent": folder}));
    let alps = album(&mut session, json!({"name": "Alps", "parent": inner}));
    let beach = album(&mut session, json!({"name": "Beach"}));
    let coast = album(&mut session, json!({"name": "Coast"}));
    let archive = album(&mut session, json!({"name": "Archive", "folder": true}));
    let referenced = album(&mut session, json!({"name": "Referenced"}));
    let empty = album(&mut session, json!({"name": "Empty"}));
    let picks = session.execute("album.createSmart", &json!({"name": "Picks", "rules": {"flag": "pick"}})).unwrap()["id"].as_u64().unwrap();
    let broken = session
        .execute(
            "album.createSmart",
            &json!({"name": "Broken", "rules": {"ruleSet": {"rules": [{"field": "album", "op": "is", "value": referenced}]}}}),
        )
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    session.execute("album.addPhotos", &json!({"id": alps, "ids": [first.0]})).unwrap();
    session.execute("album.addPhotos", &json!({"id": beach, "ids": [second.0, third.0]})).unwrap();
    session.execute("album.delete", &json!({"id": referenced})).unwrap();
    session.execute("album.toggleTarget", &json!({"ids": [first.0]})).unwrap();
    let quick = session.catalog.quick_collection().unwrap().0;
    AlbumFixture { session, first, second, third, local, folder, inner, alps, beach, coast, archive, empty, picks, broken, quick }
}

fn album_filter_label(_filter: &lightcraft_engine::catalog::Filter, _catalog: &lightcraft_engine::catalog::Catalog) -> String {
    "Flag is Pick".to_string()
}

fn album_problem_line(problem: &lightcraft_engine::catalog::rules::Problem) -> String {
    format!("problem: {}", problem.message)
}

fn album_loop_note(_catalog: &lightcraft_engine::catalog::Catalog, _id: lightcraft_engine::catalog::AlbumId) -> Option<(String, String)> {
    None
}

fn album_smart_title(rules: &str) -> String {
    format!("Smart album: {rules}")
}

fn album_text() -> lightcraft_workspace_runtime::sidebar::albums::AlbumText<'static> {
    lightcraft_workspace_runtime::sidebar::albums::AlbumText {
        filter_label: &album_filter_label,
        problem_line: &album_problem_line,
        loop_note: &album_loop_note,
        smart_title: &album_smart_title,
        fix_heading: "Fix rules:",
    }
}

fn album_counts(session: &Session) -> std::collections::HashMap<lightcraft_engine::catalog::AlbumId, usize> {
    session.catalog.albums().map(|album| (album.id, session.catalog.album_count(album.id))).collect()
}

fn album_problems(
    session: &Session,
) -> std::collections::HashMap<lightcraft_engine::catalog::AlbumId, Vec<lightcraft_engine::catalog::rules::Problem>> {
    session
        .catalog
        .albums()
        .filter_map(|album| {
            let problems = session.catalog.smart_album_problems(album.id);
            (!problems.is_empty()).then_some((album.id, problems))
        })
        .collect()
}

fn album_snapshot(session: &Session) -> lightcraft_workspace_api::sidebar::AlbumSnapshot {
    let text = album_text();
    lightcraft_workspace_runtime::sidebar::albums::snapshot(session, &album_counts(session), &album_problems(session), None, &text)
}

fn album_revealing(session: &Session, reveal: u64) -> lightcraft_workspace_api::sidebar::AlbumSnapshot {
    let text = album_text();
    lightcraft_workspace_runtime::sidebar::albums::snapshot(session, &album_counts(session), &album_problems(session), Some(reveal), &text)
}

fn album_commands(plan: lightcraft_workspace_runtime::sidebar::albums::AlbumPlan) -> Vec<lightcraft_workspace_runtime::sidebar::Command> {
    match plan {
        lightcraft_workspace_runtime::sidebar::albums::AlbumPlan::Commands(commands) => commands,
        lightcraft_workspace_runtime::sidebar::albums::AlbumPlan::Rename { .. } => panic!("expected commands"),
    }
}

fn album_plan_commands(
    session: &Session,
    snapshot: &lightcraft_workspace_api::sidebar::AlbumSnapshot,
    action: &lightcraft_workspace_api::sidebar::AlbumMenuAction,
) -> Vec<lightcraft_workspace_runtime::sidebar::Command> {
    album_commands(lightcraft_workspace_runtime::sidebar::albums::menu_plan(session, snapshot, action).unwrap())
}

#[test]
fn albums_snapshot_lists_hierarchy_counts_and_icons() {
    use lightcraft_engine::catalog::AlbumId;

    let AlbumFixture { session, first, second, third, folder, inner, alps, beach, picks, .. } = album_fixture();
    let snapshot = album_snapshot(&session);
    assert_eq!(snapshot.library, session.library_generation());
    assert_eq!(snapshot.children(Some(folder)).iter().map(|entry| entry.id).collect::<Vec<_>>(), [inner]);
    assert_eq!(snapshot.children(Some(inner)).iter().map(|entry| entry.id).collect::<Vec<_>>(), [alps]);
    let top = snapshot.children(None);
    assert!(top.iter().position(|entry| entry.folder).unwrap() < top.iter().rposition(|entry| !entry.folder).unwrap());

    let folder_entry = snapshot.entry(folder).unwrap();
    let alps_entry = snapshot.entry(alps).unwrap();
    let beach_entry = snapshot.entry(beach).unwrap();
    let picks_entry = snapshot.entry(picks).unwrap();
    assert_eq!(folder_entry.icon(), "folder");
    assert_eq!(alps_entry.icon(), "bookmark");
    assert_eq!(picks_entry.icon(), "sparkles");
    assert_eq!(alps_entry.count, Some(1));
    assert_eq!(beach_entry.count, Some(2));
    assert_eq!(alps_entry.photos.as_ref(), [first.0]);
    assert_eq!(beach_entry.photos.as_ref(), [second.0, third.0]);
    assert!(folder_entry.photos.is_empty());
    assert!(picks_entry.photos.is_empty());
    assert_eq!(picks_entry.count, Some(session.catalog.album_count(AlbumId(picks))));
    assert!(alps_entry.exportable);
    assert!(!folder_entry.exportable);
}

#[test]
fn albums_snapshot_marks_targets_problems_and_move_targets() {
    use lightcraft_workspace_api::sidebar::is_within;

    let AlbumFixture { session, folder, inner, alps, archive, picks, broken, quick, .. } = album_fixture();
    let snapshot = album_snapshot(&session);
    assert!(is_within(&snapshot, alps, inner));
    assert!(is_within(&snapshot, alps, folder));
    assert!(!is_within(&snapshot, alps, archive));
    let broken_entry = snapshot.entry(broken).unwrap();
    let picks_entry = snapshot.entry(picks).unwrap();
    let quick_entry = snapshot.entry(quick).unwrap();
    assert!(broken_entry.problems);
    assert!(!picks_entry.problems);
    assert!(picks_entry.display_label().starts_with("Picks"));
    assert!(broken_entry.display_label().starts_with('\u{26a0}'));
    assert!(broken_entry.tip.as_deref().unwrap().contains("Fix rules:"));
    assert!(broken_entry.tip.as_deref().unwrap().contains("problem:"));
    assert!(picks_entry.tip.as_deref().unwrap().contains("Smart album: Flag is Pick"));
    assert_eq!(snapshot.target, Some(quick));
    assert!(quick_entry.target);
    assert!(snapshot.is_target(quick));
    assert!(quick_entry.display_label().ends_with(" +"));
    assert_eq!(snapshot.move_targets(folder).iter().map(|entry| entry.id).collect::<Vec<_>>(), [archive]);
    assert!(snapshot.move_targets(alps).iter().any(|entry| entry.id == archive));
    assert!(snapshot.move_targets(alps).iter().all(|entry| entry.id != alps));

    let revealing = album_revealing(&session, alps);
    assert!(revealing.open_to.contains(&inner));
    assert!(revealing.open_to.contains(&folder));
    assert!(!revealing.open_to.contains(&alps));
}

#[test]
fn album_drop_rules_place_albums_inside_folders_and_among_siblings() {
    use lightcraft_workspace_api::sidebar::{AlbumDrop, album_drop_at, auto_scroll_speed, can_drop_album};

    let AlbumFixture { session, folder, inner, alps, beach, coast, archive, .. } = album_fixture();
    let snapshot = album_snapshot(&session);
    assert_eq!(album_drop_at(&snapshot, coast, folder, 0.5, false), Some(AlbumDrop::Into(folder)));
    assert_eq!(album_drop_at(&snapshot, coast, archive, 0.5, false), Some(AlbumDrop::Into(archive)));
    assert_eq!(album_drop_at(&snapshot, folder, coast, 0.25, false), None);
    assert_eq!(album_drop_at(&snapshot, folder, inner, 0.5, false), None);
    assert!(!can_drop_album(&snapshot, folder, Some(inner)));
    assert!(can_drop_album(&snapshot, alps, None));
    assert!(!can_drop_album(&snapshot, beach, None));
    assert!(auto_scroll_speed(0.0, 100.0, 700.0) < 0.0);
    assert!(auto_scroll_speed(800.0, 100.0, 700.0) > 0.0);
}

#[test]
fn album_source_add_and_drop_commands_follow_the_session() {
    use lightcraft_engine::catalog::AlbumId;
    use lightcraft_workspace_api::sidebar::AlbumDrop;
    use lightcraft_workspace_runtime::sidebar::albums::{self as albums_runtime, AlbumAddSummary};

    let AlbumFixture { mut session, first, third, folder, inner, alps, beach, coast, picks, .. } = album_fixture();
    let snapshot = album_snapshot(&session);

    let (command, params) = albums_runtime::source_command(&session, &snapshot, beach).unwrap();
    assert_eq!(command, "library.source");
    assert_eq!(params, json!({"kind": "album", "id": beach}));
    session.execute(command, &params).unwrap();
    assert_eq!(session.source, LibrarySource::Album(AlbumId(beach)));
    assert!(albums_runtime::source_command(&session, &snapshot, folder).unwrap_err().contains("folders"));
    assert_eq!(album_snapshot(&session).selected, Some(beach));

    let (command, params) = albums_runtime::add_photos_command(&session, &snapshot, alps, Some(&[third.0])).unwrap();
    assert_eq!(command, "album.addPhotos");
    assert_eq!(params, json!({"id": alps, "ids": [third.0]}));
    let added = session.execute(command, &params).unwrap();
    assert_eq!(albums_runtime::added_summary(&added), AlbumAddSummary { added: 1, skipped: 0 });
    assert!(session.catalog.album(AlbumId(alps)).unwrap().photos.contains(&third));
    assert!(albums_runtime::add_photos_command(&session, &snapshot, picks, Some(&[third.0])).unwrap_err().contains("regular album"));
    assert!(albums_runtime::add_photos_command(&session, &snapshot, folder, None).unwrap_err().contains("regular album"));

    let (command, params) = albums_runtime::top_level_drop_command(&session, &snapshot, alps).unwrap();
    assert_eq!(command, "album.move");
    assert_eq!(params, json!({"id": alps, "parent": null}));
    session.execute(command, &params).unwrap();
    assert_eq!(session.catalog.album(AlbumId(alps)).unwrap().parent, None);
    assert!(albums_runtime::top_level_drop_command(&session, &snapshot, beach).unwrap_err().contains("top level"));

    let (command, params) = albums_runtime::drop_command(&session, &snapshot, coast, AlbumDrop::Into(folder)).unwrap();
    assert_eq!(command, "album.move");
    assert_eq!(params, json!({"id": coast, "parent": folder}));
    session.execute(command, &params).unwrap();
    assert_eq!(session.catalog.album(AlbumId(coast)).unwrap().parent, Some(AlbumId(folder)));
    assert!(albums_runtime::drop_command(&session, &snapshot, folder, AlbumDrop::Into(inner)).is_err());

    let snapshot = album_snapshot(&session);
    let placement = album_drop_at_public(&snapshot, picks, beach, 0.25).expect("placing an album above another album");
    let AlbumDrop::Place { parent, before, .. } = placement else { panic!("expected a sibling placement") };
    let (command, params) = albums_runtime::drop_command(&session, &snapshot, picks, placement).unwrap();
    assert_eq!(command, "album.reorder");
    assert_eq!(params, json!({"id": picks, "parent": parent, "before": before}));
    session.execute(command, &params).unwrap();
    let top = session.catalog.album_children(None);
    let picks_at = top.iter().position(|album| album.id == AlbumId(picks)).unwrap();
    let beach_at = top.iter().position(|album| album.id == AlbumId(beach)).unwrap();
    assert!(picks_at < beach_at);
    assert_eq!(album_snapshot(&session).selected, Some(beach));
    let _ = first;
}

fn album_drop_at_public(
    snapshot: &lightcraft_workspace_api::sidebar::AlbumSnapshot,
    dragged: u64,
    target: u64,
    frac: f32,
) -> Option<lightcraft_workspace_api::sidebar::AlbumDrop> {
    lightcraft_workspace_api::sidebar::album_drop_at(snapshot, dragged, target, frac, false)
}

#[test]
fn album_photo_drag_classification_counts_fresh_skipped_and_local_photos() {
    use lightcraft_workspace_api::sidebar::{AlbumPhotoAction, album_photo_action};
    use lightcraft_workspace_runtime::sidebar::albums as albums_runtime;

    let AlbumFixture { mut session, first, second, third, local, alps, .. } = album_fixture();
    session.execute("album.addPhotos", &json!({"id": alps, "ids": [third.0]})).unwrap();
    let snapshot = album_snapshot(&session);
    let alps_photos = snapshot.entry(alps).unwrap().photos.clone();

    let drag = albums_runtime::photo_drag(&session, &[first.0, third.0, local]);
    assert_eq!(drag.ids.as_slice(), [first.0, third.0, local]);
    assert_eq!((drag.library_count, drag.local_only), (2, false));
    assert_eq!(album_photo_action(&alps_photos, &drag), AlbumPhotoAction::RefuseLocal { skipped: 1 });

    let fresh = albums_runtime::photo_drag(&session, &[first.0, second.0, local]);
    assert_eq!(album_photo_action(&alps_photos, &fresh), AlbumPhotoAction::Add { fresh: 1, already: 1 });
    let only_local = albums_runtime::photo_drag(&session, &[local]);
    assert!(only_local.local_only);
    assert_eq!(only_local.library_count, 0);
    assert_eq!(album_photo_action(&[], &only_local), AlbumPhotoAction::RefuseLocalOnly);
    let all_here = albums_runtime::photo_drag(&session, &[first.0, third.0]);
    assert_eq!(album_photo_action(&alps_photos, &all_here), AlbumPhotoAction::AlreadyIn);
}

#[test]
fn album_creation_import_and_export_menu_actions_map_to_commands() {
    use lightcraft_workspace_api::sidebar::{AlbumImportKind, AlbumMenuAction, NewAlbumKind};
    use lightcraft_workspace_runtime::sidebar::albums as albums_runtime;

    let AlbumFixture { session, folder, beach, empty, picks, .. } = album_fixture();
    let snapshot = album_snapshot(&session);

    assert_eq!(
        album_plan_commands(&session, &snapshot, &AlbumMenuAction::New { parent: folder, kind: NewAlbumKind::Album }),
        vec![("dialog.newAlbum", json!({"parent": folder}))]
    );
    assert_eq!(
        album_plan_commands(&session, &snapshot, &AlbumMenuAction::New { parent: folder, kind: NewAlbumKind::SmartAlbum }),
        vec![("dialog.smartAlbum", json!({"parent": folder}))]
    );
    assert_eq!(
        album_plan_commands(&session, &snapshot, &AlbumMenuAction::New { parent: folder, kind: NewAlbumKind::SmartAlbumFromFilter }),
        vec![("dialog.newSmartAlbum", json!({"parent": folder}))]
    );
    assert_eq!(
        album_plan_commands(&session, &snapshot, &AlbumMenuAction::New { parent: folder, kind: NewAlbumKind::Folder }),
        vec![("dialog.newFolder", json!({"parent": folder}))]
    );
    assert!(albums_runtime::menu_plan(&session, &snapshot, &AlbumMenuAction::New { parent: beach, kind: NewAlbumKind::Album }).is_err());
    assert_eq!(
        album_plan_commands(&session, &snapshot, &AlbumMenuAction::SortContents { parent: folder }),
        vec![("album.sort", json!({"parent": folder}))]
    );
    assert!(albums_runtime::menu_plan(&session, &snapshot, &AlbumMenuAction::SortContents { parent: beach }).is_err());
    assert_eq!(
        album_plan_commands(&session, &snapshot, &AlbumMenuAction::EditSmart { id: picks }),
        vec![("dialog.smartAlbum", json!({"id": picks}))]
    );
    assert!(albums_runtime::menu_plan(&session, &snapshot, &AlbumMenuAction::EditSmart { id: beach }).is_err());
    assert_eq!(
        album_plan_commands(&session, &snapshot, &AlbumMenuAction::UpdateRulesFromFilter { id: picks }),
        vec![("album.setRules", json!({"id": picks, "fromView": true}))]
    );
    assert!(albums_runtime::menu_plan(&session, &snapshot, &AlbumMenuAction::UpdateRulesFromFilter { id: beach }).is_err());
    assert_eq!(
        album_plan_commands(&session, &snapshot, &AlbumMenuAction::Export { id: beach }),
        vec![("library.source", json!({"kind": "album", "id": beach})), ("library.selectAll", json!({})), ("dialog.export", json!({}))]
    );
    assert!(albums_runtime::menu_plan(&session, &snapshot, &AlbumMenuAction::Export { id: empty }).is_err());
    assert!(
        albums_runtime::menu_plan(&session, &snapshot, &AlbumMenuAction::ExportWithPreset { id: beach, preset: "Missing".into() })
            .unwrap_err()
            .contains("export preset")
    );
    assert_eq!(
        album_plan_commands(&session, &snapshot, &AlbumMenuAction::Import { id: beach, kind: AlbumImportKind::Photos }),
        vec![("file.addPhotos", json!({"album": beach}))]
    );
    assert_eq!(
        album_plan_commands(&session, &snapshot, &AlbumMenuAction::Import { id: beach, kind: AlbumImportKind::Folder }),
        vec![("file.addFolder", json!({"album": beach}))]
    );
    assert!(albums_runtime::menu_plan(&session, &snapshot, &AlbumMenuAction::Import { id: folder, kind: AlbumImportKind::Photos }).is_err());
    assert_eq!(
        album_plan_commands(&session, &snapshot, &AlbumMenuAction::ImportDevice { id: beach, path: "/dev/camera".into() }),
        vec![("file.addFromDevice", json!({"path": "/dev/camera", "album": beach}))]
    );
}

#[test]
fn album_membership_menu_actions_validate_selection_target_and_move() {
    use lightcraft_engine::catalog::AlbumId;
    use lightcraft_workspace_api::sidebar::AlbumMenuAction;
    use lightcraft_workspace_runtime::sidebar::albums::{self as albums_runtime, AlbumPlan};

    let AlbumFixture { mut session, first, local, folder, inner, beach, coast, archive, picks, quick, .. } = album_fixture();
    session.execute("album.move", &json!({"id": coast, "parent": folder})).unwrap();
    let snapshot = album_snapshot(&session);

    assert_eq!(
        album_plan_commands(&session, &snapshot, &AlbumMenuAction::SetTarget { id: Some(beach) }),
        vec![("album.setTarget", json!({"id": beach}))]
    );
    assert_eq!(
        album_plan_commands(&session, &snapshot, &AlbumMenuAction::SetTarget { id: Some(quick) }),
        vec![("album.setTarget", json!({"id": null}))]
    );
    assert!(albums_runtime::menu_plan(&session, &snapshot, &AlbumMenuAction::SetTarget { id: Some(folder) }).is_err());
    assert!(albums_runtime::menu_plan(&session, &snapshot, &AlbumMenuAction::ClearQuick { id: beach }).is_err());
    assert_eq!(album_plan_commands(&session, &snapshot, &AlbumMenuAction::ClearQuick { id: quick }), vec![("album.clearQuick", json!({}))]);
    assert_eq!(
        album_plan_commands(&session, &snapshot, &AlbumMenuAction::Move { id: picks, parent: Some(archive) }),
        vec![("album.move", json!({"id": picks, "parent": archive}))]
    );
    assert!(albums_runtime::menu_plan(&session, &snapshot, &AlbumMenuAction::Move { id: coast, parent: Some(folder) }).is_err());
    assert!(albums_runtime::menu_plan(&session, &snapshot, &AlbumMenuAction::Move { id: folder, parent: Some(inner) }).is_err());
    assert_eq!(
        albums_runtime::menu_plan(&session, &snapshot, &AlbumMenuAction::Rename { id: beach, name: "Shore".into() }).unwrap(),
        AlbumPlan::Rename { id: beach, name: "Shore".into() }
    );

    let temp = album(&mut session, json!({"name": "Temp"}));
    let snapshot = album_snapshot(&session);
    let mut delete = album_commands(albums_runtime::menu_plan(&session, &snapshot, &AlbumMenuAction::Delete { id: temp }).unwrap());
    let (command, params) = delete.remove(0);
    session.execute(command, &params).unwrap();
    assert!(session.catalog.album(AlbumId(temp)).is_none());

    session.selection.ids = vec![PhotoId(local)];
    session.selection.active = Some(PhotoId(local));
    assert!(albums_runtime::local_only_selection(&session));
    assert!(
        albums_runtime::menu_plan(&session, &snapshot, &AlbumMenuAction::AddSelectedPhotos { id: beach }).unwrap_err().contains("library photos")
    );
    session.selection.ids = vec![first];
    session.selection.active = Some(first);
    assert!(!albums_runtime::local_only_selection(&session));
    assert_eq!(
        album_commands(albums_runtime::menu_plan(&session, &snapshot, &AlbumMenuAction::AddSelectedPhotos { id: beach }).unwrap()),
        vec![("album.addPhotos", json!({"id": beach}))]
    );
}

// ---------------------------------------------------------------------------------------------
// Catalog folders

struct FolderFixture {
    session: Session,
    trip_a: PhotoId,
    trip_b: PhotoId,
    home_c: PhotoId,
    local_x: PhotoId,
    demo: PhotoId,
}

fn folder_fixture() -> FolderFixture {
    let mut session = Session::new();
    let trip_a = file_photo(&mut session, "/pics/trip/a.jpg", false);
    let trip_b = file_photo(&mut session, "/pics/trip/day1/b.jpg", false);
    let home_c = file_photo(&mut session, "/pics/home/c.jpg", false);
    let local_x = file_photo(&mut session, "/pics/trip/local.jpg", true);
    let demo = session.catalog.alloc_photo_id();
    let demo_photo = Photo::new(demo, Source::Demo { scene: 1 }, "demo.jpg", "JPEG", 60, 40, "2026-01-01T00:00:00Z");
    session.commit("Sidebar demo", Op::AddPhoto { photo: Box::new(demo_photo) }).unwrap();
    FolderFixture { session, trip_a, trip_b, home_c, local_x, demo }
}

fn folder_snapshot(session: &Session) -> lightcraft_workspace_api::sidebar::FolderSnapshot {
    runtime::folders::snapshot(session, &session.catalog.folder_tree())
}

#[test]
fn folders_snapshot_lookup_and_selection_follow_the_session() {
    use lightcraft_workspace_api::sidebar::{folder_key, folder_within, library_node_for, same_folder};
    use lightcraft_workspace_runtime::sidebar::folders as folders_runtime;

    let FolderFixture { mut session, .. } = folder_fixture();
    let snapshot = folder_snapshot(&session);
    assert_eq!(snapshot.library, session.library_generation());
    let trip = snapshot.node("/pics/trip").expect("trip row");
    assert_eq!((trip.name.as_str(), trip.count, trip.own, trip.selectable), ("trip", 2, 1, true));
    assert_eq!(snapshot.node("/pics//trip/./").map(|node| node.path.as_str()), Some("/pics/trip"));
    assert_eq!(snapshot.node("/pics/home").map(|node| node.count), Some(1));
    let root = snapshot.node("/").expect("startup volume");
    assert!(root.volume);
    assert!(!root.selectable);
    assert_eq!(snapshot.selection, Default::default());
    assert!(same_folder("/pics//trip/", "/pics/trip"));
    assert!(folder_within("/pics/trip/day1", "/pics/trip"));
    assert!(!folder_within("/pics/trip2", "/pics/trip"));
    assert_eq!(folder_key("/pics/./trip/../trip/"), folder_key("/pics/trip"));

    let (node, label) = library_node_for(&snapshot.nodes, "/pics/trip").unwrap();
    assert_eq!((node.path.as_str(), label.as_str()), ("/pics/trip", "pics/trip"));
    assert!(library_node_for(&snapshot.nodes, "/elsewhere").is_none());
    let (synthetic, name) = library_node_for(std::slice::from_ref(trip), "/pics").unwrap();
    assert_eq!((synthetic.path.as_str(), name.as_str(), synthetic.count, synthetic.selectable), ("/pics", "pics", 0, false));
    let mut pics = snapshot.node("/pics").unwrap().clone();
    pics.children.clear();
    assert!(library_node_for(&[pics], "/pics/trip").is_none());

    let (command, params) = folders_runtime::row_command(&session, &snapshot, "/pics/trip").unwrap();
    assert_eq!(command, "library.source");
    assert_eq!(params, json!({"kind": "libraryFolder", "path": "/pics/trip"}));
    assert!(folders_runtime::row_command(&session, &snapshot, "/").unwrap_err().contains("opens and closes"));
    assert!(folders_runtime::row_command(&session, &snapshot, "/nope").is_err());
    session.execute(command, &params).unwrap();
    assert_eq!(session.source, LibrarySource::LibraryFolder);
    let snapshot = folder_snapshot(&session);
    assert_eq!(snapshot.selection.selected_key.as_deref(), Some("libfolder:/pics/trip"));
    assert_eq!(snapshot.selection.chosen_key.as_deref(), Some(folder_key("/pics/trip").as_str()));
    assert!(snapshot.selection.reveal_open.contains(&folder_key("/")));
    assert!(snapshot.selection.reveal_open.contains(&folder_key("/pics")));
    assert!(!snapshot.selection.reveal_open.contains(&folder_key("/pics/trip")));
}

#[test]
fn folder_photo_drop_classifies_moves_and_refusals() {
    use lightcraft_workspace_api::sidebar::{FolderDropRefusal, folder_key};
    use lightcraft_workspace_runtime::sidebar::folders as folders_runtime;

    let FolderFixture { session, trip_a, trip_b, home_c, local_x, demo } = folder_fixture();
    let snapshot = folder_snapshot(&session);
    let drag = folders_runtime::photo_drag(&session, &[trip_a.0, trip_b.0, home_c.0]);
    assert_eq!(drag.ids, [trip_a.0, trip_b.0, home_c.0]);
    let drop = folders_runtime::photo_drop(snapshot.node("/pics/home").unwrap(), &drag);
    assert_eq!((drop.refusal, drop.files_moved, drop.all_here), (None, 2, false));
    let drop = folders_runtime::photo_drop(snapshot.node("/pics/trip").unwrap(), &drag);
    assert_eq!((drop.refusal, drop.files_moved, drop.all_here), (None, 2, false));
    let only_trip_b = folders_runtime::photo_drag(&session, &[trip_b.0]);
    let drop = folders_runtime::photo_drop(snapshot.node("/pics/trip/day1").unwrap(), &only_trip_b);
    assert_eq!((drop.refusal, drop.files_moved, drop.all_here), (None, 0, true));
    let local_drag = folders_runtime::photo_drag(&session, &[local_x.0]);
    assert_eq!(folders_runtime::photo_drop(snapshot.node("/pics/home").unwrap(), &local_drag).refusal, Some(FolderDropRefusal::LocalPhoto));
    let demo_drag = folders_runtime::photo_drag(&session, &[demo.0]);
    assert_eq!(folders_runtime::photo_drop(snapshot.node("/pics/home").unwrap(), &demo_drag).refusal, Some(FolderDropRefusal::NoFile));
    let root_drop = folders_runtime::photo_drop(snapshot.node("/").unwrap(), &drag);
    assert_eq!(root_drop.refusal, Some(FolderDropRefusal::CoversSeveralDisks));
    let classified = folders_runtime::snapshot_photo_drag(&session, &snapshot, &[trip_a.0]).unwrap();
    assert_eq!(classified.photos[0].path.as_deref(), Some("/pics/trip/a.jpg"));
    assert_eq!(classified.photos[0].parent_key.as_deref(), Some(folder_key("/pics/trip").as_str()));
}

#[test]
fn folder_move_commands_and_selection_visibility_follow_the_session() {
    use lightcraft_workspace_api::sidebar::{MovedMessage, moved_message};
    use lightcraft_workspace_runtime::sidebar::folders as folders_runtime;

    let FolderFixture { mut session, trip_a, home_c, .. } = folder_fixture();
    let snapshot = folder_snapshot(&session);

    let (command, params) = folders_runtime::move_photos_command(&session, snapshot.library, Some(&[trip_a.0]), "/pics/home").unwrap();
    assert_eq!(command, "photo.moveToFolder");
    assert_eq!(params, json!({"folder": "/pics/home", "ids": [trip_a.0]}));
    let (_, params) = folders_runtime::move_photos_command(&session, snapshot.library, None, "/pics/home").unwrap();
    assert_eq!(params, json!({"folder": "/pics/home"}));
    assert!(folders_runtime::move_photos_command(&session, snapshot.library, None, "").is_err());
    let (command, params) = folders_runtime::move_folder_command(&session, snapshot.library, "/pics/trip/day1", "/pics/home").unwrap();
    assert_eq!(command, "folder.move");
    assert_eq!(params, json!({"path": "/pics/trip/day1", "into": "/pics/home"}));
    assert!(folders_runtime::move_folder_command(&session, snapshot.library, "", "/pics/home").is_err());
    assert!(folders_runtime::move_folder_command(&session, snapshot.library, "/pics/trip", "").is_err());
    assert!(folders_runtime::can_move_folder(["app.openLibrary"]).unwrap_err().contains("Open Library"));
    assert!(folders_runtime::can_move_folder(["app.newLibrary"]).unwrap_err().contains("New Library"));
    assert!(folders_runtime::can_move_folder(["album.create"]).is_ok());

    let source = folders_runtime::row_command(&session, &snapshot, "/pics/trip").unwrap();
    session.execute(source.0, &source.1).unwrap();
    session.selection.ids = vec![home_c, trip_a];
    session.selection.active = Some(home_c);
    folders_runtime::keep_selection_visible(&mut session);
    assert_eq!(session.selection.ids, [trip_a]);
    assert_eq!(session.selection.active, Some(trip_a));
    assert_eq!(moved_message(1, "home"), MovedMessage::Moved { count: 1, name: "home" });
}

#[test]
fn folder_menu_actions_map_to_commands_or_host_requests() {
    use lightcraft_workspace_api::Label;
    use lightcraft_workspace_api::sidebar::{FolderMenuAction, label_id};
    use lightcraft_workspace_runtime::sidebar::folders::{self as folders_runtime, FolderPlan};

    let FolderFixture { mut session, trip_a, .. } = folder_fixture();
    session.selection.ids = vec![trip_a];
    session.selection.active = Some(trip_a);
    let snapshot = folder_snapshot(&session);

    let plan =
        folders_runtime::menu_plan(&session, &snapshot, &FolderMenuAction::SetLabel { path: "/pics/trip".into(), label: Some(Label::Red) }).unwrap();
    let FolderPlan::Commands(commands) = plan else { panic!("expected a label command") };
    assert_eq!(commands, vec![("folder.label", json!({"path": "/pics/trip", "label": "red"}))]);
    for (command, params) in commands {
        session.execute(command, &params).unwrap();
    }
    let snapshot = folder_snapshot(&session);
    assert_eq!(snapshot.node("/pics/trip").unwrap().label, Some(Label::Red));
    let FolderPlan::Commands(commands) =
        folders_runtime::menu_plan(&session, &snapshot, &FolderMenuAction::SetLabel { path: "/pics/trip".into(), label: None }).unwrap()
    else {
        panic!("expected a label command");
    };
    assert_eq!(commands, vec![("folder.label", json!({"path": "/pics/trip", "label": "none"}))]);
    assert_eq!(folders_runtime::label_parameter(Some(Label::Blue)), label_id(Some(Label::Blue)));
    assert_eq!(folders_runtime::label_parameter(None), "none");
    assert_eq!(
        folders_runtime::menu_plan(&session, &snapshot, &FolderMenuAction::EditLabelNames).unwrap(),
        FolderPlan::Commands(vec![("dialog.labelNames", json!({}))])
    );
    assert_eq!(
        folders_runtime::menu_plan(&session, &snapshot, &FolderMenuAction::LocateMissing { within: "/pics/trip".into() }).unwrap(),
        FolderPlan::Commands(vec![("file.findMissing", json!({"within": "/pics/trip"}))])
    );
    assert_eq!(
        folders_runtime::menu_plan(
            &session,
            &snapshot,
            &FolderMenuAction::Rename { path: "/pics/trip".into(), name: "trip".into(), label: "pics/trip".into() }
        )
        .unwrap(),
        FolderPlan::Rename { path: "/pics/trip".into(), name: "trip".into(), label: "pics/trip".into() }
    );
    assert_eq!(
        folders_runtime::menu_plan(&session, &snapshot, &FolderMenuAction::MoveFolder { path: "/pics/trip".into() }).unwrap(),
        FolderPlan::MoveFolder { path: "/pics/trip".into() }
    );
    assert_eq!(
        folders_runtime::menu_plan(&session, &snapshot, &FolderMenuAction::NewFolder { parent: "/pics/trip".into(), label: "pics/trip".into() })
            .unwrap(),
        FolderPlan::NewFolder { parent: "/pics/trip".into(), label: "pics/trip".into() }
    );
    assert_eq!(
        folders_runtime::menu_plan(&session, &snapshot, &FolderMenuAction::Reveal { path: "/pics/trip".into() }).unwrap(),
        FolderPlan::Reveal { path: "/pics/trip".into() }
    );
    assert_eq!(
        folders_runtime::menu_plan(
            &session,
            &snapshot,
            &FolderMenuAction::Synchronize { path: "/pics/trip".into(), name: "trip".into(), disk: false }
        )
        .unwrap(),
        FolderPlan::Synchronize { path: "/pics/trip".into(), name: "trip".into(), disk: false }
    );
    assert_eq!(
        folders_runtime::menu_plan(
            &session,
            &snapshot,
            &FolderMenuAction::RemoveFromLibrary { path: "/pics/trip".into(), name: "trip".into(), count: 2, disk: false }
        )
        .unwrap(),
        FolderPlan::RemoveFromLibrary { path: "/pics/trip".into(), name: "trip".into(), count: 2, disk: false }
    );
    assert_eq!(
        folders_runtime::menu_plan(&session, &snapshot, &FolderMenuAction::MoveSelectedPhotosHere { path: "/pics/home".into(), name: "home".into() })
            .unwrap(),
        FolderPlan::MovePhotos { path: "/pics/home".into(), name: "home".into(), library: snapshot.library }
    );
    session.selection.ids.clear();
    session.selection.active = None;
    assert!(
        folders_runtime::menu_plan(&session, &snapshot, &FolderMenuAction::MoveSelectedPhotosHere { path: "/pics/home".into(), name: "home".into() })
            .unwrap_err()
            .contains("Select photos")
    );
}

// ---------------------------------------------------------------------------------------------
// Local

#[test]
fn local_places_unlisted_ancestors_and_builtin_places_are_consistent() {
    use lightcraft_workspace_api::sidebar::{folder_key, same_folder};
    use lightcraft_workspace_runtime::sidebar::local as local_runtime;

    assert_eq!(local_runtime::folder_label("/home/example/Pictures"), "Pictures");
    assert!(same_folder("/pics//trip/", "/pics/./trip"));
    assert!(!same_folder("/pics/trip", "/pics/trip2"));
    assert!(local_runtime::folder_within("/pics/trip/day1", "/pics/trip"));
    assert!(local_runtime::builtin_place_in(None, "/home/example", "/home/example/Pictures/"));
    assert!(!local_runtime::builtin_place_in(None, "", "Pictures"));
    assert_eq!(local_runtime::folder_key("/data//Trips/"), folder_key("/data/Trips"));

    let builtin = || vec![("Pictures".to_string(), "/home/example/Pictures".to_string()), ("Home".to_string(), "/home/example".to_string())];
    let places = local_runtime::local_places(builtin(), &["/data/Trips".into()], Some("/data/Trips/Day1"), None, &[]);
    let owner = places.owner.expect("the kept root opens to the browsed folder");
    assert_eq!(places.places[owner].1, "/data/Trips");
    assert!(places.places.iter().any(|(name, path)| name == "Trips" && path == "/data/Trips"));
    assert_eq!(places.browse_root, None);
    assert_eq!(local_runtime::local_places(builtin(), &["/home/example/".into()], None, None, &[]).places.len(), 2);
    let hidden_places = local_runtime::local_places(builtin(), &[], Some("/data/Trips"), None, &["/data/Trips/".into()]);
    assert!(hidden_places.places.iter().all(|(_, path)| path != "/data/Trips"));
    assert!(hidden_places.browse_root.is_none());

    let unlisted = local_runtime::unlisted_ancestors("/home/example/.cache/Trips/Day1");
    assert!(unlisted.iter().any(|path| path.ends_with(".cache")));
    assert!(!unlisted.iter().any(|path| path.ends_with("Day1")));
    let transient = local_runtime::local_places_with_unlisted(builtin(), &[], Some("/home/example/.cache/Trips/Day1"), None, &[], &unlisted);
    assert_eq!(transient.browse_root.as_deref(), Some("/home/example/.cache/Trips/Day1"));
    assert_eq!(transient.owner, Some(2));
    let kept = local_runtime::local_places_with_unlisted(
        builtin(),
        &["/home/example/.cache/Trips".into()],
        Some("/home/example/.cache/Trips/Day1"),
        None,
        &[],
        &unlisted,
    );
    assert_eq!(kept.browse_root, None);
    assert_eq!(kept.owner, Some(2));
    let hidden = local_runtime::local_places_with_unlisted(
        builtin(),
        &[],
        Some("/home/example/AppData/Temp/lc"),
        None,
        &["/home/example/AppData/Temp/lc".into()],
        &[],
    );
    assert_eq!((hidden.owner, hidden.browse_root), (None, None));
}

#[test]
fn local_snapshot_and_menu_commands_follow_the_session() {
    use lightcraft_workspace_api::sidebar::{HiddenPlace, LOCAL_BROWSE, LOCAL_RESTORE, LocalMenuAction, LocalPlaces, folder_key};
    use lightcraft_workspace_runtime::sidebar::local::{self as local_runtime, LocalPlan};

    let builtin = || vec![("Pictures".to_string(), "/home/example/Pictures".to_string()), ("Home".to_string(), "/home/example".to_string())];
    let places = local_runtime::local_places(builtin(), &["/data/Trips".into()], Some("/data/Trips/Day1"), None, &[]);
    let session = Session::new();
    let snapshot =
        local_runtime::snapshot(&session, &places, Some("/data/Trips/Day1"), vec![("Old".into(), "/old".into())], true, None, "/home/example");
    assert_eq!(snapshot.library, session.library_generation());
    assert_eq!(snapshot.current.as_deref(), Some("/data/Trips/Day1"));
    assert_eq!(snapshot.current_key.as_deref(), Some(folder_key("/data/Trips/Day1").as_str()));
    assert_eq!(snapshot.hidden, [HiddenPlace { name: "Old".into(), path: "/old".into() }]);
    assert!(snapshot.browse_available);
    assert!(snapshot.places.iter().find(|place| place.path == "/home/example/Pictures").unwrap().builtin);
    let trips = snapshot.places.iter().find(|place| place.path == "/data/Trips").unwrap();
    assert!(!trips.builtin);
    assert!(trips.reveal);
    assert!(!trips.transient);
    assert!(trips.sync.is_none());
    let injected = vec![("Sandbox".to_string(), "/sandbox".to_string())];
    let injected_places = LocalPlaces { places: vec![("Sandbox".into(), "/sandbox".into())], owner: None, browse_root: Some("/sandbox".into()) };
    let injected_snapshot = local_runtime::snapshot(&session, &injected_places, None, Vec::new(), false, Some(&injected), "/home/example");
    assert!(injected_snapshot.places[0].builtin);
    assert!(injected_snapshot.places[0].transient);
    assert!(!injected_snapshot.browse_available);

    assert_eq!(local_runtime::browse_command(&session, &snapshot, "/data/Trips").unwrap(), ("library.browse", json!({"path": "/data/Trips"})));
    assert!(local_runtime::browse_command(&session, &snapshot, "").is_err());
    assert_eq!(local_runtime::add_root_command(&session, &snapshot, "/data/Trips").unwrap(), ("local.addRoot", json!({"path": "/data/Trips"})));
    assert!(local_runtime::add_root_command(&session, &snapshot, "").is_err());
    assert_eq!(
        local_runtime::menu_plan(&session, &snapshot, &LocalMenuAction::AddToLocal { path: "/x".into() }).unwrap(),
        LocalPlan::Commands(vec![("local.addRoot", json!({"path": "/x"}))])
    );
    assert_eq!(
        local_runtime::menu_plan(&session, &snapshot, &LocalMenuAction::RemoveFromLocal { path: "/x".into() }).unwrap(),
        LocalPlan::Commands(vec![("local.hide", json!({"path": "/x"}))])
    );
    assert_eq!(
        local_runtime::menu_plan(&session, &snapshot, &LocalMenuAction::RestoreHidden { path: Some("/x".into()) }).unwrap(),
        LocalPlan::Commands(vec![("local.restoreHidden", json!({"path": "/x"}))])
    );
    assert_eq!(
        local_runtime::menu_plan(&session, &snapshot, &LocalMenuAction::RestoreHidden { path: None }).unwrap(),
        LocalPlan::Commands(vec![("local.restoreHidden", json!({}))])
    );
    assert_eq!(
        local_runtime::menu_plan(&session, &snapshot, &LocalMenuAction::Rename { path: "/x".into(), name: "x".into() }).unwrap(),
        LocalPlan::Rename { path: "/x".into(), name: "x".into() }
    );
    assert_eq!(
        local_runtime::menu_plan(&session, &snapshot, &LocalMenuAction::MoveFolder { path: "/x".into() }).unwrap(),
        LocalPlan::MoveFolder { path: "/x".into() }
    );
    assert_eq!(
        local_runtime::menu_plan(&session, &snapshot, &LocalMenuAction::Reveal { path: "/x".into() }).unwrap(),
        LocalPlan::Reveal { path: "/x".into() }
    );
    assert_eq!(
        local_runtime::menu_plan(&session, &snapshot, &LocalMenuAction::Synchronize { path: "/x".into(), name: "x".into(), disk: true }).unwrap(),
        LocalPlan::Synchronize { path: "/x".into(), name: "x".into(), disk: true }
    );
    assert_eq!(local_runtime::hidden_places(&[("Old".into(), "/old".into())]), [HiddenPlace { name: "Old".into(), path: "/old".into() }]);
    assert_eq!((LOCAL_BROWSE, LOCAL_RESTORE), ("local:browse", "local:restoreHidden"));
}

#[test]
fn stale_library_generations_reject_album_folder_and_local_commands() {
    use lightcraft_workspace_api::sidebar::{
        AlbumDrop, AlbumMenuAction, CreatedFolder, FolderMenuAction, MovedMessage, created_folder, folder_key, library_node_for, moved_message,
    };

    let AlbumFixture { mut session, folder, .. } = album_fixture();
    let item = album(&mut session, json!({"name": "Stale album"}));
    let snapshot = album_snapshot(&session);
    let other = Session::new();
    assert_ne!(session.library_generation(), other.library_generation());
    assert!(runtime::albums::source_command(&other, &snapshot, item).unwrap_err().contains("library"));
    assert!(runtime::albums::drop_command(&other, &snapshot, item, AlbumDrop::Into(folder)).unwrap_err().contains("library"));
    assert!(runtime::albums::top_level_drop_command(&other, &snapshot, item).unwrap_err().contains("library"));
    assert!(runtime::albums::add_photos_command(&other, &snapshot, item, None).unwrap_err().contains("library"));
    assert!(runtime::albums::menu_plan(&other, &snapshot, &AlbumMenuAction::Delete { id: item }).unwrap_err().contains("library"));

    let folders = folder_snapshot(&session);
    assert!(runtime::folders::row_command(&other, &folders, "/").unwrap_err().contains("library"));
    assert!(runtime::folders::snapshot_photo_drag(&other, &folders, &[]).unwrap_err().contains("library"));
    assert!(runtime::folders::move_photos_command(&other, folders.library, None, "/pics").unwrap_err().contains("library"));
    assert!(runtime::folders::move_folder_command(&other, folders.library, "/a", "/b").unwrap_err().contains("library"));
    assert!(runtime::folders::menu_plan(&other, &folders, &FolderMenuAction::Reveal { path: "/".into() }).unwrap_err().contains("library"));
    assert!(!runtime::folders::current(&other, &folders));
    assert!(runtime::folders::current(&session, &folders));

    let places = runtime::local::local_places(Vec::new(), &[], None, None, &[]);
    let local = runtime::local::snapshot(&session, &places, None, Vec::new(), true, None, "");
    assert!(runtime::local::browse_command(&other, &local, "/a").unwrap_err().contains("library"));
    assert!(runtime::local::add_root_command(&other, &local, "/a").unwrap_err().contains("library"));
    assert!(
        runtime::local::menu_plan(&other, &local, &lightcraft_workspace_api::sidebar::LocalMenuAction::Reveal { path: "/a".into() })
            .unwrap_err()
            .contains("library")
    );

    assert_eq!(moved_message(0, "trip"), MovedMessage::AlreadyIn("trip"));
    assert_eq!(created_folder("/data/Trips/New", "data/Trips"), CreatedFolder { name: "New".into(), parent: "data/Trips".into() });
    assert_eq!(folder_key("/pics//trip/./"), folder_key("/pics/trip"));
    let empty: &[lightcraft_workspace_api::sidebar::FolderNode] = &[];
    assert!(library_node_for(empty, "/pics/trip").is_none());
}
