//! macOS Vision subject mattes for automatic Subject / Background masks and Lens Blur.

use lightcraft_develop::{DevelopSettings, Mask, MaskShape};
use lightcraft_pipeline::{Overlay, SourceInfo};
use lightcraft_preview::Hash128;
use lightcraft_raster::Rgb32f;

#[cfg(any(target_os = "macos", test))]
use lightcraft_preview::{Hasher128, Lru};
#[cfg(any(target_os = "macos", test))]
use lightcraft_raster::Image;
#[cfg(any(target_os = "macos", test))]
use std::sync::{Arc, Mutex, OnceLock};

#[cfg(any(target_os = "macos", test))]
const CACHE_ENTRIES: usize = 64;
#[cfg(any(target_os = "macos", test))]
const MATTE_EDGE: usize = 1024;

#[cfg(any(target_os = "macos", test))]
type CachedMatte = (usize, Option<Arc<Image<u8>>>);
#[cfg(any(target_os = "macos", test))]
type SubjectMatteCache = Lru<Hash128, CachedMatte>;

#[cfg(any(target_os = "macos", test))]
static SUBJECT_MATTES: OnceLock<Mutex<SubjectMatteCache>> = OnceLock::new();

#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Debug, PartialEq)]
enum MatteResult {
    Mask(Arc<Image<u8>>),
    Empty,
    Unavailable,
    Failed,
}

/// Whether rendering these settings with `overlay` can use a foreground subject matte.
pub(crate) fn needs_subject_matte(settings: &DevelopSettings, overlay: Overlay) -> bool {
    let lens_focus = settings.lens_blur.enabled.then_some(settings.lens_blur.focus_mask).flatten();
    let mask_needs_matte = |mask: &Mask| {
        let uses_subject = mask.components.iter().any(|c| matches!(c.shape, MaskShape::Subject | MaskShape::Background));
        let used = mask.visible
            || lens_focus == Some(mask.id)
            || match overlay {
                Overlay::Mask { id, .. } => u32::from(id) == mask.id,
                Overlay::AllMasks { .. } => true,
                _ => false,
            };
        uses_subject && used
    };
    settings.masks.iter().any(mask_needs_matte) || (settings.lens_blur.enabled && settings.lens_blur.focus_mask.is_none())
}

/// Salt persistent render keys on macOS when Vision can supply a subject matte.
pub(crate) fn render_salt(settings: &DevelopSettings) -> u64 {
    #[cfg(target_os = "macos")]
    {
        if needs_subject_matte(settings, Overlay::None) { Hasher128::new().str("vision-subject-matte").finish().0 as u64 | 1 } else { 0 }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = settings;
        0
    }
}

/// Attach a Vision foreground-subject matte when the render needs one and the source has none.
pub(crate) fn attach_subject_matte(
    src: &Rgb32f,
    info: SourceInfo,
    settings: &DevelopSettings,
    overlay: Overlay,
    source_key: Option<Hash128>,
    pixel_salt: u64,
) -> SourceInfo {
    if !needs_subject_matte(settings, overlay) {
        return info;
    }
    ensure_subject_matte(src, info, source_key, pixel_salt)
}

/// Attach a Vision foreground-subject matte unless the source already has a subject matte.
pub(crate) fn ensure_subject_matte(src: &Rgb32f, info: SourceInfo, source_key: Option<Hash128>, pixel_salt: u64) -> SourceInfo {
    #[cfg(target_os = "macos")]
    {
        attach_on_macos(src, info, source_key, pixel_salt)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (src, source_key, pixel_salt);
        info
    }
}

#[cfg(target_os = "macos")]
fn attach_on_macos(src: &Rgb32f, info: SourceInfo, source_key: Option<Hash128>, pixel_salt: u64) -> SourceInfo {
    use lightcraft_pipeline::masks::{MatteKind, Mattes};

    if info.mattes.as_deref().is_some_and(Mattes::selects_subject) {
        return info;
    }
    let requested = src.width.max(src.height).min(MATTE_EDGE);
    let (key, prepared) = match source_key {
        Some(base) => (salted_source_key(base, pixel_salt), None),
        None => {
            let Some(input) = prepare_vision_input(src) else { return info };
            let key = rgba8_key(&input);
            (key, Some(input))
        }
    };
    let Some(mask) = cached_or_compute(key, requested, || match prepared {
        Some(input) => vision_matte(&input),
        None => prepare_vision_input(src).map_or(MatteResult::Failed, |input| vision_matte(&input)),
    }) else {
        return info;
    };
    let mut mattes = info.mattes.as_deref().cloned().unwrap_or_default();
    mattes.push(MatteKind::Subject, (*mask).clone());
    SourceInfo { mattes: Some(Arc::new(mattes)), ..info }
}

