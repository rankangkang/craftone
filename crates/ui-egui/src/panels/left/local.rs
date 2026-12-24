use lightcraft_workspace_api::sidebar::{
    LOCAL_RESTORE, LocalMenuAction, LocalSnapshot, SyncTarget, library_node_for, local_places_with_unlisted as api_local_places_with_unlisted,
};
use lightcraft_workspace_runtime::sidebar::{folders as folders_runtime, local as runtime};
use lightcraft_workspace_ui::sidebar::local as view;

use super::folders::{can_move_folder, move_folder_item, reveal_folder, synchronize_folder};
use super::rows::{MenuAt, host_menu, words};
use super::{LibrarySource, LightcraftApp, SidebarSection, json};

pub(crate) use lightcraft_workspace_api::sidebar::{LocalPlaces, folder_label, same_folder};

/// Local's folders as they stand this frame, and the folder being browsed among them.
pub(super) struct LocalNow {
    pub(super) places: LocalPlaces,
    current: Option<String>,
    /// The places removed from Local, as (name, path), in the order they were hidden.
    hidden: Vec<(String, String)>,
}

/// Folders on this computer to browse without adding (Lightroom's Local): Pictures, Desktop,
/// Downloads, the home folder, the folder being browsed, and the folders kept with Browse
/// Folder…. Worked out every frame the sidebar shows, drawn or not: the row listed for this
/// session only (`local_browse_root`) follows the browsing. `None` where there is no Local (web).
pub(super) fn local_now(app: &mut LightcraftApp, ui: &egui::Ui) -> Option<LocalNow> {
    if !SidebarSection::Local.available() {
        return None;
    }
    let home = home_folder();
    let mut builtin = app.services.local_places.clone().unwrap_or_default();
    if app.services.local_places.is_none() {
        for (name, p) in default_places(&home) {
            // (checked off the UI thread: a home folder can be on a network share)
            if fs_cached(ui, "is-dir", &p, 5.0, |p| std::path::Path::new(p).is_dir()) == Some(true) {
                builtin.push((crate::i18n::tr(name).to_string(), p));
            }
        }
    }
    let browsing = app.runtime().session().browse.clone().filter(|_| app.runtime().session().source == LibrarySource::Folder);
    let current = browsing.as_ref().map(|b| b.path.clone());
    // a hidden built-in place keeps its name (Home, not the user's folder name)
    let name_of = |path: &str| builtin.iter().find(|(_, p)| same_folder(p, path)).map_or_else(|| folder_label(path), |(n, _)| n.clone());
    let hidden = app.ui.hidden_locations.iter().map(|h| (name_of(h), h.clone())).collect();
    let unlisted = current.as_deref().and_then(|path| fs_cached(ui, "unlisted-ancestors", path, 2.0, unlisted_ancestors));
    let mut places = local_places_with_unlisted(
        builtin,
        &app.ui.local_roots,
        current.as_deref(),
        app.ui.local_browse_root.as_deref(),
        &app.ui.hidden_locations,
        unlisted.as_deref().unwrap_or(&[]),
    );
    if current.is_some() && unlisted.is_none() {
        places.owner = None;
    }
    if current.is_some() && unlisted.is_some() {
        app.ui.local_browse_root = places.browse_root.clone();
    }
    Some(LocalNow { places, current, hidden })
}

