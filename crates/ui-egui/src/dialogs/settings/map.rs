//! Settings › Map: host adapter for the workspace view.
//!
//! The tile-cache walk, the Esri key file, documentation links and the opened Map view stay in the
//! host; `lightcraft_workspace_ui::settings::map` owns the controls and typed actions.

use lightcraft_workspace_api::settings::{ARCGIS_SIGN_UP, MAP_DOCS, MapAction, MapCacheInfo, MapDraft};
use lightcraft_workspace_runtime::settings as runtime_settings;
use lightcraft_workspace_ui::settings::map as view;

use crate::LightcraftApp;
use crate::theme::Tokens;
use lightcraft_engine::activity::{Activity, Cancel};

/// A measurement of the tile cache (bytes, tiles) running on a worker thread: it lands here.
type CacheJob = std::sync::Arc<std::sync::Mutex<Option<(u64, u64)>>>;

/// What measures the cache under a folder: bytes, tiles (a test puts a slow one in its place).
type Measure = std::sync::Arc<dyn Fn(&std::path::Path) -> (u64, u64) + Send + Sync>;

/// A measurement still running after this long shows in the activity stack, as the free-space read
/// does: most caches answer at once, and the tab measures every 5 s, so a row for each would flash.
const SHOW_ROW_AFTER: std::time::Duration = std::time::Duration::from_millis(200);

/// The activity stack's label for a slow measurement (English; the stack translates it).
const MEASURING_LABEL: &str = "Measuring the map tile cache";

/// What Settings ▸ Map remembers between frames (egui temporary memory: never saved): the custom
/// server's fields as typed, the last refusal, and the cache size with when it was measured.
#[derive(Clone, Default)]
struct HostMapState {
    draft: MapDraft,
    /// The last measurement that finished: bytes, tiles, when.
    cache: Option<(u64, u64, f64)>,
    /// A measurement under way (the last one stays shown meanwhile).
    measuring: Option<CacheJob>,
}

/// Measure the tile cache under `root` on a worker thread (it walks the cache folder, up to a
/// million files): the result lands in the job. Where no thread can be started (the web) it is
/// measured at once.
fn measure_cache(root: Option<std::path::PathBuf>, activity: &Activity) -> CacheJob {
    measure_cache_with(
        root,
        activity,
        std::sync::Arc::new(|root: &std::path::Path| {
            let info = std::panic::catch_unwind(|| lightcraft_engine::map::cache::info(root)).unwrap_or_default();
            (info.bytes, info.tiles)
        }),
    )
}

fn store(job: &CacheJob, r: (u64, u64)) {
    *job.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(r);
}

/// [`measure_cache`] with `measure` doing the walk. The walk runs on its own thread; once it has
/// taken more than [`SHOW_ROW_AFTER`] the worker shows it in the activity stack (it can't stop:
/// `Cancel::No`) until its result has landed in the job.
fn measure_cache_with(root: Option<std::path::PathBuf>, activity: &Activity, measure: Measure) -> CacheJob {
    let job = CacheJob::default();
    let Some(root) = root else {
        store(&job, (0, 0));
        return job;
    };
    let (out, worker_root, activity, inline) = (job.clone(), root.clone(), activity.clone(), measure.clone());
    let started = std::thread::Builder::new().name("map-cache-size".into()).spawn(move || {
        let row = |a: &Activity| a.start("cache", MEASURING_LABEL, Cancel::No);
        let (tx, rx) = std::sync::mpsc::channel();
        let (walk, walk_root) = (measure.clone(), worker_root.clone());
        let walking = std::thread::Builder::new().name("map-cache-walk".into()).spawn(move || {
            let _ = tx.send(walk(&walk_root));
        });
        // `_row` is dropped only after the result is stored
        let (r, _row) = match walking {
            Ok(_) => match rx.recv_timeout(SHOW_ROW_AFTER) {
                Ok(r) => (r, None),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    let g = row(&activity);
                    (rx.recv().unwrap_or_default(), Some(g))
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => ((0, 0), None),
            },
            // no second thread: the walk runs here, shown from the start
            Err(_) => {
                let g = row(&activity);
                (measure(&worker_root), Some(g))
            }
        };
        store(&out, r);
    });
    if started.is_err() {
        store(&job, inline(&root));
    }
    job
}

