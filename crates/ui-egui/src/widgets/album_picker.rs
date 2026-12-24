//! Catalog projection and translated labels for the independent album picker.
#[cfg(test)]
use egui::{Rect, vec2};
use egui::{Response, Ui};
use lightcraft_workspace_ui::album_picker as picker;
#[cfg(test)]
use lightcraft_workspace_ui::album_picker::State;
pub use lightcraft_workspace_ui::album_picker::{AlbumEntry, ancestors, path_label, search, set_depths, visible_tree};
pub struct AlbumPicker<'a>(picker::AlbumPicker<'a>);
impl<'a> AlbumPicker<'a> {
    pub fn new(id: impl Into<String>, value: &'a mut Option<u64>, entries: &'a [AlbumEntry]) -> Self {
        Self(picker::AlbumPicker::new(id, value, entries).labels(picker::Labels {
            choose: crate::i18n::tr("Choose an album…"),
            albums: crate::i18n::tr("Albums"),
            search: crate::i18n::tr("Search albums"),
            empty: crate::i18n::tr("No albums yet"),
            no_match: crate::i18n::tr("No albums match"),
            menu: ["Cut", "Copy", "Paste", "Select All"].map(crate::i18n::tr),
            edges: None,
        }))
    }
    pub fn width(self, width: f32) -> Self {
        Self(self.0.width(width))
    }
    pub fn empty_text(self, text: impl Into<String>) -> Self {
        Self(self.0.empty_text(text))
    }
    pub fn show(self, ui: &mut Ui) -> Response {
        self.0.edges(crate::text_field::options(ui.ctx()).edges).show(ui)
    }
    pub fn show_with_choices(self, ui: &mut Ui, choices: impl FnMut(&mut Ui) -> bool) -> Response {
        self.0.edges(crate::text_field::options(ui.ctx()).edges).show_with_choices(ui, choices)
    }
}
pub fn entries_from(cat: &lightcraft_catalog::Catalog, blocked: impl Fn(&lightcraft_catalog::Album) -> Option<String>) -> Vec<AlbumEntry> {
    let mut entries = lightcraft_workspace_runtime::intake::album_entries(cat);
    for entry in &mut entries {
        if !entry.folder {
            entry.blocked = cat.album(lightcraft_catalog::AlbumId(entry.id)).and_then(&blocked);
        }
    }
    entries
}

