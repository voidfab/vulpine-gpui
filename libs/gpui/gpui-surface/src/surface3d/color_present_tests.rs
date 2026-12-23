//! What the present path keeps of a value past white, per output mode: a CAMetalLayer in no window (nothing on
//! screen), a surface over it on a headless device, configured by the producer's own [`configure`] (format, color
//! space and the layer's EDR flag, set again after every configure), one frame cleared to a value past 1, copied back
//! by the producer's own [`copy_rest`] and presented.
//!
//! * [`OutputColor::EdrEncoded`] keeps 2.0 and 4.0 in the drawable, tags the layer extended sRGB (encoded) and asks
//!   Core Animation for EDR, so the display shows them brighter than UI white up to its headroom;
//! * [`OutputColor::ExtendedSrgb`] keeps the same values but leaves EDR off (SDR wide gamut: white stays 1);
//! * the sRGB fallback (a layer that cannot take extended sRGB half floats) clamps them to 255 in the store.

use std::ffi::c_void;
use std::time::Duration;

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_quartz_core::CAMetalLayer;

use super::{acquire, configure, copy_rest, Target};
use crate::surface3d::{wgpu, CGColorSpace, Gpu, OutputColor, RestSnapshot};

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    static kCGColorSpaceSRGB: *const c_void;
    static kCGColorSpaceExtendedSRGB: *const c_void;
    static kCGColorSpaceExtendedLinearSRGB: *const c_void;
    fn CGColorSpaceCopyName(space: *mut CGColorSpace) -> *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFEqual(a: *const c_void, b: *const c_void) -> u8;
    fn CFRelease(cf: *const c_void);
}

/// The value cleared into every frame: red past white, green at half, blue at four times white.
const PAST_WHITE: wgpu::Color = wgpu::Color {
    r: 2.0,
    g: 0.5,
    b: 4.0,
    a: 1.0,
};

/// What the layer and the drawable say after one frame.
#[derive(Debug)]
struct Presented {
    format: wgpu::TextureFormat,
    /// `-[CAMetalLayer wantsExtendedDynamicRangeContent]`.
    edr: bool,
    /// The layer's color space by name (`srgb`, `extended-srgb`, `extended-linear-srgb`, `other`).
    space: &'static str,
    /// `-[CAMetalLayer pixelFormat]` (MTLPixelFormat: 80 BGRA8Unorm, 115 RGBA16Float).
    pixel_format: u64,
    /// The first texel read back, RGBA in 0..1 for bytes, as stored for half floats.
    texel: [f32; 4],
}

fn space_name(layer: *mut AnyObject) -> &'static str {
    // SAFETY: a live CAMetalLayer; the copied name is released here and the names compared are CoreGraphics' own.
    unsafe {
        let space: *mut CGColorSpace = msg_send![layer, colorspace];
        if space.is_null() {
            return "none";
        }
        let name = CGColorSpaceCopyName(space);
        if name.is_null() {
            return "unnamed";
        }
        let found = [
            (kCGColorSpaceSRGB, "srgb"),
            (kCGColorSpaceExtendedSRGB, "extended-srgb"),
            (kCGColorSpaceExtendedLinearSRGB, "extended-linear-srgb"),
        ]
        .into_iter()
        .find(|(known, _)| CFEqual(name, *known) != 0)
        .map_or("other", |(_, said)| said);
        CFRelease(name);
        found
    }
}

