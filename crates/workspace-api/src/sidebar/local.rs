//! Local filesystem browser rows and menu intents.
use super::folders::{folder_key, folder_within, same_folder};

/// The key of the Browse Folder… row, and of the one that brings hidden places back.
pub const LOCAL_BROWSE: &str = "local:browse";
pub const LOCAL_RESTORE: &str = "local:restoreHidden";

/// A folder holding library photos, as Synchronize Folder… should open it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncTarget {
    pub name: String,
    pub disk: bool,
}

/// One hidden place listed under “Show N hidden locations”.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HiddenPlace {
    pub name: String,
    pub path: String,
}

/// One top-level Local place in the sidebar tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalPlace {
    pub name: String,
    pub path: String,
    /// Catalog folder identity (`folder_key`), used for selection and reveal.
    pub key: String,
    pub builtin: bool,
    pub transient: bool,
    pub reveal: bool,
    pub sync: Option<SyncTarget>,
}

/// One subfolder listed inside a Local place's tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalFolder {
    pub name: String,
    pub path: String,
    pub key: String,
    pub sync: Option<SyncTarget>,
}

/// Local's top-level folders and how the folder being browsed sits among them.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct LocalPlaces {
    /// (label, path) of each top-level folder, in order.
    pub places: Vec<(String, String)>,
    /// The top-level folder the browsed folder lies in (the innermost one).
    pub owner: Option<usize>,
    /// A folder listed only for this session because the browsed folder is in no saved location.
    pub browse_root: Option<String>,
}

/// The Local tree for one frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalSnapshot {
    pub library: u64,
    pub places: Vec<LocalPlace>,
    pub current: Option<String>,
    pub current_key: Option<String>,
    pub hidden: Vec<HiddenPlace>,
    pub browse_available: bool,
}

/// What a Local row's context menu asks the host to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalMenuAction {
    AddToLocal { path: String },
    RemoveFromLocal { path: String },
    Rename { path: String, name: String },
    MoveFolder { path: String },
    Reveal { path: String },
    Synchronize { path: String, name: String, disk: bool },
    RestoreHidden { path: Option<String> },
}

/// The last path component, as Local's saved-root labels show a folder.
pub fn folder_label(path: &str) -> String {
    std::path::Path::new(path).file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_else(|| path.to_string())
}

/// Local's built-in places under `home` as (English name, path), in order. The names are keys
/// for translation, never folder names: the folders on disk keep their own.
pub fn default_places(home: &str) -> Vec<(&'static str, String)> {
    if home.is_empty() {
        return Vec::new();
    }
    [("Pictures", "Pictures"), ("Desktop", "Desktop"), ("Downloads", "Downloads"), ("Home", "")]
        .into_iter()
        .map(|(name, sub)| (name, if sub.is_empty() { home.to_string() } else { std::path::Path::new(home).join(sub).to_string_lossy().to_string() }))
        .collect()
}

/// Whether `path` is one of Local's built-in places (the home folder, Pictures, Desktop,
/// Downloads, or a place the host listed itself).
pub fn builtin_place_in(injected: Option<&[(String, String)]>, home: &str, path: &str) -> bool {
    match injected {
        Some(places) => places.iter().any(|(_, p)| same_folder(p, path)),
        None => default_places(home).iter().any(|(_, p)| same_folder(p, path)),
    }
}

/// Local's top-level folders, in order: built-in places, saved roots, then — only when the
/// browsed folder lies in none of those — a session root for it.
pub fn local_places(
    builtin: Vec<(String, String)>,
    saved: &[String],
    browsing: Option<&str>,
    browse_root: Option<&str>,
    hidden: &[String],
) -> LocalPlaces {
    local_places_with_unlisted(builtin, saved, browsing, browse_root, hidden, &[])
}

/// [`local_places`] with the hidden folders above the browsed folder, so a hidden ancestor never
/// reveals the browsed folder inside an outer tree.
pub fn local_places_with_unlisted(
    builtin: Vec<(String, String)>,
    saved: &[String],
    browsing: Option<&str>,
    browse_root: Option<&str>,
    hidden: &[String],
    unlisted: &[String],
) -> LocalPlaces {
    let is_hidden = |p: &str| hidden.iter().any(|h| same_folder(h, p));
    let listed_below = |current: &str, root: &str| {
        folder_within(current, root) && !unlisted.iter().any(|h| !same_folder(h, root) && folder_within(current, h) && folder_within(h, root))
    };
    let mut places = builtin;
    for path in saved {
        if !places.iter().any(|(_, p)| same_folder(p, path)) {
            places.push((folder_label(path), path.clone()));
        }
    }
    places.retain(|(_, p)| !is_hidden(p));
    let mut out = LocalPlaces::default();
    if let Some(c) = browsing
        && !places.iter().any(|(_, p)| listed_below(c, p))
    {
        let root = browse_root.filter(|r| listed_below(c, r)).unwrap_or(c);
        if !is_hidden(root) {
            places.push((folder_label(root), root.to_string()));
            out.browse_root = Some(root.to_string());
        }
    }
    if let Some(c) = browsing {
        let through_hidden = |p: &str| hidden.iter().any(|h| folder_within(c, h) && folder_within(h, p));
        out.owner = places
            .iter()
            .enumerate()
            .filter(|(_, (_, p))| listed_below(c, p) && !through_hidden(p))
            .max_by_key(|(_, (_, p))| folder_key(p).len())
            .map(|(i, _)| i);
    }
    out.places = places;
    out
}

