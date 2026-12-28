//! Export dialog conversion, serialization, validation, and payloads.

use lightcraft_engine::catalog::CopyrightStatus;
use lightcraft_engine::export::{
    Anchor, Conflict, DestinationMode, DngCompression, ExportFormat, ExportOptions, HdrCurve, MatteColor as EngineMatte, MetadataPolicy, OutputSpace,
    PngCompression, Resize, ResizeMode, RightsOverride, SharpenAmount, SharpenFor, TiffCompression, Watermark,
};
use lightcraft_workspace_api::dialogs::export as api;
use serde_json::{Value, json};

fn matte_to_engine(value: api::MatteColor) -> EngineMatte {
    match value {
        api::MatteColor::White => EngineMatte::White,
        api::MatteColor::Black => EngineMatte::Black,
    }
}

fn matte_from_engine(value: EngineMatte) -> api::MatteColor {
    match value {
        EngineMatte::White => api::MatteColor::White,
        EngineMatte::Black => api::MatteColor::Black,
    }
}

pub fn format_to_engine(value: api::ExportFormat) -> ExportFormat {
    match value {
        api::ExportFormat::Jpeg => ExportFormat::Jpeg,
        api::ExportFormat::Png => ExportFormat::Png,
        api::ExportFormat::Tiff => ExportFormat::Tiff,
        api::ExportFormat::Psd => ExportFormat::Psd,
        api::ExportFormat::Webp => ExportFormat::Webp,
        api::ExportFormat::Avif => ExportFormat::Avif,
        api::ExportFormat::Jxl => ExportFormat::Jxl,
        api::ExportFormat::Original => ExportFormat::Original,
        api::ExportFormat::Dng => ExportFormat::Dng,
        api::ExportFormat::RenderedDng => ExportFormat::RenderedDng,
    }
}

pub fn format_from_engine(value: ExportFormat) -> api::ExportFormat {
    match value {
        ExportFormat::Jpeg => api::ExportFormat::Jpeg,
        ExportFormat::Png => api::ExportFormat::Png,
        ExportFormat::Tiff => api::ExportFormat::Tiff,
        ExportFormat::Psd => api::ExportFormat::Psd,
        ExportFormat::Webp => api::ExportFormat::Webp,
        ExportFormat::Avif => api::ExportFormat::Avif,
        ExportFormat::Jxl => api::ExportFormat::Jxl,
        ExportFormat::Original => api::ExportFormat::Original,
        ExportFormat::Dng => api::ExportFormat::Dng,
        ExportFormat::RenderedDng => api::ExportFormat::RenderedDng,
    }
}

pub fn resize_to_engine(value: api::Resize) -> Resize {
    let mode = match value.mode {
        api::ResizeMode::LongEdge => ResizeMode::LongEdge,
        api::ResizeMode::ShortEdge => ResizeMode::ShortEdge,
        api::ResizeMode::Width => ResizeMode::Width,
        api::ResizeMode::Height => ResizeMode::Height,
        api::ResizeMode::WidthHeight => ResizeMode::WidthHeight,
        api::ResizeMode::Dimensions => ResizeMode::Dimensions,
        api::ResizeMode::Megapixels => ResizeMode::Megapixels,
        api::ResizeMode::Percent => ResizeMode::Percent,
    };
    Resize { mode, value: value.value, height: value.height, dont_enlarge: value.dont_enlarge }
}

pub fn resize_from_engine(value: Resize) -> api::Resize {
    let mode = match value.mode {
        ResizeMode::LongEdge => api::ResizeMode::LongEdge,
        ResizeMode::ShortEdge => api::ResizeMode::ShortEdge,
        ResizeMode::Width => api::ResizeMode::Width,
        ResizeMode::Height => api::ResizeMode::Height,
        ResizeMode::WidthHeight => api::ResizeMode::WidthHeight,
        ResizeMode::Dimensions => api::ResizeMode::Dimensions,
        ResizeMode::Megapixels => api::ResizeMode::Megapixels,
        ResizeMode::Percent => api::ResizeMode::Percent,
    };
    api::Resize { mode, value: value.value, height: value.height, dont_enlarge: value.dont_enlarge }
}

