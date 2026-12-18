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