/// The Local tree for one library generation, with built-in/transient/reveal flags resolved.
pub fn local_snapshot(
    library: u64,
    places: &LocalPlaces,
    current: Option<&str>,
    hidden: Vec<(String, String)>,
    browse_available: bool,
    injected: Option<&[(String, String)]>,
    home: &str,
) -> LocalSnapshot {
    LocalSnapshot {
        library,
        places: places
            .places
            .iter()
            .enumerate()
            .map(|(i, (name, path))| LocalPlace {
                name: name.clone(),
                path: path.clone(),
                key: folder_key(path),
                builtin: builtin_place_in(injected, home, path),
                transient: places.browse_root.as_deref() == Some(path.as_str()),
                reveal: places.owner == Some(i),
                sync: None,
            })
            .collect(),
        current: current.map(str::to_string),
        current_key: current.map(folder_key),
        hidden: hidden.into_iter().map(|(name, path)| HiddenPlace { name, path }).collect(),
        browse_available,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_standard_places_under_a_home_are_built_in_and_nothing_else_is() {
        let home = "/home/example";
        for path in [home, "/home/example/", "/home/example/Pictures", "/home/example/Pictures/", "/home/example/Desktop", "/home/example/Downloads"]
        {
            assert!(builtin_place_in(None, home, path), "{path}");
        }
        for path in ["/home/example/Pictures/Trip", "/home/example/Documents", "/home/other", "/home", "Pictures"] {
            assert!(!builtin_place_in(None, home, path), "{path}");
        }
        assert!(!builtin_place_in(None, "", "Pictures") && !builtin_place_in(None, "", ""));
        let injected = vec![("Sandbox".to_string(), "/lightcraft-test/home".to_string())];
        assert!(builtin_place_in(Some(&injected), home, "/lightcraft-test/home"));
        assert!(!builtin_place_in(Some(&injected), home, "/home/example/Pictures"));
    }

    #[test]
    fn equivalent_paths_are_one_local_location() {
        for (home, sep) in [("D:\\Example", '\\'), ("D:/Example", '/'), ("/home/example", '/')] {
            let builtin: Vec<(String, String)> =
                ["Pictures", "Desktop", "Downloads"].iter().map(|s| (s.to_string(), format!("{home}{sep}{s}"))).collect();
            for (_, p) in builtin.clone() {
                let flipped = p.replace(['/', '\\'], if sep == '/' { "\\" } else { "/" });
                for browsing in [flipped.clone(), format!("{p}{sep}"), p.replacen("D:", "d:", 1)] {
                    let l = local_places(builtin.clone(), std::slice::from_ref(&browsing), Some(&browsing), None, &[]);
                    let names: Vec<&str> = l.places.iter().map(|(n, _)| n.as_str()).collect();
                    assert_eq!(names, ["Pictures", "Desktop", "Downloads"], "{p} browsed as {browsing}");
                    assert_eq!(l.places[l.owner.unwrap()].1, p, "the built-in row is the one highlighted");
                }
                let l = local_places(builtin.clone(), &[], None, None, std::slice::from_ref(&flipped));
                assert_eq!(l.places.len(), 2, "hidden {flipped}");
            }
        }
        let l = local_places(vec![("Pictures".into(), "/home/example/Pictures".into())], &[], Some("/home/example/Pictures2"), None, &[]);
        let names: Vec<&str> = l.places.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["Pictures", "Pictures2"]);
    }

    #[test]
    fn hidden_folder_is_not_revealed_in_an_outer_tree() {
        let builtin = || vec![("Pictures".to_string(), "/home/example/Pictures".to_string()), ("Home".to_string(), "/home/example".to_string())];
        let kept = ["/home/example/AppData/Temp/lc".to_string()];
        let l = local_places_with_unlisted(builtin(), &kept, Some("/home/example/AppData/Temp/lc"), None, &[], &[]);
        assert_eq!(l.owner, Some(2), "shown as its own kept row");
        for browsing in ["/home/example/AppData/Temp/lc", "/home/example/AppData/Temp/lc/Day 1"] {
            let l = local_places_with_unlisted(builtin(), &kept, Some(browsing), None, &["/home/example/AppData/Temp/lc/".into()], &[]);
            let names: Vec<&str> = l.places.iter().map(|(n, _)| n.as_str()).collect();
            assert_eq!(names, ["Pictures", "Home"], "{browsing}");
            assert_eq!((l.owner, l.browse_root.as_deref()), (None, None), "Home does not open down to {browsing}");
        }
        let l = local_places_with_unlisted(builtin(), &[], Some("/home/example/Pictures/Trip"), None, &["/home/example".into()], &[]);
        let names: Vec<&str> = l.places.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!((names, l.owner), (vec!["Pictures"], Some(0)));
    }
}
