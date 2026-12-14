//! Merge results as linear DNGs (`PhotometricInterpretation = LinearRaw`, three samples per
//! pixel), written with LightCraft's own TIFF/DNG writer.
//!
//! - Pixel values are scaled so the brightest pixel sits just below 1.0 (the white level); the
//!   scale is carried in `BaselineExposure`, so a default rendering looks like the reference frame.
//! - Raw sources: the reference frame's DNG colour tags (`ColorMatrix*`, `ForwardMatrix*`,
//!   `CameraCalibration*`, `AsShotNeutral`, illuminants) are carried over — the data is still camera
//!   RGB. A raw with its white balance only in vendor multipliers (CR2, NEF…) has none of its own: the
//!   result's `AsShotNeutral` comes from the frames' multipliers ([`FrameColor::set_as_shot_multipliers`]).
//! - Other sources: the "camera" is the file's linear RGB space; `ColorMatrix1` = XYZ(D65) → RGB,
//!   `ForwardMatrix1` = RGB → XYZ(D50), `AsShotNeutral` = (1, 1, 1).
//! - Lens corrections (an HDR merge's: the reference frame's, [`crate::Frame::lens`]) go in `OpcodeList3`, where the
//!   develop settings' profile corrections find them as they do in the sources.

use lightcraft_color::{D50, D65, Mat3, bradford};
use lightcraft_geom::Orientation;
use lightcraft_meta::Metadata;
use lightcraft_raster::Rgb32f;
use lightcraft_raw::{BlackLevel, ColorData, DngCompression, DngWriteOptions, Opcode, OpcodeLists, RawData, RawFormat, RawImage, Rect};

use crate::frame::FrameColor;
use crate::{MergeError, Result};

/// Sample encoding of the output DNG.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DngSamples {
    /// 16-bit floating point, Deflate + floating-point predictor (HDR).
    Half,
    /// 32-bit floating point, Deflate + floating-point predictor.
    Float,
    /// 16-bit integer, lossless JPEG tiles (panoramas of normal-range photos).
    U16,
}

/// The DNG colour tags for frames of `color`. A source's gain table map is dropped: it is
/// positioned on that one capture's active area, which a merged image (aligned, oriented,
/// stitched, cropped) no longer shares.
pub fn color_data(color: &FrameColor) -> ColorData {
    match color {
        FrameColor::Camera(c) => {
            let mut c = (**c).clone();
            c.profile.gain_table_map = None;
            c
        }
        FrameColor::Linear { to_xyz_d50 } => {
            let to_xyz_d65 = bradford(D50, D65).mul(to_xyz_d50);
            let cm = to_xyz_d65.inverse().unwrap_or(Mat3::IDENTITY);
            ColorData {
                illuminant: [21, 0],
                color_matrix: [Some(cm), None],
                forward_matrix: [Some(*to_xyz_d50), None],
                camera_calibration: [None, None],
                analog_balance: None,
                as_shot_neutral: Some([1.0, 1.0, 1.0]),
                as_shot_white_xy: None,
                baseline_exposure: 0.0,
                baseline_sharpness: None,
                profile: Default::default(),
                kelvin_presets: None,
            }
        }
    }
}

