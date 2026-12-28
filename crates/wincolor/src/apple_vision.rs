//! macOS Vision foreground-subject masks.

use crate::{SubjectMask, SubjectMaskOutcome};
use objc2::AnyThread;
use objc2::rc::autoreleasepool;
use objc2::runtime::AnyClass;
use objc2_core_foundation::CFData;
use objc2_core_graphics::{CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo, kCGColorSpaceSRGB};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetDataSize, CVPixelBufferGetHeight,
    CVPixelBufferGetPixelFormatType, CVPixelBufferGetWidth, CVPixelBufferIsPlanar, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress, kCVPixelFormatType_OneComponent8, kCVPixelFormatType_OneComponent32Float, kCVReturnSuccess,
};
use objc2_foundation::{NSArray, NSDictionary};
use objc2_vision::{VNGenerateForegroundInstanceMaskRequest, VNImageRequestHandler, VNRequest};

const MAX_DIMENSION: usize = 4096;

/// Segment the foreground subject of an opaque RGBA8 image using macOS Vision.
pub(super) fn foreground_subject_mask_rgba8(width: usize, height: usize, rgba: &[u8]) -> SubjectMaskOutcome {
    if width == 0 || height == 0 || width.max(height) > MAX_DIMENSION {
        return SubjectMaskOutcome::Failed;
    }
    if width.checked_mul(height).and_then(|pixels| pixels.checked_mul(4)) != Some(rgba.len()) {
        return SubjectMaskOutcome::Failed;
    }
    // The foreground-instance request exists from macOS 14 on; older systems lack the class.
    if AnyClass::get(c"VNGenerateForegroundInstanceMaskRequest").is_none() {
        return SubjectMaskOutcome::Unavailable;
    }
    autoreleasepool(|_| run_vision(width, height, rgba))
}

fn run_vision(width: usize, height: usize, rgba: &[u8]) -> SubjectMaskOutcome {
    let data = CFData::from_bytes(rgba);
    let Some(provider) = CGDataProvider::with_cf_data(Some(&data)) else { return SubjectMaskOutcome::Failed };
    // SAFETY: kCGColorSpaceSRGB is an immutable Core Graphics constant valid for the process
    // lifetime; reading it only creates a retained color space below.
    let name = unsafe { kCGColorSpaceSRGB };
    let Some(space) = CGColorSpace::with_name(Some(name)) else { return SubjectMaskOutcome::Failed };
    let Some(bytes_per_row) = width.checked_mul(4) else { return SubjectMaskOutcome::Failed };
    // SAFETY: width and height are nonzero and at most MAX_DIMENSION, bytes_per_row is exactly
    // width * 4, and provider retains an immutable CFData copy of the validated RGBA slice. The
    // sRGB space, 8-bit RGBA layout with an ignored final alpha byte, and null decode table are
    // valid for a buffer of exactly bytes_per_row * height bytes, which CGImage retains.
    let image = unsafe {
        CGImage::new(
            width,
            height,
            8,
            32,
            bytes_per_row,
            Some(&space),
            CGBitmapInfo(CGImageAlphaInfo::NoneSkipLast.0),
            Some(&provider),
            std::ptr::null(),
            true,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    };
    let Some(image) = image else { return SubjectMaskOutcome::Failed };
    let options = NSDictionary::new();
    // SAFETY: options is an empty dictionary of the handler's exact key and value types, image is a
    // valid immutable CGImage retained by the handler, and the handler is safe on worker threads.
    let handler = unsafe { VNImageRequestHandler::initWithCGImage_options(VNImageRequestHandler::alloc(), &image, &options) };
    // SAFETY: the runtime class check above confirmed this request class exists; new allocates and
    // initializes it with no arguments or completion handler.
    let request = unsafe { VNGenerateForegroundInstanceMaskRequest::new() };
    let request_ref: &VNRequest = &request;
    let requests = NSArray::from_slice(&[request_ref]);
    if handler.performRequests_error(&requests).is_err() {
        return SubjectMaskOutcome::Failed;
    }
    // SAFETY: performRequests_error returned success synchronously, so the request has completed
    // and its results property is valid to read on this thread.
    let Some(results) = (unsafe { request.results() }) else { return SubjectMaskOutcome::Empty };
    if results.count() == 0 {
        return SubjectMaskOutcome::Empty;
    }
    let observation = results.objectAtIndex(0);
    // SAFETY: observation is a valid VNInstanceMaskObservation returned by the completed request;
    // allInstances takes no pointer arguments and returns a retained index set.
    let instances = unsafe { observation.allInstances() };
    if instances.count() == 0 {
        return SubjectMaskOutcome::Empty;
    }
    // SAFETY: instances is the nonempty index set obtained from this observation, and handler is
    // the live handler that performed the request; the method takes references only and returns a
    // retained pixel buffer or an error.
    let Ok(pixel_buffer) = (unsafe { observation.generateScaledMaskForImageForInstances_fromRequestHandler_error(&instances, &handler) }) else {
        return SubjectMaskOutcome::Failed;
    };
    copy_mask(&pixel_buffer)
}

struct PixelBufferReadGuard<'a> {
    buffer: &'a CVPixelBuffer,
}

