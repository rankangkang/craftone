//! Large transfers and automatic source picking must not decode on the UI thread.
use crate::LightcraftApp;
use lightcraft_workspace_runtime::jobs::{TransferStart, transfer};
use serde_json::{Value, json};
const LABEL: &str = "Transfer Settings";
const REVIEW: &str = "Preview Local Changes";

pub(crate) fn command(app: &mut LightcraftApp, id: &str, p: &Value, preview_key: Option<egui::Id>) -> Option<Result<Value, String>> {
    if !matches!(id, "develop.sync" | "develop.paste" | "develop.pastePrevious") || (p["preview"] == true && preview_key.is_none()) {
        return None;
    }
    let label = if preview_key.is_some() { REVIEW } else { LABEL };
    let busy = app.tasks.is_running(label);
    let plan = match transfer(app.runtime_mut().session_mut(), id, p, busy, label)? {
        Ok(TransferStart::Worker(plan)) => plan,
        Ok(TransferStart::Applied(v)) => return Some(Ok(v)),
        Err(e) => return Some(Err(e)),
    };
    let count = plan.len();
    let result = crate::tasks::submit(
        app,
        label,
        crate::tasks::Work::Transfer(plan),
        crate::tasks::Presentation { preview: preview_key, ..Default::default() },
    );
    Some(result.map(|()| json!({"pending":true,"photos":count})))
}

pub(crate) fn present(app: &mut LightcraftApp, ctx: &egui::Context, result: Option<lightcraft_engine::Result<Value>>, preview_key: Option<egui::Id>) {
    let Some(result) = result else { return app.toast(ctx, crate::i18n::tr("Settings transfer cancelled").to_string()) };
    match result {
        Ok(v) => {
            if let Some(key) = preview_key {
                crate::dialogs::store_local_preview(ctx, key, &v["local"]);
            } else {
                app.toast(
                    ctx,
                    crate::i18n::tr_format!(
                        "Settings applied to {count} photos · Conflicts {conflicts} · Skipped {skipped}",
                        count = v["changed"],
                        conflicts = v["local"]["conflicts"],
                        skipped = v["local"]["skipped"]
                    ),
                );
            }
        }
        Err(e) => app.toast_error(ctx, e.to_string()),
    }
}

#[test]
fn batch_transfer_is_deferred_and_writes_one_undo_step() -> Result<(), String> {
    let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), crate::Services::default());
    app.run("library.select", json!({"ids":[1]}))?;
    app.run("mask.add", json!({"kind":"linear"}))?;
    app.run("library.select", json!({"ids":[1,2,3,4,5,6,7,8,9,10],"active":1}))?;
    let previous = app.session.commits();
    let r = app.run("develop.sync", json!({"groups":["masks"]}))?;
    assert_eq!(r["pending"], true);
    assert_eq!(previous, app.session.commits());
    assert!(crate::tasks::wait_for(&mut app, &egui::Context::default(), LABEL, std::time::Duration::from_secs(60)));
    assert_eq!(previous + 1, app.session.commits());
    for id in app.session.selected() {
        assert!(app.session.develop_of(id).is_some_and(|d| !d.masks.is_empty()));
    }
    app.run("edit.undo", json!({}))?;
    assert!(app.session.develop_of(lightcraft_catalog::PhotoId(2)).is_some_and(|d| d.masks.is_empty()));
    Ok(())
}
