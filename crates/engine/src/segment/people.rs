//! Person detections belong to one inference, photo, and library. A candidate
//! number is never a durable identifier for a person across photos.
use super::{PhotoId, SegMask, Session};
#[cfg(feature = "sam")]
use super::{Tag, WAIT, worker};
use lightcraft_pipeline::masks::MatteKind;

pub struct Candidate {
    pub bounds: [f64; 4],
    pub seg: SegMask,
}

pub struct People {
    pub batch: String,
    pub candidates: Vec<Candidate>,
    pub source: &'static str,
    pub pending: bool,
    key: u64,
    library: u64,
    photo: PhotoId,
}

impl Candidate {
    fn new(seg: SegMask) -> Option<Self> {
        let side = seg.side as usize;
        let mut r = [side, side, 0, 0];
        for (i, v) in seg.logits()?.into_iter().enumerate() {
            if v > 0. {
                let (x, y) = (i % side, i / side);
                r = [r[0].min(x), r[1].min(y), r[2].max(x + 1), r[3].max(y + 1)];
            }
        }
        (r[0] < r[2]).then(|| Self { bounds: r.map(|v| v as f64 / side as f64), seg })
    }
}

impl Session {
    pub(crate) fn people_source(&mut self, id: PhotoId) -> crate::Result<lightcraft_pipeline::SourceInfo> {
        use crate::media::SourceLevel;
        let mut info = self.source_info(id);
        if info.raw && info.mattes.is_none() && !self.media.has_source(id, SourceLevel::Preview) {
            self.source_now(id, SourceLevel::Preview).map_err(crate::EngineError::Other)?;
            info = self.source_info(id);
        }
        Ok(info)
    }

    pub fn people_candidates(&self) -> Option<&People> {
        let list = self.segmenter.people.as_ref()?;
        (self.active() == Some(list.photo) && self.library_generation() == list.library && self.segment_key(list.photo)?.0 == list.key)
            .then_some(list)
    }

    pub(crate) fn dismiss_people(&mut self) {
        self.segmenter.people = None;
    }

    pub(crate) fn find_people(&mut self) -> crate::Result<()> {
        let other = |s: &str| crate::EngineError::Other(s.to_owned());
        let id = self.active().ok_or_else(|| other("No active photo"))?;
        let info = self.people_source(id)?;
        let (key, d) = self.segment_key(id).ok_or_else(|| other("No active photo"))?;
        self.dismiss_people();
        let mut masks = Vec::new();
        if let Some(mattes) = info.mattes {
            let people: Vec<_> = mattes.iter().filter(|(k, _)| *k == MatteKind::Person).collect();
            // One embedded union can contain several people. Do not call it an instance.
            if people.len() > 32 {
                return Err(other("More than 32 people detected. Use a smaller selection."));
            }
            if people.len() > 1 {
                for (_, plane) in people {
                    let mut m = lightcraft_pipeline::masks::Mattes::default();
                    m.push(MatteKind::Person, plane.clone());
                    if let Some(seg) = m.people_selection(d.orientation) {
                        masks.push(seg);
                    }
                }
            }
        }
        let embedded = masks.len() > 1;
        if !embedded {
            if self.segmenter.remote_endpoint().is_some() {
                return Err(other("Individual people require the local model. The remote worker only returns one selection."));
            }
            self.segmenter.require_model()?;
        }
        self.segmenter.people_serial = self.segmenter.people_serial.wrapping_add(1);
        let batch = format!("{:016x}-{:016x}", key, self.segmenter.people_serial);
        self.segmenter.people = Some(People {
            batch: batch.clone(),
            candidates: vec![],
            source: if embedded { "embedded" } else { "model" },
            pending: true,
            key,
            photo: id,
            library: self.library_generation(),
        });
        let result = if embedded { self.receive_people(&batch, Ok(masks)) } else { self.infer_people(id, &batch) };
        if let Err(e) = result {
            self.dismiss_people();
            return Err(crate::EngineError::Other(e));
        }
        Ok(())
    }

    fn infer_people(&mut self, id: PhotoId, batch: &str) -> Result<(), String> {
        #[cfg(feature = "sam")]
        {
            let tag = Tag::People { batch: batch.to_owned(), masks: vec![] };
            if self.segmenter.background {
                return self.segment_queue(id, worker::Kind::People, tag, None);
            }
            let (tx, rx) = std::sync::mpsc::channel();
            let job = self.segment_job(id, worker::Kind::People, tag, tx, None)?;
            self.segmenter.worker.submit(job)?;
            let o = rx.recv_timeout(WAIT).map_err(|_| "People detection timed out")?;
            self.segmenter.messages.extend(o.notice);
            let Tag::People { masks, .. } = o.tag else { return Err("Missing people result".into()) };
            self.receive_people(batch, o.result.map(|_| masks))
        }
        #[cfg(not(feature = "sam"))]
        {
            let _ = (id, batch);
            Err("People detection needs a model or separate person mattes.".into())
        }
    }

    pub(super) fn receive_people(&mut self, batch: &str, result: Result<Vec<SegMask>, String>) -> Result<(), String> {
        if self.segmenter.people.as_ref().is_none_or(|l| l.batch != batch) {
            return Ok(());
        }
        if self.people_candidates().is_none() {
            self.dismiss_people();
            return Err("Photo changed before detection finished. Find people again.".into());
        }
        let Some(mut list) = self.segmenter.people.take() else { return Ok(()) };
        let masks = result?;
        if masks.len() > 32 {
            return Err("More than 32 people detected. Use a smaller selection.".into());
        }
        let mut items: Vec<_> = masks.into_iter().filter_map(Candidate::new).collect();
        items.sort_by(|a, b| a.bounds[0].total_cmp(&b.bounds[0]).then_with(|| a.bounds[1].total_cmp(&b.bounds[1])));
        items.dedup_by(|a, b| a.seg == b.seg);
        if items.is_empty() {
            return Err("No people found in this photo.".into());
        }
        list.candidates = items;
        list.pending = false;
        self.segmenter.people = Some(list);
        Ok(())
    }
}