/// The user's home folder, the engine's own reading of it (so the menu and the rename/move guard
/// agree); empty when the host has none.
fn home_folder() -> String {
    lightcraft_engine::library::home_folder().map(|h| h.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Local's built-in places under `home` as (English name, path), in order. The names are keys for
/// `tr`, never folder names: the folders on disk keep their own (Pictures, not "Bilder").
fn default_places(home: &str) -> Vec<(&'static str, String)> {
    if home.is_empty() {
        return Vec::new();
    }
    [("Pictures", "Pictures"), ("Desktop", "Desktop"), ("Downloads", "Downloads"), ("Home", "")]
        .into_iter()
        // joined with the platform's separator, like the paths browsing gives back
        .map(|(name, sub)| (name, if sub.is_empty() { home.to_string() } else { std::path::Path::new(home).join(sub).to_string_lossy().to_string() }))
        .collect()
}

/// Whether `path` is one of the places the host listed (`injected`, which replace the defaults)
/// or, without them, the ones under `home`.
#[cfg(test)]
fn builtin_place_in(injected: Option<&[(String, String)]>, home: &str, path: &str) -> bool {
    lightcraft_workspace_api::sidebar::builtin_place_in(injected, home, path)
}

/// Local's rows: each place as a folder tree, Browse Folder…, and the way back for hidden places.
pub(super) fn local_rows(app: &mut LightcraftApp, ui: &mut egui::Ui, now: &LocalNow) {
    let snapshot = runtime::snapshot(
        app.runtime().session(),
        &now.places,
        now.current.as_deref(),
        now.hidden.clone(),
        app.services.pick_folder.is_some(),
        app.services.local_places.as_deref(),
        &home_folder(),
    );
    let labels = words(ui.ctx());
    let list = subfolders as fn(&egui::Ui, &str) -> std::sync::Arc<Vec<(String, String)>>;
    let out = view::local_tree(ui, &snapshot, app.ui.show_counts, &labels, &list);
    let mut request: Option<(String, MenuAt)> = None;
    for event in &out.events {
        match event {
            view::LocalEvent::Browse => {
                let picked = app.services.pick_folder.as_mut().and_then(|f| f());
                if let Some(path) = picked {
                    match runtime::browse_command(app.runtime().session(), &snapshot, &path).and_then(|(command, params)| app.run(command, params)) {
                        Ok(result) => {
                            let dir = result["path"].as_str().unwrap_or(&path).to_string();
                            if let Ok((command, params)) = runtime::add_root_command(app.runtime().session(), &snapshot, &dir) {
                                let _ = app.run(command, params);
                            }
                        }
                        Err(e) => app.toast(ui.ctx(), e),
                    }
                }
            }
            view::LocalEvent::RestoreSingle { path } => {
                apply_local_action(app, ui, &snapshot, LocalMenuAction::RestoreHidden { path: Some(path.clone()) });
            }
            view::LocalEvent::RestoreMenu { key, rect } => request = Some((key.clone(), MenuAt::Rect(*rect))),
            view::LocalEvent::Activate { path } => {
                if let Err(e) =
                    runtime::browse_command(app.runtime().session(), &snapshot, path).and_then(|(command, params)| app.run(command, params))
                {
                    app.toast(ui.ctx(), e);
                }
            }
            view::LocalEvent::Menu { key, at, .. } => request = Some((key.clone(), MenuAt::Point(egui::pos2(at[0], at[1])))),
        }
    }
    host_menu(ui, "local", labels.text("Local"), out.side.response.as_ref(), request, |ui, key| {
        if key == LOCAL_RESTORE {
            if let Some(action) = view::hidden_places_menu(ui, &snapshot.hidden, &labels) {
                apply_local_action(app, ui, &snapshot, action);
            }
        } else if let Some(row) = out.row(key) {
            let folder_snapshot = {
                let (runtime, caches) = app.split_runtime_caches();
                let tree = caches.folder_tree(&runtime.session().catalog);
                folders_runtime::snapshot(runtime.session(), &tree)
            };
            let sync =
                library_node_for(&folder_snapshot.nodes, &row.path).map(|(node, name)| SyncTarget { name, disk: node.volume || !node.selectable });
            let reveal_label = app.services.reveal.is_some().then(|| crate::menus::reveal_label());
            let input = view::LocalMenuInput {
                pick_available: app.services.pick_folder.is_some() || app.services.picker.is_some(),
                can_move_folder: can_move_folder(app).is_ok(),
                reveal_label,
                sync,
            };
            if let Some(action) = view::local_context_menu(ui, row, &input, &labels) {
                apply_local_action(app, ui, &snapshot, action);
            }
        }
    });
}

fn apply_local_action(app: &mut LightcraftApp, ui: &mut egui::Ui, snapshot: &LocalSnapshot, action: LocalMenuAction) {
    match runtime::menu_plan(app.runtime().session(), snapshot, &action) {
        Ok(runtime::LocalPlan::Commands(commands)) => {
            for (command, params) in commands {
                if let Err(e) = app.run(command, params) {
                    app.toast(ui.ctx(), e);
                }
            }
        }
        Ok(runtime::LocalPlan::Rename { path, name }) => {
            app.ui.dialog = Some(crate::state::Dialog::TextPrompt {
                title: crate::i18n::tr_format!("Rename “{name}”", name = name),
                hint: "Folder name (renamed on disk; its photos follow)".into(),
                value: name,
                command: "folder.rename".into(),
                params: json!({"path": path}),
                key: "name".into(),
                scope: None,
            });
        }
        Ok(runtime::LocalPlan::MoveFolder { path }) => move_folder_item(app, ui, &path),
        Ok(runtime::LocalPlan::Reveal { path }) => reveal_folder(app, &path),
        Ok(runtime::LocalPlan::Synchronize { path, name, disk }) => synchronize_folder(app, ui.ctx(), &path, &name, disk),
        Err(e) => app.toast(ui.ctx(), e),
    }
}

/// Local's top-level folders and how the folder being browsed sits among them.
#[cfg(test)]
fn local_places(
    builtin: Vec<(String, String)>,
    saved: &[String],
    browsing: Option<&str>,
    browse_root: Option<&str>,
    hidden: &[String],
) -> LocalPlaces {
    lightcraft_workspace_api::sidebar::local_places(builtin, saved, browsing, browse_root, hidden)
}

fn local_places_with_unlisted(
    builtin: Vec<(String, String)>,
    saved: &[String],
    browsing: Option<&str>,
    browse_root: Option<&str>,
    hidden: &[String],
    unlisted: &[String],
) -> LocalPlaces {
    api_local_places_with_unlisted(builtin, saved, browsing, browse_root, hidden, unlisted)
}

fn unlisted_ancestors(path: &str) -> Vec<String> {
    runtime::unlisted_ancestors(path)
}

/// The subfolders of `path` (not hidden ones), sorted; listed on a worker thread at most every
/// 2 s per folder (empty until the first listing).
pub(super) fn subfolders(ui: &egui::Ui, path: &str) -> std::sync::Arc<Vec<(String, String)>> {
    fs_cached(ui, "subfolders", path, 2.0, list_subfolders).unwrap_or_default()
}

fn list_subfolders(path: &str) -> std::sync::Arc<Vec<(String, String)>> {
    let mut v: Vec<(String, String)> = std::fs::read_dir(path)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && !lightcraft_engine::walk::is_hidden_entry(e))
                .map(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    (name, e.path().to_string_lossy().to_string())
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|(n, _)| n.to_lowercase());
    v.into()
}

/// How many file-system answers for `ctx` are being worked out right now: [`fs_cached`]'s and the
/// Missing Photos count's. Rows appear (and the sidebar below them moves) when they land, so the
/// headless driver counts them as pending work and waits for them before acting on widget
/// positions.
pub(crate) fn fs_cached_running(ctx: &egui::Context) -> usize {
    fs_running_counter(ctx).load(std::sync::atomic::Ordering::Acquire)
}

/// The counter behind [`fs_cached_running`]: a worker adds one before it starts and takes it off
/// after its answer is stored.
pub(super) fn fs_running_counter(ctx: &egui::Context) -> std::sync::Arc<std::sync::atomic::AtomicUsize> {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<std::sync::Arc<std::sync::atomic::AtomicUsize>>(egui::Id::unique("fs-cached-running")).clone())
}

