//! HEIF / HEIC (the iPhone and Mac photo format), read-only.
//!
//! Decoding lives in the optional `craft-heif` crate (heic-rs, a pure-Rust HEVC
//! still-picture decoder, plus a libheif-matching colour conversion), enabled by this crate's
//! `heif` feature — off by default because HEVC is patent-encumbered and whether a build carries
//! an HEVC decoder is the distributor's call (the same policy as the sibling PhotoCraft). Without
//! the feature, HEIF files are still detected and opening one is an [`Error::Unsupported`] error
//! saying so, never a panic.
//!
//! HEIF records orientation in the container (`irot`/`imir`, plus a `clap` crop), not in EXIF,
//! so the decoder applies them and `orientation` is reported as 1: the EXIF Orientation tag only
//! mirrors what the container says, and applying it as well would turn the photo twice.
//! The samples come back as 16-bit RGB in the container's own primaries, with its ICC profile
//! (iPhones: Display P3) or, without one, its `nclx` / VUI colour description; like every decoder
//! here, the colour interpretation happens in [`crate::convert::finish`].

#[cfg(feature = "heif")]
use crate::convert::{Buf, Meta, Model, Raw, finish};
use crate::{DecodeOptions, Decoded, Error, Format, Result};

const F: Format = Format::Heif;

/// The reason given when this build has no HEIF decoder.
#[cfg(not(feature = "heif"))]
pub(crate) const NOT_IN_BUILD: &str = "HEIC/HEIF support isn't included in this build of LightCraft";

#[cfg(not(feature = "heif"))]
pub(crate) fn decode(_bytes: &[u8], _opts: &DecodeOptions) -> Result<Decoded> {
    Err(Error::Unsupported(F, NOT_IN_BUILD))
}

#[cfg(not(feature = "heif"))]
pub(crate) fn header(_bytes: &[u8]) -> Result<(u32, u32, u16)> {
    Err(Error::Unsupported(F, NOT_IN_BUILD))
}

#[cfg(feature = "heif")]
fn err(e: craft_heif::Error) -> Error {
    match e {
        craft_heif::Error::Unsupported(why) => Error::Unsupported(F, why),
        craft_heif::Error::Limit(m) | craft_heif::Error::Malformed(m) => Error::Malformed(F, m),
    }
}

/// The displayed size (container transforms applied, so orientation 1), from the container
/// alone: no picture is decoded.
#[cfg(feature = "heif")]
pub(crate) fn header(bytes: &[u8]) -> Result<(u32, u32, u16)> {
    let info = craft_heif::probe(bytes).map_err(err)?;
    Ok((info.width, info.height, 1))
}

#[cfg(feature = "heif")]
pub(crate) fn decode(bytes: &[u8], opts: &DecodeOptions) -> Result<Decoded> {
    // The container alone: the declared size is checked before any pixel is decoded.
    let info = craft_heif::probe(bytes).map_err(err)?;
    if (info.width as u64).saturating_mul(info.height as u64) > opts.max_pixels {
        return Err(Error::TooLarge(info.width as u64, info.height as u64));
    }
    let options = craft_heif::Options { max_pixels: opts.max_pixels, apply_transforms: true, ..Default::default() };
    // A small decode (a thumbnail or a cataloguing probe) uses the file's own thumbnail image when
    // it is at least as large as asked: iPhones store one of 320 × 240, and decoding it is a
    // hundredth of the work of the 12 MP photo.
    let thumb = match opts.max_size {
        Some((mw, mh)) if mw > 0 && mh > 0 && mw.max(mh) < info.width.max(info.height) => {
            craft_heif::decode_thumbnail(bytes, mw.max(mh), &options).ok().flatten().filter(|t| {
                // Only a thumbnail of the same picture: same orientation and aspect within 1 %.
                let aspect = |w: u32, h: u32| w as f64 / h.max(1) as f64;
                (aspect(t.width, t.height) / aspect(info.width, info.height) - 1.0).abs() < 0.01
            })
        }
        _ => None,
    };
    let decoded = match thumb {
        Some(t) => t,
        None => craft_heif::decode(bytes, &options).map_err(err)?,
    };
    finish_heif(decoded, (info.width, info.height), opts)
}

