//! Shared selection summary and Info panel adaptation. The host borrows field values and shares
//! one immutable target list with drafts; the display model and command mapping stay here.
use lightcraft_engine::{
    Session,
    catalog::{self, PhotoId},
};
use lightcraft_workspace_api::{
    PhotoRef,
    info::{self as api, Action, Field, Info, LabelChoice},
};
use serde_json::{Value, json};
use std::sync::Arc;

pub type Command = (&'static str, Value);

#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    library: u64,
    revision: u64,
    selection: u64,
    count: usize,
    active: PhotoId,
    batch: bool,
}

pub struct Summary {
    pub values: catalog::Meta,
    pub mixed: Vec<&'static str>,
    pub targets: Arc<[PhotoId]>,
}

#[derive(Default)]
pub struct Cache {
    summary: Option<(Key, Arc<Summary>)>,
    info: Option<(Key, Arc<Info>)>,
}

impl Cache {
    pub fn read(&mut self, s: &Session, selection: u64, batch: bool) -> Option<Arc<Summary>> {
        let active = s.active()?;
        let ids = &s.selection.ids;
        let key = Key { library: s.library_generation(), revision: s.catalog.revision, selection, count: ids.len(), active, batch };
        if let Some((old, summary)) = &self.summary
            && *old == key
        {
            return Some(summary.clone());
        }
        let p = s.catalog.photo(active)?;
        let values = shown_meta(&s.catalog, p, ids, batch);
        let mixed = if batch { mixed_meta(&s.catalog, ids, &values) } else { Vec::new() };
        let targets = if ids.is_empty() || (!batch && ids.len() > 1) { Arc::from([active]) } else { Arc::from(ids.as_slice()) };
        let summary = Arc::new(Summary { values, mixed, targets });
        self.summary = Some((key, summary.clone()));
        Some(summary)
    }

    /// The complete Info display model, derived from the same cached selection summary.
    pub fn info(&mut self, s: &Session, selection: u64, batch: bool) -> Option<Arc<Info>> {
        let summary = self.read(s, selection, batch)?;
        let key = self.summary.as_ref()?.0;
        if let Some((old, view)) = &self.info
            && *old == key
        {
            return Some(view.clone());
        }
        let view = Arc::new(build_info(s, &summary, batch)?);
        self.info = Some((key, view.clone()));
        Some(view)
    }
}

/// The Info panel's text fields, by their `photo.setMeta` key.
const META_TEXT_KEYS: [&str; 12] = [
    "title",
    "caption",
    "altText",
    "extendedDescription",
    "copyright",
    "usageTerms",
    "copyrightUrl",
    "creator",
    "location",
    "city",
    "state",
    "country",
];

/// The value of one of [`META_TEXT_KEYS`].
fn meta_text<'a>(m: &'a catalog::Meta, key: &str) -> Option<&'a str> {
    Some(match key {
        "title" => &m.title,
        "caption" => &m.caption,
        "altText" => &m.alt_text,
        "extendedDescription" => &m.extended_description,
        "copyright" => &m.copyright,
        "usageTerms" => &m.usage_terms,
        "copyrightUrl" => &m.copyright_url,
        "creator" => &m.creator,
        "location" => &m.location,
        "city" => &m.city,
        "state" => &m.state,
        "country" => &m.country,
        _ => return None,
    })
}

/// The metadata the Info panel's fields show: the active photo `p`'s, or with `for_selected`
/// (Selected Photos) the active photo's when it is one of the `selected` photos, else the first
/// selected photo's.
fn shown_meta(catalog: &catalog::Catalog, p: &catalog::Photo, selected: &[PhotoId], for_selected: bool) -> catalog::Meta {
    if !for_selected || selected.contains(&p.id) {
        return p.meta.clone();
    }
    selected.iter().find_map(|&id| catalog.photo(id)).map_or_else(|| p.meta.clone(), |q| q.meta.clone())
}

/// The Info panel fields (`photo.setMeta` keys, plus `copyrightStatus` and `gps`) where one of
/// the photos `ids` has a value other than `shown`'s, the metadata the panel draws.
pub fn mixed_meta(catalog: &catalog::Catalog, ids: &[PhotoId], shown: &catalog::Meta) -> Vec<&'static str> {
    let mut mixed = Vec::new();
    for m in ids.iter().filter_map(|&id| catalog.photo(id)).map(|p| &p.meta) {
        for key in META_TEXT_KEYS {
            if !mixed.contains(&key) && meta_text(m, key) != meta_text(shown, key) {
                mixed.push(key);
            }
        }
        if !mixed.contains(&"copyrightStatus") && m.copyright_status != shown.copyright_status {
            mixed.push("copyrightStatus");
        }
        if !mixed.contains(&"gps") && m.gps != shown.gps {
            mixed.push("gps");
        }
        if mixed.len() == META_TEXT_KEYS.len() + 2 {
            break;
        }
    }
    mixed
}

