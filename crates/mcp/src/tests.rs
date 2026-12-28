use serde_json::{Value, json};

use crate::{Backend, Headless, PROTOCOL_VERSION, Server, call_tool, command_tool_name, tool_definitions};

/// An undated file takes its own date (#1216): give the fixture the date its folder template expects (noon UTC,
/// the same day in every time zone the tests run in).
fn file_dated_2026_01_14(path: &std::path::Path) {
    let noon = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_768_392_000);
    std::fs::File::options().write(true).open(path).unwrap().set_modified(noon).unwrap();
}

fn server() -> Server {
    Server::new(Box::new(Headless::demo()))
}

fn rpc(s: &mut Server, id: u64, method: &str, params: Value) -> Value {
    let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string();
    let reply = s.handle_line(&line).expect("reply");
    let v: Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(v["jsonrpc"], "2.0");
    assert_eq!(v["id"], id);
    v
}

#[test]
fn initialize_negotiates_version() {
    let mut s = server();
    let r = rpc(&mut s, 1, "initialize", json!({"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}));
    assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
    let info = &r["result"]["serverInfo"];
    assert_eq!(info["name"], "craftone");
    assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));
    assert!(info["title"].as_str().unwrap().contains(&format!("fork of LightCraft {}", lightcraft_engine::UPSTREAM_VERSION)));
    assert!(r["result"]["capabilities"]["tools"].is_object());
    let r = rpc(&mut s, 2, "initialize", json!({"protocolVersion": "1999-01-01"}));
    assert_eq!(r["result"]["protocolVersion"], PROTOCOL_VERSION);
    assert!(s.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
    assert!(s.is_initialized());
}

#[test]
fn errors() {
    let mut s = server();
    let v: Value = serde_json::from_str(&s.handle_line("{not json").unwrap()).unwrap();
    assert_eq!(v["error"]["code"], -32700);
    assert_eq!(rpc(&mut s, 1, "nope", json!({}))["error"]["code"], -32601);
    assert_eq!(rpc(&mut s, 2, "tools/call", json!({}))["error"]["code"], -32602);
    assert!(s.handle_line("   ").is_none());
    // Unknown tools and failing commands are tool errors, not protocol errors.
    let r = rpc(&mut s, 3, "tools/call", json!({"name": "nope", "arguments": {}}));
    assert_eq!(r["result"]["isError"], true);
    let r = rpc(&mut s, 4, "tools/call", json!({"name": "command_run", "arguments": {"id": "no.such"}}));
    assert_eq!(r["result"]["isError"], true);
    assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("unknown command"));
}

/// The older helper names are not listed but still work, with their old argument names.
#[test]
fn unlisted_aliases_stay_callable() {
    let mut s = server();
    let call = |s: &mut Server, id: u64, name: &str, args: Value| rpc(s, id, "tools/call", json!({"name": name, "arguments": args}));
    let r = call(&mut s, 1, "run_command", json!({"command": "catalog.stats"}));
    assert_eq!(r["result"]["isError"], false, "{r}");
    let r = call(&mut s, 2, "list_commands", json!({"enabled_only": true}));
    assert_eq!(r["result"]["isError"], false, "{r}");
    let r = call(&mut s, 3, "run_command", json!({"command": "catalog.stats", "bogus": 1}));
    assert_eq!(r["error"]["code"], -32602, "{r}");
    let r = call(&mut s, 4, "run_command", json!({"command": "catalog.stats", "id": "catalog.stats"}));
    assert_eq!(r["error"]["code"], -32602, "{r}");
}

#[test]
fn tools_list_has_helpers_and_every_command() {
    let mut s = server();
    let r = rpc(&mut s, 1, "tools/list", json!({}));
    let tools = r["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    for n in ["command_list", "command_run", "import", "set_develop", "render_photo", "export"] {
        assert!(names.contains(&n), "{n}");
    }
    // The older names stay callable but are not listed.
    for n in ["list_commands", "run_command", "inspect_ui"] {
        assert!(!names.contains(&n), "{n}");
    }
    // Headless: no UI tools.
    assert!(!names.contains(&"screenshot"));
    let hl = Headless::demo();
    for c in hl.session.commands() {
        assert!(!c.id.contains('_'), "command ids must not contain `_` ({})", c.id);
        let n = command_tool_name(c.id);
        assert!(names.contains(&n.as_str()), "{n}");
        assert!(n.len() <= 64 && n.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_'), "{n}");
    }
    assert!(names.contains(&"cmd_app_export"));
    for t in tools {
        assert_eq!(t["inputSchema"]["type"], "object");
    }
    // Compact mode keeps only the helpers.
    let mut s = Server::new(Box::new(Headless::demo())).with_command_tools(false);
    let r = rpc(&mut s, 1, "tools/list", json!({}));
    assert!(r["result"]["tools"].as_array().unwrap().iter().all(|t| !t["name"].as_str().unwrap().starts_with("cmd_")));
}

/// A backend whose first `engine.commands` call fails, as a `--connect` server does before the app runs.
struct LateApp {
    inner: Headless,
    failed_once: bool,
}

impl Backend for LateApp {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        if method == "engine.commands" && !self.failed_once {
            self.failed_once = true;
            return Err("not reachable".into());
        }
        self.inner.call(method, params)
    }
    fn has_ui(&self) -> bool {
        self.inner.has_ui()
    }
    fn describe(&self) -> String {
        self.inner.describe()
    }
}

/// #5041: a client that listed tools before the app was up is told when the command tools appear.
#[test]
fn command_tools_are_announced_once_the_app_is_reachable() {
    let lines = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": PROTOCOL_VERSION}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "doc_inspect", "arguments": {}}}),
        json!({"jsonrpc": "2.0", "id": 4, "method": "tools/list"}),
    ];
    let input = lines.iter().map(Value::to_string).collect::<Vec<_>>().join("\n") + "\n";
    let mut out = Vec::new();
    let mut s = Server::new(Box::new(LateApp { inner: Headless::demo(), failed_once: false }));
    s.serve(std::io::Cursor::new(input.into_bytes()), &mut out).unwrap();
    let out: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let at = |pred: &dyn Fn(&Value) -> bool| out.iter().position(pred);
    let reply = |id: u64| at(&|m| m["id"] == id).unwrap();
    let changed: Vec<usize> = (0..out.len()).filter(|&i| out[i]["method"] == "notifications/tools/list_changed").collect();
    let cmd_count =
        |id: u64| out[reply(id)]["result"]["tools"].as_array().unwrap().iter().filter(|t| t["name"].as_str().unwrap().starts_with("cmd_")).count();

    assert_eq!(out[reply(1)]["result"]["capabilities"]["tools"]["listChanged"], true);
    assert_eq!(cmd_count(2), 0);
    assert_eq!(changed.len(), 1);
    assert!(reply(3) < changed[0] && changed[0] < reply(4));
    assert!(cmd_count(4) > cmd_count(2));
    assert!(out[reply(4)]["result"]["tools"].as_array().unwrap().len() > out[reply(2)]["result"]["tools"].as_array().unwrap().len());
}

