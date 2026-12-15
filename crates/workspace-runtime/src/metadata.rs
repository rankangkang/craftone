//! Shared selection summary for the existing Info inspector. The legacy
//! host borrows field values and shares one immutable target list with drafts.
use lightcraft_engine::{
    Session,
    catalog::{self, PhotoId},
};
use std::sync::Arc;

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
pub struct Cache(Option<(Key, Arc<Summary>)>);

impl Cache {
    pub fn read(&mut self, s: &Session, selection: u64, batch: bool) -> Option<Arc<Summary>> {
        let active = s.active()?;
        let ids = &s.selection.ids;
        let key = Key { library: s.library_generation(), revision: s.catalog.revision, selection, count: ids.len(), active, batch };
        if let Some((old, summary)) = &self.0
            && *old == key
        {
            return Some(summary.clone());
        }
        let p = s.catalog.photo(active)?;
        let values = shown_meta(&s.catalog, p, ids, batch);
        let mixed = if batch { mixed_meta(&s.catalog, ids, &values) } else { Vec::new() };
        let targets = if ids.is_empty() || (!batch && ids.len() > 1) { Arc::from([active]) } else { Arc::from(ids.as_slice()) };
        let summary = Arc::new(Summary { values, mixed, targets });
        self.0 = Some((key, summary.clone()));
        Some(summary)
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
