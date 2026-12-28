//! File capabilities for the stdio host. Validate before directory expansion,
//! before backend dispatch (including command aliases), and at the writer.
//! Never infer access from a working directory or desktop preference.
use crate::{Backend, ProgressHook};
use serde_json::{Value, json};
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Roots {
    read: PathBuf,
    write: PathBuf,
}

fn root(path: Option<&str>, flag: &str) -> Result<PathBuf, String> {
    let p = path
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("mcp requires --automation-read-root and --automation-write-root (missing {flag})"))?;
    let dir = std::fs::canonicalize(p).map_err(|e| format!("{flag}: {e}"))?;
    if !dir.is_dir() {
        return Err(format!("{flag} must be an existing directory"));
    }
    Ok(dir)
}

fn within(root: &Path, path: &str) -> Result<(), String> {
    let denied = || "path is outside the permitted automation root".to_owned();
    if path.trim().is_empty() || Path::new(path).components().any(|c| c == Component::ParentDir) {
        return Err(denied());
    }
    let abs = std::path::absolute(path).map_err(|e| e.to_string())?;
    // Check the nearest existing ancestor for a new file. A dangling link
    // is an existing directory entry and cannot stand in for a new leaf.
    for ancestor in abs.ancestors() {
        match std::fs::symlink_metadata(ancestor) {
            Ok(_) => {
                let real = ancestor.canonicalize().map_err(|_| denied())?;
                if !real.starts_with(root) {
                    return Err(denied());
                }
                return Ok(());
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(denied()),
        }
    }
    Err(denied())
}

impl Roots {
    pub fn new(read: Option<&str>, write: Option<&str>) -> Result<Self, String> {
        Ok(Self { read: root(read, "--automation-read-root")?, write: root(write, "--automation-write-root")? })
    }
    pub fn read(&self, path: &str) -> Result<(), String> {
        within(&self.read, path)
    }
    pub fn write(&self, path: &str) -> Result<(), String> {
        within(&self.write, path)
    }
    pub(crate) fn scratch(&self) -> &Path {
        &self.write
    }
    pub fn bind(self, backend: Box<dyn Backend>) -> Box<dyn Backend> {
        Box::new(Scoped { roots: self, backend })
    }
    pub fn inputs(&self, paths: &[String]) -> Result<Vec<String>, String> {
        let mut files = Vec::new();
        for name in paths {
            self.read(name)?;
            let path = std::path::absolute(name).map_err(|e| e.to_string())?;
            if path.is_dir() {
                let mut denied = None;
                let found =
                    lightcraft_engine::walk::files_in_entering(&path, None, Default::default(), lightcraft_engine::import::is_supported, |dir| {
                        if let Err(e) = self.read(&dir.to_string_lossy()) {
                            denied = Some(e);
                            false
                        } else {
                            true
                        }
                    });
                if let Some(e) = denied {
                    return Err(e);
                }
                for file in found.files {
                    let file = file.to_string_lossy().into_owned();
                    self.read(&file)?;
                    files.push(file);
                }
            } else {
                files.push(path.to_string_lossy().into_owned())
            }
        }
        Ok(files)
    }

    fn command(&self, cmd: &str, p: &Value) -> Result<(), String> {
        let refused = || format!("{cmd} requires file access that cannot be confined to the automation roots");
        let write = |key: &str| {
            let path = p[key].as_str().ok_or_else(refused)?;
            if path.trim() != path {
                return Err(refused());
            }
            self.write(path)
        };
        match cmd {
            "library.import" | "library.importPreview" => {
                for path in p["paths"].as_array().ok_or_else(refused)? {
                    let path = path.as_str().ok_or_else(refused)?;
                    self.read(path)?;
                    if Path::new(path).is_dir() {
                        return Err("Use the import tool to expand directories within the read root".into());
                    }
                    if p["mode"] == "move" {
                        self.write(path)?
                    }
                }
                if p.get("destination").is_some() || matches!(p["mode"].as_str(), Some("copy" | "move")) {
                    write("destination")?
                }
                if p.get("backup").is_some() {
                    write("backup")?
                }
                if p["local"] == true {
                    return Err(refused());
                }
            }
            "app.export" | "export.contactSheet" | "export.checkTarget" => {
                if p["destinationMode"] == "sameAsOriginal" || p["addToPhotos"] == true || p.get("preset").is_some() {
                    return Err(refused());
                }
                if p.get("path").is_some() {
                    write("path")?
                }
                if p.get("dir").is_some() || p.get("path").is_none() {
                    write("dir")?
                }
                if let Some(img) = p["watermark"]["image"].as_str() {
                    self.read(img)?
                }
                for part in p["variants"].as_array().into_iter().flatten().chain(std::iter::once(p)) {
                    if let Some(folder) = part["subfolder"].as_str() {
                        let dir = p["dir"].as_str().ok_or_else(refused)?;
                        self.write(Path::new(dir).join(folder).to_str().ok_or_else(refused)?)?;
                    }
                }
            }
            // No implicit destinations, execution of nested commands, pickers
            // or unrestricted window input. Add file commands here with their
            // read/write contract, never by guessing from path-like strings.
            "export.history"
            | "catalog.query"
            | "catalog.stats"
            | "library.info"
            | "library.state"
            | "library.select"
            | "library.selectAll"
            | "library.selectNone"
            | "library.selectBy"
            | "library.selectOnlyActive"
            | "library.next"
            | "library.previous"
            | "library.filter"
            | "library.clearFilter"
            | "library.sort"
            | "library.source"
            | "library.groups"
            | "library.memory"
            | "library.folders"
            | "library.missing"
            | "library.findSimilar"
            | "library.previewProgress"
            | "photo.rate"
            | "photo.flag"
            | "photo.label"
            | "photo.pick"
            | "photo.reject"
            | "photo.unflag"
            | "photo.clearLabel"
            | "photo.setMeta"
            | "photo.inspect"
            | "photo.allMetadata"
            | "photo.rotateLeft"
            | "photo.rotateRight"
            | "photo.virtualCopy"
            | "photo.duplicate"
            | "edit.undo"
            | "edit.redo"
            | "export.presets"
            | "export.sets"
            | "presets.list"
            | "preset.apply"
            | "mask.add"
            | "mask.update"
            | "mask.delete"
            | "mask.adjust"
            | "mask.invert"
            | "mask.addComponent"
            | "mask.brushStroke"
            | "mask.select"
            | "mask.visible"
            | "mask.duplicate"
            | "mask.deleteAll"
            | "mask.move"
            | "mask.component"
            | "agent.version"
            | "agent.applyBatch"
            | "agent.browseOpen"
            | "agent.browsePage"
            | "agent.browseClose"
            | "agent.contactSheet"
            | "agent.draftOpen"
            | "agent.draftUpdate"
            | "agent.draftRender"
            | "agent.draftCommit"
            | "agent.draftDiscard"
            | "agent.tilePreview"
            | "agent.crossTileHeal" => {}
            "agent.jobs" => {
                // Import verification re-reads recorded source and destination files, which a
                // command-level root check cannot confine.
                if p.get("verify").and_then(Value::as_bool) == Some(true) {
                    return Err(refused());
                }
            }
            _ if matches!(
                cmd.split_once('.').map(|(kind, _)| kind),
                Some("develop" | "activity" | "crop" | "history" | "version" | "versions" | "spot" | "redEye" | "stack" | "album" | "snapshot")
            ) => {}
            _ => return Err(refused()),
        }
        Ok(())
    }
}

struct Scoped {
    roots: Roots,
    backend: Box<dyn Backend>,
}

fn resume_refused() -> String {
    "agent.resumeJob requires file access that cannot be confined to the automation roots".to_string()
}

impl Scoped {
    fn check_command(&mut self, cmd: &str, p: &Value) -> Result<(), String> {
        if cmd == "agent.resumeJob" { self.check_resume_job(p) } else { self.roots.command(cmd, p) }
    }

    fn check_resume_job(&mut self, p: &Value) -> Result<(), String> {
        match p.get("kind").and_then(Value::as_str) {
            Some("export") => self.check_export_resume(p),
            Some("import") => self.check_import_resume(p),
            _ => Err(resume_refused()),
        }
    }

    fn check_export_resume(&mut self, p: &Value) -> Result<(), String> {
        let id = p.get("id").and_then(Value::as_str).filter(|id| !id.is_empty());
        let listed = self.backend.call("engine.execute", json!({"command": "agent.jobs", "params": {"kind": "export"}}))?;
        let jobs = listed.get("jobs").and_then(Value::as_array).ok_or_else(resume_refused)?;
        let job = match id {
            Some(id) => jobs.iter().find(|job| job["id"].as_str() == Some(id)),
            None => jobs.iter().find(|job| job["resumable"].as_bool() == Some(true)),
        };
        let Some(job) = job else {
            return Err(match id {
                Some(id) => format!("no export job {id}"),
                None => "there is no resumable export job in this library".into(),
            });
        };
        let dir = job["summary"]["dir"].as_str().ok_or_else(resume_refused)?;
        self.roots.write(dir)
    }

    fn check_import_resume(&mut self, p: &Value) -> Result<(), String> {
        let id = p.get("id").and_then(Value::as_str).filter(|id| !id.is_empty());
        let listed = self.backend.call("engine.execute", json!({"command": "library.importJobs", "params": {}}))?;
        if listed.get("available").and_then(Value::as_bool) == Some(false) {
            return Err("open a library on disk to resume a copy import".into());
        }
        let jobs = listed.get("jobs").and_then(Value::as_array).ok_or_else(resume_refused)?;
        let job = match id {
            Some(id) => jobs.iter().find(|job| job["id"].as_str() == Some(id)),
            None => jobs.iter().find(|job| job["status"].as_str() != Some("Completed")),
        };
        let Some(job) = job else {
            return Err(match id {
                Some(id) => format!("No copy-import job {id} was found in this library"),
                None => "There is no resumable copy-import job in this library".into(),
            });
        };
        let destination = job["destination"].as_str().ok_or_else(resume_refused)?;
        self.roots.write(destination)?;
        for item in job["items"].as_array().into_iter().flatten() {
            if let Some(source) = item["source"].as_str().filter(|source| !source.is_empty()) {
                self.roots.read(source)?;
            }
            if let Some(destination) = item["destination"].as_str().filter(|path| !path.is_empty()) {
                self.roots.write(destination)?;
            }
        }
        Ok(())
    }
}

fn jobs_list_command(method: &str, params: &Value) -> bool {
    matches!(method, "engine.execute" | "command" | "ui.menu.invoke")
        && params.get("command").or_else(|| params.get("id")).and_then(Value::as_str) == Some("agent.jobs")
}

fn job_outside_write_root(roots: &Roots, job: &Value) -> bool {
    ["destination", "dir"].into_iter().any(|key| job["summary"][key].as_str().is_some_and(|path| roots.write(path).is_err()))
}

fn confine_agent_jobs(roots: &Roots, result: &mut Value) {
    let kept = {
        let Some(jobs) = result.get_mut("jobs").and_then(Value::as_array_mut) else { return };
        jobs.retain(|job| !job_outside_write_root(roots, job));
        jobs.len()
    };
    if result.get("count").is_some() {
        result["count"] = json!(kept);
    }
}

impl Backend for Scoped {
    fn roots(&self) -> Option<&Roots> {
        Some(&self.roots)
    }
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let list_jobs = jobs_list_command(method, &params);
        match method {
            "engine.commands" | "ui.inspect" | "ui.widgets" => {}
            "engine.execute" | "command" | "ui.menu.invoke" => {
                let cmd = params.get("command").or_else(|| params.get("id")).and_then(Value::as_str).ok_or("missing command")?;
                self.check_command(cmd, &params["params"])?;
            }
            "ui.render" | "ui.screenshot" => self.roots.write(params["path"].as_str().ok_or("missing output path")?)?,
            _ => return Err(format!("{method} cannot be confined to the automation roots")),
        }
        let mut result = self.backend.call(method, params)?;
        if list_jobs {
            confine_agent_jobs(&self.roots, &mut result);
        }
        Ok(result)
    }
    fn has_ui(&self) -> bool {
        self.backend.has_ui()
    }
    fn describe(&self) -> String {
        self.backend.describe()
    }
    fn set_progress(&mut self, hook: Option<ProgressHook>) {
        self.backend.set_progress(hook)
    }
    fn runs_exports_here(&self) -> bool {
        self.backend.runs_exports_here()
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn agent_folders(&self) -> Value {
        let mut answer = self.backend.agent_folders();
        answer["automationRoots"] = json!({"read":self.roots.read,"write":self.roots.write});
        answer["note"] = json!("The desktop preference folders are advisory. This CLI enforces the separate automationRoots.");
        answer
    }
}
