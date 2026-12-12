//! A separate Metal sublayer for the photo, attached only to the exact
//! AppKit view the desktop host owns. All AppKit access stays on its thread.
use half::f16;
use objc2::{MainThreadMarker, rc::Retained, runtime::ProtocolObject};
use objc2_app_kit::{NSApplication, NSView};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGColorSpace, kCGColorSpaceDisplayP3, kCGColorSpaceExtendedLinearDisplayP3};
use objc2_metal::{
    MTLBlitCommandEncoder, MTLCommandBuffer, MTLCommandBufferStatus, MTLCommandEncoder, MTLCommandQueue, MTLCreateSystemDefaultDevice, MTLDevice,
    MTLOrigin, MTLPixelFormat, MTLResourceOptions, MTLSize, MTLTexture,
};
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer, CATransaction};
use raw_window_handle::{RawWindowHandle, WindowHandle};
use std::ptr::NonNull;

type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Extended,
    DisplayP3,
}
impl Format {
    fn metal(self) -> MTLPixelFormat {
        match self {
            Self::Extended => MTLPixelFormat::RGBA16Float,
            Self::DisplayP3 => MTLPixelFormat::RGB10A2Unorm,
        }
    }
}

pub struct Pixels {
    format: Format,
    width: usize,
    height: usize,
    stride: usize,
    bytes: Vec<u8>,
}

impl Pixels {
    /// Quantize the encoded P3 channels once from 16 to 10 bits. In
    /// RGB10A2 the low ten bits hold red and the top two hold alpha.
    pub fn p3(width: usize, height: usize, rgb: &[u16]) -> Result<Self> {
        if width == 0 || height == 0 || width.max(height) > 8192 || rgb.len() != width * height * 3 {
            return Err("Unsupported canvas size");
        }
        let stride = (width * 4).next_multiple_of(256);
        let mut bytes = vec![0; stride * height];
        let q = |c: u16| (u32::from(c) * 1023 + 32767) / 65535;
        for (row, src) in bytes.chunks_exact_mut(stride).zip(rgb.chunks_exact(width * 3)) {
            for (p, &[r, g, b]) in row.as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks::<3>().0) {
                let packed = q(r) | (q(g) << 10) | (q(b) << 20) | (3 << 30);
                *p = packed.to_le_bytes();
            }
        }
        Ok(Self { format: Format::DisplayP3, width, height, stride, bytes })
    }

    /// Pack scene-linear Display P3. Compress just the over-limit colors,
    /// scaling RGB together to avoid changing the hue at the display peak.
    pub fn extended(width: usize, height: usize, rgb: &[f32], headroom: f32) -> Result<Self> {
        if !headroom.is_finite() || headroom <= 1.0 || headroom > 65504.0 {
            return Err("The screen has no available HDR headroom");
        }
        if width == 0 || height == 0 || width.max(height) > 8192 || rgb.len() != width * height * 3 {
            return Err("Unsupported canvas size");
        }
        let stride = (width * 8).next_multiple_of(256);
        let mut bytes = vec![0; stride * height];
        for (row, src) in bytes.chunks_exact_mut(stride).zip(rgb.chunks_exact(width * 3)) {
            for (pixel, c) in row.as_chunks_mut::<8>().0.iter_mut().zip(src.as_chunks::<3>().0) {
                if c.iter().any(|v| !v.is_finite()) {
                    return Err("Invalid display sample");
                }
                let peak = c[0].max(c[1]).max(c[2]);
                let k = if peak > headroom { headroom / peak } else { 1.0 };
                for (dest, v) in pixel.as_chunks_mut::<2>().0.iter_mut().zip([c[0] * k, c[1] * k, c[2] * k, 1.0]) {
                    dest.copy_from_slice(&f16::from_f32(v.max(0.0)).to_le_bytes());
                }
            }
        }
        Ok(Self { format: Format::Extended, width, height, stride, bytes })
    }
}

pub struct Canvas {
    format: Format,
    view: Retained<NSView>,
    layer: Retained<CAMetalLayer>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
}

fn transaction<T>(f: impl FnOnce() -> T) -> T {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    let value = f();
    CATransaction::commit();
    value
}

