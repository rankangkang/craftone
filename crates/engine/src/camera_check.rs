//! Batch diagnostics for RAW decoder support. The report is constructed from a small
//! allowlist of structural facts. Never return decoder text or arbitrary strings from the file.
use crate::{Session, activity::TaskHandle, merge::ByteReader};
use lightcraft_catalog::{PhotoId, Source};
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};

pub struct Check {
    files: Vec<String>,
    read: ByteReader,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Decoded,
    PreviewOnly,
    Unreadable,
    Unrecognized,
    DecodeFailed,
    InvalidSamples,
    Inconsistent,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub position: usize,
    pub outcome: Outcome,
    pub format: Option<String>,
    pub dimensions: Option<[usize; 2]>,
    pub bits: Option<u32>,
    pub camera_group: Option<usize>,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub total: usize,
    pub decoded: usize,
    pub preview_only: usize,
    pub failed: usize,
    pub cancelled: bool,
    pub rows: Vec<Row>,
}

impl Check {
    /// Use the host's byte reader where provided, retaining the host's storage boundaries.
    pub fn selected(s: &Session, ids: &[PhotoId]) -> Result<Self, String> {
        let mut files = Vec::new();
        for &id in ids {
            let p = s.catalog.photo(id).ok_or("Unknown photo")?;
            let Source::File { path } = &p.source else { return Err("Select file originals only".into()) };
            files.push(path.clone());
        }
        if files.is_empty() {
            return Err("Choose photos backed by files".into());
        }
        let mut check = Self::new(files);
        if let Some(read) = &s.media.file_bytes {
            check.read = read.clone();
        } else if s.media.file_loader.is_none() {
            return Err("Original file access is unavailable here".into());
        }
        Ok(check)
    }

    /// Command-line input may include files the library could not import.
    pub fn new(files: Vec<String>) -> Self {
        let mut seen = HashSet::new();
        let files = files.into_iter().filter(|p| seen.insert(p.clone())).collect();
        let read: ByteReader =
            std::sync::Arc::new(|p| crate::read_file::read_regular(p, crate::read_file::MAX_MEDIA_BYTES).map_err(|_| "read failed".into()));
        Self { files, read }
    }

    pub fn run(self, task: &TaskHandle) -> Report {
        let mut models = BTreeMap::new();
        let total = self.files.len();
        let mut rows = Vec::new();
        task.progress(0, total as u64);
        for (i, path) in self.files.iter().enumerate() {
            if task.is_cancelled() {
                break;
            }
            let mut row = Row { position: i + 1, outcome: Outcome::Unreadable, format: None, dimensions: None, bits: None, camera_group: None };
            if let Ok(bytes) = (self.read)(path) {
                if task.is_cancelled() {
                    break;
                }
                row.outcome = diagnose(&bytes, &mut row, &mut models);
            }
            rows.push(row);
            task.progress(rows.len() as u64, total as u64);
        }
        let decoded = rows.iter().filter(|r| r.outcome == Outcome::Decoded).count();
        let preview_only = rows.iter().filter(|r| r.outcome == Outcome::PreviewOnly).count();
        Report { total, decoded, preview_only, failed: rows.len() - decoded - preview_only, cancelled: rows.len() != total, rows }
    }
}

fn diagnose(bytes: &[u8], row: &mut Row, models: &mut BTreeMap<(String, String), usize>) -> Outcome {
    let Some(format) = lightcraft_raw::probe(bytes) else { return Outcome::Unrecognized };
    row.format = Some(format!("{format:?}"));
    let header = lightcraft_raw::probe_info(bytes);
    let Ok(raw) = lightcraft_raw::decode(bytes) else {
        return if crate::files::embedded_preview_srgb(bytes, 128).is_some() { Outcome::PreviewOnly } else { Outcome::DecodeFailed };
    };
    if raw.validate().is_err() {
        return Outcome::InvalidSamples;
    }
    row.dimensions = Some([raw.width, raw.height]);
    row.bits = Some(raw.bits);
    if let Some(model) = raw.metadata.model.as_deref().filter(|name| !name.trim().is_empty()) {
        let key = (raw.metadata.make.clone().unwrap_or_default(), model.to_owned());
        let next = models.len() + 1;
        row.camera_group = Some(*models.entry(key).or_insert(next));
    }
    let Ok(info) = header else { return Outcome::Inconsistent };
    if info.width != raw.width
        || info.height != raw.height
        || info.cpp != raw.cpp
        || info.bits != raw.bits
        || info.format != raw.format
        || format != raw.format
        || info.cfa != raw.cfa
        || info.orientation != raw.orientation
        || info.active_area != raw.active_area
        || info.crop != raw.crop
    {
        return Outcome::Inconsistent;
    }
    Outcome::Decoded
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::Cancel;
    use lightcraft_catalog::{MediaKind, Op, Photo};
    use serde_json::json;

    #[test]
    fn camera_check_distinguishes_previews_and_redacts_errors_and_metadata() {
        let mut s = Session::new();
        let mut ids = Vec::new();
        for path in ["private/a.dng", "private/b.cr3", "private/missing", "private/a.dng", "private/bad"] {
            let id = s.catalog.alloc_photo_id();
            let mut p = Photo::new(id, Source::File { path: path.into() }, path, "RAW", 32, 24, "2026-01-01");
            p.kind = MediaKind::Raw;
            s.catalog.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
            ids.push(id);
        }
        s.media.file_bytes = Some(std::sync::Arc::new(|path| match path {
            "private/a.dng" => Ok(crate::tests_xmp::synthetic_dng_with(
                None,
                lightcraft_meta::Metadata {
                    make: Some("private maker".into()),
                    model: Some("private model".into()),
                    serial_number: Some("private serial".into()),
                    ..Default::default()
                },
            )),
            "private/b.cr3" => Ok(crate::files::tests::cr3_with_preview(48, 32)),
            "private/bad" => Ok(vec![0; 9]),
            _ => Err(format!("private error {path}")),
        }));
        let response = s.execute("camera.check", &json!({"ids":ids})).unwrap();
        assert!(!response.to_string().contains("private"));
        let report: Report = serde_json::from_value(response).unwrap();
        let outcomes = report.rows.iter().map(|r| r.outcome).collect::<Vec<_>>();
        assert_eq!(outcomes, [Outcome::Decoded, Outcome::PreviewOnly, Outcome::Unreadable, Outcome::Unrecognized]);
        assert_eq!(report.total, report.decoded + report.preview_only + report.failed);
        assert!(!report.cancelled);
    }

    #[test]
    fn camera_check_cancellation_counts_only_examined_files() {
        let s = Session::new();
        let guard = s.activity.start("cameraCheck", "Camera check", Cancel::Yes);
        let flag = guard.cancel_flag().unwrap();
        let mut plan = Check::new(vec!["a".into(), "b".into()]);
        plan.read = std::sync::Arc::new(move |_| {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
            Err("unreadable".into())
        });
        let report = plan.run(&guard.handle());
        assert!(report.cancelled && report.failed < report.total);
        assert_eq!(report.failed, report.rows.len());
    }
}
