use std::time::Duration;

use serde_json::json;

use crate::headless::Headless;
use crate::{LightcraftApp, Services};

const T: Duration = Duration::from_secs(20);

fn click(h: &mut Headless, id: &str) {
    // a window that just appeared is placed on its second frame
    h.step();
    h.step();
    assert_eq!(h.request("ui.clickWidget", json!({"id": id}), T)["ok"], true, "{id}");
    for _ in 0..4 {
        h.step();
    }
}

#[test]
fn a_library_upgrade_is_distinct_from_a_damaged_settings_file() {
    let dir = std::env::temp_dir().join(format!("lc-upgrade-notice-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("catalog.snap"), include_str!("../../../catalog/src/fixtures/v6-catalog.snap.json")).unwrap();
    std::fs::write(dir.join("presets.json"), b"{").unwrap();
    let mut s = lightcraft_engine::Session::new();
    s.open_library(&dir, false).unwrap();
    let mut h = Headless::new(LightcraftApp::new_workspace(s, Services::default()), [1000., 640.], 1.);
    let notice = |h: &mut Headless| {
        h.step();
        h.step();
        let tree = h.request("ui.accessibility", json!({}), T);
        let nodes = tree["result"]["nodes"].as_array().unwrap();
        let title = nodes.iter().find(|n| n["role"] == "AlertDialog").unwrap()["label"].clone();
        (title, tree.to_string())
    };
    let (title, first) = notice(&mut h);
    assert_eq!(title, "Library upgraded");
    assert!(first.contains("catalog.snap.v6-"));
    click(&mut h, "button:noticeOk");
    let (title, second) = notice(&mut h);
    assert_eq!(title, "Settings file problem");
    assert!(second.contains("presets.json"));
    click(&mut h, "button:noticeOk");
    assert!(h.app.notices.is_empty());
    h.app.session.close_library().unwrap();
    drop(h);
    std::fs::remove_dir_all(dir).unwrap();
}