fn space_to_engine(value: api::OutputSpace) -> OutputSpace {
    match value {
        api::OutputSpace::Srgb => OutputSpace::Srgb,
        api::OutputSpace::DisplayP3 => OutputSpace::DisplayP3,
        api::OutputSpace::AdobeRgb => OutputSpace::AdobeRgb,
        api::OutputSpace::ProPhoto => OutputSpace::ProPhoto,
        api::OutputSpace::Rec2020 => OutputSpace::Rec2020,
    }
}

fn space_from_engine(value: OutputSpace) -> api::OutputSpace {
    match value {
        OutputSpace::Srgb => api::OutputSpace::Srgb,
        OutputSpace::DisplayP3 => api::OutputSpace::DisplayP3,
        OutputSpace::AdobeRgb => api::OutputSpace::AdobeRgb,
        OutputSpace::ProPhoto => api::OutputSpace::ProPhoto,
        OutputSpace::Rec2020 => api::OutputSpace::Rec2020,
    }
}

fn anchor_to_engine(value: api::WatermarkAnchor) -> Anchor {
    match value {
        api::WatermarkAnchor::TopLeft => Anchor::TopLeft,
        api::WatermarkAnchor::Top => Anchor::Top,
        api::WatermarkAnchor::TopRight => Anchor::TopRight,
        api::WatermarkAnchor::Left => Anchor::Left,
        api::WatermarkAnchor::Center => Anchor::Center,
        api::WatermarkAnchor::Right => Anchor::Right,
        api::WatermarkAnchor::BottomLeft => Anchor::BottomLeft,
        api::WatermarkAnchor::Bottom => Anchor::Bottom,
        api::WatermarkAnchor::BottomRight => Anchor::BottomRight,
    }
}

fn anchor_from_engine(value: Anchor) -> api::WatermarkAnchor {
    match value {
        Anchor::TopLeft => api::WatermarkAnchor::TopLeft,
        Anchor::Top => api::WatermarkAnchor::Top,
        Anchor::TopRight => api::WatermarkAnchor::TopRight,
        Anchor::Left => api::WatermarkAnchor::Left,
        Anchor::Center => api::WatermarkAnchor::Center,
        Anchor::Right => api::WatermarkAnchor::Right,
        Anchor::BottomLeft => api::WatermarkAnchor::BottomLeft,
        Anchor::Bottom => api::WatermarkAnchor::Bottom,
        Anchor::BottomRight => api::WatermarkAnchor::BottomRight,
    }
}

fn watermark_to_engine(value: &api::Watermark) -> Watermark {
    Watermark {
        text: value.text.clone(),
        photo_tags: value.photo_tags,
        vertical: value.vertical,
        size: value.size,
        opacity: value.opacity,
        anchor: anchor_to_engine(value.anchor),
        inset_x: value.inset_x,
        inset_y: value.inset_y,
        rotation: value.rotation,
        color: value.color,
        shadow: value.shadow,
        image: value.image.clone(),
        image_width: value.image_width,
        target: None,
    }
}

fn watermark_from_engine(value: &Watermark) -> api::Watermark {
    api::Watermark {
        text: value.text.clone(),
        photo_tags: value.photo_tags,
        vertical: value.vertical,
        size: value.size,
        opacity: value.opacity,
        anchor: anchor_from_engine(value.anchor),
        inset_x: value.inset_x,
        inset_y: value.inset_y,
        rotation: value.rotation,
        color: value.color,
        shadow: value.shadow,
        image: value.image.clone(),
        image_width: value.image_width,
    }
}

fn status_to_engine(value: api::CopyrightStatus) -> CopyrightStatus {
    match value {
        api::CopyrightStatus::Unknown => CopyrightStatus::Unknown,
        api::CopyrightStatus::Copyrighted => CopyrightStatus::Copyrighted,
        api::CopyrightStatus::PublicDomain => CopyrightStatus::PublicDomain,
    }
}

