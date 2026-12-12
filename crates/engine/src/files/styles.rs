//! Map capture metadata to our style IDs. Never guess from the color of the scene.
use lightcraft_meta::CaptureMode;

pub(super) fn identify(bytes: &[u8], make: &str) -> Option<&'static str> {
    let id = match lightcraft_meta::capture_mode(bytes, make)? {
        CaptureMode::Sony(code) => sony(&code)?,
        CaptureMode::Fujifilm { mode, saturation } => fuji(mode, saturation)?,
    };
    crate::pipeline::profiles::camera::find(id).map(|s| s.id)
}

fn sony(code: &str) -> Option<&'static str> {
    Some(match code.trim() {
        "ST" | "Standard" => "lc.camera.s.st",
        "PT" | "Portrait" => "lc.camera.s.pt",
        "NT" | "Neutral" => "lc.camera.s.nt",
        "VV" | "Vivid" => "lc.camera.s.vv",
        "VV2" => "lc.camera.s.vv2",
        "FL" => "lc.camera.s.fl",
        "IN" => "lc.camera.s.in",
        "SH" => "lc.camera.s.sh",
        "BW" => "lc.camera.s.bw",
        "SE" | "Sepia" => "lc.camera.s.se",
        _ => return None,
    })
}

fn fuji(mode: Option<u64>, saturation: Option<u64>) -> Option<&'static str> {
    // A monochrome filter is more specific than the base film-mode tag.
    match saturation {
        Some(0x300) => Some("lc.camera.f.gray"),
        Some(0x301) => Some("lc.camera.f.gray.red"),
        Some(0x302) => Some("lc.camera.f.gray.yellow"),
        Some(0x303) => Some("lc.camera.f.gray.green"),
        Some(0x310) => Some("lc.camera.f.toned"),
        Some(0x500) => Some("lc.camera.f.ink"),
        Some(0x501) => Some("lc.camera.f.ink.red"),
        Some(0x502) => Some("lc.camera.f.ink.yellow"),
        Some(0x503) => Some("lc.camera.f.ink.green"),
        _ => Some(match mode? {
            0 => "lc.camera.f.normal",
            0x120 => "lc.camera.f.soft",
            0x200 | 0x400 => "lc.camera.f.slide",
            0x500 => "lc.camera.f.studio",
            0x501 => "lc.camera.f.portrait",
            0x600 => "lc.camera.f.documentary",
            0x700 => "lc.camera.f.cinema",
            0x800 => "lc.camera.f.negative",
            0x900 => "lc.camera.f.silver",
            0xa00 => "lc.camera.f.amber",
            0xb00 => "lc.camera.f.clean",
            _ => return None,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_tiff::{ByteOrder, IfdBuilder, TiffWriter, Value, tags};
    fn tiff(make: &str, note: Vec<u8>) -> Vec<u8> {
        let mut exif = IfdBuilder::new();
        exif.set(tags::MAKER_NOTE, Value::Undefined(note));
        let mut root = IfdBuilder::new();
        root.set(tags::MAKE, Value::Ascii(make.into()));
        root.set_child(tags::EXIF_IFD, exif);
        TiffWriter::new(ByteOrder::Little, false).write(&[root]).unwrap()
    }
    fn record(note: &mut Vec<u8>, tag: u16, ty: u16, count: u32, inline: [u8; 4]) {
        note.extend_from_slice(&tag.to_le_bytes());
        note.extend_from_slice(&ty.to_le_bytes());
        note.extend_from_slice(&count.to_le_bytes());
        note.extend_from_slice(&inline);
    }
    #[test]
    fn camera_style_reads_both_types_of_notes_and_prefers_a_monochrome_filter() {
        let mut f = b"FUJIFILM\x0c\0\0\0\x02\0".to_vec();
        record(&mut f, 0x1003, 3, 1, [1, 5, 0, 0]);
        record(&mut f, 0x1401, 3, 1, [0, 0, 0, 0]);
        f.extend_from_slice(&[0; 4]);
        let bytes = tiff("FUJIFILM", f);
        assert_eq!(identify(&bytes, "FUJIFILM"), Some("lc.camera.f.ink.red"));
        assert!(identify(&bytes, "SONY").is_none());
        let mut s = b"SONY DSC \0\0\0\x01\0".to_vec();
        record(&mut s, 0xb020, 2, 4, *b"VV2\0");
        s.extend_from_slice(&[0; 4]);
        let bytes = tiff("SONY", s);
        assert_eq!(identify(&bytes, "SONY"), Some("lc.camera.s.vv2"));
        assert!(identify(&bytes[..bytes.len() / 2], "SONY").is_none());
        let image = lightcraft_raster::Rgba8 { width: 12, height: 8, data: vec![[40, 90, 180, 255]; 96] };
        let png = lightcraft_codecs::encode_png(
            &lightcraft_codecs::EncodeImage::rgba8(&image),
            &lightcraft_codecs::EncodeMeta { exif: Some(&bytes), ..Default::default() },
        )
        .unwrap();
        let info = crate::files::probe_bytes("capture.png", &png).unwrap();
        assert_eq!(info.meta.camera_style.as_deref(), Some("lc.camera.s.vv2"));
    }
}