/// A file-system answer for `path` (`f(path)`), kept per `kind` and path and refreshed on a worker
/// thread at most every `every` seconds: a folder on a sleeping NAS, a dropped share or a
/// spinning-up drive never blocks a frame. `None` until the first answer arrives.
pub(crate) fn fs_cached<T: Clone + Send + 'static>(ui: &egui::Ui, kind: &'static str, path: &str, every: f64, f: fn(&str) -> T) -> Option<T> {
    struct Entry<T> {
        value: Option<T>,
        at: Option<f64>,
        running: bool,
    }
    type Cell<T> = std::sync::Arc<std::sync::Mutex<Entry<T>>>;
    let id = egui::Id::unique(("fs-cached", kind, path.to_string()));
    let now = ui.input(|i| i.time);
    let cell: Cell<T> = match ui.data(|d| d.get_temp::<Cell<T>>(id)) {
        Some(c) => c,
        None => {
            let c: Cell<T> = std::sync::Arc::new(std::sync::Mutex::new(Entry { value: None, at: None, running: false }));
            ui.data_mut(|d| d.insert_temp(id, c.clone()));
            c
        }
    };
    let lock = |c: &Cell<T>| c.lock().unwrap_or_else(std::sync::PoisonError::into_inner).value.clone();
    let start = {
        let mut e = cell.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let due = !e.running && e.at.is_none_or(|at| now - at >= every || now < at);
        if due {
            e.running = true;
            e.at = Some(now);
        }
        due
    };
    if start {
        use std::sync::atomic::Ordering;
        let running = fs_running_counter(ui.ctx());
        running.fetch_add(1, Ordering::AcqRel);
        // (settled when the work ends however it ends: a listing that panics must not stay running, nor keep
        // the count up, which `Headless::busy` waits on)
        struct Settle<T> {
            cell: Cell<T>,
            count: std::sync::Arc<std::sync::atomic::AtomicUsize>,
            repaint: egui::Context,
        }
        impl<T> Drop for Settle<T> {
            fn drop(&mut self) {
                self.cell.lock().unwrap_or_else(std::sync::PoisonError::into_inner).running = false;
                // after the answer is stored: a frame that sees the count drop also sees the answer
                self.count.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
                self.repaint.request_repaint();
            }
        }
        let (path, settle) = (path.to_string(), Settle { cell: cell.clone(), count: running.clone(), repaint: ui.ctx().clone() });
        let work = move || {
            let v = f(&path);
            settle.cell.lock().unwrap_or_else(std::sync::PoisonError::into_inner).value = Some(v);
            drop(settle);
        };
        #[cfg(not(target_arch = "wasm32"))]
        // (no thread to be had: the closure is dropped unrun, which settles it)
        let _ = std::thread::Builder::new().name("lc-fs-list".into()).spawn(work);
        #[cfg(target_arch = "wasm32")]
        work();
    }
    lock(&cell)
}

