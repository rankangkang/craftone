//! Keyword calculations, keyword-set display and registered command mapping.
use std::sync::Arc;

use lightcraft_engine::{
    Session,
    catalog::{self, Catalog, PhotoId},
};
use lightcraft_workspace_api::keywords::{Chip, Entered, KeywordSets, OFFERS, Offers, Owner};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

pub fn distinct<'a>(catalog: &'a Catalog, photos: &[PhotoId]) -> Vec<&'a catalog::Photo> {
    let mut seen = std::collections::HashSet::new();
    photos.iter().filter(|id| seen.insert(**id)).filter_map(|id| catalog.photo(*id).map(|p| &**p)).collect()
}

/// "Will Export": the names exported files carry for the selected photos, by name.
pub fn will_export(catalog: &Catalog, photos: &[PhotoId]) -> Vec<Chip> {
    let photos = distinct(catalog, photos);
    let mut have: std::collections::BTreeMap<String, (String, usize)> = Default::default();
    for p in &photos {
        for name in catalog.export_keywords(&p.meta.keywords).flat {
            have.entry(name.to_lowercase()).or_insert_with(|| (name.clone(), 0)).1 += 1;
        }
    }
    have.into_values().map(|(path, have)| Chip { path, have, of: photos.len() }).collect()
}

/// "Keywords & Containing Keywords": the names of the selection's keywords and their parents.
pub fn with_containing(catalog: &Catalog, photos: &[PhotoId]) -> Vec<Chip> {
    use catalog::keywords::{SEP, clean};
    let photos = distinct(catalog, photos);
    let mut have: std::collections::BTreeMap<String, (String, usize)> = Default::default();
    let mut seen = std::collections::HashSet::new();
    for p in &photos {
        seen.clear();
        for k in &p.meta.keywords {
            for name in clean(k).split(SEP) {
                if !name.is_empty() && seen.insert(name.to_lowercase()) {
                    have.entry(name.to_lowercase()).or_insert_with(|| (name.to_string(), 0)).1 += 1;
                }
            }
        }
    }
    have.into_values().map(|(path, have)| Chip { path, have, of: photos.len() }).collect()
}

/// The keywords of the selected photos, each once whatever its case, with how many have it.
pub fn chips(catalog: &Catalog, photos: &[PhotoId]) -> Vec<Chip> {
    use catalog::keywords::clean;
    let photos = distinct(catalog, photos);
    let mut have: std::collections::BTreeMap<String, (String, usize)> = Default::default();
    let mut seen = std::collections::HashSet::new();
    for p in &photos {
        seen.clear();
        for k in &p.meta.keywords {
            let k = clean(k);
            if k.is_empty() || !seen.insert(k.to_lowercase()) {
                continue;
            }
            have.entry(k.to_lowercase()).or_insert_with(|| (k.clone(), 0)).1 += 1;
        }
    }
    have.into_values().map(|(k, n)| Chip { path: catalog.listed_path(&k).map(str::to_string).unwrap_or(k), have: n, of: photos.len() }).collect()
}

pub use lightcraft_workspace_api::keywords::{entered_text, typing};

fn quoted(token: &str) -> Option<String> {
    let inside = token.strip_prefix('"')?.strip_suffix('"')?;
    let mut name = String::with_capacity(inside.len());
    let mut chars = inside.chars();
    while let Some(ch) = chars.next() {
        if ch == '"' && chars.next() != Some('"') {
            return None;
        }
        name.push(ch);
    }
    Some(name)
}

fn levels(name: &str) -> String {
    name.split('>').flat_map(|part| part.rsplit('<')).collect::<Vec<_>>().join("|")
}

