//! Large transfers and automatic source picking must not decode on the UI thread.
use crate::LightcraftApp;
use lightcraft_engine::cmd::prepare_transfer;
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

const LABEL: &str = "Transfer Settings";
const REVIEW: &str = "Preview Local Changes";

pub(crate) fn command(app: &mut LightcraftApp, id: &str, p: &Value, preview_key: Option<egui::Id>) -> Option<Result<Value, String>> {
    if !matches!(id, "develop.sync" | "develop.paste" | "develop.pastePrevious") || (p["preview"] == true && preview_key.is_none()) {
        return None;
    }
    let groups = p.get("groups").and_then(Value::as_array);
    let repairs = groups.is_some_and(|g| g.iter().any(|v| v == "spots"));
    let many = p.get("ids").and_then(Value::as_array).map_or(app.session.selection.ids.len(), Vec::len) > 8;
    let implicit_spots = groups.is_none() && id != "develop.sync" && app.session.copy_groups.contains(&lightcraft_develop::SettingsGroup::Spots);
    let masks = groups.map_or_else(
        || id != "develop.sync" && app.session.copy_groups.contains(&lightcraft_develop::SettingsGroup::Masks),
        |g| g.iter().any(|v| v == "masks"),
    );
    if !(many && masks || repairs || implicit_spots) {
        return None;
    }
    let label = if preview_key.is_some() { REVIEW } else { LABEL };
    if app.tasks.is_running(label) {
        return Some(Err(format!("{label} is already running")));
    }
    let plan = match prepare_transfer(&mut app.session, id, p) {
        Ok(plan) => plan,
        Err(e) => return Some(Err(e.to_string())),
    };
    // Preserve the synchronous result of small, cheap transfers.
    if !plan.needs_worker() {
        return None;
    }
    let count = plan.len();
    let cancel = Arc::new(AtomicBool::new(false));
    let command = id.to_owned();
    let result = crate::tasks::spawn_tracked(
        app,
        label,
        "transfer",
        cancel.clone(),
        move |progress| plan.run(Some(&progress)),
        move |app, ctx, result| {
            if cancel.load(Ordering::Relaxed) {
                app.toast(ctx, crate::i18n::tr("Settings transfer cancelled").to_string());
                return;
            }
            let result = result.and_then(|done| app.session.execute_fn(&command, |s| done.apply(s)));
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
        },
    );
    Some(result.map(|()| json!({"pending":true,"photos":count})))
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