fn status_from_engine(value: CopyrightStatus) -> api::CopyrightStatus {
    match value {
        CopyrightStatus::Unknown => api::CopyrightStatus::Unknown,
        CopyrightStatus::Copyrighted => api::CopyrightStatus::Copyrighted,
        CopyrightStatus::PublicDomain => api::CopyrightStatus::PublicDomain,
    }
}

fn rights_to_engine(value: &api::RightsOverride) -> RightsOverride {
    RightsOverride {
        creator: value.creator.clone(),
        copyright: value.copyright.clone(),
        copyright_status: value.copyright_status.map(status_to_engine),
        usage_terms: value.usage_terms.clone(),
        copyright_url: value.copyright_url.clone(),
    }
}

fn rights_from_engine(value: &RightsOverride) -> api::RightsOverride {
    api::RightsOverride {
        creator: value.creator.clone(),
        copyright: value.copyright.clone(),
        copyright_status: value.copyright_status.map(status_from_engine),
        usage_terms: value.usage_terms.clone(),
        copyright_url: value.copyright_url.clone(),
    }
}

pub fn options_to_engine(value: &api::ExportOptions) -> ExportOptions {
    ExportOptions {
        format: format_to_engine(value.format),
        quality: value.quality,
        resize: value.resize.map(resize_to_engine),
        ppi: value.ppi,
        limit_kb: value.limit_kb,
        sharpen: match value.sharpen {
            api::SharpenFor::None => SharpenFor::None,
            api::SharpenFor::Screen => SharpenFor::Screen,
            api::SharpenFor::Matte => SharpenFor::Matte,
            api::SharpenFor::Glossy => SharpenFor::Glossy,
        },
        sharpen_amount: match value.sharpen_amount {
            api::SharpenAmount::Low => SharpenAmount::Low,
            api::SharpenAmount::Standard => SharpenAmount::Standard,
            api::SharpenAmount::High => SharpenAmount::High,
        },
        naming: value.naming.clone(),
        start_number: value.start_number,
        destination_mode: match value.destination_mode {
            api::DestinationMode::SpecificFolder => DestinationMode::SpecificFolder,
            api::DestinationMode::SameAsOriginal => DestinationMode::SameAsOriginal,
        },
        subfolder: value.subfolder.clone(),
        conflict: match value.conflict {
            api::Conflict::Unique => Conflict::Unique,
            api::Conflict::Overwrite => Conflict::Overwrite,
            api::Conflict::Skip => Conflict::Skip,
        },
        tiff_compression: match value.tiff_compression {
            api::TiffCompression::None => TiffCompression::None,
            api::TiffCompression::Lzw => TiffCompression::Lzw,
            api::TiffCompression::Deflate => TiffCompression::Deflate,
            api::TiffCompression::PackBits => TiffCompression::PackBits,
        },
        png_compression: match value.png_compression {
            api::PngCompression::None => PngCompression::None,
            api::PngCompression::Fast => PngCompression::Fast,
            api::PngCompression::Default => PngCompression::Default,
            api::PngCompression::Best => PngCompression::Best,
        },
        dng_compression: match value.dng_compression {
            api::DngCompression::Lossless => DngCompression::Lossless,
            api::DngCompression::Deflate => DngCompression::Deflate,
            api::DngCompression::Uncompressed => DngCompression::Uncompressed,
            api::DngCompression::Lossy => DngCompression::Lossy,
        },
        metadata: match value.metadata {
            api::MetadataPolicy::All => MetadataPolicy::All,
            api::MetadataPolicy::AllExceptCamera => MetadataPolicy::AllExceptCamera,
            api::MetadataPolicy::Copyright => MetadataPolicy::Copyright,
            api::MetadataPolicy::None => MetadataPolicy::None,
        },
        remove_location: value.remove_location,
        rights: value.rights.as_ref().map(|rights| Box::new(rights_to_engine(rights))),
        watermark: value.watermark.as_ref().map(watermark_to_engine),
        color_space: space_to_engine(value.color_space),
        bit_depth: value.bit_depth,
        hdr: value.hdr,
        jxl_lossless: value.jxl_lossless,
        jxl_effort: match value.jxl_effort {
            api::JxlEffort::Fast => lightcraft_engine::export::JxlEffort::Fast,
            api::JxlEffort::Normal => lightcraft_engine::export::JxlEffort::Normal,
        },
        jxl_progressive: value.jxl_progressive,
        add_to_photos: value.add_to_photos,
        photos_album: value.photos_album.clone(),
        hdr_transfer: match value.hdr_transfer {
            api::HdrCurve::Pq => HdrCurve::Pq,
            api::HdrCurve::Hlg => HdrCurve::Hlg,
        },
        preserve_alpha: value.preserve_alpha,
        jpeg_matte: matte_to_engine(value.jpeg_matte),
    }
}

