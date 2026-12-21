//! Present progress and completion of deliveries owned by the runtime.
use crate::LightcraftApp;
pub use delivery::ExportTask;
use lightcraft_workspace_runtime::delivery;
use serde_json::{Value, json};
#[cfg(test)]
use std::sync::{Arc, Mutex, atomic::Ordering, mpsc::channel};

fn available(app: &LightcraftApp) -> Result<(), String> {
    if app.export.is_some() || app.runtime().session().activity.any_of(&["multiExport"]) {
        return Err("an export is already running".into());
    }
    Ok(())
}

pub(crate) fn images(app: &mut LightcraftApp, p: &Value) -> Result<Value, String> {
    let shared = app.services.write_shared.is_some();
    let plan = delivery::Images::prepare(app.runtime_mut().session_mut(), p, crate::control::default_export_dir(), shared)?;
    let create = plan.create_new();
    if plan.background {
        available(app)?;
    }
    let (out, task) = {
        let (runtime, services) = app.split_runtime_services();
        let writer = if plan.background {
            delivery::Output::Worker {
                write: services.export_worker(create).ok_or("no background writer")?,
                adding: crate::i18n::tr("Adding to Apple Photos…").to_string(),
            }
        } else {
            delivery::Output::Inline(services.export_writer(create)?.as_mut())
        };
        plan.deliver(runtime.session_mut(), writer)?
    };
    if let Some(task) = task {
        app.export = Some(task)
    } else if app.ui.workflow.is_some() {
        crate::workspace::record_export(app, out.clone());
    }
    Ok(out)
}

pub(crate) fn variants(app: &mut LightcraftApp, p: &Value) -> Result<Value, String> {
    if app.export.is_some() || app.runtime().session().activity.any_of(&["multiExport"]) {
        return Err("An export is running".into());
    }
    let plan = delivery::Variants::prepare(app.runtime_mut().session_mut(), p)?;
    if p.get("background").and_then(Value::as_bool) != Some(true) || app.services.write_shared.is_none() {
        let writer = app.services.export_writer(true)?;
        return plan.inline(writer.as_mut());
    }
    let writer = app.services.export_worker(true).ok_or("No background writer")?;
    let total = plan.total();
    crate::tasks::submit(app, "Exporting multiple outputs", crate::tasks::Work::Outputs(Box::new(plan), writer), Default::default())?;
    Ok(json!({"started":true,"total":total}))
}

pub(crate) fn present(app: &mut LightcraftApp, ctx: &egui::Context, result: Result<Value, String>) {
    match result {
        Ok(report) => {
            let written = report["written"].as_u64().unwrap_or_default();
            let total = report["total"].as_u64().unwrap_or_default();
            let failed = report["failed"].as_u64().unwrap_or_default();
            let verified = report["verified"].as_u64().unwrap_or_default();
            let message = if report["cancelled"] == true {
                crate::i18n::tr_format!("Export cancelled. Wrote {written} of {total} files.", written = written, total = total)
            } else {
                crate::i18n::tr_format!(
                    "Wrote {written} files. Verified {verified} existing files. Failed {failed}.",
                    written = written,
                    verified = verified,
                    failed = failed
                )
            };
            crate::workspace::record_export(app, report);
            if failed > 0 {
                app.toast_error(ctx, message);
            } else {
                app.toast(ctx, message);
            }
        }
        Err(e) => app.toast_error(ctx, e),
    }
}

fn started(app: &mut LightcraftApp, task: ExportTask) -> Value {
    let total = task.total;
    app.export = Some(task);
    json!({"background":true,"total":total})
}
pub fn start_contact_sheet(app: &mut LightcraftApp, params: &Value) -> Result<Value, String> {
    available(app)?;
    let write = app.services.write_shared.clone();
    let task = delivery::start_contact_sheet(app.runtime_mut().session_mut(), params, write)?;
    Ok(started(app, task))
}
pub fn start_print(app: &mut LightcraftApp, params: &Value) -> Result<Value, String> {
    available(app)?;
    let write = app.services.write_shared.clone();
    let task = delivery::start_print(app.runtime_mut().session_mut(), params, write)?;
    Ok(started(app, task))
}

