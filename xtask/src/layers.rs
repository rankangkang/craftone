//! Dependency layering rules (plan/architecture.md §3).
//!
//! The rule engine works on a small, metadata-independent model so it can be
//! unit-tested; `from_metadata` builds that model from `cargo metadata`.

use super::{layers, metadata};
use serde_json::Value;

/// Where a workspace crate sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// Regular layered crate.
    Layer(u8),
    /// Layer 0, and additionally may depend on no workspace crate at all.
    Standalone,
    /// Test tooling: may depend on anything up to L5 (it sits at L6 for rule
    /// purposes); other crates may use it only as a dev-dependency.
    Testkit,
    /// Binaries and build tooling: exempt from the rules.
    Exempt,
}

impl Class {
    fn layer(self) -> Option<u8> {
        match self {
            Class::Layer(l) => Some(l),
            Class::Standalone => Some(0),
            Class::Testkit => Some(5),
            Class::Exempt => None,
        }
    }
}

/// The layering table. Names are package names without the `lightcraft-`
/// prefix.
pub const TABLE: &[(&str, Class)] = &[
    ("workspace-api", Class::Standalone),
    ("geom", Class::Layer(0)),
    ("color", Class::Layer(0)),
    ("raster", Class::Layer(0)),
    ("sysmem", Class::Layer(0)),
    ("wincolor", Class::Layer(0)),
    ("fetch", Class::Layer(0)),
    ("denoise-core", Class::Layer(1)),
    ("denoise", Class::Layer(1)),
    ("raw", Class::Layer(1)),
    ("codecs", Class::Layer(1)),
    ("meta", Class::Layer(1)),
    ("develop", Class::Layer(1)),
    ("film", Class::Layer(1)),
    ("lensdb", Class::Layer(2)),
    ("inpaint", Class::Layer(1)),
    ("faces", Class::Layer(1)),
    ("geocode", Class::Layer(1)),
    ("scenes", Class::Layer(1)),
    ("slideshow", Class::Layer(1)),
    ("pipeline", Class::Layer(2)),
    ("gpu", Class::Layer(3)),
    ("catalog", Class::Layer(3)),
    ("preview", Class::Layer(3)),
    ("export", Class::Layer(3)),
    ("merge", Class::Layer(3)),
    ("segment", Class::Layer(3)),
    ("engine", Class::Layer(4)),
    ("workspace-runtime", Class::Layer(5)),
    ("workspace-ui", Class::Layer(5)),
    ("ui-egui", Class::Layer(5)),
    ("mcp", Class::Layer(5)),
    ("testkit", Class::Testkit),
    // L6 apps and tooling
    ("lightcraft", Class::Exempt),
    ("cli", Class::Exempt),
    ("web", Class::Exempt),
    ("xtask", Class::Exempt),
];

/// Explicit orderings *within* a layer (earlier may be used by later).
/// L0: `raster` builds on `color` and `geom`; `color` uses `geom` for matrices.
/// L1: `raw` and `codecs` read metadata through `meta`; `develop` uses `meta` for XMP.
/// L3: `gpu` runs the SAM 3 backbone of `segment` (its `sam` feature).
pub const INTRA_LAYER_ORDER: &[&[&str]] = &[
    &["geom", "color", "raster"],
    &["denoise-core", "denoise"],
    &["meta", "raw"],
    &["meta", "codecs"],
    &["meta", "develop"],
    &["develop", "scenes"],
    &["codecs", "raw"],
    &["segment", "gpu"],
    // The existing egui shell composes both sides during migration. Neither side
    // may call back into the shell or the other side, including in its tests.
    &["workspace-ui", "ui-egui"],
    &["workspace-runtime", "ui-egui"],
];

fn intra_layer_allowed(from: &str, to: &str) -> bool {
    let (from, to) = (short_name(from), short_name(to));
    INTRA_LAYER_ORDER.iter().any(|chain| match (chain.iter().position(|n| *n == from), chain.iter().position(|n| *n == to)) {
        (Some(f), Some(t)) => t < f,
        _ => false,
    })
}

/// External crates that constitute a UI toolkit / windowing dependency.
/// Entries ending in `*` are prefixes.
pub const UI_CRATES: &[&str] = &["craft-ui", "egui", "eframe", "winit", "egui_kittest", "rfd", "bevy*"];