pub fn options_from_engine(value: &ExportOptions) -> api::ExportOptions {
    api::ExportOptions {
        format: format_from_engine(value.format),
        quality: value.quality,
        resize: value.resize.map(resize_from_engine),
        ppi: value.ppi,
        limit_kb: value.limit_kb,
        sharpen: match value.sharpen {
            SharpenFor::None => api::SharpenFor::None,
            SharpenFor::Screen => api::SharpenFor::Screen,
            SharpenFor::Matte => api::SharpenFor::Matte,
            SharpenFor::Glossy => api::SharpenFor::Glossy,
        },
        sharpen_amount: match value.sharpen_amount {
            SharpenAmount::Low => api::SharpenAmount::Low,
            SharpenAmount::Standard => api::SharpenAmount::Standard,
            SharpenAmount::High => api::SharpenAmount::High,
        },
        naming: value.naming.clone(),
        start_number: value.start_number,
        destination_mode: match value.destination_mode {
            DestinationMode::SpecificFolder => api::DestinationMode::SpecificFolder,
            DestinationMode::SameAsOriginal => api::DestinationMode::SameAsOriginal,
        },
        subfolder: value.subfolder.clone(),
        conflict: match value.conflict {
            Conflict::Unique => api::Conflict::Unique,
            Conflict::Overwrite => api::Conflict::Overwrite,
            Conflict::Skip => api::Conflict::Skip,
        },
        tiff_compression: match value.tiff_compression {
            TiffCompression::None => api::TiffCompression::None,
            TiffCompression::Lzw => api::TiffCompression::Lzw,
            TiffCompression::Deflate => api::TiffCompression::Deflate,
            TiffCompression::PackBits => api::TiffCompression::PackBits,
        },
        png_compression: match value.png_compression {
            PngCompression::None => api::PngCompression::None,
            PngCompression::Fast => api::PngCompression::Fast,
            PngCompression::Default => api::PngCompression::Default,
            PngCompression::Best => api::PngCompression::Best,
        },
        dng_compression: match value.dng_compression {
            DngCompression::Lossless => api::DngCompression::Lossless,
            DngCompression::Deflate => api::DngCompression::Deflate,
            DngCompression::Uncompressed => api::DngCompression::Uncompressed,
            DngCompression::Lossy => api::DngCompression::Lossy,
        },
        metadata: match value.metadata {
            MetadataPolicy::All => api::MetadataPolicy::All,
            MetadataPolicy::AllExceptCamera => api::MetadataPolicy::AllExceptCamera,
            MetadataPolicy::Copyright => api::MetadataPolicy::Copyright,
            MetadataPolicy::None => api::MetadataPolicy::None,
        },
        remove_location: value.remove_location,
        rights: value.rights.as_deref().map(rights_from_engine),
        watermark: value.watermark.as_ref().map(watermark_from_engine),
        color_space: space_from_engine(value.color_space),
        bit_depth: value.bit_depth,
        hdr: value.hdr,
        jxl_lossless: value.jxl_lossless,
        jxl_effort: match value.jxl_effort {
            lightcraft_engine::export::JxlEffort::Fast => api::JxlEffort::Fast,
            lightcraft_engine::export::JxlEffort::Normal => api::JxlEffort::Normal,
        },
        jxl_progressive: value.jxl_progressive,
        add_to_photos: value.add_to_photos,
        photos_album: value.photos_album.clone(),
        hdr_transfer: match value.hdr_transfer {
            HdrCurve::Pq => api::HdrCurve::Pq,
            HdrCurve::Hlg => api::HdrCurve::Hlg,
        },
        preserve_alpha: value.preserve_alpha,
        jpeg_matte: matte_from_engine(value.jpeg_matte),
    }
}