/// One frame through `color` on a fresh layer: configure, acquire, clear to [`PAST_WHITE`], copy, submit and present.
fn present(gpu: &Gpu, color: OutputColor) -> Presented {
    let layer = CAMetalLayer::new();
    let ptr = Retained::as_ptr(&layer) as *mut c_void;
    // SAFETY: the layer outlives the surface: the target is dropped before the layer at the end of this function.
    let surface = unsafe {
        gpu.instance
            .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(ptr))
    }
    .expect("a surface over a CAMetalLayer");
    let caps = surface.get_capabilities(&gpu.adapter);
    assert_eq!(
        color.resolve(&caps),
        Some(color),
        "this Mac's layer takes {color:?} ({:?})",
        caps.format_capabilities
    );
    let target = Target {
        surface,
        layer: ptr as usize,
        color,
        alpha: wgpu::CompositeAlphaMode::Opaque,
        // a rest snapshot makes the drawable a copy source, as a window with glass over it would
        snapshot: Some(RestSnapshot::new()),
    };
    assert!(
        configure(gpu, &target, (8, 8)),
        "{color:?}: configure refused"
    );
    let wgpu::CurrentSurfaceTexture::Success(texture) = acquire(&target, &Default::default())
    else {
        panic!("{color:?}: no drawable");
    };
    let view = texture
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("color_present"),
        });
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("color_present"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(PAST_WHITE),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    let format = texture.texture.format();
    let readback = copy_rest(gpu, &mut encoder, &texture.texture, color)
        .expect("the drawable is a copy source");
    {
        let _submitting = gpu.submit.lock();
        gpu.queue.submit([encoder.finish()]);
        gpu.queue.present(texture);
    }
    let slice = readback.buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r.is_ok());
    });
    let _ = gpu.device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(Duration::from_secs(2)),
    });
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2)),
        Ok(true),
        "{color:?}: map"
    );
    let texel = {
        let bytes = slice.get_mapped_range().expect("mapped");
        match format {
            wgpu::TextureFormat::Rgba16Float => std::array::from_fn(|i| {
                crate::surface3d::snapshot::half_to_f32(u16::from_le_bytes([
                    bytes[2 * i],
                    bytes[2 * i + 1],
                ]))
            }),
            wgpu::TextureFormat::Bgra8Unorm => {
                [bytes[2], bytes[1], bytes[0], bytes[3]].map(|b| f32::from(b) / 255.0)
            }
            other => panic!("{color:?}: unexpected drawable format {other:?}"),
        }
    };
    readback.buffer.unmap();
    let raw = ptr as *mut AnyObject;
    // SAFETY: the layer is alive (held above) and these are CAMetalLayer's own getters.
    let (edr, pixel_format) = unsafe {
        let edr: bool = msg_send![raw, wantsExtendedDynamicRangeContent];
        let pixel_format: usize = msg_send![raw, pixelFormat];
        (edr, pixel_format as u64)
    };
    let presented = Presented {
        format,
        edr,
        space: space_name(raw),
        pixel_format,
        texel,
    };
    drop(target);
    drop(layer);
    presented
}

fn headless() -> Option<Gpu> {
    match Gpu::headless() {
        Ok(gpu) => Some(gpu),
        Err(e) => {
            eprintln!("color_present: BLOCKED, no Metal device: {e}");
            None
        }
    }
}

#[test]
fn color_present_edr_encoded_keeps_values_past_white_and_asks_for_edr() {
    let Some(gpu) = headless() else { return };
    let p = present(&gpu, OutputColor::EdrEncoded);
    println!("color_present EdrEncoded: {p:?}");
    assert_eq!(p.format, wgpu::TextureFormat::Rgba16Float);
    assert_eq!(p.pixel_format, 115, "the layer draws RGBA16Float");
    assert_eq!(p.space, "extended-srgb", "encoded, not linear");
    assert!(p.edr, "the layer asks Core Animation for EDR");
    assert_eq!(
        p.texel,
        [2.0, 0.5, 4.0, 1.0],
        "no clamp between the scene and the drawable"
    );
}

#[test]
fn color_present_extended_srgb_keeps_the_value_with_edr_off() {
    let Some(gpu) = headless() else { return };
    let p = present(&gpu, OutputColor::ExtendedSrgb);
    println!("color_present ExtendedSrgb: {p:?}");
    assert_eq!(p.space, "extended-srgb");
    assert!(
        !p.edr,
        "SDR wide gamut: white stays 1 (wgpu turns EDR on; the tag turns it off)"
    );
    assert_eq!(p.texel, [2.0, 0.5, 4.0, 1.0]);
}

#[test]
fn color_present_the_sdr_fallback_clamps_at_white() {
    let Some(gpu) = headless() else { return };
    // a layer that cannot take extended sRGB half floats: the request resolves to bytes before any scene is built
    let only_bytes = wgpu::SurfaceCapabilities {
        format_capabilities: vec![wgpu::SurfaceFormatCapabilities {
            format: OutputColor::Srgb.format(),
            color_spaces: wgpu::SurfaceColorSpaces::SRGB,
        }],
        ..Default::default()
    };
    let fallback = OutputColor::EdrEncoded
        .resolve(&only_bytes)
        .expect("a fallback");
    assert_eq!(fallback, OutputColor::Srgb);
    let p = present(&gpu, fallback);
    println!("color_present fallback: {p:?}");
    assert_eq!(p.format, wgpu::TextureFormat::Bgra8Unorm);
    assert_eq!(p.space, "srgb");
    assert!(!p.edr);
    let [r, g, b, a] = p.texel;
    assert_eq!(
        [r, b, a],
        [1.0; 3],
        "past white clamps to 255: {:?}",
        p.texel
    );
    assert!((g - 0.5).abs() <= 1.0 / 255.0, "half stays half: {g}");
}