#[cfg(test)]
#[path = "album_picker/tests.rs"]
mod sdk_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn e(id: u64, name: &str, parent: Option<u64>, folder: bool, smart: bool) -> AlbumEntry {
        AlbumEntry { id, name: name.into(), parent, depth: 0, folder, smart, blocked: None }
    }

    /// [UTILS] (folder) > Excluded | Hidden Photos (smart), Uncurated (smart); Trip; Weddings >
    /// Tuscany Wedding
    fn sample() -> Vec<AlbumEntry> {
        let mut v = vec![
            e(1, "[UTILS]", None, true, false),
            e(2, "Excluded | Hidden Photos", Some(1), false, true),
            e(3, "Uncurated", Some(1), false, true),
            e(4, "Trip", None, false, false),
            e(5, "Weddings", None, true, false),
            e(6, "Tuscany Wedding", Some(5), false, true),
        ];
        set_depths(&mut v);
        v
    }

    #[test]
    fn paths_and_depths_follow_the_folders() {
        let v = sample();
        assert_eq!(path_label(&v, 2), "[UTILS] / Excluded | Hidden Photos");
        assert_eq!(path_label(&v, 4), "Trip");
        assert_eq!(path_label(&v, 99), "");
        assert_eq!(v.iter().map(|e| e.depth).collect::<Vec<_>>(), vec![0, 1, 1, 0, 0, 1]);
        assert_eq!(ancestors(&v, 6), vec![5]);
        assert!(ancestors(&v, 4).is_empty());
    }

    #[test]
    fn the_tree_hides_what_closed_folders_hold() {
        let v = sample();
        let ids = |open: &[u64]| visible_tree(&v, open).into_iter().map(|i| v[i].id).collect::<Vec<_>>();
        assert_eq!(ids(&[]), vec![1, 4, 5], "folders closed: only the top level");
        assert_eq!(ids(&[1]), vec![1, 2, 3, 4, 5]);
        assert_eq!(ids(&[1, 5]), vec![1, 2, 3, 4, 5, 6]);
    }

    /// Cycles, dangling parents and excessively deep chains finish with bounded paths and depths.
    #[test]
    fn damaged_parent_chains_are_bounded() {
        let mut entries = vec![e(1, "Loop A", Some(2), true, false), e(2, "Loop B", Some(1), true, false), e(3, "Photo", Some(1), false, false)];
        set_depths(&mut entries);
        assert!(ancestors(&entries, 3).len() <= 3);
        assert_eq!(search(&entries, "photo"), vec![2]);
        assert_eq!(visible_tree(&entries, &[1, 2]), vec![0, 1, 2]);
        let mut deep: Vec<_> = (1..1000).map(|id| e(id, "Deep", Some(id + 1), true, false)).collect();
        deep.push(e(1000, "End", None, true, false));
        set_depths(&mut deep);
        assert!(deep.iter().all(|entry| entry.depth <= 65));
        assert!(ancestors(&deep, 1).len() <= 65);
        assert!(path_label(&deep, 1).split(" / ").count() <= 66);
        assert_eq!(path_label(&[e(1, "Orphan", Some(99), false, false)], 1), "Orphan");
    }

    /// Big libraries stay quick: 20,000 albums in nested folders are laid out and searched in well
    /// under a second (folder paths are worked out once, not per row by scanning every album).
    #[test]
    fn many_albums_stay_quick() {
        let mut v = Vec::new();
        let mut paths = Vec::new();
        for f in 0..200u64 {
            v.push(e(f * 101 + 1, &format!("Folder {f}"), None, true, false));
            for a in 0..100u64 {
                v.push(e(f * 101 + 2 + a, &format!("Wedding {f}-{a}"), Some(f * 101 + 1), false, a % 2 == 0));
                paths.push(format!("folder {f} / wedding {f}-{a}"));
            }
        }
        let want = paths.iter().filter(|p| ["folder", "7", "wedding"].iter().all(|w| p.contains(w))).count();
        let start = std::time::Instant::now();
        set_depths(&mut v);
        let open: Vec<u64> = (0..200u64).map(|f| f * 101 + 1).collect();
        assert_eq!(visible_tree(&v, &open).len(), v.len());
        assert_eq!(search(&v, "folder 7 wedding").len(), want);
        assert!(start.elapsed() < std::time::Duration::from_secs(1), "took {:?}", start.elapsed());
    }

    /// Every word typed is in the album's path (folders included), in any case; names that start
    /// with it come first; folders themselves aren't results.
    #[test]
    fn search_finds_albums_by_any_part_of_their_path() {
        let v = sample();
        let ids = |q: &str| search(&v, q).into_iter().map(|i| v[i].id).collect::<Vec<_>>();
        assert_eq!(ids("excl"), vec![2]);
        assert_eq!(ids("UTILS"), vec![2, 3], "a folder's name finds what it holds");
        assert_eq!(ids("utils uncur"), vec![3], "every word must match");
        assert_eq!(ids("t"), vec![4, 6, 2, 3], "names starting with it first (Trip, Tuscany Wedding), then the rest, each in sidebar order");
        assert_eq!(ids("  "), Vec::<u64>::new(), "an empty search isn't a search");
        assert_eq!(ids("zzz"), Vec::<u64>::new());
        let mut accents = vec![e(7, "Été", None, false, false)];
        set_depths(&mut accents);
        assert_eq!(search(&accents, "été").len(), 1);
    }
}