#[cfg(test)]
mod tests {
    use super::local_places;
    use crate::widgets::elide_head;

    #[test]
    fn the_standard_places_under_a_home_are_built_in_and_nothing_else_is() {
        let home = "/home/example";
        for path in [home, "/home/example/", "/home/example/Pictures", "/home/example/Pictures/", "/home/example/Desktop", "/home/example/Downloads"]
        {
            assert!(super::builtin_place_in(None, home, path), "{path}");
        }
        for path in ["/home/example/Pictures/Trip", "/home/example/Documents", "/home/other", "/home", "Pictures"] {
            assert!(!super::builtin_place_in(None, home, path), "{path}");
        }
        // no home: no standard places, and no relative ones
        assert!(!super::builtin_place_in(None, "", "Pictures") && !super::builtin_place_in(None, "", ""));
        // places the host listed replace the standard ones
        let injected = vec![("Sandbox".to_string(), "/lightcraft-test/home".to_string())];
        assert!(super::builtin_place_in(Some(&injected), home, "/lightcraft-test/home"));
        assert!(!super::builtin_place_in(Some(&injected), home, "/home/example/Pictures"));
    }

    #[test]
    fn injected_places_replace_the_machine_home() {
        let places = vec![("Sandbox".to_string(), "/lightcraft-test/home".to_string())];
        let services = crate::Services { local_places: Some(places.clone()), ..Default::default() };
        let mut app = crate::LightcraftApp::new(lightcraft_engine::Session::new(), services);
        let mut view = crate::headless::HeadlessView::new();
        let raw = crate::headless::HeadlessView::raw_input(egui::vec2(300.0, 200.0), 1.0, 0.0, vec![]);
        view.run(raw, |ui| {
            assert_eq!(super::local_now(&mut app, ui).unwrap().places.places, places);
        });
    }