impl Canvas {
    pub fn format(&self) -> Format {
        self.format
    }
    pub fn attach(handle: WindowHandle<'_>, format: Format) -> Result<Self> {
        if !objc2::available!(macos = 10.15) {
            return Err("HDR display needs macOS 10.15 or later");
        }
        let RawWindowHandle::AppKit(appkit) = handle.as_raw() else { return Err("No AppKit canvas") };
        let mtm = MainThreadMarker::new().ok_or("The photo canvas needs the main thread")?;
        // Resolve by identity through AppKit instead of dereferencing a raw window pointer.
        let view = NSApplication::sharedApplication(mtm)
            .windows()
            .iter()
            .filter_map(|w| w.contentView())
            .find(|v| Retained::as_ptr(v).cast::<std::ffi::c_void>() == appkit.ns_view.as_ptr().cast_const())
            .ok_or("No matching AppKit view")?;
        let parent = view.layer().ok_or("No layer available for this window")?;
        let device = MTLCreateSystemDefaultDevice().ok_or("Metal is unavailable")?;
        let queue = device.newCommandQueue().ok_or("Could not create a Metal command queue")?;
        // SAFETY: This immutable Core Graphics name is defined for the lifetime
        // of the process on supported macOS versions.
        let name = unsafe {
            match format {
                Format::Extended => kCGColorSpaceExtendedLinearDisplayP3,
                Format::DisplayP3 => kCGColorSpaceDisplayP3,
            }
        };
        let space = CGColorSpace::with_name(Some(name)).ok_or("The requested P3 color space is unavailable")?;
        let layer = CAMetalLayer::new();
        layer.setDevice(Some(&device));
        layer.setPixelFormat(format.metal());
        layer.setColorspace(Some(&space));
        layer.setFramebufferOnly(false);
        layer.setWantsExtendedDynamicRangeContent(format == Format::Extended);
        layer.setHidden(true);
        transaction(|| parent.addSublayer(&layer));
        Ok(Self { format, view, layer, queue })
    }

    pub fn headroom(&self) -> Result<f32> {
        let screen = self.view.window().and_then(|w| w.screen()).ok_or("No active display")?;
        let h = screen.maximumExtendedDynamicRangeColorComponentValue() as f32;
        if h.is_finite() && h > 1.0 { Ok(h) } else { Err("The screen has no available HDR headroom") }
    }

    pub fn hide(&self) {
        transaction(|| self.layer.setHidden(true));
    }

    /// Bounds relative to the top-left of the host view as fractions of its size.
    pub fn position(&self, rect: [f64; 4]) -> Result<()> {
        let [x, y, w, h] = rect;
        if !rect.iter().all(|v| v.is_finite() && *v >= 0.0) || w <= 0.0 || h <= 0.0 || x + w > 1.001 || y + h > 1.001 {
            return Err("Invalid photo bounds");
        }
        let parent = self.layer.superlayer().ok_or("The photo layer is detached")?;
        let bounds = parent.bounds();
        let top = if parent.isGeometryFlipped() { y } else { 1.0 - y - h };
        let rect = CGRect {
            origin: CGPoint { x: bounds.origin.x + x * bounds.size.width, y: bounds.origin.y + top * bounds.size.height },
            size: CGSize { width: w * bounds.size.width, height: h * bounds.size.height },
        };
        transaction(|| {
            self.layer.setFrame(rect);
            self.layer.setHidden(false);
        });
        Ok(())
    }

    pub fn upload(&self, p: &Pixels) -> Result<()> {
        upload(&self.layer, &self.queue, p)
    }
}

