use crate::{edit::Command, photos};
use lightcraft_engine::{Session, catalog::PhotoId, develop::DevelopSettings, presets::rendering_profiles};
use lightcraft_workspace_api::saved::{Action, ProfileAction, Profiles, Stamp, Step, Timeline, Version};
use serde_json::json;
use std::sync::Arc;

#[derive(Default)]
pub struct Cache(Option<Arc<Timeline>>);
pub fn stamp(s: &Session, id: PhotoId) -> Stamp {
    Stamp { photo: photos::key(s, id), revision: s.catalog.revision }
}
impl Cache {
    pub fn read(&mut self, s: &Session, id: PhotoId) -> Option<Arc<Timeline>> {
        let stamp = stamp(s, id);
        let p = s.catalog.photo(id)?;
        if let Some(c) = &self.0
            && c.stamp == stamp
            && c.cursor == p.history_index()
            && c.history.len() == p.history.len()
            && c.versions.len() == p.versions.len()
        {
            return Some(c.clone());
        }
        let data = Arc::new(Timeline {
            stamp,
            history: p.history.iter().map(|h| Step { label: h.label.clone() }).collect(),
            earlier_edits: p.earlier_edits.iter().map(|h| Step { label: h.label.clone() }).collect(),
            cursor: p.history_index(),
            versions: p
                .versions
                .iter()
                .map(|v| Version { name: v.name.clone(), created: v.created.clone(), auto: v.auto, current: *v.settings == *p.develop })
                .collect(),
        });
        self.0 = Some(data.clone());
        Some(data)
    }
}

pub fn variant(s: &Session, key: Stamp, index: usize) -> Option<Arc<DevelopSettings>> {
    let id = photos::resolve(s, key.photo).ok()?;
    if key != stamp(s, id) {
        return None;
    }
    Some(s.catalog.photo(id)?.versions.get(index)?.settings.clone())
}
pub fn command(s: &Session, key: Stamp, action: Action<'_>) -> Result<Command, String> {
    let id = photos::resolve(s, key.photo)?;
    if s.active() != Some(id) || stamp(s, id) != key {
        return Err("The editing target has changed".into());
    }
    Ok(match action {
        Action::Create(Some(name)) => ("version.create", json!({"name":name})),
        Action::Create(None) => ("version.create", json!({})),
        Action::Update(index) => ("version.update", json!({"index":index})),
        Action::RestoreVersion(index) => ("version.restore", json!({"index":index})),
        Action::Delete(index) => ("version.delete", json!({"index":index})),
        Action::Clear => ("history.clear", json!({})),
        Action::Restore(index) => ("history.restore", json!({"index":index})),
        Action::Earlier(index) => ("history.restoreEarlier", json!({"index":index})),
        Action::BeforeStep(index) => ("beforeAfter.setBefore", json!({"source":"history","index":index})),
        Action::BeforeVersion(index) => {
            let version = s.catalog.photo(id).and_then(|p| p.versions.get(index)).ok_or("No such version")?;
            ("beforeAfter.setBefore", json!({"source":"version","name":version.name}))
        }
        Action::Copy { index, history } => {
            let k = if history { "historyIndex" } else { "versionIndex" };
            ("photo.virtualCopy", json!({"id":id,(k):index}))
        }
    })
}

pub fn profile(action: ProfileAction<'_>) -> Command {
    match action {
        ProfileAction::Favorite(id) => ("profile.favorite", json!({"id":id})),
        ProfileAction::Apply(id, Some(amount)) => ("develop.profile", json!({"id":id,"amount":amount})),
        ProfileAction::Apply(id, None) => ("develop.profile", json!({"id":id})),
    }
}
pub fn profiles(s: &Session) -> Vec<Profiles> {
    let mut sections = Vec::new();
    let favorites: Vec<_> = s
        .profile_favorites
        .iter()
        .filter_map(|id| s.profile_info(id).map(|(name, group)| (id.clone(), name.to_string(), group.to_string())))
        .collect();
    if !favorites.is_empty() {
        sections.push(Profiles { title: "Favorites".into(), tag: "fav", imported: false, entries: favorites });
    }
    for group in s.profile_groups_for_active() {
        let entries =
            rendering_profiles().filter(|p| p.group == group).map(|p| (p.id.to_string(), p.name.to_string(), p.group.to_string())).collect();
        sections.push(Profiles { title: group.to_string(), tag: "", imported: false, entries });
    }
    for p in s.imported_profiles() {
        if let Some(section) = sections.iter_mut().find(|g| g.imported && g.title == p.2) {
            section.entries.push(p);
        } else {
            sections.push(Profiles { title: p.2.clone(), tag: "", imported: true, entries: vec![p] });
        }
    }
    sections
}

#[derive(Default)]
pub struct PresetCache(Option<Arc<lightcraft_workspace_api::saved::PresetMenu>>);
impl PresetCache {
    pub fn read(&mut self, s: &Session) -> Arc<lightcraft_workspace_api::saved::PresetMenu> {
        let library = s.library_generation();
        let generation = s.presets.generation();
        if let Some(list) = &self.0
            && list.library == library
            && list.generation == generation
        {
            return list.clone();
        }
        let entries = s
            .presets
            .iter()
            .map(|p| lightcraft_workspace_api::saved::PresetOption {
                id: p.id.clone(),
                name: p.name.clone(),
                group: p.group.clone(),
                builtin: p.builtin,
            })
            .collect();
        let list = Arc::new(lightcraft_workspace_api::saved::PresetMenu { library, generation, entries });
        self.0 = Some(list.clone());
        list
    }
}