#[cfg(target_os = "macos")]
fn vision_matte(input: &VisionInput) -> MatteResult {
    use lightcraft_wincolor::SubjectMaskOutcome;

    match lightcraft_wincolor::foreground_subject_mask_rgba8(input.width, input.height, &input.rgba) {
        SubjectMaskOutcome::Mask(mask) => {
            if mask.width == 0 || mask.height == 0 || mask.width.checked_mul(mask.height) != Some(mask.alpha.len()) {
                return MatteResult::Failed;
            }
            MatteResult::Mask(Arc::new(Image { width: mask.width, height: mask.height, data: mask.alpha }))
        }
        SubjectMaskOutcome::Empty => MatteResult::Empty,
        SubjectMaskOutcome::Unavailable => MatteResult::Unavailable,
        SubjectMaskOutcome::Failed => MatteResult::Failed,
    }
}

#[cfg(any(target_os = "macos", test))]
struct VisionInput {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

#[cfg(any(target_os = "macos", test))]
fn prepare_vision_input(src: &Rgb32f) -> Option<VisionInput> {
    let pixels = src.width.checked_mul(src.height)?;
    if src.width == 0 || src.height == 0 || src.data.len() != pixels {
        return None;
    }
    let small = lightcraft_raster::resample::fit(src, MATTE_EDGE, MATTE_EDGE, lightcraft_raster::resample::Filter::Box);
    let rgba = srgb8_rgba(&small)?;
    Some(VisionInput { width: small.width, height: small.height, rgba })
}

#[cfg(any(target_os = "macos", test))]
fn srgb8_rgba(src: &Rgb32f) -> Option<Vec<u8>> {
    let pixels = src.width.checked_mul(src.height)?;
    if src.width == 0 || src.height == 0 || src.data.len() != pixels {
        return None;
    }
    let exposure = exposure_scale(&src.data);
    let to_srgb = lightcraft_color::REC2020.to_space(&lightcraft_color::SRGB).to_f32();
    let mut rgba = Vec::with_capacity(pixels.checked_mul(4)?);
    for pixel in &src.data {
        let mapped = pixel.map(|v| {
            let scaled = if v.is_finite() { v.max(0.0) * exposure } else { 0.0 };
            if scaled.is_finite() { scaled / (1.0 + scaled) } else { 1.0 }
        });
        let linear: [f32; 3] = std::array::from_fn(|i| to_srgb[i][0] * mapped[0] + to_srgb[i][1] * mapped[1] + to_srgb[i][2] * mapped[2]);
        let rgb = linear.map(lightcraft_color::transfer::encode_srgb8);
        rgba.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
    }
    Some(rgba)
}

#[cfg(any(target_os = "macos", test))]
fn exposure_scale(pixels: &[[f32; 3]]) -> f32 {
    const TARGET_MID: f32 = 0.25;
    const MAX_HIGHLIGHT: f32 = 8.0;
    let mut lum: Vec<f32> = pixels.iter().map(|p| lightcraft_color::luminance_2020(*p)).filter(|v| v.is_finite()).map(|v| v.max(0.0)).collect();
    if lum.is_empty() {
        return 1.0;
    }
    let median_index = (lum.len() - 1) / 2;
    let median = {
        let (_, v, _) = lum.select_nth_unstable_by(median_index, f32::total_cmp);
        *v
    };
    let high_index = (((lum.len() - 1) as f64) * 0.995).round() as usize;
    let high = {
        let (_, v, _) = lum.select_nth_unstable_by(high_index, f32::total_cmp);
        *v
    };
    if median <= 1e-6 {
        return 1.0;
    }
    let mid = TARGET_MID / median;
    let highlight_cap = (MAX_HIGHLIGHT / high.max(1e-6)).max(1.0);
    mid.min(highlight_cap).clamp(0.01, 64.0)
}

#[cfg(any(target_os = "macos", test))]
fn rgba8_key(input: &VisionInput) -> Hash128 {
    let mut h = Hasher128::new();
    h.str("vision-subject-rgba8").u64(input.width as u64).u64(input.height as u64).update(&input.rgba);
    h.finish()
}

#[cfg(any(target_os = "macos", test))]
fn salted_source_key(source_key: Hash128, pixel_salt: u64) -> Hash128 {
    if pixel_salt == 0 {
        return source_key;
    }
    let mut h = Hasher128::new();
    h.str("vision-subject-source").u64(source_key.0 as u64).u64((source_key.0 >> 64) as u64).str("actual-pixels").u64(pixel_salt);
    h.finish()
}

#[cfg(any(target_os = "macos", test))]
fn matte_cache() -> &'static Mutex<SubjectMatteCache> {
    SUBJECT_MATTES.get_or_init(|| Mutex::new(Lru::new(CACHE_ENTRIES)))
}