fn upload(layer: &CAMetalLayer, queue: &ProtocolObject<dyn MTLCommandQueue>, p: &Pixels) -> Result<()> {
    let device = queue.device();
    let ptr = NonNull::new(p.bytes.as_ptr().cast_mut().cast()).ok_or("Missing image buffer")?;
    // SAFETY: Metal copies exactly the length of the immutable, initialized
    // byte slice synchronously. Its pointer is valid throughout this call.
    let src = unsafe { device.newBufferWithBytes_length_options(ptr, p.bytes.len(), MTLResourceOptions::StorageModeShared) }
        .ok_or("Metal could not allocate the photo buffer")?;
    layer.setDrawableSize(CGSize { width: p.width as f64, height: p.height as f64 });
    let drawable = layer.nextDrawable().ok_or("Metal has no drawable for the photo")?;
    let dst = drawable.texture();
    if dst.width() != p.width || dst.height() != p.height || dst.pixelFormat() != p.format.metal() {
        return Err("Unexpected Metal photo format");
    }
    let command = queue.commandBuffer().ok_or("Could not start a Metal upload")?;
    let blit = command.blitCommandEncoder().ok_or("Could not create a Metal transfer")?;
    // SAFETY: Pixels is privately constructed with 256-byte-aligned rows
    // of width*8 (float) or width*4 (10-bit) bytes plus final-row padding. Slice
    // and mip zero exactly match the verified 2D drawable. The retained
    // command buffer owns both resources until the GPU completes its copy.
    unsafe {
        blit.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                &src,0,p.stride,0,MTLSize{width:p.width,height:p.height,depth:1},&dst,0,0,MTLOrigin{x:0,y:0,z:0});
    }
    blit.endEncoding();
    command.presentDrawable(ProtocolObject::from_ref(&*drawable));
    command.commit();
    command.waitUntilCompleted();
    if command.status() != MTLCommandBufferStatus::Completed {
        return Err("Metal rejected the frame");
    }
    Ok(())
}

impl Drop for Canvas {
    fn drop(&mut self) {
        transaction(|| self.layer.removeFromSuperlayer());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metal_accepts_a_padded_float_upload_to_a_real_drawable() {
        let Some(device) = MTLCreateSystemDefaultDevice() else {
            lightcraft_testkit::skip!(Gpu, "Metal not available");
            return;
        };
        let queue = device.newCommandQueue().unwrap();
        let layer = CAMetalLayer::new();
        layer.setDevice(Some(&device));
        layer.setPixelFormat(MTLPixelFormat::RGBA16Float);
        layer.setFramebufferOnly(false);
        let pixels = Pixels::extended(35, 7, &[0.25, 0.5, 1.5].repeat(35 * 7), 2.0).unwrap();
        upload(&layer, &queue, &pixels).unwrap();
        assert!(layer.drawableSize().width > layer.drawableSize().height);
    }

    #[test]
    fn packed_p3_retains_sub_eight_bit_changes_and_uploads_as_ten_bit() {
        let p = Pixels::p3(2, 1, &[32768, 0, 65535, 32832, 0, 65535]).unwrap();
        let unpack = |i: usize| u32::from_le_bytes(p.bytes.as_chunks::<4>().0[i]);
        assert!(unpack(1) & 1023 > unpack(0) & 1023);
        assert_eq!((unpack(0) >> 10) & 1023, 0);
        assert_eq!(unpack(0) >> 20, 4095);
        let Some(device) = MTLCreateSystemDefaultDevice() else {
            lightcraft_testkit::skip!(Gpu, "Metal not available");
            return;
        };
        let queue = device.newCommandQueue().unwrap();
        let layer = CAMetalLayer::new();
        layer.setDevice(Some(&device));
        layer.setPixelFormat(MTLPixelFormat::RGB10A2Unorm);
        layer.setFramebufferOnly(false);
        upload(&layer, &queue, &p).unwrap();
        let wrong = Pixels::extended(2, 1, &[0.0; 6], 2.0).unwrap();
        assert!(upload(&layer, &queue, &wrong).is_err());
    }

    #[test]
    fn float_rows_preserve_highlights_and_keep_hue_at_the_display_ceiling() {
        let rgb = [0.25, 0.5, 1.0, 4.0, 2.0, 1.0];
        let p = Pixels::extended(1, 2, &rgb, 2.0).unwrap();
        let read = |i| f16::from_le_bytes([p.bytes[i], p.bytes[i + 1]]).to_f32();
        assert!(read(p.stride) > read(4));
        assert_eq!(read(p.stride + 2) * 2.0, read(p.stride));
        assert_eq!(read(p.stride + 6), read(6));
        assert!(Pixels::extended(1, 2, &rgb, 1.0).is_err());
        assert!(Pixels::extended(1, 2, &rgb[..5], 2.0).is_err());
    }
}