/// Encode `img` (scene-linear, 1.0 = source white) as a LinearRaw DNG, with `lens` (lens corrections for `img`, not
/// yet turned by `orientation`) as its `OpcodeList3`.
pub fn write_linear_dng(
    img: &Rgb32f,
    color: &FrameColor,
    orientation: Orientation,
    metadata: &Metadata,
    baseline_exposure: f64,
    samples: DngSamples,
    lens: &[Opcode],
) -> Result<Vec<u8>> {
    let (w, h) = (img.width, img.height);
    if w == 0 || h == 0 {
        return Err(MergeError::Output("empty image".into()));
    }
    let peak = img.data.iter().flat_map(|p| p.iter()).copied().filter(|v| v.is_finite()).fold(0.0f32, f32::max);
    let target = 0.95f32;
    // never brighten: values ≤ 1 keep their scale (so a plain panorama keeps its white level)
    let scale = if peak > target { target / peak } else { 1.0 };
    let mut cd = color_data(color);
    cd.baseline_exposure = baseline_exposure + (1.0 / scale as f64).log2();
    let clean = |v: f32| if v.is_finite() { (v * scale).max(0.0) } else { 0.0 };
    let (data, bits, white) = match samples {
        DngSamples::Half | DngSamples::Float => {
            (RawData::F32(img.data.iter().flat_map(|p| p.map(clean)).collect()), if samples == DngSamples::Half { 16 } else { 32 }, 1.0)
        }
        DngSamples::U16 => {
            (RawData::U16(img.data.iter().flat_map(|p| p.map(|v| (clean(v) * 65535.0).round().min(65535.0) as u16)).collect()), 16, 65535.0)
        }
    };
    let mut meta = metadata.clone();
    meta.width = Some(w as u32);
    meta.height = Some(h as u32);
    meta.orientation = Some(orientation);
    let raw = RawImage {
        format: RawFormat::Dng,
        width: w,
        height: h,
        cpp: 3,
        data,
        cfa: None,
        bits,
        black: BlackLevel::uniform(0.0),
        white: vec![white],
        active_area: Rect::new(0, 0, w, h),
        crop: Rect::new(0, 0, w, h),
        orientation,
        color: cd,
        wb_multipliers: None,
        linearized: false,
        pixel_aspect: 1.0,
        opcodes: OpcodeLists { list3: lens.to_vec(), ..Default::default() },
        metadata: meta,
        lens_metadata: Default::default(),
    };
    // Common raw readers accept Deflate only for floating-point data, so integer data uses lossless JPEG.
    let compression = match samples {
        DngSamples::U16 => DngCompression::Lj92 { tile: 256 },
        DngSamples::Half => DngCompression::Deflate { tile: 256, half: true },
        DngSamples::Float => DngCompression::Deflate { tile: 256, half: false },
    };
    lightcraft_raw::write_dng(&raw, &DngWriteOptions { compression, ..Default::default() }).map_err(|e| MergeError::Output(e.to_string()))
}

