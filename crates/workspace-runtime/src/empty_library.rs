//! Session-backed empty-library predicates and snapshots.

use lightcraft_engine::{LibrarySource, Session};
use lightcraft_workspace_api::empty_library::{Hint, Snapshot};

/// The library holds no photos: none, or only ones in Recently Deleted or browsed under Local.
pub fn is_empty(session: &Session) -> bool {
    !session.catalog.photos().any(|photo| photo.in_library())
}

/// What is shown is the empty library: not a folder browsed under Local nor Recently Deleted,
/// whose photos aren't in the library but are on screen.
pub fn shown(session: &Session) -> bool {
    !matches!(session.source, LibrarySource::Folder | LibrarySource::RecentlyDeleted) && is_empty(session)
}

pub fn snapshot(allow_lightroom: bool, hint: Option<Hint>, workspace: bool) -> Snapshot {
    Snapshot::new(allow_lightroom, hint, workspace)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_engine::Session;
    use serde_json::json;

    #[test]
    fn recently_deleted_and_local_folders_are_not_empty_library_views() {
        let mut session = Session::with_demo();
        let ids: Vec<u64> = session.catalog.photos().map(|photo| photo.id.0).collect();
        session.execute("library.select", &json!({"ids": ids})).unwrap();
        session.execute("photo.delete", &json!({"ids": ids})).unwrap();
        assert!(is_empty(&session));
        assert!(shown(&session));
        session.source = LibrarySource::RecentlyDeleted;
        assert!(!shown(&session));
        session.source = LibrarySource::Folder;
        assert!(!shown(&session));
    }
}