fn entered_names<'a>(start: &[Chip], text: &'a str) -> Vec<&'a str> {
    use catalog::keywords::{clean, same};
    let is_separator = |ch: char| ch == ',' || ch == '\n';
    let spells = |s: &str, c: &Chip| {
        let marked = s.strip_suffix('*');
        let inside = [quoted(s), marked.and_then(quoted)];
        let leveled: Vec<String> = [Some(s), marked].into_iter().flatten().filter(|n| n.contains(['>', '<'])).map(levels).collect();
        [Some(s), marked]
            .into_iter()
            .flatten()
            .chain(inside.iter().flatten().map(String::as_str))
            .chain(leveled.iter().map(String::as_str))
            .any(|n| same(&clean(n), &c.path))
    };
    let unpaired = |s: &str| s.split(|ch| ch != '"').any(|run| run.len() % 2 == 1);
    let closes = |s: &str| s.strip_suffix('*').unwrap_or(s).chars().rev().take_while(|&ch| ch == '"').count() % 2 == 1;
    let mut named = vec![false; start.len()];
    let unnamed = |s: &str, named: &[bool]| start.iter().zip(named).position(|(c, n)| !n && spells(s, c));
    let mut pieces: Vec<std::ops::Range<usize>> = Vec::new();
    let mut from = 0;
    for piece in text.split(is_separator) {
        pieces.push(from..from + piece.len());
        from += piece.len() + 1;
    }
    let piece = |p: &std::ops::Range<usize>| text.get(p.clone()).unwrap_or_default().trim();
    let mut counts: Vec<usize> = start.iter().map(|c| c.path.matches(is_separator).count()).filter(|&n| n > 0).collect();
    counts.sort_unstable_by(|a, b| b.cmp(a));
    counts.dedup();
    let mut names = Vec::new();
    let mut i = 0;
    while let Some(first) = pieces.get(i) {
        let opened = piece(first).strip_prefix('"').is_some_and(|rest| !closes(rest));
        let quoted_run = opened
            .then(|| {
                pieces
                    .iter()
                    .enumerate()
                    .skip(i + 1)
                    .find(|(_, p)| unpaired(piece(p)))
                    .filter(|(_, p)| closes(piece(p)))
                    .and_then(|(j, p)| Some((j - i, text.get(first.start..p.end)?.trim())))
                    .filter(|&(_, s)| quoted(s.strip_suffix('*').unwrap_or(s)).is_some())
                    .filter(|&(_, s)| !s.contains('\n') || unnamed(s, &named).is_some())
            })
            .flatten();
        let one_each =
            |from: usize, to: usize| pieces.get(from..=to).is_some_and(|run| run.iter().all(|p| start.iter().any(|c| spells(piece(p), c))));
        let joined = quoted_run.or_else(|| {
            counts.iter().find_map(|&separators| {
                let last = pieces.get(i + separators)?;
                let s = text.get(first.start..last.end)?.trim();
                unnamed(s, &named).filter(|_| !one_each(i, i + separators)).map(|_| (separators, s))
            })
        });
        let (separators, name) = joined.unwrap_or((0, text.get(first.clone()).unwrap_or_default().trim()));
        if let Some(n) = unnamed(name, &named) {
            named[n] = true;
        }
        if !name.is_empty() {
            names.push(name);
        }
        i += separators + 1;
    }
    names
}