impl Drop for PixelBufferReadGuard<'_> {
    fn drop(&mut self) {
        // SAFETY: this guard is created only after CVPixelBufferLockBaseAddress succeeded with
        // ReadOnly for the same retained buffer, and Drop runs exactly once, so the unlock matches
        // an active lock.
        let _ = unsafe { CVPixelBufferUnlockBaseAddress(self.buffer, CVPixelBufferLockFlags::ReadOnly) };
    }
}

fn lock_read(buffer: &CVPixelBuffer) -> Option<PixelBufferReadGuard<'_>> {
    // SAFETY: buffer is a valid retained CVPixelBuffer reference, and a read-only lock only asks
    // CoreVideo to make its existing backing bytes accessible; a failure returns an error code and
    // no guard is constructed.
    if unsafe { CVPixelBufferLockBaseAddress(buffer, CVPixelBufferLockFlags::ReadOnly) } != kCVReturnSuccess {
        return None;
    }
    Some(PixelBufferReadGuard { buffer })
}

fn copy_mask(buffer: &CVPixelBuffer) -> SubjectMaskOutcome {
    if CVPixelBufferIsPlanar(buffer) {
        return SubjectMaskOutcome::Failed;
    }
    let width = CVPixelBufferGetWidth(buffer);
    let height = CVPixelBufferGetHeight(buffer);
    if width == 0 || height == 0 || width.max(height) > MAX_DIMENSION {
        return SubjectMaskOutcome::Failed;
    }
    let format = CVPixelBufferGetPixelFormatType(buffer);
    let Some(row_bytes) = mask_row_bytes(format, width) else { return SubjectMaskOutcome::Failed };
    let Some(_guard) = lock_read(buffer) else { return SubjectMaskOutcome::Failed };
    let stride = CVPixelBufferGetBytesPerRow(buffer);
    let data_size = CVPixelBufferGetDataSize(buffer);
    if stride < row_bytes {
        return SubjectMaskOutcome::Failed;
    }
    let Some(last_row) = height.checked_sub(1).and_then(|rows| stride.checked_mul(rows)) else { return SubjectMaskOutcome::Failed };
    if last_row.checked_add(row_bytes).is_none_or(|end| end > data_size) {
        return SubjectMaskOutcome::Failed;
    }
    let base = CVPixelBufferGetBaseAddress(buffer);
    if base.is_null() {
        return SubjectMaskOutcome::Failed;
    }
    // SAFETY: the successful read-only lock is held by _guard through the copy below. CoreVideo
    // returned a non-null base pointer and data_size bytes valid for that locked mapping, and the
    // stride and row-size checks above keep every row slice inside data_size. The slice is only
    // read and does not outlive the guard.
    let bytes = unsafe { std::slice::from_raw_parts(base.cast::<u8>(), data_size) };
    let Some(pixels) = width.checked_mul(height) else { return SubjectMaskOutcome::Failed };
    let mut alpha = Vec::with_capacity(pixels);
    for y in 0..height {
        let Some(start) = y.checked_mul(stride) else { return SubjectMaskOutcome::Failed };
        let Some(end) = start.checked_add(row_bytes) else { return SubjectMaskOutcome::Failed };
        let Some(row) = bytes.get(start..end) else { return SubjectMaskOutcome::Failed };
        if format == kCVPixelFormatType_OneComponent8 {
            alpha.extend_from_slice(row);
        } else {
            for pixel in row.as_chunks::<4>().0 {
                alpha.push(float_to_byte(f32::from_ne_bytes(*pixel)));
            }
        }
    }
    if alpha.iter().any(|&a| a != 0) { SubjectMaskOutcome::Mask(SubjectMask { width, height, alpha }) } else { SubjectMaskOutcome::Empty }
}

