//! Local, read-only sync preflight. Inspect the actual working tree (including
//! untracked additions) without fetching, checking out, or merging a ref.
use serde_json::json;
use std::{collections::BTreeMap, fs, path::Path, process::Command};
type Changes = BTreeMap<String, String>;
type Result<T> = std::result::Result<T, String>;
const MANIFEST: &str = "docs/upstream-overrides.tsv";

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let run = Command::new("git").args(args).current_dir(root).output().map_err(|e| e.to_string())?;
    if !run.status.success() {
        return Err(String::from_utf8_lossy(&run.stderr).trim().to_owned());
    }
    String::from_utf8(run.stdout).map_err(|e| format!("Git returned a non-UTF-8 path: {e}"))
}

fn commit(root: &Path, name: &str) -> Result<String> {
    git(root, &["rev-parse", "--verify", "--end-of-options", &format!("{name}^{{commit}}")]).map(|s| s.trim().to_owned())
}

fn diff(root: &Path, base: &str, end: Option<&str>) -> Result<Changes> {
    let mut args = vec!["diff", "--no-ext-diff", "--no-renames", "--name-status", "-z", base];
    args.extend(end);
    args.push("--");
    let raw = git(root, &args)?;
    let mut fields = raw.split_terminator('\0');
    let mut result = Changes::new();
    while let Some(status) = fields.next() {
        let path = fields.next().ok_or("incomplete Git path record")?;
        result.insert(path.to_owned(), status.to_owned());
    }
    if end.is_none() {
        for path in git(root, &["ls-files", "--others", "--exclude-standard", "-z"])?.split_terminator('\0') {
            // A path removed from the index and recreated locally is still
            // upstream-owned. Never classify it as a private addition.
            let status = if result.contains_key(path) { "M" } else { "A" };
            result.insert(path.to_owned(), status.to_owned());
        }
    }
    Ok(result)
}

struct Review<'a> {
    tag: &'a str,
    base: &'a str,
    policies: BTreeMap<&'a str, [&'a str; 3]>,
    paths: BTreeMap<&'a str, (&'a str, &'a str)>,
}
impl<'a> Review<'a> {
    fn parse(text: &'a str) -> Result<Self> {
        let mut lines = text.lines();
        let header: Vec<_> = lines.next().unwrap_or_default().split('\t').collect();
        let ["base", tag, base] = header.as_slice() else { return Err("expected base, upstream tag and full commit".into()) };
        let mut review = Review { tag, base, policies: BTreeMap::new(), paths: BTreeMap::new() };
        for line in lines.filter(|l| !l.starts_with('#') && !l.is_empty()) {
            let row: Vec<_> = line.split('\t').collect();
            if row.iter().any(|v| v.trim().is_empty()) {
                return Err(format!("empty review field: {line}"));
            }
            match row.as_slice() {
                ["policy", key, reason, check, retire] if review.policies.insert(key, [reason, check, retire]).is_none() => {}
                [status @ ("M" | "D" | "T"), key, path]
                    if review.policies.contains_key(key) && review.paths.insert(path, (status, key)).is_none() => {}
                _ => return Err(format!("duplicate, unknown policy or invalid review record: {line}")),
            }
        }
        Ok(review)
    }
    fn errors(&self, changes: &Changes) -> Vec<String> {
        let mut issues = Vec::new();
        for (path, status) in changes {
            if status == "A" {
                continue;
            }
            match self.paths.get(path.as_str()) {
                None => issues.push(format!("unreviewed {status}: {path}")),
                Some((expected, _)) if *expected != status => issues.push(format!("{expected} became {status}: {path}")),
                _ => {}
            }
        }
        for path in self.paths.keys() {
            if changes.get(*path).is_none_or(|s| s == "A") {
                issues.push(format!("retire obsolete entry: {path}"))
            }
        }
        issues
    }
}

// A wording-only exception must not also mask a change in the same file's
// behavior. Untouched historical references and identifiers are intentional.
fn product_only(original: &str, local: &str) -> bool {
    let mut before = original.split_inclusive('\n');
    for line in local.split_inclusive('\n') {
        let Some(old) = before.next() else { return false };
        if old != line && old.replace("LightCraft", "Craftone").replace("lightcraft-cli", "craftone-cli") != line {
            return false;
        }
    }
    before.next().is_none()
}

fn overlap(review: &Review<'_>, local: &Changes, incoming: &Changes) -> Vec<serde_json::Value> {
    local
        .iter()
        .filter_map(|(path, action)| {
            let upstream = incoming.get(path)?;
            let (policy, rules) = review.paths.get(path.as_str()).map_or(("addition", None), |(_, p)| (*p, review.policies.get(p)));
            Some(json!({"path":path,"local":action,"incoming":upstream,"policy":policy,"review":rules}))
        })
        .collect()
}

pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    let mut candidate = None;
    let mut machine = false;
    let mut it = args.iter().copied();
    while let Some(arg) = it.next() {
        match arg {
            "--candidate" if candidate.is_none() => candidate = Some(commit(root, it.next().ok_or("missing candidate revision")?)?),
            "--json" => machine = true,
            _ => return Err(format!("unknown argument {arg}")),
        }
    }
    let manifest = fs::read_to_string(root.join(MANIFEST)).map_err(|e| e.to_string())?;
    let review = Review::parse(&manifest)?;
    let base = commit(root, &format!("refs/tags/{}", review.tag))?;
    if base != review.base {
        return Err(format!("{} tag changed: expected {}, got {base}", review.tag, review.base));
    }
    let engine = fs::read_to_string(root.join("crates/engine/src/lib.rs")).map_err(|e| e.to_string())?;
    if !engine.contains(&format!("pub const UPSTREAM_VERSION: &str = {:?};", review.tag.trim_start_matches('v'))) {
        return Err("engine upstream version and reviewed tag disagree".into());
    }
    let head = commit(root, "HEAD")?;
    let local = diff(root, &base, None)?;
    let mut issues = review.errors(&local);
    for (path, (_, policy)) in &review.paths {
        if *policy == "product" && local.get(*path).is_some_and(|v| v == "M") {
            let original = git(root, &["show", &format!("{base}:{path}")])?;
            let text = fs::read_to_string(root.join(path)).map_err(|e| format!("{path}: {e}"))?;
            if !product_only(&original, &text) {
                issues.push(format!("changes beyond product wording: {path}"))
            }
        }
    }
    let mut counts = BTreeMap::new();
    let additions = local.values().filter(|s| *s == "A").count();
    let mut ui = 0;
    for (path, status) in &local {
        if status != "A" {
            if path.starts_with("crates/ui-egui/") {
                ui += 1;
            }
            let key = review.paths.get(path.as_str()).map_or("unreviewed", |(_, key)| *key);
            *counts.entry(key).or_insert(0usize) += 1;
        }
    }
    let existing = local.len() - additions;
    // Release tags can be built on a separate release branch. The old
    // release-only delta is not work newly made on the candidate branch.
    let (common, release_only, incoming, version_delta) = if let Some(other) = &candidate {
        let ancestry = git(root, &["merge-base", "--all", &base, other])?;
        let mut bases = ancestry.lines();
        let ancestor = bases.next().ok_or("candidate and release have no common ancestor")?;
        if bases.next().is_some() {
            return Err("multiple merge bases: review the release ancestry manually".into());
        }
        (Some(ancestor.to_owned()), diff(root, ancestor, Some(&base))?, diff(root, ancestor, Some(other))?, diff(root, &base, Some(other))?)
    } else {
        (None, Changes::new(), Changes::new(), Changes::new())
    };
    let both = overlap(&review, &local, &incoming);
    let version_overlap = overlap(&review, &local, &version_delta);
    if machine {
        println!(
            "{}",
            json!({"tag":review.tag,"base":base,"head":head,"existing":existing,"existingUi":ui,"added":additions,
        "policies":counts,"workingTree":local,"candidate":candidate,"common":common,"releaseOnly":release_only,"versionDelta":version_delta,"versionOverlap":version_overlap,"incoming":incoming,"overlap":both,"errors":issues})
        );
    } else {
        println!("{} {base} → {head} + working tree\n{existing} upstream paths ({ui} UI), {additions} additions", review.tag);
        for (key, n) in counts {
            println!("{n:4} {key}")
        }
        if let Some(other) = candidate {
            println!("Common ancestor {}, {} release-side paths", common.as_deref().unwrap_or_default(), release_only.len());
            println!("{other}: {} candidate-side paths, {} overlapping paths", incoming.len(), both.len());
            println!(
                "{} changes between releases, {} overlapping paths. Git conflicts require a separate preflight.",
                version_delta.len(),
                version_overlap.len()
            );
            for item in both {
                println!("{item}")
            }
        }
        for issue in &issues {
            eprintln!("{issue}")
        }
    }
    if !issues.is_empty() {
        return Err(format!("{} upstream changes need review in {MANIFEST}", issues.len()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const ROWS: &str = "base\tv1\tbase\npolicy\tui\twhy\ttest\twhen\nM\tui\tview.rs\nD\tui\told icon.svg";
    #[test]
    fn new_override_retired_override_and_deleted_path_are_distinct() {
        let review = Review::parse(ROWS).unwrap();
        let local = Changes::from([("view.rs".into(), "M".into()), ("old icon.svg".into(), "D".into()), ("mine.rs".into(), "A".into())]);
        assert!(review.errors(&local).is_empty());
        let candidate = Changes::from([("mine.rs".into(), "A".into()), ("other.rs".into(), "M".into())]);
        assert_eq!(overlap(&review, &local, &candidate)[0]["path"], "mine.rs");
        let mut changed = local;
        changed.remove("view.rs");
        changed.insert("old icon.svg".into(), "M".into());
        changed.insert("other.rs".into(), "M".into());
        let errors = review.errors(&changed);
        for path in ["view.rs", "old icon.svg", "other.rs"] {
            assert!(errors.iter().any(|e| e.contains(path)))
        }
    }
    #[test]
    fn branding_cannot_hide_a_behavior_change() {
        let original = "LightCraft manual\nrun(lightcraft-cli)\n";
        assert!(product_only(original, "LightCraft manual\nrun(craftone-cli)\n"));
        assert!(!product_only(original, "Craftone manual\nrun(craftone-cli, force)\n"));
        assert!(!product_only(original, "Craftone manual\n"));
    }
    #[test]
    fn a_second_entry_cannot_hide_an_earlier_policy() {
        assert!(Review::parse(&format!("{ROWS}\nD\tui\tview.rs")).is_err());
        assert!(Review::parse(&format!("{ROWS}\nM\tunknown\tadded.rs")).is_err());
    }
}