pub fn validate_options(value: &api::ExportOptions) -> Result<(), String> {
    ExportOptions::validate("export", &options_to_engine(value).to_json()).map_err(|error| error.to_string())
}

pub fn tiff_lzw_note(options: &ExportOptions) -> Option<&'static str> {
    if options.format != ExportFormat::Tiff || options.tiff_compression != TiffCompression::Lzw {
        return None;
    }
    Some(if options.effective_depth() == lightcraft_engine::export::OutputDepth::U16 { api::TIFF_LZW_NOTE_16 } else { api::TIFF_LZW_NOTE })
}

pub fn preset_lzw_note(params: &Value) -> Option<&'static str> {
    tiff_lzw_note(&ExportOptions::from_json(params))
}

pub fn dialog_params(options: &ExportOptions, full_size: bool, resize: &Resize, limit_kb: u32) -> Value {
    let rights =
        if options.format.is_rendered() && options.metadata == MetadataPolicy::None { options.watermark_rights() } else { options.rights.clone() };
    let value = ExportOptions { resize: (!full_size).then_some(*resize), limit_kb: (limit_kb > 0).then_some(limit_kb), rights, ..options.clone() };
    value.to_json()
}

pub fn draft_params(draft: &api::ExportDraft) -> Value {
    dialog_params(&options_to_engine(&draft.options), draft.full_size, &resize_to_engine(draft.resize), draft.limit_kb)
}

pub fn variant_to_engine(value: &api::Variant) -> lightcraft_engine::export::variants::Variant {
    lightcraft_engine::export::variants::Variant {
        subfolder: value.subfolder.clone(),
        format: format_to_engine(value.format),
        color_space: space_to_engine(value.color_space),
        long_edge: value.long_edge,
        quality: value.quality,
        remove_location: value.remove_location,
        naming: value.naming.clone(),
        preserve_alpha: value.preserve_alpha,
        jpeg_matte: matte_to_engine(value.jpeg_matte),
    }
}

pub fn variant_from_engine(value: &lightcraft_engine::export::variants::Variant) -> api::Variant {
    api::Variant {
        subfolder: value.subfolder.clone(),
        format: format_from_engine(value.format),
        color_space: space_from_engine(value.color_space),
        long_edge: value.long_edge,
        quality: value.quality,
        remove_location: value.remove_location,
        naming: value.naming.clone(),
        preserve_alpha: value.preserve_alpha,
        jpeg_matte: matte_from_engine(value.jpeg_matte),
    }
}

pub fn variant_set_from_engine(value: &lightcraft_engine::export::variants::VariantSet) -> api::VariantSet {
    api::VariantSet { name: value.name.clone(), variants: value.variants.iter().map(variant_from_engine).collect() }
}

pub fn validate_variants(variants: &[api::Variant]) -> Result<(), String> {
    let converted: Vec<_> = variants.iter().map(variant_to_engine).collect();
    lightcraft_engine::export::variants::validate_variants(&converted).map(|_| ())
}

pub fn save_set_params(name: &str, variants: &[api::Variant], replace: bool) -> Value {
    let converted: Vec<_> = variants.iter().map(variant_to_engine).collect();
    json!({"name": name, "variants": converted, "replace": replace})
}

pub fn delete_set_params(name: &str) -> Value {
    json!({"name": name})
}