/// Settings ▸ Map: tile source, custom server, tile cache, documentation links and the Esri key.
pub(super) fn map_tab(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let id = egui::Id::unique("settings:mapDraft");
    let mut host: HostMapState = ui.data_mut(|m| m.get_temp::<HostMapState>(id)).unwrap_or_default();
    let labels = super::labels(ui.ctx());
    let now = app.tick_now();
    if let Some(job) = &host.measuring {
        let landed = job.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
        match landed {
            Some((bytes, tiles)) => {
                host.cache = Some((bytes, tiles, now));
                host.measuring = None;
            }
            None => {
                if super::controls::live(ui) {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
    }
    if host.measuring.is_none() && host.cache.is_none_or(|(_, _, at)| now - at > 5.0) && super::controls::live(ui) {
        let session = app.runtime().session();
        host.measuring = Some(measure_cache(session.map.cache_root.clone(), &session.activity));
        ui.ctx().request_repaint();
    }
    let cache = host.cache.map(|(bytes, tiles, _)| MapCacheInfo { bytes, tiles });
    let mut state = runtime_settings::map_settings(app.runtime().session(), cache);
    let actions = view::show(ui, t, &labels, super::chrome(ui.ctx()), &mut state, &mut host.draft);
    for action in actions {
        if let Err(error) = runtime_settings::validate_map_action(&state, &action) {
            host.draft.error = Some(error);
            continue;
        }
        match action {
            MapAction::OpenMapDocs => {
                if let Err(error) = crate::links::open(app, MAP_DOCS) {
                    app.toast(ui.ctx(), error);
                }
            }
            MapAction::OpenArcgisSignUp => {
                if let Err(error) = crate::links::open(app, ARCGIS_SIGN_UP) {
                    app.toast(ui.ctx(), error);
                }
            }
            MapAction::ClearCache => {
                if let Err(error) = app.run("map.clearCache", serde_json::json!({})) {
                    app.toast(ui.ctx(), error);
                }
                host.cache = None;
                host.measuring = None;
            }
            MapAction::SetEsriKey(_) => {
                let result = runtime_settings::map_command(&state, &action).and_then(|command| {
                    let Some((id, params)) = command else { return Ok(serde_json::Value::Null) };
                    app.run(id, params)
                });
                match result {
                    Ok(_) => {
                        ui.data_mut(|d| d.remove::<String>(egui::Id::unique("settings:esriKeyDraft")));
                    }
                    Err(error) => app.toast(ui.ctx(), error),
                }
            }
            MapAction::ClearEsriKey => {
                if let Ok(Some((id, params))) = runtime_settings::map_command(&state, &action)
                    && let Err(error) = app.run(id, params)
                {
                    app.toast(ui.ctx(), error);
                }
                ui.data_mut(|d| d.remove::<String>(egui::Id::unique("settings:esriKeyDraft")));
            }
            MapAction::SelectSource(_) | MapAction::ApplyCustom { .. } => match runtime_settings::map_command(&state, &action) {
                Ok(Some((id, params))) => match app.run(id, params) {
                    Ok(_) => host.draft.error = None,
                    Err(error) => host.draft.error = Some(error),
                },
                Ok(None) => {}
                Err(error) => host.draft.error = Some(error),
            },
        }
    }
    ui.data_mut(|m| m.insert_temp(id, host));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::{Duration, Instant};

    fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
        let until = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < until, "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A cache that takes its time to measure (a big one on a slow drive) shows in the activity
    /// stack until its size has landed (CodeRabbit on #4243).
    #[test]
    fn a_slow_measurement_shows_in_the_activity_stack_until_it_lands() {
        let activity = Activity::default();
        let (release, wait) = mpsc::channel::<()>();
        let wait = Mutex::new(wait);
        let job = measure_cache_with(
            Some(std::env::temp_dir()),
            &activity,
            Arc::new(move |_: &std::path::Path| {
                // answers once the test lets it (or after 10 s, so a broken test can't hang)
                let _ = wait.lock().unwrap().recv_timeout(Duration::from_secs(10));
                (7, 3)
            }),
        );
        let shown = |a: &Activity| a.list().iter().any(|t| t.kind == "cache" && t.label == MEASURING_LABEL && !t.cancellable);
        wait_for("the slow measurement never showed in the activity stack", || shown(&activity));
        assert_eq!(*job.lock().unwrap(), None, "still measuring");
        release.send(()).unwrap();
        wait_for("the size never landed", || job.lock().unwrap().is_some());
        assert_eq!(*job.lock().unwrap(), Some((7, 3)));
        wait_for("the row stayed after the size landed", || !shown(&activity));
    }

    /// Without a cache folder there is nothing to walk: no thread, no row.
    #[test]
    fn no_cache_folder_measures_nothing() {
        let activity = Activity::default();
        let job = measure_cache_with(None, &activity, Arc::new(|_: &std::path::Path| (1, 1)));
        assert_eq!(*job.lock().unwrap(), Some((0, 0)));
        assert!(activity.list().is_empty());
    }
}
