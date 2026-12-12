//! Prepare an editable luminance range without creating a mask or history entry.
use crate::{
    Session,
    media::{SourceLevel, SourceRef, source_identity},
};
use lightcraft_catalog::PhotoId;
use lightcraft_develop::DevelopSettings;
use lightcraft_pipeline::{SourceInfo, auto::HighlightAnalysis};
use serde_json::{Value, json};
use std::sync::Arc;

pub struct HighlightJob {
    source: SourceRef,
    settings: Arc<DevelopSettings>,
    info: SourceInfo,
    stamp: Stamp,
}

struct Stamp {
    photo: PhotoId,
    library: u64,
    revision: u64,
    source: lightcraft_preview::Hash128,
    settings: u64,
}

pub struct HighlightPreview {
    pub analysis: HighlightAnalysis,
    stamp: Stamp,
}

impl HighlightJob {
    pub fn prepare(s: &mut Session) -> Result<Self, String> {
        let id = s.active().ok_or("No active photo")?;
        let photo = s.catalog.photo(id).ok_or("No active photo")?;
        let settings = photo.develop.clone();
        let source = s.media.source_ref(photo, SourceLevel::for_analysis(photo, &settings));
        let stamp = Stamp {
            photo: id,
            library: s.library_generation(),
            revision: s.catalog.revision,
            source: source_identity(photo),
            settings: settings.hash64(),
        };
        Ok(Self { source, settings, info: s.source_info(id), stamp })
    }

    pub fn read(self) -> Result<HighlightPreview, String> {
        let image = self.source.load_source()?;
        let info = image.info_or(self.info);
        let analysis = lightcraft_pipeline::auto::highlight_analysis(&image.image, &info, &self.settings)
            .ok_or("No distinct highlights in this crop. Try a manual luminance range.")?;
        Ok(HighlightPreview { analysis, stamp: self.stamp })
    }
}

impl HighlightPreview {
    pub fn current(&self, s: &Session) -> bool {
        let stamp = &self.stamp;
        s.active() == Some(stamp.photo)
            && s.library_generation() == stamp.library
            && s.catalog.revision == stamp.revision
            && s.catalog.photo(stamp.photo).is_some_and(|p| source_identity(p) == stamp.source && p.develop.hash64() == stamp.settings)
    }
}

pub(super) fn preview(s: &mut Session, p: &Value) -> crate::Result<Value> {
    let mut sample = HighlightJob::prepare(s).and_then(HighlightJob::read).map_err(crate::EngineError::Other)?;
    let a = &mut sample.analysis;
    for (key, v) in [("lo", &mut a.lo), ("loFeather", &mut a.feather)] {
        if let Some(input) = p.get(key) {
            *v = input
                .as_f64()
                .filter(|x| (0.0..=1.0).contains(x))
                .ok_or_else(|| crate::cmd::bad("mask.previewHighlights", format!("{key} must be in 0..1")))?;
        }
    }
    let (coverage, image) = a.preview(a.lo, a.feather);
    Ok(json!({"photo":sample.stamp.photo,"coverage":coverage,"shape":a.shape(),
        "preview":{"width":image.width,"height":image.height,"alpha":image.data}}))
}