fn mask_row_bytes(format: u32, width: usize) -> Option<usize> {
    if format == kCVPixelFormatType_OneComponent8 {
        Some(width)
    } else if format == kCVPixelFormatType_OneComponent32Float {
        width.checked_mul(4)
    } else {
        None
    }
}

fn float_to_byte(value: f32) -> u8 {
    if value.is_nan() { 0 } else { (value.clamp(0.0, 1.0) * 255.0).round() as u8 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_portrait(width: usize, height: usize) -> Vec<u8> {
        let (wf, hf) = (width as f32, height as f32);
        let cx = wf * 0.5;
        let mut rgba = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            let fy = y as f32;
            for x in 0..width {
                let fx = x as f32;
                let head = ((fx - cx) / (wf * 0.16)).powi(2) + ((fy - hf * 0.36) / (hf * 0.18)).powi(2);
                let face = ((fx - cx) / (wf * 0.105)).powi(2) + ((fy - hf * 0.38) / (hf * 0.13)).powi(2);
                let shoulder = wf * 0.12 + (fy - hf * 0.54).max(0.0) * (wf / hf) * 0.42;
                let torso = fy > hf * 0.54 && (fx - cx).abs() < shoulder;
                let pixel = if face <= 1.0 {
                    [224, 176, 142, 255]
                } else if head <= 1.0 {
                    [43, 31, 28, 255]
                } else if torso {
                    [31, 83, 101, 255]
                } else {
                    [205, 221, 235, 255]
                };
                rgba.extend_from_slice(&pixel);
            }
        }
        rgba
    }

    #[test]
    fn rejects_invalid_dimensions_and_lengths() {
        assert_eq!(foreground_subject_mask_rgba8(0, 1, &[]), SubjectMaskOutcome::Failed);
        assert_eq!(foreground_subject_mask_rgba8(1, 0, &[]), SubjectMaskOutcome::Failed);
        assert_eq!(foreground_subject_mask_rgba8(1, 1, &[255, 255, 255]), SubjectMaskOutcome::Failed);
        assert_eq!(foreground_subject_mask_rgba8(1, 1, &[255; 5]), SubjectMaskOutcome::Failed);
        assert_eq!(foreground_subject_mask_rgba8(MAX_DIMENSION + 1, 1, &vec![255; (MAX_DIMENSION + 1) * 4]), SubjectMaskOutcome::Failed);
    }

    #[test]
    fn real_vision_execution_returns_a_consistent_mask_or_none() {
        let (width, height) = (512, 512);
        let rgba = synthetic_portrait(width, height);
        let supported = AnyClass::get(c"VNGenerateForegroundInstanceMaskRequest").is_some();
        let outcome = foreground_subject_mask_rgba8(width, height, &rgba);
        if !supported {
            assert_eq!(outcome, SubjectMaskOutcome::Unavailable);
            return;
        }
        assert_ne!(outcome, SubjectMaskOutcome::Failed);
        if let SubjectMaskOutcome::Mask(mask) = outcome {
            assert!(mask.width > 0 && mask.height > 0);
            assert_eq!(mask.alpha.len(), mask.width * mask.height);
            assert!(mask.alpha.iter().any(|&a| a > 0));
        }
    }
}
