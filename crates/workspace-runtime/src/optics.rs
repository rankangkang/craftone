//! Optics snapshots, lens-profile reads and registered-command adaptation.
use std::{
    collections::HashSet,
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
};

use lightcraft_engine::{
    Session,
    catalog::{Photo, PhotoId},
    cmd::lens_refresh::{self, NoProfile},
    develop::{DevelopSettings, LensSource},
    lens_profiles, lensfun_download,
};
use lightcraft_workspace_api::{
    PhotoRef,
    optics::{Action, LensInfo, LensPicker, LensReadout, Optics, Tool},
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

const LENS: [&str; 2] = ["optics.profileDistortion", "optics.profileVignetting"];
const OPTICS: [&str; 3] = ["optics.distortion", "optics.vignetting", "optics.vignettingMidpoint"];
const DEFRINGE: [&str; 6] = [
    "optics.defringePurple",
    "optics.defringePurpleHueLo",
    "optics.defringePurpleHueHi",
    "optics.defringeGreen",
    "optics.defringeGreenHueLo",
    "optics.defringeGreenHueHi",
];
const LATERAL: [&str; 2] = ["optics.caRed", "optics.caBlue"];

#[derive(Clone)]
struct DbName {
    camera: String,
    lens: String,
    generation: u64,
    name: Option<String>,
}

#[derive(Clone)]
struct ProfileChoices {
    photo: PhotoRef,
    make: String,
    camera: String,
    generation: u64,
    names: Arc<[String]>,
}

struct Snapshot {
    stamp: lightcraft_workspace_api::saved::Stamp,
    settings: Arc<DevelopSettings>,
    generation: u64,
    lens_state: u8,
    view: Arc<Optics>,
}

/// Bounded read cache for one optics section, lens-profile choices and database naming.
#[derive(Default)]
pub struct Cache {
    snapshot: Option<Snapshot>,
    choices: Option<ProfileChoices>,
    db_name: Option<DbName>,
}

impl Cache {
    pub fn read(&mut self, s: &Session, id: PhotoId) -> Option<Arc<Optics>> {
        let settings = s.develop_of(id)?;
        let stamp = crate::saved::stamp(s, id);
        let generation = lens_profiles::generation();
        let lens_state = lens_state(s);
        if let Some(old) = &self.snapshot
            && old.stamp == stamp
            && old.generation == generation
            && old.lens_state == lens_state
            && Arc::ptr_eq(&old.settings, &settings)
        {
            return Some(old.view.clone());
        }
        let photo = s.catalog.photo(id)?;
        let photo_ref = stamp.photo;
        let generate = settings.optics.lens_profile;
        let mut profile = Vec::new();
        if generate {
            let has_lens = photo.embedded_lens.is_some();
            for &key in &LENS {
                if let Some(row) = crate::edit::scalar(&settings, key, has_lens) {
                    profile.push(row);
                }
            }
        }
        let mut manual = Vec::new();
        for &key in &OPTICS {
            let enabled = key != "optics.vignettingMidpoint" || settings.optics.vignetting != 0.0;
            if let Some(row) = crate::edit::scalar(&settings, key, enabled) {
                manual.push(row);
            }
        }
        let mut defringe = Vec::new();
        for &key in &DEFRINGE {
            let enabled = match key {
                "optics.defringePurpleHueLo" | "optics.defringePurpleHueHi" => settings.optics.defringe_purple_amount > 0.0,
                "optics.defringeGreenHueLo" | "optics.defringeGreenHueHi" => settings.optics.defringe_green_amount > 0.0,
                _ => true,
            };
            if let Some(row) = crate::edit::scalar(&settings, key, enabled) {
                defringe.push(row);
            }
        }
        let mut lateral = Vec::new();
        for &key in &LATERAL {
            if let Some(row) = crate::edit::scalar(&settings, key, true) {
                lateral.push(row);
            }
        }
        let lens = generate.then(|| {
            let readout = readout_with(s, photo, &mut self.db_name);
            let picker = if photo.develops_raw() && lens_profiles::database().is_some() {
                self.profile_choices(photo_ref, photo, generation).map(|names| {
                    let current = photo
                        .embedded_lens
                        .as_ref()
                        .is_some_and(|embedded| embedded.source == LensSource::Chosen)
                        .then(|| photo.meta.lens.trim().to_owned())
                        .filter(|name| !name.is_empty());
                    LensPicker { key: picker_key(photo_ref, photo, generation), current, names }
                })
            } else {
                None
            };
            LensInfo { readout, picker }
        });
        let view = Arc::new(Optics {
            photo: photo_ref,
            remove_ca: settings.optics.remove_ca,
            lens_profile: generate,
            lens,
            profile,
            manual,
            defringe,
            lateral,
        });
        self.snapshot = Some(Snapshot { stamp, settings, generation, lens_state, view: view.clone() });
        Some(view)
    }

    fn profile_choices(&mut self, photo: PhotoRef, p: &Photo, generation: u64) -> Option<Arc<[String]>> {
        if let Some(old) = &self.choices
            && old.photo == photo
            && old.make == p.meta.make
            && old.camera == p.meta.camera
            && old.generation == generation
        {
            return Some(old.names.clone());
        }
        let db = lens_profiles::database()?;
        let names = Arc::<[String]>::from(lens_profiles::choices(&db, &p.meta.make, &p.meta.camera));
        self.choices = Some(ProfileChoices { photo, make: p.meta.make.clone(), camera: p.meta.camera.clone(), generation, names: names.clone() });
        Some(names)
    }

    pub fn invalidate(&mut self) {
        self.snapshot = None;
    }
}

fn lens_state(s: &Session) -> u8 {
    if s.lensfun.running() {
        1
    } else if matches!(s.lensfun.state(), lensfun_download::State::Failed(_)) {
        2
    } else {
        0
    }
}

fn picker_key(photo: PhotoRef, p: &Photo, generation: u64) -> u64 {
    let mut hash = DefaultHasher::new();
    (photo.library, photo.id, &p.meta.make, &p.meta.camera, generation).hash(&mut hash);
    hash.finish()
}

fn database_name(camera: &str, lens: &str, generation: u64, cache: &mut Option<DbName>) -> Option<String> {
    if let Some(old) = cache
        && old.camera == camera
        && old.lens == lens
        && old.generation == generation
    {
        return old.name.clone();
    }
    let name = lens_profiles::database().and_then(|db| lens_profiles::profile_name(&db, camera, lens));
    *cache = Some(DbName { camera: camera.to_owned(), lens: lens.to_owned(), generation, name: name.clone() });
    name
}

fn readout_with(s: &Session, p: &Photo, cache: &mut Option<DbName>) -> LensReadout {
    match p.embedded_lens.as_deref().map(|embedded| embedded.source) {
        Some(LensSource::File) => LensReadout::FromFile,
        Some(LensSource::Chosen) => LensReadout::Chosen(p.meta.lens.trim().to_owned()),
        Some(LensSource::Database) => {
            let name =
                database_name(&p.meta.camera, &p.meta.lens, lens_profiles::generation(), cache).unwrap_or_else(|| p.meta.lens.trim().to_owned());
            LensReadout::Database(name)
        }
        None => match lens_refresh::no_profile_reason(p) {
            Some(NoProfile::RenderedImage) => LensReadout::RenderedImage,
            Some(NoProfile::PreviewOnly) => LensReadout::PreviewOnly,
            Some(NoProfile::Video) => LensReadout::Video,
            _ if s.lensfun.running() => LensReadout::DownloadingDatabase,
            _ if matches!(s.lensfun.state(), lensfun_download::State::Failed(_)) && lens_profiles::database().is_none() => {
                LensReadout::DatabaseFailed
            }
            Some(NoProfile::NoLens) | None => LensReadout::NoLens,
            Some(NoProfile::NotFound(lens)) => LensReadout::NotFound(lens),
        },
    }
}

/// What the Optics panel says about a photo's lens profile.
pub fn readout(s: &Session, p: &Photo) -> LensReadout {
    readout_with(s, p, &mut None)
}

/// Photos that should be looked up again after Enable Lens Corrections is turned on.
pub fn look_up_ids(s: &Session, id: PhotoId) -> Vec<PhotoId> {
    let mut seen = HashSet::new();
    std::iter::once(id)
        .chain(s.selection.ids.iter().copied())
        .filter(|candidate| {
            seen.insert(*candidate) && s.catalog.photo(*candidate).is_some_and(|p| p.embedded_lens.is_none() && p.develop.optics.lens_profile)
        })
        .collect()
}

fn active_photo(s: &Session, photo: PhotoRef) -> Result<PhotoId, String> {
    let id = crate::photos::resolve(s, photo)?;
    if s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    Ok(id)
}

/// Map one Optics action to the existing registered command, or to the host for UI-only tools.
pub fn command(s: &Session, action: &Action) -> Result<Option<Command>, String> {
    match action {
        Action::SetRemoveCa { photo, value } => {
            let id = active_photo(s, *photo)?;
            let settings = s.develop_of(id).ok_or("The editing target has changed")?;
            if settings.optics.remove_ca == *value {
                return Ok(None);
            }
            Ok(Some(("develop.merge", json!({"settings":{"optics":{"remove_ca":value}},"label":"Remove CA"}))))
        }
        Action::SetLensProfile { photo, value } => {
            let id = active_photo(s, *photo)?;
            let settings = s.develop_of(id).ok_or("The editing target has changed")?;
            if settings.optics.lens_profile == *value {
                return Ok(None);
            }
            Ok(Some(("develop.merge", json!({"settings":{"optics":{"lens_profile":value}},"label":"Lens Corrections"}))))
        }
        Action::ChooseLens { photo, name } => {
            let id = active_photo(s, *photo)?;
            let name = name.trim();
            if name.is_empty() {
                return Err("Select a lens profile".into());
            }
            Ok(Some(("photo.chooseLensProfile", json!({"ids":[id.0],"lens":name}))))
        }
        Action::SetTool { .. } => Err("This optics request belongs to the host".into()),
    }
}

pub fn tool_name(tool: Tool) -> &'static str {
    match tool {
        Tool::SampleFringe => "tat:defringe",
    }
}

pub fn parse_tool(name: &str) -> Option<Tool> {
    (name == tool_name(Tool::SampleFringe)).then_some(Tool::SampleFringe)
}

/// Whether the host's current tool is this Optics tool.
pub fn is_tool(name: &str, tool: Tool) -> bool {
    name == tool_name(tool)
}

/// Controls whose translated labels the Optics view needs.
pub const CONTROL_IDS: [&str; 14] = [
    "optics.profileDistortion",
    "optics.profileVignetting",
    "optics.distortion",
    "optics.vignetting",
    "optics.vignettingMidpoint",
    "optics.aiDefringe",
    "optics.defringePurple",
    "optics.defringePurpleHueLo",
    "optics.defringePurpleHueHi",
    "optics.defringeGreen",
    "optics.defringeGreenHueLo",
    "optics.defringeGreenHueHi",
    "optics.caRed",
    "optics.caBlue",
];
