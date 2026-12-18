//! Compatibility path for the Keywording box now drawn by `lightcraft-workspace-ui`.
//!
//! The host's Keyword List and the reusable add-keyword flow tests still reach the shared add
//! field's focus check here; the box itself, its drafts, offers, chips, sets and suggestions live
//! in the engine-free workspace layer.

#[cfg(test)]
pub(crate) use lightcraft_workspace_ui::keywords::field_focused;

#[cfg(test)]
mod flow_tests;

#[cfg(test)]
mod compat_tests {
    use lightcraft_catalog::{Catalog, Op, Photo, PhotoId, Source};
    use lightcraft_workspace_api::keywords::Chip;
    use lightcraft_workspace_runtime::keywords;

    fn library(keywords: &[&[&str]]) -> (Catalog, Vec<PhotoId>) {
        let mut c = Catalog::new();
        let mut ids = Vec::new();
        for k in keywords {
            let id = c.alloc_photo_id();
            let mut p = Photo::new(id, Source::Demo { scene: 1 }, "a.jpg", "JPEG", 3, 2, "2026-01-01");
            p.meta.keywords = k.iter().map(|s| s.to_string()).collect();
            c.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
            ids.push(id);
        }
        (c, ids)
    }

    fn shown(chips: &[Chip]) -> Vec<(&str, usize, usize)> {
        chips.iter().map(|c| (c.path.as_str(), c.have, c.of)).collect()
    }

    /// A photo listed twice in the selection counts once, and one that isn't in the library not at
    /// all: "On 1 of 2", not "On 2 of 4".
    #[test]
    fn the_counts_are_of_photos_not_ids() {
        let (c, ids) = library(&[&["beach"], &["sea"]]);
        let selection = [ids[0], ids[0], ids[1], PhotoId(999)];
        assert_eq!(shown(&keywords::chips(&c, &selection)), [("beach", 1, 2), ("sea", 1, 2)]);
        assert_eq!(shown(&keywords::will_export(&c, &selection)), [("beach", 1, 2), ("sea", 1, 2)]);
        let ticks = crate::panels::keyword_list::Ticks::of(&c, &selection);
        assert_eq!(ticks.tick("beach"), crate::panels::keyword_list::Tick::Some);
        assert_eq!(crate::panels::keyword_list::Ticks::of(&c, &[ids[0], ids[0]]).tick("beach"), crate::panels::keyword_list::Tick::All);
    }
}