    #[test]
    fn local_folder_rows_outside_the_viewport_skip_interactive_widgets() {
        let mut app = crate::LightcraftApp::new(lightcraft_engine::Session::new(), crate::Services::default());
        let mut view = crate::headless::HeadlessView::new();
        let places = (0..500).map(|index| (format!("Folder {index}"), format!("/lightcraft-test/folder-{index:04}"))).collect();
        let now = super::LocalNow { places: super::LocalPlaces { places, owner: None, browse_root: None }, current: None, hidden: Vec::new() };
        for frame in 0..3 {
            let raw = crate::headless::HeadlessView::raw_input(egui::vec2(300.0, 160.0), 1.0, frame as f64 / 60.0, vec![]);
            view.run(raw, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| super::local_rows(&mut app, ui, &now));
            });
            let widgets = crate::widgets::take_registry(&view.ctx);
            if frame == 2 {
                let rows = widgets.iter().filter(|(id, _)| id.starts_with("source:local:")).count();
                let toggles = widgets.iter().filter(|(id, _)| id.starts_with("folderToggle:")).count();
                assert_eq!(rows, 500, "offscreen rows remain available for scrolling");
                assert!((1..=10).contains(&toggles), "only visible rows build interactive widgets: {toggles}");
            }
        }
    }

    #[test]
    fn browsing_below_an_unlisted_folder_has_a_session_root() {
        let home = "/home/example";
        let hidden = format!("{home}/.hidden");
        let current = format!("{hidden}/Photos");
        let builtin = || vec![("Home".into(), home.into())];
        let unlisted = vec![hidden];
        let first = super::local_places_with_unlisted(builtin(), &[], Some(&current), None, &[], &unlisted);
        assert_eq!(first.browse_root.as_deref(), Some(current.as_str()));
        assert_eq!(first.owner, Some(1));
        let child = format!("{current}/Trip");
        let next = super::local_places_with_unlisted(builtin(), &[], Some(&child), first.browse_root.as_deref(), &[], &unlisted);
        assert_eq!(next.browse_root, first.browse_root);
        assert_eq!(next.owner, Some(1));
        let kept = super::local_places_with_unlisted(builtin(), std::slice::from_ref(&current), Some(&child), None, &[], &unlisted);
        assert_eq!(kept.browse_root, None);
        assert_eq!(kept.owner, Some(1));
        let deeper = format!("{current}/.private");
        let inside = format!("{deeper}/Trip");
        let unlisted = vec![unlisted[0].clone(), deeper];
        let moved = super::local_places_with_unlisted(builtin(), &[], Some(&inside), first.browse_root.as_deref(), &[], &unlisted);
        assert_eq!(moved.browse_root.as_deref(), Some(inside.as_str()));
        assert_eq!(moved.owner, Some(1));
    }

    #[test]
    fn subfolders_leave_out_hidden_folders() {
        let dir = std::env::temp_dir().join(format!("lc-ui-hidden-subfolders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for name in ["Shown", ".dot", "Hidden"] {
            std::fs::create_dir_all(dir.join(name)).unwrap();
        }
        #[cfg(windows)]
        assert!(std::process::Command::new("attrib").arg("+h").arg(dir.join("Hidden")).status().unwrap().success());
        #[cfg(target_os = "macos")]
        assert!(std::process::Command::new("chflags").arg("hidden").arg(dir.join("Hidden")).status().unwrap().success());
        let expected = if cfg!(any(windows, target_os = "macos")) { vec!["Shown"] } else { vec!["Hidden", "Shown"] };
        let listed = super::list_subfolders(&dir.to_string_lossy());
        assert_eq!(listed.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), expected);
        let unlisted = super::unlisted_ancestors(&dir.join(".dot/Photos").to_string_lossy());
        assert!(unlisted.contains(&dir.join(".dot").to_string_lossy().to_string()));
        if cfg!(any(windows, target_os = "macos")) {
            let unlisted = super::unlisted_ancestors(&dir.join("Hidden/Photos").to_string_lossy());
            assert!(unlisted.contains(&dir.join("Hidden").to_string_lossy().to_string()));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Width = characters, so a limit of 12 is "12 characters".
    fn fit(text: &str, max: usize) -> String {
        elide_head(text, max as f32, |s| s.chars().count() as f32)
    }

    #[test]
    fn a_label_that_fits_is_left_alone() {
        assert_eq!(fit("/Users/me/Pictures", 18), "/Users/me/Pictures");
    }

    #[test]
    fn a_long_path_loses_its_leading_folders_not_its_end() {
        assert_eq!(fit("/Users/me/Pictures/Lightroom", 20), "…/Pictures/Lightroom");
        assert_eq!(fit("/Users/me/Pictures/Lightroom", 12), "…/Lightroom");
    }

    #[test]
    fn a_single_name_too_long_is_cut_at_the_end() {
        assert_eq!(fit("2024-summer-holiday", 8), "2024-su…");
        assert_eq!(fit("2024-summer-holiday", 1), "…");
        assert_eq!(fit("2024-summer-holiday", 0), "…");
    }

    #[test]
    fn multibyte_names_are_cut_on_character_boundaries() {
        assert_eq!(fit("/写真/夏休み旅行の記録", 6), "夏休み旅行…");
    }

    fn names(v: &[(String, String)]) -> Vec<&str> {
        v.iter().map(|(n, _)| n.as_str()).collect()
    }

    /// A built-in location browsed (or picked) under another spelling of its path is the same
    /// row, not a second root — for every built-in, not just named ones.
    #[test]
    fn equivalent_paths_are_one_local_location() {
        for (home, sep) in [("D:\\Example", '\\'), ("D:/Example", '/'), ("/home/example", '/')] {
            let builtin: Vec<(String, String)> =
                ["Pictures", "Desktop", "Downloads"].iter().map(|s| (s.to_string(), format!("{home}{sep}{s}"))).collect();
            for (_, p) in builtin.clone() {
                // the browsed spelling: other separators, a trailing one, a different drive-letter case
                let flipped = p.replace(['/', '\\'], if sep == '/' { "\\" } else { "/" });
                for browsing in [flipped.clone(), format!("{p}{sep}"), p.replacen("D:", "d:", 1)] {
                    let l = local_places(builtin.clone(), std::slice::from_ref(&browsing), Some(&browsing), None, &[]);
                    assert_eq!(names(&l.places), ["Pictures", "Desktop", "Downloads"], "{p} browsed as {browsing}");
                    assert_eq!(l.places[l.owner.unwrap()].1, p, "the built-in row is the one highlighted");
                }
                // hiding under one spelling hides the other
                let l = local_places(builtin.clone(), &[], None, None, std::slice::from_ref(&flipped));
                assert_eq!(l.places.len(), 2, "hidden {flipped}");
            }
        }
        // a different folder is still added
        let l = local_places(vec![("Pictures".into(), "/home/example/Pictures".into())], &[], Some("/home/example/Pictures2"), None, &[]);
        assert_eq!(names(&l.places), ["Pictures", "Pictures2"]);
    }

    /// A folder inside a kept root is shown inside that root's tree: the root stays (its other
    /// subfolders stay reachable) and no second root appears; other kept roots stay too.
    #[test]
    fn browsing_below_a_kept_root_keeps_the_root() {
        let photos = "/data/Photos".to_string();
        let other = "/data/Scans".to_string();
        let saved = [photos.clone(), other.clone()];
        let builtin = || vec![("Home".to_string(), "/home/example".to_string())];
        for browsing in ["/data/Photos/2026/20260101", "/data/Photos/2026", "/data/Photos", "D:\\x"] {
            let l = local_places(builtin(), &saved, Some(browsing), None, &[]);
            let roots: Vec<&str> = l.places.iter().map(|(_, p)| p.as_str()).collect();
            if browsing.starts_with("/data") {
                assert_eq!(roots, ["/home/example", "/data/Photos", "/data/Scans"], "{browsing}");
                assert_eq!(l.owner, Some(1), "the Photos tree opens down to {browsing}");
                assert_eq!(l.browse_root, None);
            } else {
                assert_eq!(roots, ["/home/example", "/data/Photos", "/data/Scans", "D:\\x"], "a folder outside them gets a row");
            }
        }
        // the innermost containing root is the one that opens
        let l = local_places(builtin(), &["/home/example/Pictures".into()], Some("/home/example/Pictures/Trip"), None, &[]);
        assert_eq!(l.owner, Some(1));
    }

    /// A browsed folder outside every kept root gets a session row, which stays while browsing
    /// below it and gives way when browsing moves elsewhere.
    #[test]
    fn session_root_stays_while_browsing_below_it() {
        let l = local_places(Vec::new(), &[], Some("/t/base"), None, &[]);
        assert_eq!(l.browse_root.as_deref(), Some("/t/base"));
        let l = local_places(Vec::new(), &[], Some("/t/base/Trip/Day 1"), l.browse_root.as_deref(), &[]);
        assert_eq!((l.places.len(), l.browse_root.as_deref(), l.owner), (1, Some("/t/base"), Some(0)), "{l:?}");
        let l = local_places(Vec::new(), &[], Some("/elsewhere"), l.browse_root.as_deref(), &[]);
        assert_eq!(l.browse_root.as_deref(), Some("/elsewhere"));
        // hidden: no row at all
        let l = local_places(Vec::new(), &[], Some("/t/base"), None, &["/t/base/".into()]);
        assert!(l.places.is_empty() && l.browse_root.is_none());
    }

    /// A hidden folder inside a listed one (a kept folder beneath Home) is not revealed in that
    /// one's tree while it is browsed, nor are the folders below it; hiding Home itself still
    /// lets Pictures open down to a folder browsed inside it.
    #[test]
    fn hidden_folder_is_not_revealed_in_an_outer_tree() {
        let builtin = || vec![("Pictures".to_string(), "/home/example/Pictures".to_string()), ("Home".to_string(), "/home/example".to_string())];
        let kept = ["/home/example/AppData/Temp/lc".to_string()];
        let l = local_places(builtin(), &kept, Some("/home/example/AppData/Temp/lc"), None, &[]);
        assert_eq!(l.owner, Some(2), "shown as its own kept row");
        for browsing in ["/home/example/AppData/Temp/lc", "/home/example/AppData/Temp/lc/Day 1"] {
            let l = local_places(builtin(), &kept, Some(browsing), None, &["/home/example/AppData/Temp/lc/".into()]);
            assert_eq!(names(&l.places), ["Pictures", "Home"], "{browsing}");
            assert_eq!((l.owner, l.browse_root.as_deref()), (None, None), "Home does not open down to {browsing}");
        }
        let l = local_places(builtin(), &[], Some("/home/example/Pictures/Trip"), None, &["/home/example".into()]);
        assert_eq!((names(&l.places), l.owner), (vec!["Pictures"], Some(0)));
    }

    #[test]
    fn a_local_folder_lines_up_with_the_rows_above_and_its_triangle_stays_left_of_the_icon() {
        use crate::Services;
        use crate::headless::HeadlessView;
        use crate::panels::left::rows::{SideRow, SideSpec, side_list};
        let mut app = crate::LightcraftApp::new(lightcraft_engine::Session::new(), Services::default());
        let mut view = HeadlessView::new();
        let path = "/lightcraft-test/Pictures";
        let now = super::LocalNow {
            places: super::LocalPlaces { places: vec![("Pictures".into(), path.into())], owner: None, browse_root: None },
            current: None,
            hidden: Vec::new(),
        };
        let mut widgets = vec![];
        for frame in 0..3 {
            let raw = HeadlessView::raw_input(egui::vec2(300.0, 200.0), 1.0, frame as f64 / 60.0, vec![]);
            view.run(raw, |ui| {
                side_list(ui, SideSpec::new("test-sources", "Sources", true).flat(), vec![SideRow::new("all", "image", "All Photos")]);
                super::local_rows(&mut app, ui, &now);
            });
            widgets = crate::widgets::take_registry(&view.ctx);
        }
        let rect = |id: &str| widgets.iter().find(|(w, _)| w == id).unwrap_or_else(|| panic!("{id} not registered")).1;
        let (all, local) = (rect("label:all"), rect(&format!("label:local:{path}")));
        assert_eq!(local.left(), all.left(), "a top-level Local folder's name starts where All Photos' does");
        let triangle = rect(&format!("folderToggle:{path}"));
        let row = rect(&format!("source:local:{path}"));
        // the triangle is the row's first part, in the gutter before the icon and the name
        assert!(triangle.left() >= row.left() && triangle.center().x < local.left() + 24.0, "triangle {triangle:?} in {row:?} before {local:?}");
    }
}
