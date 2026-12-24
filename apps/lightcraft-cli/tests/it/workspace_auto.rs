//! The CLI links both hosts. Run the same request from equivalent in-memory
//! libraries and compare the actual edit after the window's worker has finished.
use lightcraft_engine::{Session, catalog::PhotoId};
use lightcraft_mcp::{Headless as Mcp, call_tool};
use lightcraft_ui_egui::{LightcraftApp, headless::Headless, tasks, workspace::Host};
use lightcraft_workspace_runtime::{HostProfile, WorkspaceRuntime};
use serde_json::{Value, json};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(30);

fn session() -> Session {
    let mut s = Session::with_demo();
    s.execute("library.select", &json!({"ids":[1,2],"active":1})).unwrap();
    s
}

fn workspace_from(session: Session) -> LightcraftApp {
    let runtime = WorkspaceRuntime::for_host(session, HostProfile::Snapshot);
    Host::Snapshot.attach_runtime(runtime, Default::default())
}

fn workspace() -> LightcraftApp {
    workspace_from(session())
}

fn check(params: Value) {
    let mut direct = session();
    let mut ui = workspace();
    let mut window = Headless::new(workspace(), [1000., 700.], 1.);
    let mut mcp = Mcp::new(session());
    let before = direct.commits();
    let photos = [PhotoId(1), PhotoId(2), PhotoId(3)];
    let originals = photos.map(|id| direct.develop_of(id).unwrap());
    let expected = direct.execute("develop.auto", &params);
    let app = ui.run_typed("develop.auto", params.clone());
    let control = window.request("engine.execute", json!({"command":"develop.auto","params":params}), TIMEOUT);
    let tool = call_tool(&mut mcp, "command_run", &json!({"id":"develop.auto","params":params}));

    assert_eq!(app.is_ok(), expected.is_ok(), "{params}");
    assert_eq!(control["ok"], expected.is_ok(), "{control}");
    assert_eq!(tool.is_error, expected.is_err(), "{params}");
    match expected {
        Ok(report) => {
            assert_eq!(app.unwrap()["pending"], true);
            assert_eq!(control["result"]["pending"], true);
            assert!(tasks::wait(&mut ui, &Default::default(), TIMEOUT));
            assert!(window.settle(TIMEOUT));
            assert_eq!(tool.structured.as_ref(), Some(&report));
            let final_state = window.request("ui.inspect", json!({}), TIMEOUT);
            assert_eq!(final_state["result"]["autoSettings"], json!({"ok":true,"result":report}));
            assert!(direct.commits() > before);
        }
        Err(error) => {
            assert_eq!(app.unwrap_err().kind, error.kind());
            assert_eq!(control["error"], error.to_string());
            assert!(ui.tasks.is_empty());
            assert!(!window.app.tasks.is_running("Auto Settings"));
            assert_eq!(direct.commits(), before);
        }
    }
    for other in [ui.runtime_mut().session_mut(), window.app.runtime_mut().session_mut(), &mut mcp.session] {
        for id in photos {
            assert_eq!(other.develop_of(id), direct.develop_of(id), "{params}, photo {}", id.0);
        }
        assert_eq!(other.commits(), direct.commits());
        let autos = |s: &Session| s.journal.iter().filter(|(name, _)| name == "develop.auto").count();
        assert_eq!(autos(other), autos(&direct));
        if direct.commits() > before {
            other.execute("edit.undo", &json!({})).unwrap();
            for (id, original) in photos.into_iter().zip(&originals) {
                assert_eq!(&other.develop_of(id).unwrap(), original);
            }
        }
    }
}

#[test]
fn auto_on_selection_preserves_color_in_all_hosts() {
    check(json!({}));
}

#[test]
fn auto_on_named_photos_matches_the_engine_in_all_hosts() {
    check(json!({"ids":[1,3]}));
    check(json!({"id":3}));
    check(json!({"id":3,"colorPolicy":"preserve"}));
    check(json!({"colorPolicy":"suggest"}));
}

#[test]
fn auto_refuses_invalid_targets_before_scheduling_work() {
    for p in [json!({"ids":[]}), json!({"ids":[1,999999]}), json!({"id":"1"}), json!({"colorPolicy":"other"}), json!([1, 2])] {
        check(p);
    }
}

#[test]
fn a_receipt_is_not_a_success_when_the_worker_finds_no_light() {
    use lightcraft_engine::media::SourceLevel;
    use lightcraft_raster::Rgb32f;
    use std::sync::Arc;

    let library = || {
        let mut s = Session::with_demo();
        s.selection = Default::default();
        s.media.insert(PhotoId(1), SourceLevel::Thumb, Arc::new(Rgb32f::new(64, 48)));
        s
    };
    let mut direct = library();
    let mut mcp = Mcp::new(library());
    let mut window = Headless::new(workspace_from(library()), [1000., 700.], 1.);
    let before = direct.commits();
    // Named photos need no selection. Repeat the partial success without adding history.
    for ids in [vec![1], vec![1, 2], vec![1, 2]] {
        let params = json!({"ids":ids});
        let expected = direct.execute("develop.auto", &params);
        let tool = call_tool(&mut mcp, "command_run", &json!({"id":"develop.auto","params":params}));
        let receipt = window.request("engine.execute", json!({"command":"develop.auto","params":params}), TIMEOUT);
        assert_eq!(receipt["result"]["pending"], true, "{receipt}");
        assert!(window.settle(TIMEOUT));
        let state = window.request("ui.inspect", json!({}), TIMEOUT);
        let completed = &state["result"]["autoSettings"];
        if ids.len() == 1 {
            let reason = expected.unwrap_err().to_string();
            assert!(tool.is_error);
            assert_eq!(tool.content[0]["text"], reason);
            assert_eq!(completed, &json!({"ok":false,"error":reason}));
            assert_eq!(direct.commits(), before);
        } else {
            let report = expected.unwrap();
            assert_eq!(report["skipped"], json!([{"photo":1,"reason":"noLight"}]));
            assert_eq!(tool.structured.as_ref(), Some(&report));
            assert_eq!(completed, &json!({"ok":true,"result":report}));
            assert_eq!(direct.commits(), before + 1);
        }
        for actual in [window.app.runtime().session(), &mcp.session] {
            assert_eq!(actual.commits(), direct.commits());
            for id in [PhotoId(1), PhotoId(2)] {
                assert_eq!(actual.develop_of(id), direct.develop_of(id));
            }
        }
    }
}