/// Map the catalog's copyright enum to the standalone Info contract.
pub fn copyright_status(status: catalog::CopyrightStatus) -> api::CopyrightStatus {
    match status {
        catalog::CopyrightStatus::Unknown => api::CopyrightStatus::Unknown,
        catalog::CopyrightStatus::Copyrighted => api::CopyrightStatus::Copyrighted,
        catalog::CopyrightStatus::PublicDomain => api::CopyrightStatus::PublicDomain,
    }
}

fn build_info(s: &Session, summary: &Summary, batch: bool) -> Option<Info> {
    let active = s.active()?;
    let p = s.catalog.photo(active)?;
    let m = &summary.values;
    let fields = [
        ("title", "Title", &m.title, 1),
        ("caption", "Caption", &m.caption, 2),
        ("altText", "Alt Text", &m.alt_text, 2),
        ("extendedDescription", "Extended Description", &m.extended_description, 3),
        ("creator", "Creator", &m.creator, 1),
        ("copyright", "Copyright", &m.copyright, 1),
        ("usageTerms", "Rights Usage Terms", &m.usage_terms, 2),
        ("copyrightUrl", "Copyright Info URL", &m.copyright_url, 1),
        ("location", "Location", &m.location, 1),
        ("city", "City", &m.city, 1),
        ("state", "State / Province", &m.state, 1),
        ("country", "Country", &m.country, 1),
    ]
    .into_iter()
    .map(|(key, label, value, lines)| Field { key, label, value: value.clone(), lines })
    .collect();
    let copy = p
        .copy_name
        .as_ref()
        .map(|name| api::CopyNote { name: name.clone(), of: p.copy_of.and_then(|id| s.catalog.photo(id)).map(|p| p.file_name.clone()) });
    let pair_eligible = !p.deleted && p.original_kind().is_some();
    let pair = if pair_eligible { pair_peer(s, active, p) } else { None };
    let label = p.label.map(crate::photos::label);
    let labels = api::ALL_LABELS
        .into_iter()
        .map(|l| LabelChoice { label: l, key: api::label_key(l), custom: s.catalog.custom_label_name(crate::photos::color(l)).map(str::to_string) })
        .collect();
    let availability = if let catalog::Source::File { path } = &p.source {
        let avail = &s.media.availability;
        let online = !avail.is_offline(path);
        let smart = s.media.smart_dir.as_ref().is_some_and(|d| {
            let shard = lightcraft_engine::smart::sharded_file_path(d, p);
            let legacy = d.join(lightcraft_engine::smart::file_name(p));
            avail.exists(&shard.to_string_lossy()) == Some(true) || avail.exists(&legacy.to_string_lossy()) == Some(true)
        });
        match (online, smart) {
            (false, true) => Some(api::Availability::OfflineSmart),
            (false, false) => Some(api::Availability::OfflineNoSmart),
            (true, true) => Some(api::Availability::Smart),
            (true, false) => None,
        }
    } else {
        None
    };
    let target_ids: Arc<[u64]> = summary.targets.iter().map(|id| id.0).collect();
    Some(Info {
        photo: PhotoRef { library: s.library_generation(), id: active.0 },
        file_name: p.file_name.clone(),
        format: p.format.clone(),
        width: p.width,
        height: p.height,
        file_size: p.file_size,
        source_path: match &p.source {
            catalog::Source::File { path } => Some(path.clone()),
            catalog::Source::Demo { .. } => None,
        },
        captured: p.captured.clone(),
        camera: p.meta.camera.clone(),
        lens: p.meta.lens.clone(),
        focal_mm: p.meta.focal_mm,
        shutter: p.meta.shutter.clone(),
        aperture: p.meta.aperture,
        iso: p.meta.iso,
        focus_words: p.meta.focus.as_ref().map(|f| f.words().into_iter().map(str::to_string).collect()),
        copy,
        can_rename_copy: p.copy_of.is_some() && !p.deleted,
        preview_only: p.preview_only.clone(),
        deleted: p.deleted,
        pair_eligible,
        pair,
        targets: target_ids,
        several: s.selection.ids.len() > 1,
        batch,
        fields,
        mixed: summary.mixed.clone(),
        copyright: copyright_status(m.copyright_status),
        gps: m.gps.map(|(lat, lon)| [lat, lon]),
        map_gps: p.meta.gps.map(|(lat, lon)| [lat, lon]),
        map_available: lightcraft_engine::map::from_gps(p.meta.gps).is_some(),
        rating: p.rating,
        label,
        label_name: p.label.map(|l| s.catalog.label_name(l)),
        labels,
        analysis: p.analysis.map(|a| api::Analysis { sharpness: a.sharpness, clipped: a.clipped, group: a.group, best: a.best }),
        availability,
    })
}