#[cfg(feature = "heif")]
fn finish_heif(decoded: craft_heif::Decoded, source_dims: (u32, u32), opts: &DecodeOptions) -> Result<Decoded> {
    let c = decoded.colour;
    // A Rec. 2020 HLG stream may be accompanied by a conflicting SDR
    // preview profile. Honor its explicit HDR transfer before resampling.
    let cicp = craft_image_codecs::cicp::Cicp { primaries: c.primaries, transfer: c.transfer, matrix: c.matrix, full_range: c.full_range };
    let raw = Raw {
        width: decoded.width as usize,
        height: decoded.height as usize,
        model: Model::Rgb,
        alpha: decoded.has_alpha,
        premultiplied: false,
        buf: Buf::U16(decoded.data),
        bit_depth: decoded.bit_depth,
    };
    let meta = Meta {
        icc: if cicp.transfer == craft_image_codecs::cicp::Cicp::TRANSFER_HLG && c.primaries == 9 { None } else { decoded.icc },
        exif: decoded.exif,
        xmp: decoded.xmp,
        orientation: Some(1),
        // Used when there is no (usable) ICC profile.
        hdr: Some(cicp),
        hint: crate::space::SourceSpace::from_cicp(c.primaries, c.transfer),
        ..Default::default()
    };
    finish(F, raw, meta, source_dims, opts)
}

#[cfg(test)]
mod tests {
    use crate::{Format, sniff};

    /// The container header both builds recognise, whatever the feature says.
    const HEIC_HEADER: &[u8] = b"\0\0\0\x18ftypheic\0\0\0\0mif1heic";

    #[test]
    fn heif_is_always_recognised() {
        assert_eq!(sniff(HEIC_HEADER), Some(Format::Heif));
    }

    #[test]
    fn can_decode_follows_the_feature() {
        assert_eq!(Format::Heif.can_decode(), cfg!(feature = "heif"));
    }

    #[cfg(not(feature = "heif"))]
    #[test]
    fn without_the_feature_heif_is_a_clear_unsupported_error() {
        let r = crate::decode(HEIC_HEADER, crate::DecodeOptions::default());
        assert!(matches!(&r, Err(crate::Error::Unsupported(Format::Heif, why)) if why.contains("isn't included in this build")), "{r:?}");
        let h = crate::read_header(HEIC_HEADER);
        assert!(matches!(&h, Err(crate::Error::Unsupported(Format::Heif, why)) if why.contains("isn't included in this build")), "{h:?}");
    }

    /// Found by PhotoCraft's `decode_heif` fuzz target: a malformed box makes heic-rs 0.1.1 slice
    /// out of range (`boxes.rs:130`). It must be an error, not a crash.
    #[cfg(feature = "heif")]
    const HEIC_RS_BOX_PANIC: [u8; 72] = [
        0x00, 0x00, 0x00, 0x24, 0x66, 0x74, 0x79, 0x70, 0x68, 0x65, 0x69, 0x63, 0x00, 0x00, 0x00, 0x00, 0x6d, 0x69, 0x66, 0x31, 0x4d, 0x69, 0x50,
        0x72, 0x6d, 0x69, 0x61, 0x66, 0x4d, 0x69, 0x48, 0x42, 0x72, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x6d, 0x65, 0x74, 0x61, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x75, 0x75, 0x69, 0x64, 0x00, 0x00, 0x00, 0x00, 0x03, 0x08, 0x08, 0x08, 0x00, 0x03, 0x01, 0x03, 0x70,
        0x00, 0xa8, 0x00,
    ];

    #[cfg(feature = "heif")]
    #[test]
    fn a_heic_rs_panic_is_a_malformed_error() {
        let r = crate::decode(&HEIC_RS_BOX_PANIC, crate::DecodeOptions::default());
        assert!(matches!(&r, Err(crate::Error::Malformed(Format::Heif, _))), "{r:?}");
        assert!(crate::read_header(&HEIC_RS_BOX_PANIC).is_err());
    }

