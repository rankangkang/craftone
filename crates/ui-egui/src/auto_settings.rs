//! Only schedule Auto and present its outcome. All edits, including undo and save, belong to the engine.
use crate::{CommandError, LightcraftApp};
use lightcraft_engine::{EngineError, cmd::auto};
use serde_json::{Value, json};

const LABEL: &str = "Auto Settings";

pub(crate) fn status(app: &LightcraftApp) -> Option<&Value> {
    app.auto_result.as_ref().filter(|(library, _)| *library == app.session.library_generation()).map(|(_, reply)| reply)
}

pub(crate) fn command(app: &mut LightcraftApp, params: &Value) -> Result<Value, CommandError> {
    if app.tasks.is_running(LABEL) {
        return Err("Auto Settings is already running".into());
    }
    let plan = auto::prepare(&mut app.session, params)?;
    let count = plan.photo_count();
    let library = app.session.library_generation();
    crate::tasks::spawn_tracked(
        app,
        LABEL,
        "auto",
        Default::default(),
        move |progress| lightcraft_engine::guard::catch(LABEL, || plan.run(Some(progress))).map_err(EngineError::Other)?,
        move |app, ctx, result| {
            // A discarded library has neither a toast nor a result in its successor.
            if library != app.session.library_generation() {
                return;
            }
            let reply = match result.and_then(|done| done.finish(&mut app.session)) {
                Ok(report) => {
                    let skipped = report["skipped"].as_array().map_or(0, Vec::len);
                    if skipped == 0 {
                        app.toast(ctx, crate::i18n::tr("Auto Settings").to_owned());
                    } else {
                        app.toast(ctx, crate::i18n::tr_format!("Auto Settings skipped {count} photos that could not be analyzed.", count = skipped));
                    }
                    crate::control::success(report)
                }
                Err(error) => {
                    app.toast_error(ctx, error.to_string());
                    crate::control::failure(error)
                }
            };
            app.auto_result = Some((library, reply));
        },
    )?;
    let pending = json!({"pending":true,"photos":count});
    app.auto_result = Some((library, pending.clone()));
    Ok(pending)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    fn app() -> LightcraftApp {
        LightcraftApp::new(lightcraft_engine::Session::with_demo(), crate::Services::default())
    }
    #[test]
    fn selection_auto_is_deferred_and_commits_once() {
        let mut app = app();
        let ids: Vec<_> = app.session.catalog.photos().take(3).map(|p| p.id).collect();
        app.session.execute("library.select", &json!({"ids": ids.iter().map(|i| i.0).collect::<Vec<_>>()})).unwrap();
        let originals: Vec<_> = ids.iter().map(|id| app.session.develop_of(*id).unwrap()).collect();
        let before = app.session.commits();
        let reply = app.run("develop.auto", json!({})).unwrap();
        assert_eq!(reply["pending"], true);
        assert_eq!(reply["photos"], 3);
        assert_eq!(app.session.commits(), before, "decoding cannot mutate the UI session");
        assert!(app.tasks.is_running(LABEL));
        assert!(crate::tasks::wait_for(&mut app, &egui::Context::default(), LABEL, std::time::Duration::from_secs(60)));
        assert_eq!(app.session.commits(), before + 1);
        for (id, original) in ids.iter().zip(&originals) {
            let now = app.session.develop_of(*id).unwrap();
            assert_ne!(now.light, original.light);
            assert_eq!(now.color, original.color);
        }
        app.session.execute("edit.undo", &json!({})).unwrap();
        for (id, original) in ids.into_iter().zip(originals) {
            assert_eq!(app.session.develop_of(id).unwrap(), original);
        }
    }
    #[test]
    fn selection_auto_does_not_overwrite_newer_edits_or_another_library() {
        let mut app = app();
        let done = auto::prepare(&mut app.session, &json!({})).unwrap().run(None).unwrap();
        app.session.execute("develop.set", &json!({"control":"light.exposure", "value": 1.25})).unwrap();
        let before = app.session.commits();
        assert!(done.finish(&mut app.session).is_err());
        assert_eq!(app.session.commits(), before);
        let done = auto::prepare(&mut app.session, &json!({})).unwrap().run(None).unwrap();
        app.session = lightcraft_engine::Session::with_demo();
        assert!(done.finish(&mut app.session).is_err());
    }

    #[test]
    fn cancel_and_switch_library_never_publish_a_late_success() {
        use std::time::Duration;
        let mut app = app();
        let ctx = egui::Context::default();
        let before = app.session.catalog.to_snapshot();
        app.run(auto::COMMAND, json!({})).unwrap();
        let task = app.session.activity.list().into_iter().find(|t| t.kind == "auto").unwrap();
        app.run("activity.cancel", json!({"id":task.id})).unwrap();
        assert!(crate::tasks::wait_for(&mut app, &ctx, LABEL, Duration::from_secs(30)));
        assert_eq!(status(&app).unwrap()["ok"], false);
        assert_eq!(app.session.catalog.to_snapshot(), before);
        app.run(auto::COMMAND, json!({})).unwrap();
        app.session = lightcraft_engine::Session::with_demo();
        let replacement = app.session.catalog.to_snapshot();
        assert!(status(&app).is_none());
        assert!(crate::tasks::wait_for(&mut app, &ctx, LABEL, Duration::from_secs(30)));
        assert!(status(&app).is_none());
        assert_eq!(app.session.catalog.to_snapshot(), replacement);
    }
}