/// First layer allowed to use UI crates.
pub const UI_MIN_LAYER: u8 = 5;

pub fn short_name(pkg: &str) -> &str {
    pkg.strip_prefix("lightcraft-").unwrap_or(pkg)
}

pub fn classify(pkg: &str) -> Option<Class> {
    let s = short_name(pkg);
    TABLE.iter().find(|(n, _)| *n == s).map(|(_, c)| *c)
}

fn is_ui_crate(name: &str) -> bool {
    UI_CRATES.iter().any(|p| match p.strip_suffix('*') {
        Some(prefix) => name.starts_with(prefix),
        None => name == *p,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DepKind {
    Normal,
    Dev,
    Build,
}

#[derive(Debug, Clone)]
pub struct Dep {
    pub name: String,
    pub kind: DepKind,
    /// `true` if the dependency is a workspace member.
    pub workspace: bool,
}

#[derive(Debug, Clone)]
pub struct Crate {
    pub name: String,
    pub deps: Vec<Dep>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Violation {
    Unregistered { krate: String },
    WorkspaceBoundary { krate: String, dep: String },
    Upward { krate: String, dep: String, from: u8, to: u8, kind: DepKind },
    StandaloneHasWorkspaceDep { krate: String, dep: String },
    TestkitAsNormalDep { krate: String },
    UiBelowL5 { krate: String, dep: String, layer: u8 },
}

impl std::fmt::Display for Violation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Violation::WorkspaceBoundary { krate, dep } => {
                write!(f, "{krate} -> {dep}: crosses the workspace UI/session boundary")
            }
            Violation::Unregistered { krate } => {
                write!(f, "{krate}: unknown workspace crate; register it in xtask/src/layers.rs TABLE (see plan/architecture.md §3)")
            }
            Violation::Upward { krate, dep, from, to, kind } => {
                write!(f, "{krate} (L{from}) -> {dep} (L{to}) [{kind:?}]: may only depend on strictly lower layers")
            }
            Violation::StandaloneHasWorkspaceDep { krate, dep } => {
                write!(f, "{krate}: standalone crate must not depend on workspace crate {dep}")
            }
            Violation::TestkitAsNormalDep { krate } => {
                write!(f, "{krate}: lightcraft-testkit may only be a dev-dependency")
            }
            Violation::UiBelowL5 { krate, dep, layer } => {
                write!(f, "{krate} (L{layer}) depends on UI crate `{dep}`; UI toolkits are only allowed in L5+")
            }
        }
    }
}

/// Layer numbers alone would let an egui component take the engine as a
/// normal, build or test dependency and let the engine consume the UI contract.
fn crosses_workspace_boundary(from: &str, dep: &Dep) -> bool {
    let from = short_name(from);
    let to = short_name(&dep.name);
    match from {
        "workspace-api" => true, // std only
        "workspace-ui" => {
            if dep.workspace {
                to != "workspace-api"
            } else {
                !matches!(to, "egui" | "egui_kittest" | "craft")
            }
        }
        "workspace-runtime" => {
            if dep.workspace {
                !matches!(to, "workspace-api" | "engine" | "geom") // engine map projection uses L0 screen geometry
            } else {
                !matches!(to, "serde_json" | "web-time") // portable, non-UI timing of engine work
            }
        }
        // The old host is the only library that composes both halves.
        // This also catches indirect imports via test helpers and build scripts.
        _ => dep.workspace && matches!(to, "workspace-api" | "workspace-runtime" | "workspace-ui") && from != "ui-egui",
    }
}

/// Check all rules. Returns violations sorted for stable output.
pub fn check(crates: &[Crate]) -> Vec<Violation> {
    let mut out = Vec::new();
    for c in crates {
        let Some(class) = classify(&c.name) else {
            out.push(Violation::Unregistered { krate: c.name.clone() });
            continue;
        };
        if class == Class::Exempt {
            continue;
        }
        let layer = class.layer().unwrap_or(0);
        for d in &c.deps {
            // Self dev-dependencies (e.g. to enable features in tests) are fine.
            if d.name == c.name {
                continue;
            }
            if crosses_workspace_boundary(&c.name, d) {
                out.push(Violation::WorkspaceBoundary { krate: c.name.clone(), dep: d.name.clone() });
                continue;
            }
            if d.workspace {
                if class == Class::Standalone {
                    out.push(Violation::StandaloneHasWorkspaceDep { krate: c.name.clone(), dep: d.name.clone() });
                    continue;
                }
                match classify(&d.name) {
                    // Unregistered deps are reported on their own entry.
                    None => {}
                    Some(Class::Testkit) if d.kind != DepKind::Dev => out.push(Violation::TestkitAsNormalDep { krate: c.name.clone() }),
                    Some(Class::Testkit) => {}
                    Some(dc) => {
                        let to = dc.layer().unwrap_or(u8::MAX);
                        if to >= layer && !(to == layer && intra_layer_allowed(&c.name, &d.name)) {
                            out.push(Violation::Upward {
                                krate: c.name.clone(),
                                dep: d.name.clone(),
                                from: layer,
                                to: if to == u8::MAX { 7 } else { to },
                                kind: d.kind,
                            });
                        }
                    }
                }
            } else if layer < UI_MIN_LAYER && is_ui_crate(&d.name) {
                out.push(Violation::UiBelowL5 { krate: c.name.clone(), dep: d.name.clone(), layer });
            }
        }
    }
    out.sort_by_key(|v| v.to_string());
    out.dedup();
    out
}

/// Build the model from `cargo metadata --format-version 1 --no-deps`.
pub fn from_metadata(meta: &Value) -> Result<Vec<Crate>, String> {
    let pkgs = meta["packages"].as_array().ok_or("metadata: no packages array")?;
    let members: Vec<&str> = pkgs.iter().filter_map(|p| p["name"].as_str()).collect();
    let mut out = Vec::new();
    for p in pkgs {
        let name = p["name"].as_str().ok_or("package without name")?.to_owned();
        let mut deps = Vec::new();
        for d in p["dependencies"].as_array().into_iter().flatten() {
            let dname = d["name"].as_str().unwrap_or_default().to_owned();
            let kind = match d["kind"].as_str() {
                Some("dev") => DepKind::Dev,
                Some("build") => DepKind::Build,
                _ => DepKind::Normal,
            };
            let workspace = members.contains(&dname.as_str()) || d["path"].is_string();
            deps.push(Dep { name: dname, kind, workspace });
        }
        out.push(Crate { name, deps });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

pub fn describe(class: Option<Class>) -> String {
    match class {
        Some(Class::Layer(l)) => format!("L{l}"),
        Some(Class::Standalone) => "L0 standalone".into(),
        Some(Class::Testkit) => "testkit".into(),
        Some(Class::Exempt) => "exempt".into(),
        None => "UNREGISTERED".into(),
    }
}

/// Check the resolved graph too. Optional dependencies and transitive
/// features can hide a windowing dependency from the manifest layer table.
fn check_headless(meta: &Value) -> Result<(), String> {
    let cli = meta["packages"].as_array().and_then(|ps| ps.iter().find(|p| p["name"] == "lightcraft-cli")).ok_or("Missing CLI package")?;
    let feature = |name: &str, member: &str| cli["features"][name].as_array().is_some_and(|items| items.iter().any(|v| v == member));
    if !feature("default", "snapshot") || !feature("snapshot", "dep:lightcraft-ui-egui") {
        return Err("The default CLI must include the optional snapshot host".into());
    }
    let tree = super::cargo()
        .args(["tree", "--locked", "-p", "lightcraft-cli", "--no-default-features", "-e", "normal,build", "--prefix", "none", "--format", "{p}"])
        .output()
        .map_err(|e| e.to_string())?;
    if !tree.status.success() {
        return Err(String::from_utf8_lossy(&tree.stderr).into_owned());
    }
    for line in String::from_utf8_lossy(&tree.stdout).lines() {
        let Some(name) = line.split_whitespace().next() else { continue };
        if is_ui_crate(name) || matches!(short_name(name), "ui-egui" | "workspace-ui") {
            return Err(format!("The headless CLI depends on {name}"));
        }
    }
    Ok(())
}

/// The manifest rule above covers all direct dependencies (including tests).
/// Also catch feature-specific transitive paths through external libraries.
fn check_workspace_trees() -> Result<(), String> {
    for target in [None, Some("wasm32-unknown-unknown")] {
        for package in ["lightcraft-workspace-ui", "lightcraft-workspace-runtime"] {
            let mut cmd = super::cargo();
            cmd.args(["tree", "--locked", "-p", package, "-e", "normal,build", "--prefix", "none", "--format", "{p}"]);
            if let Some(triple) = target {
                cmd.args(["--target", triple]);
            }
            let result = cmd.output().map_err(|e| e.to_string())?;
            if !result.status.success() {
                return Err(String::from_utf8_lossy(&result.stderr).into_owned());
            }
            for line in String::from_utf8_lossy(&result.stdout).lines() {
                let Some(name) = line.split_whitespace().next() else { continue };
                let forbidden = if package == "lightcraft-workspace-ui" {
                    name.starts_with("lightcraft-") && !matches!(name, "lightcraft-workspace-ui" | "lightcraft-workspace-api")
                } else {
                    is_ui_crate(name) || matches!(short_name(name), "ui-egui" | "workspace-ui")
                };
                if forbidden {
                    return Err(format!("{package} reaches {name} on {}", target.unwrap_or("host")));
                }
            }
        }
    }
    Ok(())
}

fn check_host_sources(dir: &std::path::Path) -> Result<(), String> {
    for entry in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        if name == "tests" || name == "tests.rs" || name.starts_with("tests_") || name.ends_with("_tests.rs") {
            continue;
        }
        if path.is_dir() {
            check_host_sources(&path)?;
            continue;
        }
        if !name.ends_with(".rs") {
            continue;
        }
        let code = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        for (index, line) in code.lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            for method in [".execute_fn(", ".commit(", ".develop_op(", ".finish_merge(", "::commit_prepared("] {
                if line.contains(method) {
                    return Err(format!("{}:{} {method} belongs to the session adapter", path.display(), index + 1));
                }
            }
        }
    }
    Ok(())
}

fn test_only_cfg(expr: &str) -> bool {
    if expr == "test" {
        return true;
    }
    let (kind, inner) = if let Some(inner) = expr.strip_prefix("all(").and_then(|s| s.strip_suffix(')')) {
        ("all", inner)
    } else if let Some(inner) = expr.strip_prefix("any(").and_then(|s| s.strip_suffix(')')) {
        ("any", inner)
    } else {
        return false;
    };
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (index, byte) in inner.bytes().enumerate() {
        match byte {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                parts.push(&inner[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(&inner[start..]);
    if kind == "all" {
        parts.into_iter().any(|part| test_only_cfg(part.trim()))
    } else {
        !parts.is_empty() && parts.into_iter().all(|part| test_only_cfg(part.trim()))
    }
}

fn is_test_only_cfg(line: &str) -> bool {
    line.trim().strip_prefix("#[cfg(").and_then(|rest| rest.strip_suffix(")]")).is_some_and(|expr| test_only_cfg(expr.trim()))
}

#[derive(Default)]
struct SourceScan {
    block_comment: usize,
    string: bool,
    escape: bool,
    raw_hashes: Option<usize>,
}

fn scan_braces(line: &str, state: &mut SourceScan) -> (usize, usize, usize, bool) {
    let bytes = line.as_bytes();
    let (mut index, mut opens, mut closes, mut depth, mut semi) = (0usize, 0usize, 0usize, 0usize, false);
    while index < bytes.len() {
        if let Some(hashes) = state.raw_hashes {
            if bytes[index] == b'"' && index + 1 + hashes <= bytes.len() && bytes[index + 1..index + 1 + hashes].iter().all(|byte| *byte == b'#') {
                state.raw_hashes = None;
                index += 1 + hashes;
            } else {
                index += 1;
            }
            continue;
        }
        if state.block_comment > 0 {
            if index + 1 < bytes.len() && bytes[index] == b'/' && bytes[index + 1] == b'*' {
                state.block_comment += 1;
                index += 2;
            } else if index + 1 < bytes.len() && bytes[index] == b'*' && bytes[index + 1] == b'/' {
                state.block_comment -= 1;
                index += 2;
            } else {
                index += 1;
            }
            continue;
        }
        if state.string {
            if state.escape {
                state.escape = false;
            } else if bytes[index] == b'\\' {
                state.escape = true;
            } else if bytes[index] == b'"' {
                state.string = false;
            }
            index += 1;
            continue;
        }
        match bytes[index] {
            b'/' if index + 1 < bytes.len() && bytes[index + 1] == b'/' => break,
            b'/' if index + 1 < bytes.len() && bytes[index + 1] == b'*' => {
                state.block_comment = 1;
                index += 2;
            }
            b'"' => {
                state.string = true;
                index += 1;
            }
            b'r' => {
                let mut end = index + 1;
                while end < bytes.len() && bytes[end] == b'#' {
                    end += 1;
                }
                if end < bytes.len() && bytes[end] == b'"' {
                    state.raw_hashes = Some(end - index - 1);
                    index = end + 1;
                } else {
                    index += 1;
                }
            }
            b'\'' => {
                let closed = if index + 1 < bytes.len() && bytes[index + 1] == b'\\' {
                    bytes[index + 2..bytes.len().min(index + 12)].iter().position(|byte| *byte == b'\'').map(|at| index + 3 + at)
                } else if index + 2 < bytes.len() && bytes[index + 2] == b'\'' {
                    Some(index + 3)
                } else {
                    None
                };
                index = closed.unwrap_or(index + 1);
            }
            b'{' => {
                opens += 1;
                depth += 1;
                index += 1;
            }
            b'}' => {
                closes += 1;
                depth = depth.saturating_sub(1);
                index += 1;
            }
            b';' if depth == 0 => {
                semi = true;
                index += 1;
            }
            _ => index += 1,
        }
    }
    (opens, closes, depth, semi)
}

/// Find a host panel import in production code, ignoring test-only modules and items.
fn forbidden_panel_line(code: &str) -> Option<usize> {
    #[derive(Clone, Copy)]
    enum Skip {
        None,
        Pending,
        Header,
        Braced(usize),
    }

    let mut skip = Skip::None;
    let mut scan = SourceScan::default();
    for (index, line) in code.lines().enumerate() {
        match skip {
            Skip::None => {
                if is_test_only_cfg(line) {
                    skip = Skip::Pending;
                    scan = SourceScan::default();
                } else if line.contains("lightcraft_ui_egui::panels::") {
                    return Some(index + 1);
                }
            }
            Skip::Pending => {
                let trimmed = line.trim_start();
                if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with("#[") || trimmed.starts_with("#![") {
                    continue;
                }
                let (opens, closes, depth, semi) = scan_braces(line, &mut scan);
                if depth > 0 {
                    skip = Skip::Braced(depth);
                } else if semi || opens > 0 && opens == closes {
                    skip = Skip::None;
                    scan = SourceScan::default();
                } else {
                    skip = Skip::Header;
                }
            }
            Skip::Header => {
                let (opens, closes, depth, semi) = scan_braces(line, &mut scan);
                if depth > 0 {
                    skip = Skip::Braced(depth);
                } else if semi || opens > 0 && opens == closes {
                    skip = Skip::None;
                    scan = SourceScan::default();
                }
            }
            Skip::Braced(depth) => {
                let (opens, closes, _, _) = scan_braces(line, &mut scan);
                let next = depth.saturating_add(opens).saturating_sub(closes);
                if next == 0 {
                    skip = Skip::None;
                    scan = SourceScan::default();
                } else {
                    skip = Skip::Braced(next);
                }
            }
        }
    }
    None
}

fn check_app_sources(dir: &std::path::Path) -> Result<(), String> {
    for entry in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        if name == "tests" || name == "tests.rs" || name.starts_with("tests_") || name.ends_with("_tests.rs") {
            continue;
        }
        if path.is_dir() {
            check_app_sources(&path)?;
            continue;
        }
        if !name.ends_with(".rs") {
            continue;
        }
        let code = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        if let Some(line) = forbidden_panel_line(&code) {
            return Err(format!(
                "{}:{line} hosts must use workspace-api/runtime or a LightcraftApp operation instead of lightcraft_ui_egui::panels::",
                path.display()
            ));
        }
    }
    Ok(())
}

pub(crate) fn cmd_layers() -> Result<(), String> {
    let meta = metadata()?;
    check_headless(&meta)?;
    check_workspace_trees()?;
    let root = super::root();
    check_host_sources(&root.join("crates/ui-egui/src"))?;
    // These former session consumers now use scoped surface operations.
    for panel in ["library_problem", "notices", "people", "person", "unnamed", "second", "slideshow"] {
        let path = root.join(format!("crates/ui-egui/src/panels/{panel}.rs"));
        let code = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        if code.lines().any(|l| !l.trim_start().starts_with("//") && l.contains(".session")) {
            return Err(format!("{}: keep session access in the workspace adapter", path.display()));
        }
    }
    // Migrated UI leaves keep only translation, font installation or factual projection.
    for file in [
        "theme.rs",
        "widgets/album_picker.rs",
        "widgets/menu_field.rs",
        "widgets/text_button.rs",
        "dialogs/import/tags.rs",
        "dialogs/import/controls.rs",
        "dialogs/print_view.rs",
        "widgets/hit_area.rs",
    ] {
        let path = root.join("crates/ui-egui/src").join(file);
        let code = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        if code.lines().any(|l| !l.trim_start().starts_with("//") && l.contains(".session")) {
            return Err(format!("{}: migrated UI leaves must receive display values", path.display()));
        }
    }
    let import_body = std::fs::read_to_string(root.join("crates/ui-egui/src/dialogs/import/body.rs")).map_err(|e| e.to_string())?;
    if import_body.contains("&mut d.clone()") {
        return Err("Import measurement must not clone the candidate list; copy only the form draft".into());
    }
    // The executable may construct a session, but must not reach inside
    // the live application after attaching it to the workspace.
    for file in [
        "apps/lightcraft/src/main.rs",
        "apps/lightcraft/src/metal_photo.rs",
        "apps/lightcraft-web/src/web.rs",
        "apps/lightcraft-web/src/drop_gate.rs",
        "apps/lightcraft-web/src/bench.rs",
        "apps/lightcraft-cli/src/snapshot.rs",
    ] {
        let code = std::fs::read_to_string(root.join(file)).map_err(|e| e.to_string())?;
        for receiver in ["app.session", "self.0.session"] {
            if code.contains(receiver) {
                return Err(format!("{file}: use a dedicated workspace host operation instead of {receiver}"));
            }
        }
    }
    for dir in ["apps/lightcraft/src", "apps/lightcraft-web/src", "apps/lightcraft-cli/src"] {
        check_app_sources(&root.join(dir))?;
    }
    let tasks = std::fs::read_to_string(root.join("crates/ui-egui/src/tasks.rs")).map_err(|e| e.to_string())?;
    if tasks.contains("FnOnce") || tasks.contains("FnMut") {
        return Err("Return a typed task result instead of a host completion callback".into());
    }
    let crates = layers::from_metadata(&meta)?;
    println!("Dependency layering (plan/architecture.md §3)\n");
    println!("{:<28} {:<14} workspace deps", "crate", "layer");
    for c in &crates {
        let ws: Vec<String> = c
            .deps
            .iter()
            .filter(|d| d.workspace)
            .map(|d| {
                let k = match d.kind {
                    layers::DepKind::Normal => "",
                    layers::DepKind::Dev => " (dev)",
                    layers::DepKind::Build => " (build)",
                };
                format!("{}{k}", layers::short_name(&d.name))
            })
            .collect();
        println!("{:<28} {:<14} {}", c.name, layers::describe(layers::classify(&c.name)), ws.join(", "));
    }
    let violations = layers::check(&crates);
    println!();
    if violations.is_empty() {
        println!("OK: {} crates, no layering violations.", crates.len());
        Ok(())
    } else {
        println!("{} violation(s):", violations.len());
        for v in &violations {
            println!("  - {v}");
        }
        Err(format!("{} layering violation(s)", violations.len()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(name: &str, deps: &[(&str, DepKind, bool)]) -> Crate {
        Crate { name: name.into(), deps: deps.iter().map(|(n, k, w)| Dep { name: (*n).into(), kind: *k, workspace: *w }).collect() }
    }
    use DepKind::*;

    #[test]
    fn the_workspace_contract_is_independent_even_for_test_and_build_dependencies() {
        for kind in [Normal, Dev, Build] {
            for (from, to, internal) in [
                ("workspace-api", "engine", true),
                ("workspace-ui", "catalog", true),
                ("workspace-ui", "engine", true),
                ("workspace-ui", "workspace-runtime", true),
                ("workspace-runtime", "egui", false),
                ("workspace-runtime", "workspace-ui", true),
                ("engine", "workspace-api", true),
                ("engine", "workspace-ui", true),
                ("testkit", "workspace-runtime", true),
                ("workspace-ui", "ui-egui", true),
                ("workspace-ui", "preview", true),
                ("workspace-ui", "gpu", true),
                ("workspace-ui", "serde_json", false),
                ("workspace-runtime", "ui-egui", true),
            ] {
                let bad = c(from, &[(to, kind, internal)]);
                assert!(matches!(check(&[bad]).as_slice(), [Violation::WorkspaceBoundary { .. }]), "{from} -> {to}");
            }
        }
    }

    #[test]
    fn clean_downward_graph_passes() {
        let g = [
            c("lightcraft-geom", &[("serde", Normal, false)]),
            c("lightcraft-develop", &[("lightcraft-geom", Normal, true)]),
            c("lightcraft-engine", &[("lightcraft-develop", Normal, true), ("lightcraft-testkit", Dev, true)]),
            c("lightcraft-ui-egui", &[("lightcraft-engine", Normal, true), ("egui", Normal, false)]),
            c("lightcraft-cli", &[("lightcraft-ui-egui", Normal, true)]),
        ];
        assert!(check(&g).is_empty(), "{:?}", check(&g));
    }

    #[test]
    fn upward_dependency_flagged() {
        let v = check(&[c("lightcraft-develop", &[("lightcraft-engine", Normal, true)])]);
        assert!(matches!(v[..], [Violation::Upward { from: 1, to: 4, .. }]));
    }

    #[test]
    fn sideways_dependency_flagged() {
        let v = check(&[c("lightcraft-catalog", &[("lightcraft-preview", Normal, true)])]);
        assert!(matches!(v[..], [Violation::Upward { from: 3, to: 3, .. }]));
    }

    #[test]
    fn l0_chain_allowed_one_way() {
        assert!(check(&[c("lightcraft-raster", &[("lightcraft-color", Normal, true)])]).is_empty());
        assert!(!check(&[c("lightcraft-color", &[("lightcraft-raster", Normal, true)])]).is_empty());
    }

    #[test]
    fn ui_crates_forbidden_below_l5() {
        for dep in ["craft-ui", "egui", "eframe", "winit", "rfd"] {
            let v = check(&[c("lightcraft-engine", &[(dep, Normal, false)])]);
            assert!(matches!(v[..], [Violation::UiBelowL5 { .. }]), "{dep}");
        }
        assert!(check(&[c("lightcraft-mcp", &[("winit", Normal, false)])]).is_empty());
    }

    #[test]
    fn unregistered_and_testkit_rules() {
        let v = check(&[c("lightcraft-mystery", &[])]);
        assert!(matches!(&v[..], [Violation::Unregistered { krate }] if krate == "lightcraft-mystery"));
        assert!(!check(&[c("lightcraft-pipeline", &[("lightcraft-testkit", Normal, true)])]).is_empty());
        assert!(check(&[c("lightcraft-pipeline", &[("lightcraft-testkit", Dev, true)])]).is_empty());
    }

    #[test]
    fn apps_exempt() {
        for app in ["lightcraft", "lightcraft-cli", "lightcraft-web", "xtask"] {
            assert!(check(&[c(app, &[("egui", Normal, false), ("lightcraft-ui-egui", Normal, true)])]).is_empty());
        }
    }

    #[test]
    fn app_panel_imports_are_rejected_only_in_production_code() {
        let production = "fn blocked(app: &App) -> bool {\n    lightcraft_ui_egui::panels::notices::blocks_input(app)\n}\n";
        assert_eq!(forbidden_panel_line(production), Some(2));

        let test_only = "mod app;\n#[cfg(test)]\nmod tests {\n    use lightcraft_ui_egui::panels::notices;\n}\n";
        assert_eq!(forbidden_panel_line(test_only), None);

        let mixed = "#[cfg(test)]\nmod tests;\nfn blocked() { lightcraft_ui_egui::panels::notices::may_close(); }\n";
        assert_eq!(forbidden_panel_line(mixed), Some(3));

        let wasm = "#[cfg(any(test, target_arch = \"wasm32\"))]\nmod host { use lightcraft_ui_egui::panels::notices; }\n";
        assert_eq!(forbidden_panel_line(wasm), Some(2));
    }
}