/// Reads the Enter Keywords text against the selection's starting chips.
pub fn entered(catalog: &Catalog, start: &[Chip], text: &str) -> Result<Entered, String> {
    use catalog::keywords::{clean, same};
    let mut kept: Vec<String> = Vec::new();
    let mut add: Vec<String> = Vec::new();
    for token in entered_names(start, text) {
        let literal = quoted(token);
        if let Some(marked) = token.strip_suffix('*').filter(|_| literal.is_none()) {
            let (whole, name) = (clean(token), clean(marked));
            let inner = quoted(marked).map(|n| clean(&n));
            let leveled = inner.is_none().then(|| clean(&levels(marked)));
            let on_all = |c: &Chip| c.on_all() && same(&c.path, &whole);
            let partial = |c: &Chip, name: &str| !c.on_all() && same(&c.path, name);
            let either = |c: &Chip| [Some(name.as_str()), inner.as_deref(), leveled.as_deref()].into_iter().flatten().any(|n| partial(c, n));
            let fresh = |c: &Chip| !kept.iter().any(|k| same(k, &c.path));
            let found = start
                .iter()
                .find(|c| fresh(c) && partial(c, &name))
                .or_else(|| inner.as_deref().and_then(|n| start.iter().find(|c| fresh(c) && partial(c, n))))
                .or_else(|| leveled.as_deref().and_then(|n| start.iter().find(|c| fresh(c) && partial(c, n))))
                .or_else(|| start.iter().find(|c| fresh(c) && on_all(c)))
                .or_else(|| start.iter().find(|c| fresh(c) && (either(c) || on_all(c))))
                .ok_or_else(|| token.to_string())?;
            kept.push(found.path.clone());
            continue;
        }
        let written = literal.as_deref().unwrap_or(token);
        let typed = clean(written);
        let path = if literal.is_some() { written.to_string() } else { levels(written) };
        let leveled = clean(&path);
        let (name, on_all) = match start.iter().find(|c| same(&c.path, &typed)).or_else(|| start.iter().find(|c| same(&c.path, &leveled))) {
            Some(c) => (c.path.clone(), c.on_all()),
            None if typed.ends_with('*') => return Err(token.to_string()),
            None => (catalog.typed_keyword(&path), false),
        };
        if name.is_empty() {
            continue;
        }
        if !on_all && !add.iter().any(|a| same(a, &name)) {
            add.push(name.clone());
        }
        kept.push(name);
    }
    let remove = start.iter().filter(|c| !kept.iter().any(|k| same(k, &c.path))).map(|c| c.path.clone()).collect();
    Ok(Entered { add, remove })
}

fn typed_levels(catalog: &Catalog, typed: &str) -> Option<String> {
    typed_levels_among(catalog, typed, || catalog.photos().filter(|p| p.in_library()).flat_map(|p| p.meta.keywords.iter().map(String::as_str)))
}

fn typed_levels_among<'a, I: Iterator<Item = &'a str>>(catalog: &'a Catalog, typed: &str, on_photos: impl FnOnce() -> I) -> Option<String> {
    use catalog::keywords::{SEP, clean, same};
    let written = clean(typed);
    let leveled = clean(&levels(typed));
    if leveled == written {
        return None;
    }
    let levels_of = format!("{SEP}{}{SEP}", written.to_lowercase());
    let spelled = |p: &str| same(p, &written) || format!("{SEP}{}{SEP}", p.to_lowercase()).contains(&levels_of);
    let known = catalog.listed_keywords().any(|l| spelled(&l.path)) || on_photos().any(spelled);
    (!known).then_some(leveled)
}

pub fn typed_before(catalog: &Catalog, text: &str) -> Vec<String> {
    let Some((before, _)) = text.rsplit_once(',') else { return Vec::new() };
    typed_names(catalog, before)
}

pub fn typed_names(catalog: &Catalog, text: &str) -> Vec<String> {
    text.split(',').map(|s| catalog.typed_keyword(&typed_levels(catalog, s).unwrap_or_else(|| s.to_string()))).filter(|s| !s.is_empty()).collect()
}

/// What the Add keyword box offers for `typed`, for photos that all have `current` keywords.
pub fn offers(catalog: &Catalog, current: &[String], typed: &str) -> Offers {
    use catalog::keywords::{SEP, clean};
    let on_photos = std::cell::OnceCell::new();
    let as_written = clean(typed);
    let leveled = typed_levels_among(catalog, typed, || on_photos.get_or_init(|| catalog.keywords()).iter().map(|(k, _)| k.as_str()));
    let name = leveled.clone().unwrap_or(as_written);
    if name.is_empty() {
        return Offers::default();
    }
    let on_photos = on_photos.into_inner().unwrap_or_else(|| catalog.keywords());
    let mut seen = std::collections::HashSet::new();
    let mut keywords = leveled.as_deref().map(|l| catalog.keyword_suggestions_among(on_photos.clone(), current, l, OFFERS)).unwrap_or_default();
    keywords.extend(catalog.keyword_suggestions_among(on_photos, current, typed, OFFERS));
    keywords.retain(|k| seen.insert(k.to_lowercase()));
    keywords.truncate(OFFERS);
    let create = (!catalog.has_keyword(&name)).then(|| match catalog.default_keyword_parent() {
        Some(parent) if !name.contains(SEP) => format!("{parent}{SEP}{name}"),
        _ => name,
    });
    Offers { keywords, create }
}