/// The toast's account of [`lightcraft_engine::export::AfterExport::run`]'s Apple Photos outcome.
pub fn apple_photos_note(outcome: &Value) -> String {
    if let Some(e) = outcome.get("error").and_then(Value::as_str) {
        return crate::i18n::tr_format!("not added to Apple Photos: {e}", e = e);
    }
    if let Some(why) = outcome.get("skipped").and_then(Value::as_str) {
        if outcome.get("cancelled").and_then(Value::as_bool) == Some(true) {
            return crate::i18n::tr("not added to Apple Photos (cancelled)").to_string();
        }
        return crate::i18n::tr_format!("not added to Apple Photos: {e}", e = why);
    }
    let n = outcome.get("imported").and_then(Value::as_u64).unwrap_or(0);
    let mut m = match outcome.get("album").and_then(Value::as_str) {
        Some(album) => crate::i18n::tr_format!("{n} added to Apple Photos album “{album}”", n = n, album = album),
        None => crate::i18n::tr_format!("{n} added to Apple Photos", n = n),
    };
    if let Some(w) = outcome.get("warning").and_then(Value::as_str) {
        m += &format!(" ({w})");
    }
    m
}

/// Per frame: when an Apple Photos import that no export task reports finishes (`app.export`
/// without `background`, `export.addToPhotos`), say how it went.
#[cfg(not(target_arch = "wasm32"))]
pub fn poll_photos(app: &mut LightcraftApp, ctx: &egui::Context) {
    let jobs = app.runtime().session().apple_photos_imports.all();
    if jobs.iter().any(|j| !j.finished()) {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
    for job in jobs {
        if job.take_announcement() {
            let outcome = job.json();
            let msg = apple_photos_note(&outcome);
            if outcome.get("error").is_some() {
                app.toast_for(ctx, msg, 15.0);
            } else {
                app.toast(ctx, msg);
            }
        }
    }
}

/// No Apple Photos on the web.
#[cfg(target_arch = "wasm32")]
pub fn poll_photos(_: &mut LightcraftApp, _: &egui::Context) {}

/// What a finished export says: how many files were written, skipped or failed, and the Apple Photos note.
fn export_summary(files: &[Value], photos: Option<&Value>, total: usize, cancelled: bool) -> String {
    let sheet = files.first().filter(|f| f["contactSheet"] == true);
    let ok = files.iter().filter(|f| f.get("path").is_some()).count();
    let failed: Vec<&Value> = files.iter().filter(|f| f.get("error").is_some()).collect();
    let skipped = files.iter().filter(|f| f.get("skipped").is_some()).count();
    let mut m = crate::i18n::tr_format!("Exported {ok} of {total} photo{}", if total == 1 { "" } else { "s" }, ok = ok, total = total);
    if let Some(sheet) = sheet {
        m = format!("Exported contact sheet: {} photos, {} pages", sheet["photos"], sheet["pages"]);
    }
    if let Some(pdf) = files.first().filter(|f| f["print"] == true) {
        m = format!("Printed to PDF: {} photos, {} pages", pdf["photos"], pdf["pages"]);
    }
    if skipped > 0 {
        m += &crate::i18n::tr_format!(" · {skipped} skipped (file exists)", skipped = skipped);
    }
    if let Some(first) = failed.first() {
        let reason = first["error"].as_str().unwrap_or("error");
        let details = first["file"].as_str().map_or_else(|| reason.to_string(), |file| format!("{file} — {reason}"));
        m += &crate::i18n::tr_format!(" · {} failed: {}", failed.len(), details);
    }
    if cancelled {
        m += " · cancelled";
    }
    if let Some(photos) = photos {
        m += " · ";
        m += &apple_photos_note(photos);
    }
    m
}

/// Per frame: keep the activity row up to date; when the batch finishes, report it.
pub fn poll(app: &mut LightcraftApp, ctx: &egui::Context) {
    let Some(task) = &app.export else { return };
    if !task.current(app.runtime().session()) {
        task.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        app.export = None;
        return;
    }
    match task.rx.try_recv() {
        Ok(r) => {
            let cancelled = matches!(&r, Ok((_, _, true)));
            let total = task.total;
            let warning = task.warning.clone();
            app.export = None;
            // Photos refused (permission, not installed…), or the files not where the subfolder suggests: leave
            // it on screen longer
            let photos_failed = matches!(&r, Ok((_, Some(p), _)) if p.get("error").is_some());
            let warned = r.is_ok() && warning.is_some();
            let msg = match r {
                Ok((files, photos, _)) => {
                    let mut m = export_summary(&files, photos.as_ref(), total, cancelled);
                    let mut last = json!({"files": files, "cancelled": cancelled, "applePhotos": photos});
                    if let Some(w) = &warning {
                        m += " · ";
                        m += crate::i18n::tr(w);
                        last["warning"] = json!(w);
                    }
                    crate::workspace::record_export(app, last);
                    m
                }
                Err(e) => {
                    crate::workspace::record_export(app, json!({"error": e}));
                    e
                }
            };
            if photos_failed || warned {
                app.toast_for(ctx, msg, 15.0);
            } else {
                app.toast(ctx, msg);
            }
        }
        Err(std::sync::mpsc::TryRecvError::Empty) => {
            task.progress();
        }
        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
            app.export = None;
            app.toast(ctx, crate::i18n::tr("Export stopped unexpectedly"));
        }
    }
}