/// The `import` helper passes the copy options through: a folder template files the copy.
#[test]
fn import_tool_copies_with_a_folder_template() {
    let base = std::env::temp_dir().join(format!("lc-mcp-import-tpl-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (src, dest) = (base.join("card"), base.join("out"));
    std::fs::create_dir_all(&src).unwrap();
    let img = lightcraft_raster::Rgba8 { width: 8, height: 8, data: vec![[20, 3, 9, 255]; 64] };
    let png = lightcraft_codecs::encode_png(&lightcraft_codecs::EncodeImage::rgba8(&img), &lightcraft_codecs::EncodeMeta::default()).unwrap();
    std::fs::write(src.join("a.png"), png).unwrap();
    file_dated_2026_01_14(&src.join("a.png"));
    let mut b = Headless::demo();
    b.session.clock = Box::new(|| "2026-01-14T05:58:48".to_string());
    let backup = base.join("backup");
    let args = json!({"paths": [src.to_string_lossy()], "mode": "copy", "destination": dest.to_string_lossy(), "organize": "{date:%Y}/{date:%Y%m%d}",
                      "backup": backup.to_string_lossy()});
    let r = call_tool(&mut b, "import", &args);
    assert!(!r.is_error, "{r:?}");
    assert!(dest.join("2026").join("20260114").join("a.png").is_file());
    assert!(backup.join("2026").join("20260114").join("a.png").is_file(), "the backup mirrors the destination");
    let _ = std::fs::remove_dir_all(&base);
}

/// Issue #93: `render_photo`, `ui.render` and `app.export` with an exact `path` must not replace
/// a photo's original.
#[test]
fn path_writes_never_replace_an_original() {
    let base = std::env::temp_dir().join(format!("lc-mcp-guard-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let img = lightcraft_raster::Rgba8 { width: 8, height: 8, data: vec![[90, 30, 9, 255]; 64] };
    let png = lightcraft_codecs::encode_png(&lightcraft_codecs::EncodeImage::rgba8(&img), &lightcraft_codecs::EncodeMeta::default()).unwrap();
    let orig = base.join("a.png");
    std::fs::write(&orig, &png).unwrap();
    let mut b = Headless::demo();
    let r = call_tool(&mut b, "import", &json!({"paths": [orig.to_string_lossy()]}));
    assert!(!r.is_error, "{r:?}");
    let id = b.session.catalog.photos().find(|p| p.file_name == "a.png").unwrap().id.0;
    let path = orig.to_string_lossy().to_string();
    let r = call_tool(&mut b, "render_photo", &json!({"id": id, "path": path}));
    assert!(r.is_error, "{r:?}");
    assert!(b.call("ui.render", json!({"id": id, "path": path})).unwrap_err().contains("original"));
    let e = b.call("app.export", json!({"ids": [id], "path": path})).unwrap_err();
    assert!(e.contains("never writes over an original"), "{e}");
    assert_eq!(std::fs::read(&orig).unwrap(), png, "the original is untouched");
    // another path still works
    let r = call_tool(&mut b, "render_photo", &json!({"id": id, "path": base.join("render.png").to_string_lossy()}));
    assert!(!r.is_error, "{r:?}");
    let _ = std::fs::remove_dir_all(&base);
}

/// Issue #181: a misspelled or unreadable `app.export` param is an error through the headless
/// backend (what `craftone-cli run` and the MCP `export` tool use), not a silent default.
#[test]
fn export_refuses_unknown_params_and_bad_values() {
    let mut b = Headless::demo();
    let out = "/nonexistent-lc-test/x.jpg";
    let e = b.call("app.export", json!({"path": out, "longEdgee": 400})).unwrap_err();
    assert!(e.contains("unknown parameter `longEdgee` (did you mean `longEdge`?)"), "{e}");
    let e = b.call("app.export", json!({"path": out, "longEdge": "banana"})).unwrap_err();
    assert!(e.contains("`longEdge` must be a number"), "{e}");
    let e = b.call("app.export", json!({"path": out, "watermark": {"text": "x", "size": 3}})).unwrap_err();
    assert!(e.contains("`watermark.size` must be a number 0.005..0.5"), "{e}");
    // `export` tool and preset expansion go through the same check
    let r = call_tool(&mut b, "export", &json!({"path": out, "quality": 101}));
    assert!(r.is_error, "{r:?}");
    let e = b.session.execute("export.savePreset", &json!({"name": "Typo", "params": {"qualty": 5}})).unwrap_err().to_string();
    assert!(e.contains("did you mean `quality`"), "{e}");
}

/// Review of #1966: a `path` whose extension names no format exports PNG through the headless
/// backend, so its `bitDepth` is checked against PNG's, not let through to an 8-bit file.
#[test]
fn export_checks_the_depth_of_the_format_a_bare_path_gets() {
    let mut b = Headless::demo();
    let base = std::env::temp_dir().join(format!("lc-mcp-bare-path-depth-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    for name in ["output", "output.xyz"] {
        let e = b.call("app.export", json!({"path": base.join(name).to_string_lossy(), "longEdge": 32, "bitDepth": 10})).unwrap_err();
        assert!(e.contains("`bitDepth` must be 8 or 16 for png"), "{name}: {e}");
    }
    assert_eq!(std::fs::read_dir(&base).unwrap().count(), 0, "nothing written");
    // the format such a path gets is still PNG, and 16 bits is one of its depths
    b.call("app.export", json!({"path": base.join("output").to_string_lossy(), "longEdge": 32, "bitDepth": 16})).unwrap();
    let written = std::fs::read_dir(&base).unwrap().next().unwrap().unwrap().path();
    let bytes = std::fs::read(&written).unwrap();
    assert!(bytes.starts_with(b"\x89PNG"), "{written:?} is a PNG");
    assert_eq!(bytes[24], 16, "{written:?} is 16-bit");
    let _ = std::fs::remove_dir_all(&base);
}

/// Review of #1966: a preset's `bitDepth` is judged against the format this backend writes, PNG
/// for a `path` that names none, so a 16-bit preset without `format` writes a 16-bit PNG.
#[test]
fn a_preset_depth_is_judged_against_the_format_written() {
    let mut b = Headless::demo();
    let base = std::env::temp_dir().join(format!("lc-mcp-preset-depth-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    b.session.export_presets.push(lightcraft_engine::export::ExportPreset { name: "Deep".into(), params: json!({"bitDepth": 16}) });
    b.call("app.export", json!({"preset": "Deep", "path": base.join("output").to_string_lossy(), "longEdge": 32})).unwrap();
    let bytes = std::fs::read(base.join("output")).unwrap();
    assert!(bytes.starts_with(b"\x89PNG") && bytes[24] == 16, "a 16-bit PNG: {:?}", bytes.get(..25));
    let _ = std::fs::remove_dir_all(&base);
}

/// Every option the `export` tool advertises reaches `app.export` (they were accepted, then dropped).
#[test]
fn export_tool_forwards_its_advertised_options() {
    let mut b = Headless::demo();
    let base = std::env::temp_dir().join(format!("lc-mcp-export-fwd-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let r = call_tool(&mut b, "export", &json!({"dir": base.to_string_lossy(), "subfolder": "sub", "longEdge": 64, "format": "png"}));
    assert!(!r.is_error, "{r:?}");
    let files: Vec<_> = std::fs::read_dir(base.join("sub")).unwrap().collect();
    assert_eq!(files.len(), 1, "written into the subfolder");
    let _ = std::fs::remove_dir_all(&base);
}

/// Issue #236: `app.export {addToPhotos, photosAlbum}` through the headless backend (the MCP
/// `export` tool, `craftone-cli run`): the files written go to Photos and the result says how
/// it went; where Photos isn't (not macOS), it is refused before anything is written. A fake
/// runner replaces the real one first: tests never start osascript or Photos.
#[test]
fn export_adds_to_apple_photos_where_there_is_photos() {
    use std::sync::{Arc, Mutex};
    let mut b = Headless::demo();
    let calls = Arc::new(Mutex::new(Vec::<Vec<String>>::new()));
    let c = calls.clone();
    b.session.apple_photos = Some(Arc::new(move |args: &[String], _| {
        c.lock().unwrap().push(args.to_vec());
        Ok(lightcraft_engine::apple_photos::Output { status: Some(0), stdout: "ID-1/L0/001\n".into(), stderr: String::new() })
    }));
    let base = std::env::temp_dir().join(format!("lc-mcp-export-photos-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let r = call_tool(&mut b, "export", &json!({"dir": base.to_string_lossy(), "longEdge": 32, "addToPhotos": true, "photosAlbum": "From \"MCP\""}));
    if cfg!(target_os = "macos") {
        assert!(!r.is_error, "{r:?}");
        let out = r.structured.unwrap();
        assert_eq!(out["applePhotos"]["imported"], 1, "{out}");
        assert_eq!(out["applePhotos"]["album"], "From \"MCP\"");
        let written = out["files"][0]["path"].as_str().unwrap().to_string();
        let args = calls.lock().unwrap().clone();
        assert_eq!(args.len(), 1);
        assert_eq!(args[0].last(), Some(&written));
    } else {
        assert!(r.is_error, "{r:?}");
        assert!(format!("{:?}", r.content).contains("only available on macOS"), "{r:?}");
        assert!(!base.exists(), "nothing written");
        assert!(calls.lock().unwrap().is_empty());
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// Review of #236: a one-shot process (`craftone-cli run`, an MCP server reaching EOF) must not
/// end in the middle of an Apple Photos import, abandoning osascript and the result. The test runs
/// itself as a child process (`LC_PHOTOS_CHILD`): the child adds a file with a fake runner that
/// takes a while and then leaves a marker, prints the reply and ends as the CLI does (dropping
/// its backend). The parent checks the import had finished: by default the call waited for
/// Photos, and with `wait: false` the backend waited before the process ended. Never osascript:
/// the child's session has no file-system hooks and only the fake runner.
#[test]
fn a_one_shot_process_never_ends_during_a_photos_import() {
    use std::sync::Arc;
    use std::time::Duration;
    if let (Ok(dir), Ok(mode)) = (std::env::var("LC_PHOTOS_CHILD"), std::env::var("LC_PHOTOS_CHILD_MODE")) {
        let dir = std::path::PathBuf::from(dir);
        let file = dir.join("a.jpg");
        let marker = dir.join("imported");
        let mut h = Headless::new(lightcraft_engine::Session::with_demo());
        h.session.apple_photos = Some(Arc::new(move |args: &[String], _| {
            std::thread::sleep(Duration::from_millis(400));
            std::fs::write(&marker, args.last().cloned().unwrap_or_default()).unwrap();
            Ok(lightcraft_engine::apple_photos::Output { status: Some(0), stdout: "ID-1\n".into(), stderr: String::new() })
        }));
        let mut p = json!({"paths": [file.to_string_lossy()]});
        if mode == "nowait" {
            p["wait"] = json!(false);
        }
        let r = h.call("engine.execute", json!({"command": "export.addToPhotos", "params": p})).unwrap();
        println!("CHILD-REPLY {r}");
        drop(h); // what craftone-cli does before it exits
        return;
    }
    let _serial = crate::serial_sockets_and_children();
    for mode in ["default", "nowait"] {
        let dir = std::env::temp_dir().join(format!("lc-mcp-photos-child-{mode}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.jpg"), b"jpeg").unwrap();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::a_one_shot_process_never_ends_during_a_photos_import", "--nocapture", "--test-threads=1"])
            .env("LC_PHOTOS_CHILD", &dir)
            .env("LC_PHOTOS_CHILD_MODE", mode)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{mode}: {stdout}\n{}", String::from_utf8_lossy(&out.stderr));
        let reply: Value = stdout
            .lines()
            .find_map(|l| l.split_once("CHILD-REPLY ").map(|(_, j)| serde_json::from_str(j).unwrap()))
            .unwrap_or_else(|| panic!("{mode}: no reply in {stdout}"));
        let marker = std::fs::read_to_string(dir.join("imported")).unwrap_or_else(|_| panic!("{mode}: the process ended before the import did"));
        assert!(marker.ends_with("a.jpg"), "{marker}");
        if mode == "default" {
            assert_eq!((reply["running"].as_bool(), reply["imported"].as_u64()), (Some(false), Some(1)), "waited: {reply}");
        } else {
            assert_eq!(reply["running"], true, "{reply}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The `import` helper moves: renamed into the folder template, the source removed.
#[test]
fn import_tool_moves_with_a_folder_template() {
    let base = std::env::temp_dir().join(format!("lc-mcp-import-move-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (src, dest) = (base.join("card"), base.join("out"));
    std::fs::create_dir_all(&src).unwrap();
    let img = lightcraft_raster::Rgba8 { width: 8, height: 8, data: vec![[21, 3, 9, 255]; 64] };
    let png = lightcraft_codecs::encode_png(&lightcraft_codecs::EncodeImage::rgba8(&img), &lightcraft_codecs::EncodeMeta::default()).unwrap();
    std::fs::write(src.join("sample.png"), png).unwrap();
    file_dated_2026_01_14(&src.join("sample.png"));
    let mut b = Headless::demo();
    b.session.clock = Box::new(|| "2026-01-14T05:58:48".to_string());
    let args = json!({"paths": [src.to_string_lossy()], "mode": "move", "destination": dest.to_string_lossy(),
        "organize": "{date:%Y}/{date:%Y%m%d}", "rename": "{date:%Y%m%d}_{seq:3}"});
    let r = call_tool(&mut b, "import", &args);
    assert!(!r.is_error, "{r:?}");
    assert!(dest.join("2026").join("20260114").join("20260114_001.png").is_file());
    assert!(!src.join("sample.png").exists(), "moved");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn command_tools_run_commands() {
    let mut b = Headless::demo();
    let first = b.session.visible_cloned()[0];
    let r = call_tool(&mut b, "cmd_library_select", &json!({"ids": [first.0]}));
    assert!(!r.is_error, "{r:?}");
    let r = call_tool(&mut b, "cmd_photo_rate", &json!({"rating": 4}));
    assert!(!r.is_error, "{r:?}");
    assert_eq!(b.session.catalog.photo(first).unwrap().rating, 4);
    let r = call_tool(&mut b, "cmd_edit_undo", &json!({}));
    assert!(!r.is_error);
    assert_eq!(b.session.catalog.photo(first).unwrap().rating, 0);
}

#[test]
fn command_tool_hints_follow_read_only() {
    let mut b = Headless::demo();
    let (tools, _) = tool_definitions(&mut b, true);
    let hints = |name: &str| tools.iter().find(|t| t["name"] == name).unwrap_or_else(|| panic!("missing {name}"))["annotations"].clone();
    let read = hints(&command_tool_name("catalog.query"));
    assert_eq!((&read["readOnlyHint"], &read["destructiveHint"]), (&json!(true), &json!(false)));
    // not journaled, but it changes state: still an edit
    let write = hints(&command_tool_name("print.template.delete"));
    assert_eq!((&write["readOnlyHint"], &write["destructiveHint"]), (&json!(false), &json!(true)));
}

#[test]
fn set_develop_values_and_settings() {
    let mut b = Headless::demo();
    let first = b.session.visible_cloned()[0];
    let r = call_tool(&mut b, "set_develop", &json!({"id": first.0, "values": {"light.exposure": 1.25}}));
    assert!(!r.is_error, "{r:?}");
    assert_eq!(r.structured.as_ref().unwrap()["controls"][0]["value"], 1.25);
    assert_eq!(b.session.develop_of(first).unwrap().light.exposure, 1.25);
    let r = call_tool(&mut b, "set_develop", &json!({"settings": {"light": {"contrast": 30.0}}}));
    assert!(!r.is_error, "{r:?}");
    let d = b.session.develop_of(first).unwrap();
    assert_eq!((d.light.exposure, d.light.contrast), (1.25, 30.0));
    assert!(call_tool(&mut b, "set_develop", &json!({})).is_error);
    assert!(call_tool(&mut b, "set_develop", &json!({"values": {"no.such": 1}})).is_error);
}

#[test]
fn crop_needs_a_rect_angle_or_reset() {
    let mut b = Headless::demo();
    let first = b.session.visible_cloned()[0];
    // A guessed parameter must not succeed silently.
    let r = call_tool(&mut b, "crop", &json!({"id": first.0, "aspect": "1:1"}));
    assert!(r.is_error, "{r:?}");
    assert!(call_tool(&mut b, "crop", &json!({"id": first.0, "reset": false})).is_error);
    assert!(!call_tool(&mut b, "crop", &json!({"id": first.0, "rect": [0.1, 0.0, 0.9, 1.0]})).is_error);
    assert!(!call_tool(&mut b, "crop", &json!({"id": first.0, "reset": true})).is_error);
}

#[test]
fn ui_tools_need_the_app() {
    let mut b = Headless::demo();
    let r = call_tool(&mut b, "screenshot", &json!({}));
    assert!(r.is_error);
    assert!(r.content[0]["text"].as_str().unwrap().contains("--connect"));
}

#[test]
fn resources() {
    let mut s = server();
    let r = rpc(&mut s, 1, "resources/list", json!({}));
    let list = r["result"]["resources"].as_array().unwrap();
    assert_eq!(list.len(), 7);
    for (i, res) in list.iter().enumerate() {
        let uri = res["uri"].as_str().unwrap();
        let r = rpc(&mut s, 10 + i as u64, "resources/read", json!({"uri": uri}));
        let text = r["result"]["contents"][0]["text"].as_str().unwrap_or_else(|| panic!("{uri}: {r}"));
        serde_json::from_str::<Value>(text).unwrap();
    }
    assert_eq!(rpc(&mut s, 99, "resources/read", json!({"uri": "lightcraft://nope"}))["error"]["code"], -32002);
}

/// `select_photos` with an id that is not in the library is a tool error, and the photo that was
/// active stays active (#182).
#[test]
fn select_photos_rejects_unknown_ids_and_keeps_the_active_photo() {
    let mut b = Headless::demo();
    let first = b.session.visible_cloned()[0];
    let r = call_tool(&mut b, "select_photos", &json!({"ids": [first.0]}));
    assert!(!r.is_error, "{r:?}");
    let r = call_tool(&mut b, "select_photos", &json!({"ids": [9999]}));
    assert!(r.is_error, "{r:?}");
    assert!(r.content[0]["text"].as_str().unwrap().contains("no such photo 9999"), "{r:?}");
    assert_eq!(b.session.active(), Some(first));
    let r = call_tool(&mut b, "get_develop", &json!({}));
    assert!(!r.is_error, "{r:?}");
    let r = call_tool(&mut b, "get_develop", &json!({"id": 9999}));
    assert!(r.is_error, "{r:?}");
    let r = call_tool(&mut b, "set_develop", &json!({"id": 9999, "values": {"light.exposure": 1.0}}));
    assert!(r.is_error, "{r:?}");
    assert_eq!(b.session.active(), Some(first));
}

#[test]
fn core_tools_have_hints_and_reject_unknown_keys() {
    for compact in [false, true] {
        let mut s = server().with_command_tools(!compact);
        let list = rpc(&mut s, 1, "tools/list", json!({}));
        let tools = list["result"]["tools"].as_array().unwrap();
        for name in ["command_list", "command_run", "command_batch", "doc_inspect", "render_preview", "render_photo"] {
            assert!(tools.iter().any(|t| t["name"] == name), "missing {name}");
        }
        for name in ["list_commands", "run_command", "inspect_ui"] {
            assert!(!tools.iter().any(|t| t["name"] == name), "{name} is listed");
        }
        for t in tools {
            assert!(!t["title"].as_str().unwrap().is_empty());
            for hint in ["readOnlyHint", "destructiveHint", "idempotentHint", "openWorldHint"] {
                assert!(t["annotations"][hint].is_boolean(), "{t}");
            }
        }
        for name in ["command_list", "command_run", "command_batch", "doc_inspect", "render_preview", "query_photos"] {
            let r = rpc(&mut s, 2, "tools/call", json!({"name":name,"arguments":{"misspelled":true}}));
            assert_eq!(r["error"]["code"], -32602, "{r}");
            assert!(r["error"]["message"].as_str().unwrap().contains("misspelled"), "{r}");
        }
        let preview = tools.iter().find(|t| t["name"] == "render_preview").unwrap();
        assert_eq!(preview["annotations"]["readOnlyHint"], true);
        assert!(preview["inputSchema"]["properties"].get("path").is_none());
        let writer = tools.iter().find(|t| t["name"] == "render_photo").unwrap();
        assert_eq!(writer["annotations"]["readOnlyHint"], false);
        let export = tools.iter().find(|t| t["name"] == "export").unwrap();
        for key in lightcraft_engine::export::OPTION_PARAMS.iter().chain(lightcraft_engine::export::TARGET_PARAMS) {
            assert!(export["inputSchema"]["properties"].get(*key).is_some(), "missing export argument {key}");
        }
        let before = rpc(&mut s, 2, "resources/read", json!({"uri":"lightcraft://library"}));
        let image = rpc(&mut s, 2, "tools/call", json!({"name":"render_preview","arguments":{"max_side":64}}));
        assert_eq!(image["result"]["isError"], false, "{image}");
        assert!(image["result"]["content"].as_array().unwrap().iter().any(|c| c["type"] == "image"));
        assert_eq!(before, rpc(&mut s, 2, "resources/read", json!({"uri":"lightcraft://library"})));
        let batch = json!({"steps":[{"id":"catalog.stats"},{"id":"no.such"},{"id":"catalog.stats"}],"stop_on_error":false});
        let r = rpc(&mut s, 3, "tools/call", json!({"name":"command_batch","arguments":batch}));
        assert_eq!(r["result"]["isError"], true);
        assert_eq!(r["result"]["structuredContent"]["completed"], 2);
        assert_eq!(r["result"]["structuredContent"]["failed"], 1);
        let r = rpc(&mut s, 4, "tools/call", json!({"name":"command_batch","arguments":{"steps":[{"id":"no.such"},{"id":"catalog.stats"}]}}));
        assert_eq!(r["result"]["structuredContent"]["completed"], 0);
        assert_eq!(r["result"]["structuredContent"]["results"].as_array().unwrap().len(), 1);
    }
}

#[test]
fn core_resources_match_tools_after_parse_error() {
    let mut s = server();
    let bad: Value = serde_json::from_str(&s.handle_line("{bad").unwrap()).unwrap();
    assert_eq!(bad["error"]["code"], -32700);
    assert!(bad["id"].is_null());
    let list = rpc(&mut s, 1, "resources/list", json!({}));
    for (uri, tool) in [("lightcraft://document", "doc_inspect"), ("lightcraft://commands", "command_list")] {
        assert!(list["result"]["resources"].as_array().unwrap().iter().any(|r| r["uri"] == uri));
        let resource = rpc(&mut s, 2, "resources/read", json!({"uri":uri}));
        let call = rpc(&mut s, 3, "tools/call", json!({"name":tool,"arguments":{}}));
        let a: Value = serde_json::from_str(resource["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
        let b: Value = serde_json::from_str(call["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(a, b);
    }
    let old = rpc(&mut s, 4, "resources/read", json!({"uri":"lightcraft://library"}));
    assert!(old["result"]["contents"].is_array(), "{old}");
}

#[test]
fn escaped_tool_panic_is_an_error_and_session_survives() {
    struct Faulty {
        inner: Headless,
        fail: bool,
    }
    impl Backend for Faulty {
        fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
            if method == "engine.execute" && params["command"] == "catalog.stats" && std::mem::take(&mut self.fail) {
                panic!("synthetic backend panic");
            }
            self.inner.call(method, params)
        }
        fn has_ui(&self) -> bool {
            false
        }
        fn describe(&self) -> String {
            "test".into()
        }
    }
    let mut s = Server::new(Box::new(Faulty { inner: Headless::demo(), fail: true }));
    let params = json!({"name":"command_run","arguments":{"id":"catalog.stats"}});
    let r = rpc(&mut s, 1, "tools/call", params.clone());
    assert_eq!(r["result"]["isError"], true, "{r}");
    assert!(r.to_string().contains("synthetic backend panic"));
    assert_eq!(rpc(&mut s, 2, "tools/call", params)["result"]["isError"], false);
    assert!(rpc(&mut s, 3, "ping", json!({}))["result"].is_object());
}

#[test]
fn modern_requests_receive_result_and_cache_fields() {
    let mut s = server();
    let meta = json!({"io.modelcontextprotocol/protocolVersion":"2026-07-28"});
    for (method, mut params) in [
        ("tools/list", json!({})),
        ("resources/list", json!({})),
        ("resources/templates/list", json!({})),
        ("resources/read", json!({"uri":"lightcraft://library"})),
    ] {
        params["_meta"] = meta.clone();
        let r = rpc(&mut s, 1, method, params);
        assert_eq!(r["result"]["resultType"], "complete", "{r}");
        assert_eq!(r["result"]["cacheScope"], "private");
        assert_eq!(r["result"]["ttlMs"], if method == "resources/read" { 0 } else { 600_000 });
    }
    assert!(rpc(&mut s, 2, "tools/list", json!({}))["result"].get("resultType").is_none());
}

/// A running app's control channel, as far as the MCP server can tell: it records each call.
struct Recorder(Vec<(String, Value)>);

impl Backend for Recorder {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.0.push((method.to_string(), params));
        Ok(Value::Null)
    }
    fn has_ui(&self) -> bool {
        true
    }
    fn describe(&self) -> String {
        "recorder".into()
    }
}

/// With the app attached, agents cut, copy and paste in its text fields (`clipboard`).
#[test]
fn the_clipboard_tool_cuts_copies_and_pastes_in_the_app() {
    let names: Vec<String> = crate::tools::helper_tools(true).iter().filter_map(|t| t["name"].as_str().map(str::to_string)).collect();
    assert!(names.iter().any(|n| n == "clipboard"), "{names:?}");
    assert!(!crate::tools::helper_tools(false).iter().any(|t| t["name"] == "clipboard"), "not without the app");
    let mut b = Recorder(vec![]);
    let r = call_tool(&mut b, "clipboard", &json!({"action": "paste", "text": "travel"}));
    assert!(!r.is_error, "{r:?}");
    assert_eq!(b.0, vec![("ui.clipboard".to_string(), json!({"action": "paste", "text": "travel"}))]);
}

/// A running app that writes the PNG `ui.render` / `ui.screenshot` ask for. It notes each path and
/// what its folder looked like then; with `dies_mid_write` it leaves a half-written temp file and
/// fails instead, like an app that quits part-way through.
struct PngWriter {
    seen: Vec<(std::path::PathBuf, Option<std::fs::Metadata>)>,
    dies_mid_write: bool,
}

impl Backend for PngWriter {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        assert!(matches!(method, "ui.render" | "ui.screenshot"), "{method}");
        let path = std::path::PathBuf::from(params["path"].as_str().unwrap());
        self.seen.push((path.clone(), path.parent().and_then(|d| std::fs::symlink_metadata(d).ok())));
        if self.dies_mid_write {
            std::fs::write(path.with_file_name(".lightcraft-mcp-test.tmp"), b"half a png").unwrap();
            return Err("connection closed".into());
        }
        crate::write_image(&path, &lightcraft_raster::Rgba8::new(1, 1), 92)?;
        Ok(json!({"width": 1, "height": 1}))
    }
    fn has_ui(&self) -> bool {
        true
    }
    fn describe(&self) -> String {
        "png writer".into()
    }
}

/// Renders and screenshots reach the agent through a PNG the app writes. In a shared /tmp other
/// users could read it or take its predictable name first and make the render fail, so it goes in
/// a new folder of its own, private on Unix, that is gone afterwards even when the write fails
/// (#2573).
#[test]
fn render_and_screenshot_pngs_go_through_a_private_folder() {
    let mut b = PngWriter { seen: vec![], dies_mid_write: false };
    for (tool, args) in [("render_photo", json!({"id": 1})), ("render_preview", json!({"id": 1})), ("screenshot", json!({}))] {
        let r = call_tool(&mut b, tool, &args);
        assert!(!r.is_error, "{tool}: {r:?}");
        assert_eq!(r.image().map(|(_, mime)| mime), Some("image/png"), "{tool}: {r:?}");
    }
    b.dies_mid_write = true;
    assert!(call_tool(&mut b, "screenshot", &json!({})).is_error);
    assert_eq!(b.seen.len(), 4);
    let temp = std::env::temp_dir();
    let mut folders = vec![];
    for (file, folder) in &b.seen {
        let dir = file.parent().unwrap();
        let meta = folder.as_ref().unwrap();
        assert!(meta.is_dir() && !meta.file_type().is_symlink(), "{}", dir.display());
        assert_ne!(dir, temp, "{} is right in the shared temp dir", file.display());
        assert_eq!(dir.parent(), Some(temp.as_path()), "{}", file.display());
        assert!(dir.file_name().unwrap().to_string_lossy().starts_with("lightcraft-mcp-"), "{}", dir.display());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(meta.permissions().mode() & 0o777, 0o700, "{}", dir.display());
        }
        assert!(!dir.exists(), "{} was left behind", dir.display());
        assert!(!folders.contains(&dir), "{} was used twice", dir.display());
        folders.push(dir);
    }
}

/// A relative save `path` is made absolute in this process before the desktop checks it, so the check
/// and the write name the same file whatever the two processes' working directories are (#4157, #5189).
#[test]
fn a_relative_save_path_is_checked_and_written_as_the_same_absolute_path() {
    struct Rec(Vec<(String, Value)>);
    impl Backend for Rec {
        fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
            self.0.push((method.into(), params.clone()));
            match method {
                "engine.execute" => Ok(json!({})),
                "ui.render" | "ui.screenshot" => {
                    let path = std::path::PathBuf::from(params["path"].as_str().ok_or("no path")?);
                    crate::write_image(&path, &lightcraft_raster::Rgba8::new(1, 1), 92)?;
                    Ok(json!({"width": 1, "height": 1}))
                }
                _ => Err(format!("unexpected {method}")),
            }
        }
        fn has_ui(&self) -> bool {
            true
        }
        fn describe(&self) -> String {
            "rec".into()
        }
    }
    /// Removes the folder the test made in the working directory, even when an assertion fails.
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    for (tool, id) in [("render_photo", Some(1)), ("screenshot", None)] {
        let dir = format!("lightcraft-mcp-save-test-{}-{tool}", std::process::id());
        std::fs::create_dir_all(&dir).unwrap();
        let _cleanup = Cleanup(dir.clone().into());
        let rel = format!("{dir}/x.png");
        let mut args = json!({"path": rel});
        if let Some(id) = id {
            args["id"] = json!(id);
        }
        let mut b = Rec(Vec::new());
        let r = call_tool(&mut b, tool, &args);
        assert!(!r.is_error, "{tool}: {r:?}");
        let checked =
            b.0.iter()
                .find(|(m, p)| m == "engine.execute" && p["command"] == "export.checkTarget")
                .unwrap_or_else(|| panic!("{tool}: the target was checked"));
        let checked = checked.1["params"]["path"].as_str().unwrap();
        assert!(std::path::Path::new(checked).is_absolute(), "{tool}: {checked}");
        assert_eq!(r.structured.as_ref().and_then(|s| s["path"].as_str()), Some(checked), "{tool}: {r:?}");
        assert!(std::path::Path::new(checked).is_file(), "{tool}: nothing written at {checked}");
        assert_eq!(
            std::path::Path::new(checked),
            std::path::absolute(&rel).unwrap(),
            "{tool}: not resolved against this process's working directory"
        );
    }
}

/// Issue #4496: the Gemini API takes only string `enum`s in a tool's parameters and refuses the whole tool list
/// (400) for one integer enum, so no helper tool declares one.
#[test]
fn every_enum_in_the_helper_tools_is_a_list_of_strings() {
    fn check(at: &str, v: &Value, bad: &mut Vec<String>) {
        match v {
            Value::Object(m) => {
                if let Some(e) = m.get("enum")
                    && !e.as_array().is_some_and(|a| !a.is_empty() && a.iter().all(Value::is_string))
                {
                    bad.push(format!("{at}: {e}"));
                }
                for (k, x) in m {
                    check(&format!("{at}.{k}"), x, bad);
                }
            }
            Value::Array(a) => a.iter().enumerate().for_each(|(i, x)| check(&format!("{at}[{i}]"), x, bad)),
            _ => {}
        }
    }
    let mut bad = Vec::new();
    for has_ui in [false, true] {
        for t in crate::tools::helper_tools(has_ui) {
            check(t["name"].as_str().unwrap_or("?"), &t["inputSchema"], &mut bad);
        }
    }
    assert!(bad.is_empty(), "non-string enums: {bad:?}");
}

/// A wrong type or a missing required argument is an error naming the argument, not a silent default.
#[test]
fn helper_arguments_are_checked_for_type_and_required_keys() {
    use crate::tools::check_args;
    let rejected = [
        ("render_photo", json!({"size": "800"}), "size"),
        ("set_develop", json!({"values": {"light.exposure": "0.5"}}), "light.exposure"),
        ("select_photos", json!({"ids": 3}), "ids"),
        ("select_photos", json!({"ids": ["a"]}), "ids[0]"),
        ("render_photo", json!({"size": 800.5}), "size"),
        ("render_photo", json!({"size": 800.0}), "size"),
        ("import", json!({"paths": "/a.jpg"}), "paths"),
        ("apply_preset", json!({}), "preset"),
        ("apply_preset", Value::Null, "preset"),
        ("crop", json!({"rect": [0, 0, 1]}), "rect"),
        ("command_batch", json!({"steps": [{"params": {}}]}), "steps[0].id"),
        ("command_run", json!({"id": null}), "id"),
    ];
    for (tool, args, arg) in rejected {
        let e = check_args(tool, &args).expect_err(&format!("{tool} {args} should be rejected"));
        assert!(e.contains(arg) && e.contains(tool), "{tool} {args}: {e}");
    }
    let accepted = [
        ("render_photo", json!({"size": 800})),
        ("set_develop", json!({"values": {"light.exposure": 0.5}})),
        ("select_photos", json!({"ids": [1, 2]})),
        ("apply_preset", json!({"preset": "p", "amount": 50})),
        ("command_list", Value::Null),
        // handlers read a null optional argument as "not given"
        ("command_run", json!({"id": "catalog.stats", "params": null})),
        ("render_preview", json!({"id": null, "max_side": 512})),
        ("command_batch", json!({"steps": [{"id": "catalog.stats", "params": null}]})),
        // generated command tools are not checked here
        ("cmd_photo_rate", json!({"rating": "four"})),
    ];
    for (tool, args) in accepted {
        assert_eq!(check_args(tool, &args), Ok(()), "{tool} {args}");
    }
    // a non-object stays an error, and so does a misspelled key
    assert!(check_args("render_photo", &json!(3)).is_err());
    assert!(check_args("render_photo", &json!({"sizee": 1})).unwrap_err().contains("sizee"));
}

/// A schema whose `required` names a key it does not declare could never be satisfied.
#[test]
fn every_required_helper_argument_is_declared() {
    for t in crate::tools::helper_tools(true) {
        let schema = &t["inputSchema"];
        for k in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            assert!(schema["properties"].get(k).is_some(), "{}: required `{k}` is not a property", t["name"]);
        }
    }
}

/// Both templates are listed, and a photo that is not the active one reads by id without the
/// selection moving; unknown and malformed ids are not found.
#[test]
fn resource_templates_read_any_photo_without_changing_the_selection() {
    let mut hl = Headless::demo();
    let ids: Vec<u64> = hl.session.visible_cloned().iter().map(|p| p.0).collect();
    let mut s = Server::new(Box::new(hl));
    let r = rpc(&mut s, 1, "resources/templates/list", json!({}));
    let templates = r["result"]["resourceTemplates"].as_array().unwrap();
    for prefix in ["lightcraft://photo/", "lightcraft://develop/"] {
        let t = templates.iter().find(|t| t["uriTemplate"].as_str().is_some_and(|u| u.starts_with(prefix) && u.contains("{id}"))).unwrap();
        for key in ["name", "title", "description"] {
            assert!(!t[key].as_str().unwrap().is_empty(), "{t}");
        }
        assert_eq!(t["mimeType"], "application/json");
    }
    let select = rpc(&mut s, 2, "tools/call", json!({"name": "select_photos", "arguments": {"ids": [ids[0]]}}));
    assert_eq!(select["result"]["isError"], false, "{select}");
    let before = rpc(&mut s, 3, "resources/read", json!({"uri": "lightcraft://library"}));
    let other = ids[1];
    let read = |s: &mut Server, uri: &str| rpc(s, 4, "resources/read", json!({"uri": uri}));
    let photo_uri = format!("lightcraft://photo/{other}");
    let r = read(&mut s, &photo_uri);
    assert_eq!(r["result"]["contents"][0]["uri"], photo_uri.as_str(), "{r}");
    let photo: Value = serde_json::from_str(r["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(photo["id"], other);
    assert_ne!(photo["id"], ids[0]);
    let develop_uri = format!("lightcraft://develop/{other}");
    let r = read(&mut s, &develop_uri);
    assert_eq!(r["result"]["contents"][0]["uri"], develop_uri.as_str(), "{r}");
    let develop: Value = serde_json::from_str(r["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert!(develop.is_object());
    assert_eq!(before["result"], read(&mut s, "lightcraft://library")["result"], "reading by id leaves the selection alone");
    // the literal URIs still read the active photo
    let active: Value = serde_json::from_str(read(&mut s, "lightcraft://photo/active")["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(active["id"], ids[0]);
    for uri in [
        "lightcraft://photo/999999999",
        "lightcraft://develop/999999999",
        "lightcraft://photo/abc",
        "lightcraft://photo/",
        "lightcraft://photo/+1",
        "lightcraft://photo/1/2",
        "lightcraft://develop/-1",
    ] {
        assert_eq!(read(&mut s, uri)["error"]["code"], -32002, "{uri}");
    }
}

/// Check the subset used by our output schemas: type (including unions), properties, required,
/// and items. Extra keys are allowed, and a node without a type can hold any JSON value.
fn conforms(schema: &Value, value: &Value) -> Result<(), String> {
    fn matches_type(ty: &str, value: &Value) -> bool {
        match ty {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "boolean" => value.is_boolean(),
            "integer" => value.is_i64() || value.is_u64(),
            "number" => value.is_number(),
            "null" => value.is_null(),
            other => panic!("unchecked output schema type {other}"),
        }
    }

    fn check(schema: &Value, value: &Value, path: &str) -> Result<(), String> {
        if let Some(ty) = schema.get("type") {
            let matches = match ty {
                Value::String(ty) => matches_type(ty, value),
                Value::Array(types) => types.iter().any(|ty| matches_type(ty.as_str().expect("type union member is a string"), value)),
                _ => panic!("invalid output schema type at {path}: {ty}"),
            };
            if !matches {
                return Err(format!("{path}: expected {ty}, got {value}"));
            }
        }
        if let Some(obj) = value.as_object() {
            if let Some(required) = schema["required"].as_array() {
                for key in required {
                    let key = key.as_str().expect("required key is a string");
                    if !obj.contains_key(key) {
                        return Err(format!("{path}.{key}: missing required key"));
                    }
                }
            }
            if let Some(properties) = schema["properties"].as_object() {
                for (key, prop) in properties {
                    if let Some(value) = obj.get(key) {
                        check(prop, value, &format!("{path}.{key}"))?;
                    }
                }
            }
        }
        if let (Some(items), Some(values)) = (schema.get("items"), value.as_array()) {
            for (i, value) in values.iter().enumerate() {
                check(items, value, &format!("{path}[{i}]"))?;
            }
        }
        Ok(())
    }

    if !value.is_object() {
        return Err("structuredContent is not an object".into());
    }
    check(schema, value, "structuredContent")
}

/// The `set_develop` output contract checks each control, not just the array that contains them.
#[test]
fn set_develop_output_schema_checks_each_control() {
    let mut s = server();
    let list = rpc(&mut s, 1, "tools/list", json!({}));
    let tool = list["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "set_develop").unwrap();
    let schema = tool.get("outputSchema").expect("set_develop advertises an output schema");
    let valid = json!({"ok": true, "controls": [{"id": "light.exposure", "value": 0.5}, {"id": "light.exposure", "value": null, "extra": true}]});
    assert_eq!(conforms(schema, &valid), Ok(()));
    for (control, field) in [
        (json!({"id": 7, "value": 0.5}), "id"),
        (json!({"id": "light.exposure", "value": "bad"}), "value"),
        (json!({"id": "light.exposure"}), "value"),
    ] {
        let invalid = json!({"ok": true, "controls": [valid["controls"][0].clone(), control]});
        let error = conforms(schema, &invalid).expect_err("an invalid nested control passes the output contract check");
        assert!(error.starts_with(&format!("structuredContent.controls[1].{field}:")), "{error}");
    }
}

/// A tool that declares `outputSchema` returns `structuredContent` that conforms to it.
#[test]
fn tools_with_an_output_schema_return_conforming_structured_content() {
    let base = std::env::temp_dir().join(format!("lc-mcp-output-schema-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let img = lightcraft_raster::Rgba8 { width: 8, height: 8, data: vec![[20, 3, 9, 255]; 64] };
    let png = lightcraft_codecs::encode_png(&lightcraft_codecs::EncodeImage::rgba8(&img), &lightcraft_codecs::EncodeMeta::default()).unwrap();
    std::fs::write(base.join("a.png"), png).unwrap();
    let mut s = server();
    let list = rpc(&mut s, 1, "tools/list", json!({}));
    let mut checked = Vec::new();
    for t in list["result"]["tools"].as_array().unwrap() {
        let name = t["name"].as_str().unwrap();
        let Some(schema) = t.get("outputSchema") else { continue };
        assert_eq!(schema["type"], "object", "{name}");
        // (the screenshot tools need the desktop app, so they are not listed here)
        let args = match name {
            "render_preview" => json!({"max_side": 64}),
            "render_photo" => json!({"size": 64}),
            "set_develop" => json!({"values": {"light.exposure": 0.5}}),
            "command_batch" => json!({"steps": [{"id": "catalog.stats"}]}),
            "import" => json!({"paths": [base.join("a.png").to_string_lossy()]}),
            other => panic!("{other} declares outputSchema: add a sample call"),
        };
        let r = rpc(&mut s, 2, "tools/call", json!({"name": name, "arguments": args}));
        assert_eq!(r["result"]["isError"], false, "{name}: {r}");
        conforms(schema, &r["result"]["structuredContent"]).unwrap_or_else(|e| panic!("{name}: {e}: {r}"));
        checked.push(name.to_string());
    }
    assert!(checked.len() >= 4, "{checked:?}");
    // a batch with failing steps is an error result that still conforms
    let schema = list["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "command_batch").unwrap()["outputSchema"].clone();
    let r = rpc(&mut s, 3, "tools/call", json!({"name": "command_batch", "arguments": {"steps": [{"id": "no.such"}]}}));
    assert_eq!(r["result"]["isError"], true);
    conforms(&schema, &r["result"]["structuredContent"]).unwrap();
    let _ = std::fs::remove_dir_all(&base);
}

/// Image tools carry their metadata as `structuredContent` next to the image.
#[test]
fn render_preview_returns_structured_size() {
    let mut s = server();
    let r = rpc(&mut s, 1, "tools/call", json!({"name": "render_preview", "arguments": {"max_side": 64}}));
    let sc = &r["result"]["structuredContent"];
    let (w, h) = (sc["width"].as_u64().unwrap(), sc["height"].as_u64().unwrap());
    assert!(w > 0 && h > 0 && w.max(h) <= 64, "{sc}");
    assert!(r["result"]["content"].as_array().unwrap().iter().any(|c| c["type"] == "image"));
}

const AGENT_HELPERS: [&str; 15] = [
    "photo_versions",
    "apply_batch",
    "jobs_list",
    "job_resume",
    "browse_open",
    "browse_page",
    "browse_close",
    "contact_sheet_page",
    "draft_open",
    "draft_update",
    "draft_render",
    "draft_commit",
    "draft_discard",
    "tile_preview",
    "cross_tile_heal",
];

const PREVIEW_SHARING_DISABLED: &str = "Photo preview sharing is disabled in Settings › AI Agents";

fn rpc_call(s: &mut Server, id: u64, name: &str, args: Value) -> Value {
    rpc(s, id, "tools/call", json!({"name": name, "arguments": args}))["result"].clone()
}

fn listed_tool<'a>(tools: &'a [Value], name: &str) -> &'a Value {
    tools.iter().find(|t| t["name"] == name).unwrap_or_else(|| panic!("missing tool {name}"))
}

fn agent_photo_ids(s: &mut Server, id: u64) -> Vec<u64> {
    let r = rpc_call(s, id, "query_photos", json!({"limit": 8}));
    assert_eq!(r["isError"], false, "{r}");
    r["structuredContent"]["photos"].as_array().unwrap().iter().filter_map(|p| p["id"].as_u64()).collect()
}

fn agent_photo(s: &mut Server, id: u64, rpc_id: u64) -> Value {
    let r = rpc_call(s, rpc_id, "query_photos", json!({"limit": 200}));
    assert_eq!(r["isError"], false, "{r}");
    r["structuredContent"]["photos"].as_array().unwrap().iter().find(|p| p["id"] == id).cloned().unwrap_or_else(|| panic!("missing photo {id}"))
}

fn agent_versions(s: &mut Server, rpc_id: u64, ids: &[u64]) -> Vec<Value> {
    let r = rpc_call(s, rpc_id, "photo_versions", json!({"ids": ids}));
    assert_eq!(r["isError"], false, "{r}");
    r["structuredContent"]["versions"].as_array().unwrap().clone()
}

fn decode_tool_image(result: &Value) -> lightcraft_codecs::Decoded {
    let image = result["content"].as_array().unwrap().iter().find(|c| c["type"] == "image").unwrap_or_else(|| panic!("no image: {result}"));
    let bytes = crate::base64_decode(image["data"].as_str().unwrap()).unwrap();
    lightcraft_codecs::decode(&bytes, lightcraft_codecs::DecodeOptions::default()).unwrap()
}

fn image_metadata(result: &Value, mime: &str) -> Value {
    let content = result["content"].as_array().unwrap();
    let image = content.iter().find(|c| c["type"] == "image").unwrap_or_else(|| panic!("no image block: {result}"));
    assert_eq!(image["mimeType"], mime, "{result}");
    assert!(!image["data"].as_str().unwrap().is_empty());
    let text = content.iter().find(|c| c["type"] == "text").unwrap_or_else(|| panic!("no metadata text: {result}"));
    let text = text["text"].as_str().unwrap();
    assert!(!text.contains("dataBase64"), "image base64 leaked into metadata text: {text}");
    assert!(!text.contains("\"mimeType\""), "image mimeType leaked into metadata text: {text}");
    let metadata: Value = serde_json::from_str(text).unwrap();
    assert_eq!(metadata, result["structuredContent"], "text and structured metadata differ");
    metadata
}

#[test]
fn agent_helpers_are_listed_with_engine_parameter_schemas() {
    let mut s = server();
    let listed = rpc(&mut s, 1, "tools/list", json!({}));
    let tools = listed["result"]["tools"].as_array().unwrap();
    for name in AGENT_HELPERS {
        let t = listed_tool(tools, name);
        let schema = &t["inputSchema"];
        assert_eq!(schema["type"], "object", "{name}");
        assert_eq!(schema["additionalProperties"], false, "{name}");
        assert!(schema["properties"].is_object(), "{name}");
        let required = schema["required"].as_array().unwrap_or_else(|| panic!("{name} has no required array"));
        for key in required {
            assert!(schema["properties"].get(key.as_str().unwrap()).is_some(), "{name}: required `{key}` is undeclared");
        }
        for hint in ["readOnlyHint", "destructiveHint", "idempotentHint", "openWorldHint"] {
            assert!(t["annotations"][hint].is_boolean(), "{name}: {hint}");
        }
    }
    let apply = &listed_tool(tools, "apply_batch")["inputSchema"];
    let item = &apply["properties"]["items"]["items"];
    assert_eq!(item["required"], json!(["photoId"]));
    for key in ["photoId", "expectedVersion", "develop", "rating", "flag", "label", "title", "caption", "addKeywords", "removeKeywords"] {
        assert!(item["properties"].get(key).is_some(), "apply_batch item missing `{key}`");
    }
    for key in ["items", "label", "requestId", "dryRun"] {
        assert!(apply["properties"].get(key).is_some(), "apply_batch missing `{key}`");
    }
    assert_eq!(listed_tool(tools, "draft_open")["inputSchema"]["required"], json!(["photoId"]));
    assert_eq!(listed_tool(tools, "job_resume")["inputSchema"]["required"], json!(["kind"]));
    assert_eq!(listed_tool(tools, "cross_tile_heal")["inputSchema"]["required"], json!(["targetTileId", "target", "sourceTileId", "source"]));
    let export = &listed_tool(tools, "export")["inputSchema"]["properties"];
    assert_eq!(export["preserveAlpha"]["type"], "boolean");
    assert_eq!(export["jpegMatte"]["enum"], json!(["white", "black"]));

    for (name, args, expected) in [
        ("draft_open", json!({"photoId": "1"}), "photoId"),
        ("browse_page", json!({}), "sessionId"),
        ("apply_batch", json!({"items": [{"photoId": 1, "rating": "high"}]}), "rating"),
        ("apply_batch", json!({"items": [{"photoId": 1, "bogus": true}]}), "bogus"),
        ("cross_tile_heal", json!({"targetTileId": "a", "target": [0.5], "sourceTileId": "b", "source": [0.5, 0.5]}), "target"),
    ] {
        let error = crate::tools::check_args(name, &args).expect_err("invalid agent helper arguments");
        assert!(error.contains(expected) && error.contains(name), "{name} {args}: {error}");
    }
    assert_eq!(crate::tools::check_args("export", &json!({"preserveAlpha": true, "jpegMatte": "black"})), Ok(()));
}

#[test]
fn browse_and_numbered_contact_sheet_flow_leaves_the_selection_alone() {
    let mut s = server();
    let ids = agent_photo_ids(&mut s, 1);
    assert!(ids.len() >= 3, "{ids:?}");
    let selected = rpc_call(&mut s, 2, "select_photos", json!({"ids": [ids[0]]}));
    assert_eq!(selected["isError"], false, "{selected}");
    let before = rpc_call(&mut s, 3, "doc_inspect", json!({}))["structuredContent"]["library"]["selection"].clone();

    let opened = rpc_call(&mut s, 4, "browse_open", json!({"ids": [ids[1], ids[2]], "pageSize": 1}));
    assert_eq!(opened["isError"], false, "{opened}");
    let open = &opened["structuredContent"];
    let session_id = open["sessionId"].as_str().unwrap();
    assert_eq!(open["total"], 2);
    assert_eq!(open["pageSize"], 1);
    assert_eq!(open["pageCount"], 2);
    assert_eq!(open["cursor"], 0);

    let first = rpc_call(&mut s, 5, "browse_page", json!({"sessionId": session_id, "advance": true}));
    assert_eq!(first["isError"], false, "{first}");
    assert_eq!(first["structuredContent"]["items"][0]["index"], 1);
    assert_eq!(first["structuredContent"]["items"][0]["photoId"], ids[1]);
    assert_eq!(first["structuredContent"]["hasMore"], true);
    let second = rpc_call(&mut s, 6, "browse_page", json!({"sessionId": session_id}));
    assert_eq!(second["structuredContent"]["offset"], 1);
    assert_eq!(second["structuredContent"]["items"][0]["photoId"], ids[2]);
    assert_eq!(second["structuredContent"]["hasMore"], false);

    let sheet = rpc_call(&mut s, 7, "contact_sheet_page", json!({"sessionId": session_id, "page": 0, "columns": 2, "cellSize": 64, "format": "png"}));
    assert_eq!(sheet["isError"], false, "{sheet}");
    let metadata = image_metadata(&sheet, "image/png");
    assert_eq!(metadata["width"], 128);
    assert_eq!(metadata["height"], 64);
    assert_eq!(metadata["columns"], 2);
    assert_eq!(metadata["rows"], 1);
    let cells = metadata["cells"].as_array().unwrap();
    assert_eq!(cells.len(), 1);
    assert_eq!(cells[0]["index"], 1);
    assert_eq!(cells[0]["photoId"], ids[1]);
    let image = decode_tool_image(&sheet);
    assert_eq!((image.width, image.height), (128, 64));

    let after = rpc_call(&mut s, 8, "doc_inspect", json!({}))["structuredContent"]["library"]["selection"].clone();
    assert_eq!(before, after, "browse or contact sheet changed the active selection");
    let closed = rpc_call(&mut s, 9, "browse_close", json!({"sessionId": session_id}));
    assert_eq!(closed["isError"], false, "{closed}");
    assert_eq!(closed["structuredContent"]["closed"], true);
    let gone = rpc_call(&mut s, 10, "browse_page", json!({"sessionId": session_id}));
    assert_eq!(gone["isError"], true, "{gone}");
}

#[test]
fn draft_flow_renders_without_touching_the_catalog_and_commits_once() {
    let mut s = server();
    let id = agent_photo_ids(&mut s, 1)[0];
    let initial = agent_versions(&mut s, 2, &[id])[0].clone();
    let history_before = initial["historyLen"].as_u64().unwrap();
    let develop_before = rpc_call(&mut s, 3, "get_develop", json!({"id": id}))["structuredContent"].clone();

    let opened = rpc_call(&mut s, 4, "draft_open", json!({"photoId": id}));
    assert_eq!(opened["isError"], false, "{opened}");
    let draft_id = opened["structuredContent"]["draftId"].as_str().unwrap().to_string();
    assert_eq!(opened["structuredContent"]["photoId"], id);
    assert_eq!(opened["structuredContent"]["baseVersion"], initial["versionToken"]);

    let updated = rpc_call(&mut s, 5, "draft_update", json!({"draftId": draft_id, "values": {"light.exposure": 0.75}}));
    assert_eq!(updated["isError"], false, "{updated}");
    assert_eq!(updated["structuredContent"]["changedControls"], json!(["light.exposure"]));
    let rendered = rpc_call(&mut s, 6, "draft_render", json!({"draftId": draft_id, "size": 64, "format": "png"}));
    assert_eq!(rendered["isError"], false, "{rendered}");
    let metadata = image_metadata(&rendered, "image/png");
    assert_eq!(metadata["draftId"], draft_id);
    assert_eq!(metadata["photoId"], id);
    let image = decode_tool_image(&rendered);
    assert_eq!((metadata["width"].as_u64().unwrap(), metadata["height"].as_u64().unwrap()), (image.width as u64, image.height as u64));
    assert!(image.width.max(image.height) <= 64);
    assert_eq!(rpc_call(&mut s, 7, "get_develop", json!({"id": id}))["structuredContent"], develop_before, "rendering a draft changed the catalog");

    let committed = rpc_call(&mut s, 8, "draft_commit", json!({"draftId": draft_id, "label": "Agent test"}));
    assert_eq!(committed["isError"], false, "{committed}");
    assert_eq!(committed["structuredContent"]["committed"], true);
    assert_eq!(committed["structuredContent"]["photoId"], id);
    let committed_develop = rpc_call(&mut s, 9, "get_develop", json!({"id": id}))["structuredContent"].clone();
    assert_eq!(committed_develop["light"]["exposure"], 0.75);
    let committed_version = agent_versions(&mut s, 10, &[id])[0].clone();
    assert_eq!(committed_version["historyLen"], history_before + 1);
    assert_ne!(committed_version["versionToken"], initial["versionToken"]);

    let again = rpc_call(&mut s, 11, "draft_commit", json!({"draftId": draft_id}));
    assert_eq!(again["isError"], true, "{again}");
    assert_eq!(agent_versions(&mut s, 12, &[id])[0]["historyLen"], history_before + 1, "a second commit wrote history");
}

#[test]
fn draft_commit_conflicts_after_a_catalog_edit_and_draft_discard_cleans_up() {
    let mut s = server();
    let id = agent_photo_ids(&mut s, 1)[0];
    let opened = rpc_call(&mut s, 2, "draft_open", json!({"photoId": id}));
    let draft_id = opened["structuredContent"]["draftId"].as_str().unwrap().to_string();
    let updated = rpc_call(&mut s, 3, "draft_update", json!({"draftId": draft_id, "values": {"light.contrast": 25.0}}));
    assert_eq!(updated["isError"], false, "{updated}");
    let edited = rpc_call(&mut s, 4, "set_develop", json!({"id": id, "values": {"light.exposure": 0.25}}));
    assert_eq!(edited["isError"], false, "{edited}");
    let develop = rpc_call(&mut s, 5, "get_develop", json!({"id": id}))["structuredContent"].clone();
    let versions = agent_versions(&mut s, 6, &[id]);

    let conflict = rpc_call(&mut s, 7, "draft_commit", json!({"draftId": draft_id}));
    assert_eq!(conflict["isError"], true, "{conflict}");
    let message = conflict["content"][0]["text"].as_str().unwrap();
    assert!(message.contains("version conflict"), "{message}");
    assert_eq!(rpc_call(&mut s, 8, "get_develop", json!({"id": id}))["structuredContent"], develop, "a conflicting commit wrote settings");
    assert_eq!(agent_versions(&mut s, 9, &[id]), versions, "a conflicting commit wrote history");

    let discarded = rpc_call(&mut s, 10, "draft_discard", json!({"draftId": draft_id}));
    assert_eq!(discarded["isError"], false, "{discarded}");
    assert_eq!(discarded["structuredContent"]["discarded"], true);
    let gone = rpc_call(&mut s, 11, "draft_discard", json!({"draftId": draft_id}));
    assert_eq!(gone["isError"], true, "{gone}");
}

#[test]
fn tile_preview_and_cross_tile_heal_flow_maps_points_and_commits_one_edit() {
    let mut s = server();
    let id = agent_photo_ids(&mut s, 1)[0];
    let develop = rpc_call(&mut s, 2, "get_develop", json!({"id": id}))["structuredContent"].clone();
    let spots_before = develop["spots"].as_array().map_or(0, Vec::len);
    let version_before = agent_versions(&mut s, 3, &[id])[0].clone();

    let left = rpc_call(&mut s, 4, "tile_preview", json!({"photoId": id, "rectNorm": [0.1, 0.1, 0.1, 0.1], "maxSize": 64, "format": "png"}));
    assert_eq!(left["isError"], false, "{left}");
    let left_meta = image_metadata(&left, "image/png");
    for key in ["tileId", "photoId", "versionToken", "imageSize", "regionPx", "regionNorm", "outputSize"] {
        assert!(left_meta.get(key).is_some_and(|v| !v.is_null()), "tile metadata missing {key}: {left_meta}");
    }
    assert_eq!(left_meta["photoId"], id);
    let left_image = decode_tool_image(&left);
    assert_eq!(left_meta["outputSize"], json!([left_image.width, left_image.height]));

    let right = rpc_call(&mut s, 5, "tile_preview", json!({"photoId": id, "rectNorm": [0.7, 0.7, 0.1, 0.1], "maxSize": 64, "format": "png"}));
    let right_meta = image_metadata(&right, "image/png");
    assert_eq!(left_meta["versionToken"], right_meta["versionToken"]);

    let healed = rpc_call(
        &mut s,
        6,
        "cross_tile_heal",
        json!({
            "targetTileId": left_meta["tileId"],
            "target": [0.5, 0.6],
            "sourceTileId": right_meta["tileId"],
            "source": [0.25, 0.75],
            "mode": "heal"
        }),
    );
    assert_eq!(healed["isError"], false, "{healed}");
    let healed = &healed["structuredContent"];
    assert_eq!(healed["photoId"], id);
    assert_eq!(healed["spotCount"], spots_before + 1);
    assert!((healed["targetNorm"][0].as_f64().unwrap() - 0.15).abs() < 1e-6, "{healed}");
    assert!((healed["targetNorm"][1].as_f64().unwrap() - 0.16).abs() < 1e-6, "{healed}");
    assert!((healed["sourceNorm"][0].as_f64().unwrap() - 0.725).abs() < 1e-6, "{healed}");
    assert!((healed["sourceNorm"][1].as_f64().unwrap() - 0.775).abs() < 1e-6, "{healed}");
    let after = rpc_call(&mut s, 7, "get_develop", json!({"id": id}))["structuredContent"].clone();
    assert_eq!(after["spots"].as_array().unwrap().len(), spots_before + 1);
    let version_after = agent_versions(&mut s, 8, &[id])[0].clone();
    assert_ne!(version_after["versionToken"], version_before["versionToken"]);
    assert_eq!(version_after["historyLen"], version_before["historyLen"].as_u64().unwrap() + 1);
}

#[test]
fn photo_versions_and_apply_batch_are_atomic_conflict_safe_and_idempotent() {
    let mut s = server();
    let ids = agent_photo_ids(&mut s, 1);
    assert!(ids.len() >= 3, "{ids:?}");
    let selected = rpc_call(&mut s, 2, "select_photos", json!({"ids": [ids[0]]}));
    assert_eq!(selected["isError"], false, "{selected}");
    let selection = rpc_call(&mut s, 3, "doc_inspect", json!({}))["structuredContent"]["library"]["selection"].clone();
    let versions = agent_versions(&mut s, 4, &ids[..3]);
    assert_eq!(versions.len(), 3);
    let token = |index: usize| versions[index]["versionToken"].clone();

    let payload = json!({
        "requestId": "wave5d-batch",
        "label": "Wave 5D",
        "items": [
            {"photoId": ids[0], "expectedVersion": token(0), "rating": 4, "label": "red", "develop": {"light.exposure": 0.75}},
            {"photoId": ids[1], "expectedVersion": token(1), "flag": "pick", "addKeywords": ["wave5d"]},
            {"photoId": ids[2], "expectedVersion": token(2), "rating": 2, "title": "Batch title"}
        ]
    });
    let applied = rpc_call(&mut s, 5, "apply_batch", payload.clone());
    assert_eq!(applied["isError"], false, "{applied}");
    assert_eq!(applied["structuredContent"]["applied"], 3);
    assert_eq!(applied["structuredContent"]["replayed"], false);
    assert_eq!(applied["structuredContent"]["requestId"], "wave5d-batch");
    assert_eq!(agent_photo(&mut s, ids[0], 6)["rating"], 4);
    assert_eq!(agent_photo(&mut s, ids[0], 7)["label"], "red");
    assert_eq!(rpc_call(&mut s, 8, "get_develop", json!({"id": ids[0]}))["structuredContent"]["light"]["exposure"], 0.75);
    let second_photo = agent_photo(&mut s, ids[1], 9);
    assert_eq!(second_photo["flag"], "pick");
    assert!(second_photo["keywords"].as_array().unwrap().iter().any(|k| k == "wave5d"), "{second_photo}");
    let third_photo = agent_photo(&mut s, ids[2], 10);
    assert_eq!(third_photo["rating"], 2);
    assert_eq!(third_photo["title"], "Batch title");
    assert_eq!(
        rpc_call(&mut s, 11, "doc_inspect", json!({}))["structuredContent"]["library"]["selection"],
        selection,
        "apply_batch changed the selection"
    );
    let histories = agent_versions(&mut s, 12, &ids[..3]);

    let replay = rpc_call(&mut s, 13, "apply_batch", payload);
    assert_eq!(replay["isError"], false, "{replay}");
    assert_eq!(replay["structuredContent"]["replayed"], true);
    assert_eq!(replay["structuredContent"]["applied"], 3);
    assert_eq!(agent_versions(&mut s, 14, &ids[..3]), histories, "an idempotent replay wrote history");

    let edited = rpc_call(&mut s, 15, "command_run", json!({"id": "photo.rate", "params": {"ids": [ids[1]], "rating": 5}}));
    assert_eq!(edited["isError"], false, "{edited}");
    let first_before = agent_photo(&mut s, ids[0], 16);
    let third_before = agent_photo(&mut s, ids[2], 17);
    let histories = agent_versions(&mut s, 18, &ids[..3]);
    let conflicting = json!({
        "items": [
            {"photoId": ids[0], "expectedVersion": histories[0]["versionToken"], "rating": 1},
            {"photoId": ids[1], "expectedVersion": token(1), "rating": 1},
            {"photoId": ids[2], "expectedVersion": histories[2]["versionToken"], "rating": 5}
        ]
    });
    let conflict = rpc_call(&mut s, 19, "apply_batch", conflicting);
    assert_eq!(conflict["isError"], true, "{conflict}");
    assert!(conflict["content"][0]["text"].as_str().unwrap().contains("version conflict"), "{conflict}");
    assert_eq!(agent_photo(&mut s, ids[0], 20), first_before, "a conflicting batch wrote the first photo");
    assert_eq!(agent_photo(&mut s, ids[2], 21), third_before, "a conflicting batch wrote the third photo");
    assert_eq!(agent_versions(&mut s, 22, &ids[..3]), histories, "a conflicting batch wrote history");

    let reuse = rpc_call(&mut s, 23, "apply_batch", json!({"requestId": "wave5d-batch", "items": [{"photoId": ids[0], "rating": 1}]}));
    assert_eq!(reuse["isError"], true, "{reuse}");
    assert!(reuse["content"][0]["text"].as_str().unwrap().contains("requestId conflict"), "{reuse}");
    assert_eq!(agent_photo(&mut s, ids[0], 24), first_before, "a requestId conflict wrote the photo");
}

#[test]
fn jobs_list_returns_structured_jobs_and_job_resume_reaches_the_engine() {
    let mut s = server();
    let listed = rpc_call(&mut s, 1, "jobs_list", json!({}));
    assert_eq!(listed["isError"], false, "{listed}");
    assert!(listed["structuredContent"]["jobs"].is_array(), "{listed}");
    let text = listed["content"][0]["text"].as_str().unwrap();
    let parsed: Value = serde_json::from_str(text).unwrap();
    assert_eq!(parsed, listed["structuredContent"]);

    let resumed = rpc_call(&mut s, 2, "job_resume", json!({"kind": "export"}));
    assert_eq!(resumed["isError"], true, "{resumed}");
    assert!(resumed["content"][0]["text"].as_str().unwrap().contains("no resumable export job"), "{resumed}");
}

#[test]
fn headless_preview_sharing_blocks_pixels_but_allows_metadata_calls() {
    let mut s = Server::new(Box::new(Headless::demo().with_preview_sharing(false)));
    let id = agent_photo_ids(&mut s, 1)[0];
    let draft = rpc_call(&mut s, 2, "draft_open", json!({"photoId": id}));
    assert_eq!(draft["isError"], false, "{draft}");
    let draft_id = draft["structuredContent"]["draftId"].as_str().unwrap().to_string();

    let blocked = [
        ("contact_sheet_page", json!({"ids": [id], "cellSize": 64})),
        ("tile_preview", json!({"photoId": id, "rectNorm": [0.1, 0.1, 0.1, 0.1], "maxSize": 64})),
        ("draft_render", json!({"draftId": draft_id})),
        ("render_preview", json!({"id": id, "max_side": 32})),
        ("ui_screenshot", json!({})),
        ("command_run", json!({"id": "slideshow.preview"})),
        ("command_run", json!({"id": "mask.previewHighlights"})),
        ("export", json!({"id": id, "dir": std::env::temp_dir().join("lc-preview-export-blocked"), "longEdge": 32, "format": "png"})),
        ("command_run", json!({"id": "app.export", "params": {"dir": std::env::temp_dir().join("lc-preview-export-blocked"), "longEdge": 32}})),
        ("command_run", json!({"id": "slideshow.export", "params": {"format": "pdf", "path": "slides.pdf"}})),
        ("command_run", json!({"id": "export.contactSheet", "params": {"dir": "sheets"}})),
    ];
    for (index, (name, args)) in blocked.into_iter().enumerate() {
        let r = rpc_call(&mut s, 10 + index as u64, name, args);
        assert_eq!(r["isError"], true, "{name}: {r}");
        assert_eq!(r["content"][0]["text"], PREVIEW_SHARING_DISABLED, "{name}: {r}");
    }

    let versions = rpc_call(&mut s, 30, "photo_versions", json!({"id": id}));
    assert_eq!(versions["isError"], false, "{versions}");
    assert_eq!(versions["structuredContent"]["versions"][0]["photoId"], id);
    let browse = rpc_call(&mut s, 31, "browse_open", json!({"ids": [id]}));
    assert_eq!(browse["isError"], false, "{browse}");
    let develop = rpc_call(&mut s, 32, "get_develop", json!({"id": id}));
    assert_eq!(develop["isError"], false, "{develop}");
}

#[test]
fn headless_preview_sharing_blocks_export_until_reenabled() {
    let dir = std::env::temp_dir().join(format!("lc-mcp-preview-export-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let mut blocked = Server::new(Box::new(Headless::demo().with_preview_sharing(false)));
    let id = agent_photo_ids(&mut blocked, 1)[0];
    let refused = rpc_call(&mut blocked, 2, "export", json!({"id": id, "dir": dir.to_string_lossy(), "longEdge": 32, "format": "png"}));
    assert_eq!(refused["isError"], true, "{refused}");
    assert_eq!(refused["content"][0]["text"], PREVIEW_SHARING_DISABLED, "{refused}");
    let refused_cmd = rpc_call(
        &mut blocked,
        3,
        "command_run",
        json!({"id": "app.export", "params": {"ids": [id], "dir": dir.to_string_lossy(), "longEdge": 32, "format": "png"}}),
    );
    assert_eq!(refused_cmd["isError"], true, "{refused_cmd}");
    assert_eq!(refused_cmd["content"][0]["text"], PREVIEW_SHARING_DISABLED, "{refused_cmd}");

    let mut allowed = Server::new(Box::new(Headless::demo().with_preview_sharing(true)));
    let id = agent_photo_ids(&mut allowed, 4)[0];
    let exported = rpc_call(&mut allowed, 5, "export", json!({"id": id, "dir": dir.to_string_lossy(), "longEdge": 32, "format": "png"}));
    assert_eq!(exported["isError"], false, "{exported}");
    assert!(exported["structuredContent"]["files"][0]["path"].as_str().is_some(), "{exported}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_forwarding_preserves_alpha_and_applies_the_jpeg_matte() {
    let base = std::env::temp_dir().join(format!("lc-mcp-agent-export-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let pixels = (0..16 * 8)
        .map(|i| {
            let x = i % 16;
            if x < 8 { [255, 0, 0, 0] } else { [0, 255, 0, 255] }
        })
        .collect();
    let source = base.join("transparent.png");
    let image = lightcraft_raster::Rgba8 { width: 16, height: 8, data: pixels };
    let png = lightcraft_codecs::encode_png(&lightcraft_codecs::EncodeImage::rgba8(&image), &lightcraft_codecs::EncodeMeta::default()).unwrap();
    std::fs::write(&source, png).unwrap();

    let mut s = Server::new(Box::new(Headless::default()));
    let imported = rpc_call(&mut s, 1, "import", json!({"paths": [source.to_string_lossy()]}));
    assert_eq!(imported["isError"], false, "{imported}");
    let id = imported["structuredContent"]["imported"][0].as_u64().unwrap();
    let alpha = rpc_call(
        &mut s,
        2,
        "export",
        json!({"ids": [id], "dir": base.join("png"), "format": "png", "longEdge": 16, "dontEnlarge": true, "preserveAlpha": true}),
    );
    assert_eq!(alpha["isError"], false, "{alpha}");
    let alpha_path = alpha["structuredContent"]["files"][0]["path"].as_str().unwrap();
    let decoded = lightcraft_codecs::decode(&std::fs::read(alpha_path).unwrap(), Default::default()).unwrap();
    assert!(decoded.has_alpha, "preserveAlpha did not reach the export");
    assert!(decoded.alpha.as_ref().unwrap().get(0, 0) < 0.05, "transparent pixel lost alpha");

    let matte = rpc_call(
        &mut s,
        3,
        "export",
        json!({
            "ids": [id],
            "dir": base.join("jpeg"),
            "format": "jpeg",
            "longEdge": 16,
            "dontEnlarge": true,
            "quality": 100,
            "jpegMatte": "black"
        }),
    );
    assert_eq!(matte["isError"], false, "{matte}");
    let jpeg_path = matte["structuredContent"]["files"][0]["path"].as_str().unwrap();
    let jpeg = lightcraft_codecs::decode(&std::fs::read(jpeg_path).unwrap(), Default::default()).unwrap().to_srgb8();
    let transparent = jpeg.get(0, 0);
    assert!(transparent[0] < 40 && transparent[1] < 40 && transparent[2] < 40, "black matte not applied: {transparent:?}");
    let opaque = jpeg.get(15, 0);
    assert!(opaque[1] > 80 && opaque[0] < 60, "opaque foreground changed: {opaque:?}");
    let _ = std::fs::remove_dir_all(&base);
}

struct ScopedJobsProbe {
    calls: std::sync::Arc<std::sync::Mutex<Vec<Value>>>,
    response: Value,
}

impl Backend for ScopedJobsProbe {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        assert_eq!(method, "engine.execute", "{method}");
        self.calls.lock().unwrap().push(params.clone());
        match params["command"].as_str().unwrap_or_default() {
            "agent.jobs" | "library.importJobs" => Ok(self.response.clone()),
            "agent.resumeJob" => Ok(json!({"resumed": true})),
            other => Err(format!("unexpected command `{other}`")),
        }
    }

    fn has_ui(&self) -> bool {
        false
    }

    fn describe(&self) -> String {
        "scoped jobs probe".into()
    }
}

#[test]
fn scoped_agent_helpers_work_and_job_resume_stays_inside_the_roots() {
    let base = std::env::temp_dir().join(format!("lc-mcp-agent-roots-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (read, write, outside) = (base.join("read"), base.join("write"), base.join("outside"));
    for dir in [&read, &write, &outside] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let roots = crate::Roots::new(read.to_str(), write.to_str()).unwrap();
    let mut demo = Server::new(roots.clone().bind(Box::new(Headless::demo())));
    let id = agent_photo_ids(&mut demo, 1)[0];
    let versions = rpc_call(&mut demo, 2, "photo_versions", json!({"id": id}));
    assert_eq!(versions["isError"], false, "{versions}");
    let browse = rpc_call(&mut demo, 3, "browse_open", json!({"ids": [id]}));
    assert_eq!(browse["isError"], false, "{browse}");
    let verify = rpc_call(&mut demo, 4, "jobs_list", json!({"verify": true}));
    assert_eq!(verify["isError"], true, "{verify}");
    assert!(verify["content"][0]["text"].as_str().unwrap().contains("cannot be confined"), "{verify}");
    let denied = rpc_call(&mut demo, 5, "export", json!({"id": id, "path": outside.join("denied.jpg")}));
    assert_eq!(denied["isError"], true, "{denied}");
    assert!(denied["content"][0]["text"].as_str().unwrap().contains("outside the permitted automation root"), "{denied}");

    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let export_job = json!({"jobs": [{"id": "export-1", "resumable": true, "summary": {"dir": write.join("out").to_string_lossy()}}]});
    let mut scoped = roots.clone().bind(Box::new(ScopedJobsProbe { calls: calls.clone(), response: export_job }));
    let resumed = scoped.call("engine.execute", json!({"command": "agent.resumeJob", "params": {"kind": "export", "id": "export-1"}}));
    assert_eq!(resumed.unwrap()["resumed"], true);
    let forwarded: Vec<String> = calls.lock().unwrap().iter().filter_map(|p| p["command"].as_str().map(str::to_string)).collect();
    assert_eq!(forwarded, ["agent.jobs", "agent.resumeJob"]);

    calls.lock().unwrap().clear();
    let outside_job = json!({"jobs": [{"id": "export-2", "resumable": true, "summary": {"dir": outside.join("out").to_string_lossy()}}]});
    let mut scoped = roots.clone().bind(Box::new(ScopedJobsProbe { calls: calls.clone(), response: outside_job }));
    let refused = scoped.call("engine.execute", json!({"command": "agent.resumeJob", "params": {"kind": "export", "id": "export-2"}}));
    assert!(refused.unwrap_err().contains("outside the permitted automation root"));
    let forwarded: Vec<String> = calls.lock().unwrap().iter().filter_map(|p| p["command"].as_str().map(str::to_string)).collect();
    assert_eq!(forwarded, ["agent.jobs"], "an outside export destination was forwarded");

    calls.lock().unwrap().clear();
    let source = read.join("source.png");
    let destination = write.join("dest/source.png");
    let import_job = json!({"available": true, "jobs": [{
        "id": "import-1",
        "status": "Interrupted",
        "destination": write.join("dest").to_string_lossy(),
        "items": [{"source": source.to_string_lossy(), "destination": destination.to_string_lossy()}]
    }]});
    let mut scoped = roots.clone().bind(Box::new(ScopedJobsProbe { calls: calls.clone(), response: import_job }));
    let resumed = scoped.call("engine.execute", json!({"command": "agent.resumeJob", "params": {"kind": "import", "id": "import-1"}}));
    assert_eq!(resumed.unwrap()["resumed"], true);
    let forwarded: Vec<String> = calls.lock().unwrap().iter().filter_map(|p| p["command"].as_str().map(str::to_string)).collect();
    assert_eq!(forwarded, ["library.importJobs", "agent.resumeJob"]);

    calls.lock().unwrap().clear();
    let outside_source_job = json!({"available": true, "jobs": [{
        "id": "import-2",
        "status": "Interrupted",
        "destination": write.join("dest").to_string_lossy(),
        "items": [{"source": outside.join("source.png").to_string_lossy()}]
    }]});
    let mut scoped = roots.bind(Box::new(ScopedJobsProbe { calls: calls.clone(), response: outside_source_job }));
    let refused = scoped.call("engine.execute", json!({"command": "agent.resumeJob", "params": {"kind": "import", "id": "import-2"}}));
    assert!(refused.unwrap_err().contains("outside the permitted automation root"));
    let forwarded: Vec<String> = calls.lock().unwrap().iter().filter_map(|p| p["command"].as_str().map(str::to_string)).collect();
    assert_eq!(forwarded, ["library.importJobs"], "an outside import source was forwarded");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn jobs_list_hides_jobs_outside_the_write_root() {
    let base = std::env::temp_dir().join(format!("lc-mcp-jobs-filter-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (read, write, outside) = (base.join("read"), base.join("write"), base.join("outside"));
    for dir in [&read, &write, &outside] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let roots = crate::Roots::new(read.to_str(), write.to_str()).unwrap();
    let listed = json!({
        "count": 3,
        "jobs": [
            {"id": "export-in", "kind": "export", "summary": {"dir": write.join("out").to_string_lossy()}},
            {"id": "export-out", "kind": "export", "summary": {"dir": outside.join("out").to_string_lossy()}},
            {"id": "import-out", "kind": "import", "summary": {"destination": outside.join("dest").to_string_lossy()}},
        ]
    });
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut scoped = roots.bind(Box::new(ScopedJobsProbe { calls, response: listed }));
    let result = scoped.call("engine.execute", json!({"command": "agent.jobs", "params": {}})).unwrap();
    let jobs = result["jobs"].as_array().unwrap();
    assert_eq!(jobs.len(), 1, "{result}");
    assert_eq!(jobs[0]["id"], "export-in", "{result}");
    assert_eq!(result["count"], 1, "{result}");
    let leaked = result.to_string();
    assert!(!leaked.contains(&outside.to_string_lossy().into_owned()), "{result}");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn job_resume_dry_run_refuses_an_export_outside_the_write_root() {
    let base = std::env::temp_dir().join(format!("lc-mcp-jobs-dry-run-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (read, write, outside) = (base.join("read"), base.join("write"), base.join("outside"));
    for dir in [&read, &write, &outside] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let roots = crate::Roots::new(read.to_str(), write.to_str()).unwrap();
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let outside_job = json!({"jobs": [{"id": "export-2", "resumable": true, "summary": {"dir": outside.join("out").to_string_lossy()}}]});
    let mut scoped = roots.bind(Box::new(ScopedJobsProbe { calls: calls.clone(), response: outside_job }));
    let refused =
        scoped.call("engine.execute", json!({"command": "agent.resumeJob", "params": {"kind": "export", "id": "export-2", "dryRun": true}}));
    assert!(refused.unwrap_err().contains("outside the permitted automation root"));
    let forwarded: Vec<String> = calls.lock().unwrap().iter().filter_map(|p| p["command"].as_str().map(str::to_string)).collect();
    assert_eq!(forwarded, ["agent.jobs"], "an outside export dry-run was forwarded");
    let _ = std::fs::remove_dir_all(&base);
}
