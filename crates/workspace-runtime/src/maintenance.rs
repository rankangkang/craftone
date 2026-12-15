//! Detached library reads. The command that consumes a plan must still own
//! the same library. A failed or abandoned read never yields a partial relink.
use crate::worker::Work;
use lightcraft_engine::{
    Session,
    activity::TaskHandle,
    availability::ExistsProbe,
    catalog::PhotoId,
    cmd::{lens_refresh, missing, recheck},
    lens_profiles,
    media::{FileProbe, ProbeInfo},
};
use serde_json::Value;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub type LensKey = (u64, u64, u64);
pub fn lens_key(s: &Session) -> LensKey {
    (s.library_generation(), lens_profiles::generation(), lens_profiles::replacements())
}

type Probes<T> = Vec<(T, Result<ProbeInfo, String>)>;
type Files = Vec<(PhotoId, String)>;

pub enum Check {
    Raw(FileProbe, Vec<recheck::Stale>),
    Lenses(LensKey, FileProbe, Vec<lens_refresh::Missing>),
    Find(missing::FindSnapshot, String),
    Missing(Files, ExistsProbe, Arc<AtomicBool>),
}
pub(crate) enum Checked {
    Raw(Probes<recheck::Stale>),
    Lenses(LensKey, Probes<lens_refresh::Missing>),
    Find(Result<missing::FindPlan, String>),
    Missing(u64, Result<Option<Files>, String>),
}
pub enum Report {
    Raw(Result<usize, String>),
    Lenses(Option<Result<usize, String>>),
    Find(Result<missing::FindPlan, String>),
    Missing { library: u64, snapshot: u64, complete: bool, result: Result<Value, String> },
}

impl Check {
    pub fn raw(s: &Session) -> Option<Work> {
        let probe = recheck::file_probe(s)?;
        let stale = recheck::stale(&s.catalog, false);
        (!stale.is_empty()).then_some(Work::Check(Self::Raw(probe, stale)))
    }
    pub fn lenses(s: &Session, key: LensKey, ids: Option<&[PhotoId]>, again: bool) -> Option<Work> {
        let probe = recheck::file_probe(s)?;
        let db = lens_profiles::database()?;
        let listed = lens_refresh::missing(&s.catalog, &db, ids, again);
        (!listed.is_empty()).then_some(Work::Check(Self::Lenses(key, probe, listed)))
    }
    pub fn find(s: &Session, folder: String, within: Option<&str>) -> Work {
        let mut candidates = missing::find_candidates(s);
        if let Some(within) = within {
            candidates.retain(|c| lightcraft_engine::catalog::query::folder_within(&c.path, within));
        }
        Work::Check(Self::Find(candidates, folder))
    }
    pub fn missing(s: &Session) -> Work {
        Work::Check(Self::Missing(missing::checked(&s.catalog), s.media.availability.probe(), Default::default()))
    }
    pub(crate) fn run(self, task: TaskHandle) -> Checked {
        match self {
            Self::Raw(probe, items) => Checked::Raw(recheck::probe(&probe, items)),
            Self::Lenses(key, probe, items) => Checked::Lenses(key, lens_refresh::probe(&probe, items)),
            Self::Find(candidates, folder) => Checked::Find(missing::plan_find_missing(&candidates, &folder)),
            Self::Missing(files, exists, flag) => {
                let total = files.len() as u64;
                let snapshot = missing::fingerprint_of_checked(&files);
                task.progress(0, total);
                Checked::Missing(
                    snapshot,
                    lightcraft_engine::guard::catch("Missing Photos", || {
                        missing::sweep(files, |f| exists(f), || flag.load(Ordering::Relaxed), |done| task.progress(done as u64, total))
                    }),
                )
            }
        }
    }
}
impl Checked {
    pub(crate) fn finish(self, s: &mut Session, library: u64) -> Option<Report> {
        let stale = library != s.library_generation();
        Some(match self {
            Self::Raw(items) if !stale => Report::Raw(recheck::apply(s, items).map(|r| r.cleared.len()).map_err(|e| e.to_string())),
            Self::Raw(_) => return None,
            Self::Lenses(key, items) => {
                Report::Lenses((lens_key(s) == key).then(|| lens_refresh::apply(s, items).map(|ids| ids.len()).map_err(|e| e.to_string())))
            }
            Self::Find(plan) => {
                Report::Find(if stale { Err("Find Missing Photos: another library was opened before the search ended".into()) } else { plan })
            }
            Self::Missing(snapshot, checked) => {
                let (result, complete) = match checked {
                    _ if stale => (Err("Missing Photos: another library was opened before the check ended".into()), false),
                    Err(e) => (Err(e), false),
                    Ok(None) => (Err("Missing Photos: the check was stopped".into()), false),
                    Ok(Some(gone)) if missing::fingerprint(&s.catalog) == snapshot => (Ok(missing::missing_json(gone)), true),
                    Ok(Some(gone)) => (Ok(missing::missing_json(missing::still_missing(&s.catalog, gone))), false),
                };
                Report::Missing { library, snapshot, complete, result }
            }
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub struct Listing {
    pub folder: String,
    pub files: Result<Vec<(String, u64)>, String>,
}
#[cfg(not(target_arch = "wasm32"))]
impl Listing {
    pub fn import(self, s: &mut Session) -> Option<crate::intake::ImportTask> {
        if s.import_defaults.auto_folder.as_ref() != Some(&self.folder) {
            return None;
        }
        let reply = s.execute("library.autoImportScan", &serde_json::json!({"listing":self.files.ok()?,"start":false})).ok()?;
        let mut params = reply.get("import")?.clone();
        let paths = params.as_object_mut()?.remove("paths")?;
        let paths = paths.as_array()?.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect();
        Some(crate::intake::ImportTask::new(s, paths, params, s.undo.len(), false).auto())
    }
}