pub fn history(records: &Value) -> Option<api::ExportHistory> {
    let jobs = records.get("jobs")?.as_array()?;
    let jobs = jobs
        .iter()
        .map(|job| {
            let last = job.get("last").filter(|last| last.is_object()).map(|last| api::ExportJobLast {
                written: last.get("written").and_then(Value::as_u64).unwrap_or(0),
                verified: last.get("verified").and_then(Value::as_u64).unwrap_or(0),
                failed: last.get("failed").and_then(Value::as_u64).unwrap_or(0),
                cancelled: last.get("cancelled") == Some(&Value::Bool(true)),
            });
            api::ExportJob {
                id: job.get("id").and_then(Value::as_str).unwrap_or_default().to_owned(),
                created: job.get("created").and_then(Value::as_str).unwrap_or_default().to_owned(),
                dir: job.get("dir").and_then(Value::as_str).unwrap_or_default().to_owned(),
                photos: job.get("photos").and_then(Value::as_u64).unwrap_or(0),
                total: job.get("total").and_then(Value::as_u64).unwrap_or(0),
                last,
            }
        })
        .collect();
    Some(api::ExportHistory { jobs, unreadable: records.get("unreadable").and_then(Value::as_u64).unwrap_or(0) })
}

pub fn resume_params(job: &api::ExportJob) -> Value {
    json!({"dir": job.dir, "resume": job.id, "background": true})
}

pub fn last_export_view(result: &Value, batch: u64, groups: [Vec<usize>; 3]) -> api::LastExportView {
    let mut rows = Vec::new();
    let files = result.get("files").and_then(Value::as_array);
    if let Some(files) = files {
        for (index, file) in files.iter().enumerate() {
            let (status, path) = if file.get("error").and_then(Value::as_str).is_some() {
                (api::ExportRowStatus::Error, String::new())
            } else if let Some(skipped) = file.get("skipped").and_then(Value::as_str) {
                (api::ExportRowStatus::Skipped, skipped.to_owned())
            } else if let Some(path) = file.get("path").and_then(Value::as_str) {
                (api::ExportRowStatus::Written, path.to_owned())
            } else {
                continue;
            };
            rows.push(api::LastExportRow {
                index,
                status,
                name: file.get("file").and_then(Value::as_str).map(str::to_owned),
                path,
                error: file.get("error").and_then(Value::as_str).map(str::to_owned),
            });
        }
    }
    api::LastExportView {
        batch,
        error: result.get("error").and_then(Value::as_str).map(str::to_owned),
        cancelled: result.get("cancelled") == Some(&Value::Bool(true)),
        apple_photos_note: None,
        files: files.is_some(),
        rows,
        groups,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha_export_options_round_trip_through_engine_and_params() {
        let options =
            api::ExportOptions { format: api::ExportFormat::Png, preserve_alpha: true, jpeg_matte: api::MatteColor::Black, ..Default::default() };
        let engine = options_to_engine(&options);
        assert!(engine.preserve_alpha);
        assert_eq!(engine.jpeg_matte, EngineMatte::Black);
        assert_eq!(options_from_engine(&engine), options);
        let params = engine.to_json();
        assert_eq!(params["preserveAlpha"], true);
        assert_eq!(params["jpegMatte"], "black");
        let parsed = ExportOptions::from_params(&params).unwrap();
        assert!(parsed.preserve_alpha);
        assert_eq!(parsed.jpeg_matte, EngineMatte::Black);
    }

    #[test]
    fn alpha_export_variant_round_trip_through_engine_and_set_params() {
        let variant = api::Variant {
            subfolder: "Transparent".into(),
            format: api::ExportFormat::Png,
            preserve_alpha: true,
            jpeg_matte: api::MatteColor::Black,
            ..Default::default()
        };
        let engine = variant_to_engine(&variant);
        assert!(engine.preserve_alpha);
        assert_eq!(engine.jpeg_matte, EngineMatte::Black);
        assert_eq!(variant_from_engine(&engine), variant);
        let params = save_set_params("Web", std::slice::from_ref(&variant), false);
        assert_eq!(params["variants"][0]["preserveAlpha"], true);
        assert_eq!(params["variants"][0]["jpegMatte"], "black");
    }
}