/// Right-panel suggestions: keywords used with the selection's keywords, else the most used.
pub fn suggestions(catalog: &Catalog, current: &[String], prefix: &str, n: usize) -> Vec<String> {
    catalog.keyword_suggestions(current, prefix, n)
}

/// The keyword-set dropdown and its current nine slots.
pub fn keyword_sets(s: &Session) -> KeywordSets {
    let recent = lightcraft_engine::cmd::keywords::RECENT;
    let current = s.keyword_set.clone().unwrap_or_else(|| recent.to_owned());
    let mut names = vec![recent.to_owned()];
    names.extend(s.keyword_sets.iter().map(|set| set.name.clone()));
    let slots = lightcraft_engine::cmd::keywords::current_keywords(s);
    KeywordSets { recent: current == recent, current, names, slots }
}

/// A snapshot of what the selection-scoped keyword commands target.
pub fn owner(s: &Session, changes: u64) -> Owner {
    Owner {
        library: s.library_generation(),
        active: s.active().map(|id| id.0),
        selected: s.selected().into_iter().map(|id| id.0).collect::<Arc<[_]>>(),
        changes,
    }
}

pub fn owner_matches(s: &Session, owner: &Owner) -> bool {
    selection_matches(s, owner) && owner.active == s.active().map(|id| id.0)
}

/// Whether `owner` names the same library and the same selected photos, whatever the active photo.
pub fn selection_matches(s: &Session, owner: &Owner) -> bool {
    owner.library == s.library_generation() && owner.selected.as_ref() == s.selected().into_iter().map(|id| id.0).collect::<Vec<_>>().as_slice()
}

fn check_owner(s: &Session, owner: &Owner) -> Result<(), String> {
    if owner_matches(s, owner) { Ok(()) } else { Err("The photo selection changed before the command".into()) }
}

fn check_selection(s: &Session, owner: &Owner) -> Result<(), String> {
    if selection_matches(s, owner) { Ok(()) } else { Err("The photo selection changed before the command".into()) }
}

/// Map a typed keyword action to its registered command.
pub fn commands(s: &Session, action: &lightcraft_workspace_api::keywords::Change) -> Result<Vec<Command>, String> {
    use lightcraft_workspace_api::keywords::Change;
    match action {
        Change::Add { owner, keyword } => {
            check_owner(s, owner)?;
            Ok(vec![("photo.setMeta", json!({"addKeywords": [keyword]}))])
        }
        Change::Remove { owner, path, .. } => {
            check_owner(s, owner)?;
            Ok(vec![("photo.setMeta", json!({"removeKeywords": [path]}))])
        }
        Change::AddMany { owner, ids, keywords } => {
            check_owner(s, owner)?;
            if ids.is_empty() {
                return Ok(Vec::new());
            }
            if !ids.iter().all(|id| owner.selected.contains(id)) {
                return Err("The photo selection changed before the command".into());
            }
            Ok(vec![("photo.setMeta", json!({"ids": ids.as_ref(), "addKeywords": keywords}))])
        }
        Change::UseSet { name } => Ok(vec![("keyword.useSet", json!({"name": name}))]),
        Change::DeleteSet { name } => Ok(vec![("keyword.deleteSet", json!({"name": name}))]),
        Change::ToggleSet { owner, index } => {
            check_owner(s, owner)?;
            if !(1..=9).contains(index) {
                return Err("`index` must be 1..9".into());
            }
            Ok(vec![("keyword.toggleFromSet", json!({"index": index}))])
        }
        Change::Enter { owner, ids, add, remove } => {
            check_selection(s, owner)?;
            if ids.is_empty() {
                return Ok(Vec::new());
            }
            if !ids.iter().all(|id| owner.selected.contains(id)) {
                return Err("The photo selection changed before the command".into());
            }
            if add.is_empty() && remove.is_empty() {
                return Ok(Vec::new());
            }
            Ok(vec![("photo.setMeta", json!({"ids": ids.as_ref(), "addKeywords": add, "removeKeywords": remove}))])
        }
        Change::Paint { keyword } => Ok(vec![("tool.keywordPainter", json!({"keyword": keyword}))]),
    }
}