/// A scene-linear TIFF master. Convert camera samples through the recorded
/// illuminant and color matrices. Do not apply a display curve or clamp HDR.
pub fn write_float_tiff(mut image: Rgb32f, color: &FrameColor, orientation: Orientation, metadata: &Metadata, baseline: f64) -> Result<Vec<u8>> {
    use lightcraft_codecs::{EncodeImage, EncodeMeta, Samples, TiffCompression, Trc, encode_tiff, icc};
    use lightcraft_color::REC2020;
    use rayon::prelude::*;
    let (matrix, wb) = match color {
        FrameColor::Linear { to_xyz_d50 } => (REC2020.from_xyz().mul(&bradford(D50, D65)).mul(to_xyz_d50), [1.0; 3]),
        FrameColor::Camera(c) => {
            let white = lightcraft_raw::color::as_shot_white_of(c, None);
            let transform = lightcraft_raw::color::camera_transform_of(c, white);
            if transform.matrix_is_fallback {
                return Err(MergeError::Output("A calibrated camera matrix is required for a linear RGB TIFF. Choose DNG instead.".into()));
            }
            (transform.matrix, transform.wb)
        }
    };
    let gain = 2.0f32.powf(baseline as f32);
    image.data.par_iter_mut().for_each(|p| {
        *p = matrix.apply_f32(std::array::from_fn(|c| p[c] * wb[c] * gain));
    });
    if !image.data.par_iter().all(|p| p.iter().all(|v| v.is_finite())) {
        return Err(MergeError::Output("Color conversion exceeds the TIFF sample range".into()));
    }
    let image = image.into_oriented(orientation);
    let mut metadata = metadata.clone();
    metadata.orientation = Some(Orientation::Normal);
    metadata.width = Some(image.width as u32);
    metadata.height = Some(image.height as u32);
    let xmp = lightcraft_meta::write_xmp_lc(&metadata, &[("mergeRecipe", metadata.software.as_deref().unwrap_or_default())]);
    let profile = icc::write_matrix_trc(&REC2020, &Trc::Linear);
    let meta = EncodeMeta { icc: Some(&profile), xmp: Some(&xmp), ..Default::default() };
    let img = EncodeImage::new(image.width as u32, image.height as u32, 3, Samples::F32(image.data.as_flattened()));
    encode_tiff(&img, TiffCompression::Deflate, &meta).map_err(|e| MergeError::Output(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn float_tiff_bakes_orientation_and_preserves_linear_headroom_and_precision() {
        let img = Rgb32f::from_fn(48, 24, |x, y| [1.25 + x as f32 * 0.00001, 0.5 + y as f32 * 0.01, 0.14]);
        let frame = crate::Frame::from_linear_rec2020(img, None);
        let data = write_float_tiff(frame.image, &frame.color, Orientation::Rotate90, &frame.metadata, 0.0).unwrap();
        let back = lightcraft_codecs::decode(&data, Default::default()).unwrap();
        assert!(back.float && back.bit_depth == 32);
        assert_eq!((back.image.width, back.image.height), (24, 48));
        let a = back.image.get(0, 0);
        let b = back.image.get(0, 1);
        assert!(b[0] > a[0] && a[0] > 1.0, "{a:?} {b:?}");
        assert!(a[1] > back.image.get(23, 0)[1]);
    }

    #[test]
    fn linear_dng_round_trips_through_the_raw_decoder() {
        let img = Rgb32f::from_fn(80, 60, |x, y| [x as f32 / 20.0, y as f32 / 30.0, 0.3]);
        let color = FrameColor::Linear { to_xyz_d50: bradford(D65, D50).mul(&lightcraft_color::SRGB.to_xyz()) };
        let bytes = write_linear_dng(&img, &color, Orientation::Normal, &Metadata::default(), 0.0, DngSamples::Half, &[]).unwrap();
        let raw = lightcraft_raw::decode(&bytes).unwrap();
        assert_eq!((raw.width, raw.height, raw.cpp), (80, 60, 3));
        let gain = 2f32.powf(raw.color.baseline_exposure as f32);
        let back = raw.develop(lightcraft_raw::Method::Bilinear).unwrap();
        for (a, b) in img.data.iter().zip(&back.data) {
            for c in 0..3 {
                assert!((a[c] - b[c] * gain).abs() <= a[c] * 2e-3 + 1e-5, "{a:?} {b:?}");
            }
        }
        // the colour model maps the source white to neutral (no white-balance shift)
        let xy = lightcraft_raw::color::as_shot_white_xy(&raw);
        assert!((xy.x - D65.x).abs() < 2e-3 && (xy.y - D65.y).abs() < 2e-3, "{xy:?}");
        let t = lightcraft_raw::color::camera_transform(&raw, xy);
        let white = t.matrix.apply([t.wb[0] as f64, t.wb[1] as f64, t.wb[2] as f64]);
        assert!(white.iter().all(|v| (v - white[0]).abs() < 1e-3), "{white:?}");
        // sRGB red maps to the Rec.2020 coordinates of sRGB red
        let red = t.matrix.apply([t.wb[0] as f64, 0.0, 0.0]);
        let want = lightcraft_color::SRGB.to_space(&lightcraft_color::REC2020).apply([1.0, 0.0, 0.0]);
        let k = white[0];
        for c in 0..3 {
            assert!((red[c] / k - want[c]).abs() < 5e-3, "{red:?} vs {want:?}");
        }
        let u16 = write_linear_dng(&img, &color, Orientation::Normal, &Metadata::default(), 0.0, DngSamples::U16, &[]).unwrap();
        let raw16 = lightcraft_raw::decode(&u16).unwrap();
        assert_eq!((raw16.width, raw16.height, raw16.cpp), (80, 60, 3));
        assert!(matches!(raw16.data, lightcraft_raw::RawData::U16(_)));
    }
}