#[cfg(test)]
mod contact_sheet_tests {
    use super::*;
    use crate::pick::{PickKind, PickRequest};
    use crate::state::Dialog;
    use std::time::{Duration, Instant};

    #[test]
    fn contact_sheet_menu_dialog_picker_and_background_export() {
        let asked = Arc::new(Mutex::new(Vec::<PickRequest>::new()));
        let requests = asked.clone();
        let bytes = Arc::new(Mutex::new(Vec::new()));
        let written = bytes.clone();
        let services = crate::Services {
            picker: Some(Box::new(move |req| {
                requests.lock().unwrap().push(req);
                let (tx, rx) = channel();
                tx.send(vec!["Contact Sheet.pdf".into()]).unwrap();
                Ok(rx)
            })),
            write_shared: Some(Arc::new(move |path, data| {
                assert_eq!(path, "Contact Sheet.pdf");
                *written.lock().unwrap() = data.to_vec();
                Ok(())
            })),
            ..Default::default()
        };
        // Exercise the menu/picker/background PDF workflow with a small procedural original.
        // A full-size demo makes this test's deadline depend on unrelated concurrent renders.
        let demo = lightcraft_engine::Session::with_demo();
        let id = demo.active().unwrap();
        let mut photo = (**demo.catalog.photo(id).unwrap()).clone();
        photo.width = 96;
        photo.height = 64;
        let mut session = lightcraft_engine::Session::new();
        session.catalog.apply(lightcraft_catalog::Op::AddPhoto { photo: Box::new(photo) }).unwrap();
        session.execute("library.select", &json!({"ids": [id.0], "active": id.0})).unwrap();
        let mut app = LightcraftApp::new(session, services);
        app.run("dialog.contactSheet", json!({})).unwrap();
        let Some(Dialog::ContactSheet { options }) = app.ui.dialog.as_mut() else { panic!("no contact sheet settings") };
        options.paper = "letter".into();
        options.landscape = true;
        let dialog = app.ui.dialog.take().unwrap();
        crate::panels::dialogs::confirm_dialog(&mut app, &dialog).unwrap();
        assert_eq!(app.pending_picks.len(), 1);
        let ctx = egui::Context::default();
        crate::pick::poll(&mut app, &ctx);
        assert!(app.pending_picks.is_empty());
        assert!(app.export.is_some(), "picker did not start export: {:?}", app.ui.toast);
        // a hang guard, not a speed check: the render queues behind other tests' demo scenes (generated one at a
        // time process-wide), which on a loaded machine takes minutes
        let deadline = Instant::now() + Duration::from_secs(300);
        loop {
            // Poll the real worker without starting unrelated gallery renders each frame.
            poll(&mut app, &ctx);
            if app.export.is_none() {
                break;
            }
            assert!(Instant::now() < deadline, "export did not finish");
            std::thread::sleep(Duration::from_millis(10));
        }
        let result = app.last_export_result.as_ref().unwrap_or_else(|| panic!("export failed: {:?}", app.ui.toast));
        let req = asked.lock().unwrap();
        assert_eq!(req[0].kind, PickKind::Save);
        assert_eq!(req[0].filter.as_ref().unwrap().1, &["pdf"]);
        assert_eq!(req[0].file_name.as_deref(), Some("Contact Sheet.pdf"));
        let b = bytes.lock().unwrap();
        assert!(b.starts_with(b"%PDF-1.4"));
        assert!(String::from_utf8_lossy(&b).contains("/MediaBox [0 0 792.00 612.00]"));
        assert_eq!(result["files"][0]["photos"], 1);
    }