/// The other original selected or paired with the active photo, when it matches.
fn pair_peer(s: &Session, active: PhotoId, p: &catalog::Photo) -> Option<api::OriginalPair> {
    let paired = s.catalog.paired_original(active);
    let selected = &s.selection.ids;
    let candidate = paired.or_else(|| {
        if selected.len() != 2 || !selected.contains(&active) {
            return None;
        }
        selected.iter().copied().find(|&x| x != active && s.catalog.paired_original(x).is_none())
    });
    let other = candidate
        .and_then(|peer| s.catalog.photo(peer))
        .filter(|other| other.original_kind().is_some() && other.original_kind() != p.original_kind())?;
    Some(api::OriginalPair {
        linked: paired.is_some(),
        peer_id: other.id.0,
        peer_name: other.file_name.clone(),
        peer_deleted: other.deleted,
        peer_format: other.format.clone(),
        peer_width: other.width,
        peer_height: other.height,
        peer_captured: other.captured.clone(),
        peer_camera: other.meta.camera.clone(),
        mismatch: p.capture_conflicts(other),
    })
}

/// The camera card rows of one catalog photo.
pub fn camera(p: &catalog::Photo) -> api::Camera {
    api::Camera {
        camera: p.meta.camera.clone(),
        lens: p.meta.lens.clone(),
        width: p.width,
        height: p.height,
        file_size: p.file_size,
        format: p.format.clone(),
        focal_mm: p.meta.focal_mm,
        shutter: p.meta.shutter.clone(),
        aperture: p.meta.aperture,
        iso: p.meta.iso,
    }
}

fn targets(s: &Session, ids: &[u64]) -> Result<Vec<PhotoId>, String> {
    if ids.is_empty() {
        return Err("No photo selected".into());
    }
    ids.iter().map(|id| s.catalog.photo(PhotoId(*id)).map(|_| PhotoId(*id)).ok_or_else(|| "The photo changed before the edit".to_string())).collect()
}

fn meta_command(key: &str, ids: &[u64], value: impl Into<Value>) -> Result<Command, String> {
    Ok(("photo.setMeta", json!({"ids": ids, (key): value.into()})))
}

/// Base parameters for `photo.renameCopy`; the host prompt appends the `name` field.
pub fn rename_copy(id: u64, name: Option<&str>) -> Command {
    let mut params = json!({"id": id});
    if let Some(name) = name {
        params["name"] = json!(name);
    }
    ("photo.renameCopy", params)
}

/// Map one typed Info action to its registered host/engine command.
pub fn commands(s: &Session, action: &Action) -> Result<Vec<Command>, String> {
    match action {
        Action::SetMeta { key, ids, value } => {
            targets(s, ids)?;
            Ok(vec![meta_command(key, ids, value.clone())?])
        }
        Action::SetCopyright { ids, status } => {
            targets(s, ids)?;
            Ok(vec![meta_command("copyrightStatus", ids, status.id())?])
        }
        Action::SetScope(on) => Ok(vec![("view.infoSelectedPhotos", json!({"on": on}))]),
        Action::Rename => Ok(vec![("dialog.rename", json!({}))]),
        Action::Reveal(id) => {
            s.catalog.photo(PhotoId(*id)).ok_or("The photo changed before the command")?;
            Ok(vec![("app.showInFinder", json!({"id": id}))])
        }
        Action::EditCaptureTime => Ok(vec![("dialog.captureTime", json!({}))]),
        Action::AllMetadata => Ok(vec![("dialog.allMetadata", json!({}))]),
        Action::ShowPrivateMap => Ok(Vec::new()),
        Action::OpenUrl(_) => Ok(Vec::new()),
        Action::FillLocation => Ok(vec![("metadata.reverseGeocode", json!({}))]),
        Action::RenameCopy { id } => Ok(vec![rename_copy(*id, None)]),
        Action::ReloadPreviewOnly { .. } => Ok(Vec::new()),
        Action::Rate { rating } => Ok(vec![("photo.rate", json!({"rating": rating}))]),
        Action::SetLabel { label } => {
            let label = label.map(|l| format!("{:?}", crate::photos::color(l)).to_lowercase()).unwrap_or_else(|| "none".into());
            Ok(vec![("photo.label", json!({"label": label}))])
        }
        Action::AutoPair { id } => Ok(vec![("photo.autoPair", json!({"id": id}))]),
        Action::CompareOriginals { active, peer } => {
            targets(s, &[*active, *peer])?;
            Ok(vec![("library.select", json!({"ids": [active, peer], "active": active}))])
        }
        Action::PairOriginals { ids, linked, mismatch } => {
            targets(s, ids)?;
            let cmd = if *linked { "photo.unpairOriginals" } else { "photo.pairOriginals" };
            Ok(vec![(cmd, json!({"ids": ids, "confirmMismatch": mismatch}))])
        }
    }
}