    #[cfg(feature = "heif")]
    #[test]
    fn an_image_sequence_is_unsupported() {
        // An ftyp with no meta box: a video track, not a still.
        let r = crate::decode(b"\0\0\0\x18ftypmsf1\0\0\0\0msf1hevc", crate::DecodeOptions::default());
        assert!(matches!(&r, Err(crate::Error::Unsupported(Format::Heif, why)) if why.contains("sequence")), "{r:?}");
    }
}

#[cfg(all(test, feature = "heif"))]
mod hdr_tests {
    use crate::{DecodeOptions, NamedSpace, SpaceOrigin, icc};
    use craft_image_codecs::cicp::Cicp;

    // Original procedural RGB and alpha samples at the boundary between
    // HEVC decoding and color management. No external bitstreams.
    fn samples(transfer: u16, primaries: u16, signals: &[[f32; 3]], icc: Option<Vec<u8>>) -> craft_heif::Decoded {
        let mut data = Vec::new();
        for signal in signals {
            data.extend(signal.map(|x| (x * 65535.0).round() as u16));
            data.push(16384);
        }
        craft_heif::Decoded {
            width: signals.len() as u32,
            height: 1,
            has_alpha: true,
            bit_depth: 10,
            data,
            colour: craft_heif::Colour { primaries, transfer, matrix: 9, full_range: true },
            icc,
            exif: None,
            xmp: None,
        }
    }

    #[test]
    fn pq_fallback_keeps_primaries_source_precision_and_straight_alpha() {
        let signal = [203.0, 600.0, 1200.0].map(crate::encode::pq_encode);
        for icc in [None, Some(vec![0, 1, 2])] {
            let decoded = super::finish_heif(samples(Cicp::TRANSFER_PQ, 12, &[signal], icc), (1, 1), &DecodeOptions::default()).unwrap();
            let [r, g, b] = decoded.image.data[0];
            assert!((r - 1.0).abs() < 0.002 && b > g && g > r && (b / g - 2.0).abs() < 0.002);
            assert_eq!(decoded.space.named, Some(NamedSpace::DisplayP3));
            assert_eq!(decoded.space.origin, SpaceOrigin::Container);
            assert!(!decoded.float && decoded.bit_depth == 10 && decoded.icc.is_none());
            assert!((decoded.alpha.unwrap().data[0] - 0.25).abs() < 0.0001);
        }
    }

    #[test]
    fn hlg_round_trip_precedes_linear_downsampling() {
        let source = [3.0, 1.0, 0.25];
        let signals = [crate::encode::hlg_signal(source), [0.0; 3]];
        let hdr = samples(Cicp::TRANSFER_HLG, 9, &signals, None);
        let full = super::finish_heif(hdr.clone(), (2, 1), &DecodeOptions::default()).unwrap();
        let small = super::finish_heif(hdr, (2, 1), &DecodeOptions::fit(1, 1)).unwrap();
        assert_eq!(full.space.named, Some(NamedSpace::Rec2020));
        for (i, value) in source.into_iter().enumerate() {
            assert!((full.image.data[0][i] - value).abs() < 0.002);
            assert!((small.image.data[0][i] - value * 0.5).abs() < 0.002);
        }
    }

    #[test]
    fn usable_rgb_profile_wins_and_unknown_hdr_primaries_are_not_assumed_srgb() {
        let icc = icc::write_named(NamedSpace::Srgb);
        let hdr = samples(Cicp::TRANSFER_PQ, 9, &[[0.75; 3]], Some(icc));
        let decoded = super::finish_heif(hdr, (1, 1), &DecodeOptions::default()).unwrap();
        assert_eq!(decoded.space.origin, SpaceOrigin::IccMatrixTrc);
        assert!(decoded.image.data[0][1] < 1.0);
        assert!(super::finish_heif(samples(Cicp::TRANSFER_PQ, 255, &[[0.75; 3]], None), (1, 1), &DecodeOptions::default()).is_err());
    }
}