#[cfg(any(target_os = "macos", test))]
fn cache_get(key: Hash128, requested_long_edge: usize) -> Option<CachedMatte> {
    let mut cache = matte_cache().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let cached_edge = cache.peek(&key)?.0;
    if cached_edge < requested_long_edge {
        return None;
    }
    cache.get(&key).cloned()
}

#[cfg(any(target_os = "macos", test))]
fn cache_insert(key: Hash128, long_edge: usize, mask: Option<Arc<Image<u8>>>) {
    let mut cache = matte_cache().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if cache.peek(&key).is_some_and(|(stored_edge, _)| *stored_edge > long_edge) {
        return;
    }
    cache.insert(key, (long_edge, mask), 1);
}

#[cfg(any(target_os = "macos", test))]
fn cached_or_compute(key: Hash128, requested_long_edge: usize, compute: impl FnOnce() -> MatteResult) -> Option<Arc<Image<u8>>> {
    if let Some((_, mask)) = cache_get(key, requested_long_edge) {
        return mask;
    }
    match compute() {
        MatteResult::Mask(mask) => {
            cache_insert(key, requested_long_edge, Some(mask.clone()));
            Some(mask)
        }
        MatteResult::Empty | MatteResult::Unavailable => {
            cache_insert(key, requested_long_edge, None);
            None
        }
        MatteResult::Failed => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_develop::{Mask, MaskComponent, MaskOp};
    use lightcraft_pipeline::masks::{MatteKind, Mattes};
    use lightcraft_pipeline::{MaskView, Overlay};
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn settings_with_shape(shape: MaskShape) -> DevelopSettings {
        let mut settings = DevelopSettings::default();
        settings.masks.push(Mask { components: vec![MaskComponent { name: None, op: MaskOp::Add, invert: false, shape }], ..Default::default() });
        settings
    }

    #[test]
    fn subject_and_background_need_a_vision_matte_only_when_shown_or_targeted() {
        assert!(!needs_subject_matte(&DevelopSettings::default(), Overlay::None));
        assert!(needs_subject_matte(&settings_with_shape(MaskShape::Subject), Overlay::None));
        assert!(needs_subject_matte(&settings_with_shape(MaskShape::Background), Overlay::None));
        assert!(!needs_subject_matte(&settings_with_shape(MaskShape::Brush { strokes: Vec::new() }), Overlay::None));
        assert!(!needs_subject_matte(&settings_with_shape(MaskShape::Sky), Overlay::None));

        let mut hidden = settings_with_shape(MaskShape::Subject);
        hidden.masks[0].visible = false;
        let id = hidden.masks[0].id.min(u32::from(u16::MAX)) as u16;
        assert!(!needs_subject_matte(&hidden, Overlay::None), "a hidden Subject mask does not run Vision in a normal render");
        let overlay = Overlay::Mask { id, view: MaskView::Color, color: [255, 0, 0], opacity: 100 };
        assert!(needs_subject_matte(&hidden, overlay), "hovering a hidden Subject mask previews Vision");
        let all = Overlay::AllMasks { view: MaskView::Color, color: [255, 0, 0], opacity: 100 };
        assert!(needs_subject_matte(&hidden, all));

        let mut hidden_focus = hidden;
        hidden_focus.lens_blur.enabled = true;
        hidden_focus.lens_blur.focus_mask = Some(hidden_focus.masks[0].id);
        assert!(needs_subject_matte(&hidden_focus, Overlay::None), "a hidden Lens Blur focus mask still needs its matte");
    }

    #[test]
    fn lens_blur_without_a_focus_mask_needs_a_vision_matte() {
        let mut settings = DevelopSettings::default();
        settings.lens_blur.enabled = true;
        assert!(needs_subject_matte(&settings, Overlay::None));
        settings.lens_blur.focus_mask = Some(7);
        assert!(!needs_subject_matte(&settings, Overlay::None));
        settings.lens_blur.enabled = false;
        settings.lens_blur.focus_mask = None;
        assert!(!needs_subject_matte(&settings, Overlay::None));
    }

    #[test]
    fn an_existing_person_matte_is_not_overwritten() {
        let mut mattes = Mattes::default();
        mattes.push(MatteKind::Person, Image::filled(8, 8, 255));
        let info = SourceInfo { mattes: Some(Arc::new(mattes)), ..Default::default() };
        let before = info.clone();
        let after = attach_subject_matte(
            &Rgb32f::filled(8, 8, [0.2; 3]),
            info,
            &settings_with_shape(MaskShape::Subject),
            Overlay::None,
            Some(Hash128(17)),
            0,
        );
        assert_eq!(after, before);
    }

    #[test]
    fn unrelated_settings_leave_source_info_unchanged() {
        let info = SourceInfo::default();
        let after = attach_subject_matte(
            &Rgb32f::filled(8, 8, [0.2; 3]),
            info.clone(),
            &settings_with_shape(MaskShape::Sky),
            Overlay::None,
            Some(Hash128(19)),
            0,
        );
        assert_eq!(after, info);
    }

    #[test]
    fn cache_keeps_positive_and_negative_results() {
        let mask = Arc::new(Image::filled(2, 2, 255));

        let positive_key = Hasher128::new().str("vision-subject-test").str("positive").finish();
        let positive_calls = AtomicUsize::new(0);
        let first = cached_or_compute(positive_key, 512, || {
            positive_calls.fetch_add(1, Ordering::Relaxed);
            MatteResult::Mask(mask.clone())
        });
        let second = cached_or_compute(positive_key, 512, || {
            positive_calls.fetch_add(1, Ordering::Relaxed);
            MatteResult::Empty
        });
        assert_eq!(positive_calls.load(Ordering::Relaxed), 1);
        assert_eq!(first, second);
        assert_eq!(first.as_deref(), Some(mask.as_ref()));

        let negative_key = Hasher128::new().str("vision-subject-test").str("negative").finish();
        let negative_calls = AtomicUsize::new(0);
        let first = cached_or_compute(negative_key, 512, || {
            negative_calls.fetch_add(1, Ordering::Relaxed);
            MatteResult::Empty
        });
        let second = cached_or_compute(negative_key, 512, || {
            negative_calls.fetch_add(1, Ordering::Relaxed);
            MatteResult::Mask(mask.clone())
        });
        assert!(first.is_none() && second.is_none());
        assert_eq!(negative_calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn cache_upgrades_lower_resolution_and_never_downgrades_higher() {
        let key = Hasher128::new().str("vision-subject-test").str("resolution").finish();
        let low = Arc::new(Image::filled(2, 2, 17));
        let high = Arc::new(Image::filled(4, 4, 29));
        let calls = AtomicUsize::new(0);
        let first = cached_or_compute(key, 512, || {
            calls.fetch_add(1, Ordering::Relaxed);
            MatteResult::Mask(low.clone())
        });
        assert_eq!(first.as_deref(), Some(low.as_ref()));
        assert_eq!(calls.load(Ordering::Relaxed), 1);

        let upgraded = cached_or_compute(key, 1024, || {
            calls.fetch_add(1, Ordering::Relaxed);
            MatteResult::Mask(high.clone())
        });
        assert_eq!(upgraded.as_deref(), Some(high.as_ref()));
        assert_eq!(calls.load(Ordering::Relaxed), 2);

        let reused = cached_or_compute(key, 512, || {
            calls.fetch_add(1, Ordering::Relaxed);
            MatteResult::Mask(low.clone())
        });
        assert_eq!(reused.as_deref(), Some(high.as_ref()));
        assert_eq!(calls.load(Ordering::Relaxed), 2, "a 512px request reuses the 1024px mask");

        cache_insert(key, 512, Some(low));
        let kept = cache_get(key, 1024);
        assert!(
            kept.is_some_and(|(edge, mask)| edge == 1024 && mask.as_deref() == Some(high.as_ref())),
            "a slower 512px write must not downgrade a 1024px entry"
        );
    }

    #[test]
    fn cache_keeps_empty_and_unavailable_but_retries_failed() {
        let mask = Arc::new(Image::filled(2, 2, 255));
        for (label, outcome) in [("empty", MatteResult::Empty), ("unavailable", MatteResult::Unavailable)] {
            let key = Hasher128::new().str("vision-subject-test").str(label).finish();
            let calls = AtomicUsize::new(0);
            let first = cached_or_compute(key, 512, || {
                calls.fetch_add(1, Ordering::Relaxed);
                outcome
            });
            let second = cached_or_compute(key, 512, || {
                calls.fetch_add(1, Ordering::Relaxed);
                MatteResult::Mask(mask.clone())
            });
            assert!(first.is_none() && second.is_none(), "{label} stays cached");
            assert_eq!(calls.load(Ordering::Relaxed), 1, "{label} is computed once");
        }

        let failed_key = Hasher128::new().str("vision-subject-test").str("failed").finish();
        let failed_calls = AtomicUsize::new(0);
        let first = cached_or_compute(failed_key, 512, || {
            failed_calls.fetch_add(1, Ordering::Relaxed);
            MatteResult::Failed
        });
        let retry = cached_or_compute(failed_key, 512, || {
            failed_calls.fetch_add(1, Ordering::Relaxed);
            MatteResult::Mask(mask.clone())
        });
        assert!(first.is_none());
        assert_eq!(retry.as_deref(), Some(mask.as_ref()));
        assert_eq!(failed_calls.load(Ordering::Relaxed), 2, "Failed is not cached");
    }

    #[test]
    fn cache_evicts_the_oldest_entry_after_64() {
        let key = |i| Hasher128::new().str("vision-subject-test").str("eviction").u64(i as u64).finish();
        let mask = Arc::new(Image::filled(1, 1, 255));
        for i in 0..CACHE_ENTRIES {
            let _ = cached_or_compute(key(i), 512, || MatteResult::Mask(mask.clone()));
        }
        let _ = cached_or_compute(key(CACHE_ENTRIES), 512, || MatteResult::Mask(mask.clone()));
        let misses = AtomicUsize::new(0);
        let evicted = cached_or_compute(key(0), 512, || {
            misses.fetch_add(1, Ordering::Relaxed);
            MatteResult::Empty
        });
        assert!(evicted.is_none());
        assert_eq!(misses.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn fallback_key_hashes_the_whole_downscaled_vision_input() {
        let mut image = Rgb32f::filled(64, 64, [0.2; 3]);
        let same = image.clone();
        let before = prepare_vision_input(&image).map(|input| rgba8_key(&input));
        let duplicate = prepare_vision_input(&same).map(|input| rgba8_key(&input));
        assert_eq!(before, duplicate);
        image.set(1, 1, [0.9; 3]);
        let changed = prepare_vision_input(&image).map(|input| rgba8_key(&input));
        assert_ne!(before, changed, "a pixel outside a sparse grid still changes the key");
    }

    #[test]
    fn actual_pixel_salt_separates_cache_keys() {
        let base = Hash128(17);
        assert_eq!(salted_source_key(base, 0), base);
        assert_ne!(salted_source_key(base, 1), base);
        assert_ne!(salted_source_key(base, 1), salted_source_key(base, 2));
    }

    #[test]
    fn vision_input_lifts_underexposed_and_rolls_off_hdr_highlights() {
        let dark = Rgb32f::from_fn(64, 4, |x, _| {
            let v = 0.02 + 0.03 * (x as f32 / 63.0);
            [v; 3]
        });
        let dark_rgba = srgb8_rgba(&dark);
        assert!(dark_rgba.is_some(), "valid dark input encodes");
        if let Some(dark_rgba) = dark_rgba {
            let pixels = dark_rgba.as_chunks::<4>().0;
            let min_dark = pixels.iter().map(|p| p[0]).min().unwrap_or(0);
            let max_dark = pixels.iter().map(|p| p[0]).max().unwrap_or(0);
            let raw_shadow = lightcraft_color::transfer::encode_srgb8(0.02);
            assert!(min_dark > raw_shadow, "underexposed values are lifted above direct sRGB: {min_dark} vs {raw_shadow}");
            assert!((80..=200).contains(&min_dark), "underexposed shadows are usable: {min_dark}");
            assert!(max_dark <= 200, "underexposed highlights are not clipped: {max_dark}");
            assert!(max_dark - min_dark >= 24, "underexposed tones stay separated: {min_dark}..{max_dark}");
        }

        let hdr = Rgb32f::from_fn(100, 4, |x, _| {
            [if x < 90 {
                0.18
            } else if x < 95 {
                2.0
            } else {
                4.0
            }; 3]
        });
        let hdr_rgba = srgb8_rgba(&hdr);
        assert!(hdr_rgba.is_some(), "valid HDR input encodes");
        if let Some(hdr_rgba) = hdr_rgba {
            let at = |x: usize| hdr_rgba.get(x * 4).copied().unwrap_or(0);
            let (mid, bright, brighter) = (at(0), at(92), at(97));
            assert!((80..=200).contains(&mid), "HDR midtones are usable: {mid}");
            assert!(bright > mid && brighter > bright, "HDR highlights keep their order: {mid}, {bright}, {brighter}");
            assert!(brighter < lightcraft_color::transfer::encode_srgb8(4.0), "HDR highlights roll off instead of clipping: {brighter}");
            assert!(brighter <= 250, "HDR highlights are not flat white: {brighter}");
            assert!(brighter - bright >= 8, "HDR highlights stay separated: {bright} vs {brighter}");
        }
    }
}
