//! A fresh sibling folder per run. Publish completed frames one by one, so
//! cancellation and a full volume leave earlier PNGs usable.
use super::{Frame, err, render_preview};
use lightcraft_catalog::{OpenedFolder, safe_file};
use lightcraft_codecs::{EncodeImage, EncodeMeta, encode_png};
use std::path::Path;

pub(super) struct Sequence {
    folder: OpenedFolder,
    pub written: usize,
}

impl Sequence {
    pub fn create(first: &str) -> Result<Self, String> {
        let first = Path::new(first);
        let stem = first.file_stem().ok_or("Missing source filename")?.to_string_lossy();
        for n in 1..=10_000 {
            let extra = if n == 1 { String::new() } else { format!("-{n}") };
            let path = first.with_file_name(format!("{stem}-Trails{extra}"));
            match std::fs::create_dir(&path) {
                Ok(()) => return Ok(Self { folder: OpenedFolder::at(&path).map_err(err)?, written: 0 }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("Cannot create {}: {e}", path.display())),
            }
        }
        Err("No free folder for trail images".into())
    }

    pub fn path(&self) -> &Path {
        self.folder.path()
    }

    pub fn push(&mut self, f: &Frame) -> Result<(), String> {
        // Use the same color model, lens opcodes and orientation as the master.
        // Automatic edits would vary from frame to frame, so use neutral settings.
        let mut color = f.color.clone();
        if let Some(wb) = f.wb_multipliers {
            color.set_as_shot_multipliers(wb);
        }
        let data = lightcraft_merge::write_linear_dng(
            &f.image,
            &color,
            f.orientation,
            &f.metadata,
            f.baseline_exposure,
            lightcraft_merge::DngSamples::Half,
            &f.lens,
        )
        .map_err(err)?;
        let img = render_preview(&data, f.width().max(f.height()), false, None, None)?;
        let png = encode_png(&EncodeImage::rgba8(&img), &EncodeMeta::default()).map_err(err)?;
        self.folder.check().map_err(err)?;
        let path = self.path().join(format!("Trail-{:04}.png", self.written + 1));
        safe_file::write_new(&path, &png).map_err(err)?;
        self.written += 1;
        Ok(())
    }
}
