//! Read recorded capture modes from bounded Exif maker notes.
use craft_tiff::{
    ParseOptions, Tiff,
    makernote::{MakerNoteKind, parse_makernote},
    tags,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureMode {
    Sony(String),
    Fujifilm { mode: Option<u64>, saturation: Option<u64> },
}

/// Camera-specific capture fields only. Keep rendering decisions in the application.
pub fn capture_mode(bytes: &[u8], make: &str) -> Option<CaptureMode> {
    let make = make.trim();
    if !make.eq_ignore_ascii_case("SONY") && !make.eq_ignore_ascii_case("FUJIFILM") {
        return None;
    }
    let embedded;
    let data = if Tiff::sniff(bytes).is_some() {
        bytes
    } else {
        embedded = crate::embedded(bytes).exif?;
        crate::strip_exif_header(&embedded)
    };
    let opts = ParseOptions { max_ifds: 32, max_entries_total: 8192, value_budget: Some(8 << 20), ..Default::default() };
    let tiff = Tiff::parse_with(data, &opts).ok()?;
    let entry = tiff.exif()?.get(tags::MAKER_NOTE)?;
    let len = entry.value.as_bytes()?.len();
    if !(6..=4 * 1024 * 1024).contains(&len) {
        return None;
    }
    let note = parse_makernote(data, entry.offset, len as u64, tiff.order, make)?;
    match note.kind {
        MakerNoteKind::Sony | MakerNoteKind::Plain if make.eq_ignore_ascii_case("SONY") => Some(CaptureMode::Sony(note.ifd.string(0xb020)?)),
        MakerNoteKind::Fujifilm if make.eq_ignore_ascii_case("FUJIFILM") => {
            Some(CaptureMode::Fujifilm { mode: note.ifd.u64(0x1401), saturation: note.ifd.u64(0x1003) })
        }
        _ => None,
    }
}