    #[test]
    fn contact_sheet_export_shows_a_row_and_its_cross_stops_it() {
        let mut app = LightcraftApp::new(
            lightcraft_engine::Session::with_demo(),
            crate::Services { write_shared: Some(Arc::new(|_, _| Ok(()))), ..Default::default() },
        );
        let ids: Vec<_> = app.session.catalog.photos().take(24).map(|p| p.id.0).collect();
        start_contact_sheet(&mut app, &json!({"path": "Sheet.pdf", "ids": ids})).unwrap();
        let rows = app.session.activity.list();
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!((rows[0].kind, rows[0].label.as_str(), rows[0].total), ("export", "Exporting contact sheet", 24));
        assert!(rows[0].cancellable);
        app.session.activity.cancel(rows[0].id).unwrap();
        assert!(app.export.as_ref().unwrap().cancel.load(Ordering::Relaxed), "the stack's ✕ stops the sheet");
        let task = app.export.take().unwrap();
        assert!(task.rx.recv_timeout(Duration::from_secs(20)).unwrap().is_err(), "a stopped sheet is not written");
        drop(task);
        assert!(app.session.activity.list().is_empty(), "the row goes with the export");
    }

    #[test]
    fn cancelled_contact_sheet_never_calls_writer() {
        let mut app = LightcraftApp::new(
            lightcraft_engine::Session::with_demo(),
            crate::Services { write_shared: Some(Arc::new(|_, _| panic!("cancelled export wrote a file"))), ..Default::default() },
        );
        let ids: Vec<_> = app.session.catalog.photos().take(24).map(|p| p.id.0).collect();
        start_contact_sheet(&mut app, &json!({"path": "Cancelled.pdf", "ids": ids})).unwrap();
        app.export.as_ref().unwrap().cancel.store(true, Ordering::Relaxed);
        let task = app.export.take().unwrap();
        assert!(task.rx.recv_timeout(Duration::from_secs(20)).unwrap().is_err());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_claimed_during_multi_output_delivery_is_never_replaced() {
        let root = std::env::temp_dir().join(format!(
            "lc-competing-export-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let mut app = LightcraftApp::new(
            lightcraft_engine::Session::with_demo(),
            crate::Services {
                write: Some(Box::new(lightcraft_engine::export::write_file)),
                write_new: Some(Box::new(|path, data| {
                    // Simulate another app publishing a file after path selection.
                    lightcraft_engine::export::write_file_new(path, b"other app")?;
                    lightcraft_engine::export::write_file_new(path, data)
                })),
                ..Default::default()
            },
        );
        let result = variants(&mut app, &json!({"dir":root,"variants":[{"subfolder":"web","longEdge":60}]})).unwrap();
        assert_eq!(result["failed"], 1, "{result}");
        assert_eq!(result["written"], 0);
        let file = std::fs::read_dir(root.join("web")).unwrap().next().unwrap().unwrap().path();
        assert_eq!(std::fs::read(file).unwrap(), b"other app");
        let _ = std::fs::remove_dir_all(root);
    }

    /// `{album}` in the subfolder with no album shown: the Export dialog's background export, Export with Previous and
    /// Export with Preset each say so when they finish, and the results keep the `warning`. Nothing is written: the
    /// writer only records the paths.
    #[test]
    fn background_exports_say_when_the_album_subfolder_is_empty() {
        use std::time::{Duration, Instant};
        let written = Arc::new(Mutex::new(Vec::<String>::new()));
        let paths = written.clone();
        let services = crate::Services {
            write_shared: Some(Arc::new(move |path: &str, _: &[u8]| {
                paths.lock().unwrap().push(path.to_string());
                Ok(())
            })),
            ..Default::default()
        };
        // one small procedural photo: a full-size demo makes the wait depend on unrelated renders
        let demo = lightcraft_engine::Session::with_demo();
        let id = demo.active().unwrap();
        let mut photo = (**demo.catalog.photo(id).unwrap()).clone();
        (photo.width, photo.height) = (96, 64);
        let mut session = lightcraft_engine::Session::new();
        session.catalog.apply(lightcraft_catalog::Op::AddPhoto { photo: Box::new(photo) }).unwrap();
        session.execute("library.select", &json!({"ids": [id.0], "active": id.0})).unwrap();
        let mut app = LightcraftApp::new(session, services);
        let ctx = egui::Context::default();
        // Export with Previous only repeats an export whose folder exists; the writer is a fake, so nothing goes in it.
        let out = tempfile::tempdir().unwrap();
        let dir = out.path().to_path_buf();
        let finish = |app: &mut LightcraftApp| {
            // a hang guard, not a speed check
            let deadline = Instant::now() + Duration::from_secs(300);
            while app.export.is_some() {
                poll(app, &ctx);
                assert!(Instant::now() < deadline, "export did not finish");
                std::thread::sleep(Duration::from_millis(10));
            }
            let toast = app.ui.toast.as_ref().map(|t| t.0.clone()).unwrap_or_default();
            (app.last_export_result.take().unwrap_or_else(|| panic!("export failed: {toast}")), toast)
        };

        // the Export dialog's way
        let p = json!({"dir": dir.to_string_lossy(), "subfolder": "{album}", "longEdge": 32, "format": "png", "background": true});
        let r = app.run("app.export", p).unwrap();
        let warning = r["warning"].as_str().expect("the started export says it").to_string();
        let (last, toast) = finish(&mut app);
        assert_eq!(last["warning"].as_str(), Some(warning.as_str()), "{last}");
        assert!(toast.contains(&warning), "{toast}");
        let first = written.lock().unwrap()[0].clone();
        assert_eq!(std::path::Path::new(&first).parent(), Some(dir.as_path()), "the export path is unchanged");

        // Export with Previous
        let started = app.run("app.exportPrevious", json!({})).unwrap();
        assert_eq!(started["background"], true, "{started}");
        // the folder check runs on a worker; the export starts when it has answered
        assert!(crate::tasks::wait(&mut app, &ctx, Duration::from_secs(20)), "the folder check did not finish");
        assert!(app.export.is_some(), "the export started, not the replacement dialog");
        let (last, toast) = finish(&mut app);
        assert_eq!(last["warning"].as_str(), Some(warning.as_str()), "{last}");
        assert!(toast.contains(&warning), "{toast}");

        // Export with Preset (as the File menu runs it)
        let preset = json!({"subfolder": "{album}", "longEdge": 32, "format": "png"});
        app.session.execute("export.savePreset", &json!({"name": "Album folders", "params": preset})).unwrap();
        app.run("app.export", json!({"preset": "Album folders", "background": true})).unwrap();
        let (last, toast) = finish(&mut app);
        assert_eq!(last["warning"].as_str(), Some(warning.as_str()), "{last}");
        assert!(toast.contains(&warning), "{toast}");
    }

    /// Without a background writer (the web) Export with Preset runs here, and what it says afterwards keeps the
    /// `{album}` warning. Nothing is written: the writer only records the paths.
    #[test]
    fn a_foreground_preset_export_still_says_the_album_subfolder_is_empty() {
        let written = Arc::new(Mutex::new(Vec::<String>::new()));
        let paths = written.clone();
        let services = crate::Services {
            write: Some(Box::new(move |path: &str, _: &[u8]| {
                paths.lock().unwrap().push(path.to_string());
                Ok(())
            })),
            write_shared: None,
            ..Default::default()
        };
        let demo = lightcraft_engine::Session::with_demo();
        let id = demo.active().unwrap();
        let mut photo = (**demo.catalog.photo(id).unwrap()).clone();
        (photo.width, photo.height) = (96, 64);
        let mut session = lightcraft_engine::Session::new();
        session.catalog.apply(lightcraft_catalog::Op::AddPhoto { photo: Box::new(photo) }).unwrap();
        session.execute("library.select", &json!({"ids": [id.0], "active": id.0})).unwrap();
        let mut app = LightcraftApp::new(session, services);
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("lc-album-warning-here-{}", std::process::id()));
        let preset = json!({"subfolder": "{album}", "longEdge": 32, "format": "png"});
        app.session.execute("export.savePreset", &json!({"name": "Album folders", "params": preset})).unwrap();

        let r = app.run("app.export", json!({"preset": "Album folders", "dir": dir.to_string_lossy(), "background": true})).unwrap();
        assert!(r.get("background").is_none(), "ran here: {r}");
        let warning = r["warning"].as_str().expect("the export says it").to_string();
        crate::panels::grid::preset_export_done(&mut app, &ctx, Ok(r));
        let toast = app.ui.toast.as_ref().map(|t| t.0.clone()).unwrap_or_default();
        assert!(toast.contains(crate::i18n::tr(&warning)), "{toast}");
        assert_eq!(written.lock().unwrap().len(), 1);
    }

    /// The toast's Apple Photos part (issue #236): the count and album, a partial import's
    /// warning, an error with what to do, a cancelled export.
    #[test]
    fn apple_photos_outcomes_read_well() {
        assert_eq!(apple_photos_note(&json!({"imported": 3, "requested": 3, "ids": [], "album": null})), "3 added to Apple Photos");
        assert_eq!(apple_photos_note(&json!({"imported": 1, "album": "Trip"})), "1 added to Apple Photos album “Trip”");
        let partial = apple_photos_note(&json!({"imported": 1, "requested": 2, "warning": "Photos added 1 of 2 files"}));
        assert_eq!(partial, "1 added to Apple Photos (Photos added 1 of 2 files)");
        let denied = apple_photos_note(
            &json!({"error": "Craftone isn't allowed to control Photos. Allow it in System Settings › Privacy & Security › Automation"}),
        );
        assert!(denied.starts_with("not added to Apple Photos: ") && denied.contains("Automation"), "{denied}");
        assert_eq!(apple_photos_note(&json!({"skipped": "the export was cancelled", "cancelled": true})), "not added to Apple Photos (cancelled)");
        assert_eq!(apple_photos_note(&json!({"skipped": "the export wrote no files"})), "not added to Apple Photos: the export wrote no files");
        // decided on the `cancelled` flag, not the words (#1046): reworded it is still a cancel, and a
        // reason that only mentions the word is shown as it is
        assert_eq!(apple_photos_note(&json!({"skipped": "Export abgebrochen", "cancelled": true})), "not added to Apple Photos (cancelled)");
        assert_eq!(
            apple_photos_note(&json!({"skipped": "an earlier, cancelled request is still running"})),
            "not added to Apple Photos: an earlier, cancelled request is still running"
        );
    }
}
