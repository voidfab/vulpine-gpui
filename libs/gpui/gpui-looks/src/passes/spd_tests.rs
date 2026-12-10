//! The pyramid drawn on a Metal device of its own, held to its CPU twin (`crate::exposure::pyramid`): every level of
//! pictures from one pixel to 64 tiles across, byte and half-float sources, within 1e-3 (log2 luminance: a thousandth
//! of a stop; the GPU's `pow` and `log2` differ from the CPU's in the last bits), and the same answer when the dispatch
//! runs again (the last workgroup reset the counter).

use super::{Pyramid, Spd};
use crate::exposure::{log_lum, pyramid, Layout};
use crate::passes::{wgpu, Gpu};

/// The tolerance, log2 luminance.
const TOL: f32 = 1e-3;

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

/// A deterministic picture: RGB bytes from a hash of the pixel's place and `seed`.
fn bytes(size: (u32, u32), seed: u32) -> Vec<[u8; 3]> {
    (0..size.0 * size.1)
        .map(|i| {
            let mut x = i
                .wrapping_mul(2_654_435_761)
                .wrapping_add(seed.wrapping_mul(97));
            x ^= x >> 13;
            x = x.wrapping_mul(1_274_126_177);
            [
                (x & 0xff) as u8,
                ((x >> 8) & 0xff) as u8,
                ((x >> 16) & 0xff) as u8,
            ]
        })
        .collect()
}

fn texture(
    gpu: &Gpu,
    size: (u32, u32),
    format: wgpu::TextureFormat,
    data: &[u8],
    bpp: u32,
) -> wgpu::TextureView {
    let t = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("spd test picture"),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    gpu.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &t,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.0 * bpp),
            rows_per_image: Some(size.1),
        },
        wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
    );
    t.create_view(&wgpu::TextureViewDescriptor::default())
}

/// Dispatches the pyramid once (or `times`) and reads it back.
fn run(gpu: &Gpu, spd: &Spd, p: &Pyramid, times: u32) -> Vec<f32> {
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    for _ in 0..times {
        p.encode(spd, &mut encoder);
    }
    gpu.queue.submit([encoder.finish()]);
    p.read(gpu).expect("read back")
}

fn assert_close(layout: &Layout, gpu: &[f32], cpu: &[f32], what: &str) {
    assert_eq!(gpu.len(), cpu.len(), "{what}: one value a level's cell");
    for m in 1..=layout.levels {
        let (off, w, h) = layout.mip(m);
        for i in off..off + w * h {
            let (g, c) = (gpu[i as usize], cpu[i as usize]);
            assert!(
                (g - c).abs() <= TOL,
                "{what}: level {m} cell {} of {w}x{h}: GPU {g} CPU {c}",
                i - off
            );
        }
    }
}

#[test]
fn byte_pictures_match_the_twin_at_every_size() {
    let gpu = gpu();
    let spd = Spd::new(&gpu);
    for (n, size) in [
        (1, 1),
        (63, 17),
        (64, 64),
        (65, 1),
        (300, 200),
        (836, 528),
        (4096, 8),
    ]
    .into_iter()
    .enumerate()
    {
        let rgb = bytes(size, n as u32);
        let bgra: Vec<u8> = rgb.iter().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
        let view = texture(&gpu, size, wgpu::TextureFormat::Bgra8Unorm, &bgra, 4);
        let p = Pyramid::new(&gpu, &spd, &view, size, false).expect("a pyramid");
        let lum: Vec<f32> = rgb
            .iter()
            .map(|p| log_lum(p.map(|c| f32::from(c) / 255.0), false))
            .collect();
        let cpu = pyramid(p.layout(), &lum);
        let once = run(&gpu, &spd, &p, 1);
        assert_close(p.layout(), &once, &cpu, &format!("{size:?}"));
        // again, twice in one submission: the counter was put back, so the last workgroup is found again
        let again = run(&gpu, &spd, &p, 2);
        assert_close(p.layout(), &again, &cpu, &format!("{size:?} again"));
    }
}

#[test]
fn many_tiles_agree_run_after_run() {
    // the last workgroup reads every tile's mean: any one it read early would show here
    let gpu = gpu();
    let spd = Spd::new(&gpu);
    let size = (1500, 900);
    for seed in 0..12 {
        let rgb = bytes(size, 1000 + seed);
        let bgra: Vec<u8> = rgb.iter().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
        let view = texture(&gpu, size, wgpu::TextureFormat::Bgra8Unorm, &bgra, 4);
        let p = Pyramid::new(&gpu, &spd, &view, size, false).expect("a pyramid");
        let lum: Vec<f32> = rgb
            .iter()
            .map(|p| log_lum(p.map(|c| f32::from(c) / 255.0), false))
            .collect();
        let cpu = pyramid(p.layout(), &lum);
        assert_close(
            p.layout(),
            &run(&gpu, &spd, &p, 1),
            &cpu,
            &format!("seed {seed}"),
        );
    }
}

/// An f32 the half float holds exactly (a multiple of 1/1024 in 0..2) as its bits.
fn half(v: f32) -> u16 {
    if v == 0.0 {
        return 0;
    }
    let bits = v.to_bits();
    let exp = ((bits >> 23) & 0xff) as i32 - 127 + 15;
    let mant = (bits >> 13) & 0x3ff;
    ((exp as u32) << 10 | mant) as u16
}

#[test]
fn half_float_pictures_match_linear_and_encoded() {
    let gpu = gpu();
    let spd = Spd::new(&gpu);
    let size = (200, 90);
    let rgb: Vec<[f32; 3]> = bytes(size, 7)
        .iter()
        .map(|p| p.map(|c| f32::from(c) * 2.0 / 256.0))
        .collect();
    let data: Vec<u8> = rgb
        .iter()
        .flat_map(|p| [p[0], p[1], p[2], 1.0])
        .flat_map(|v| half(v).to_le_bytes())
        .collect();
    let view = texture(&gpu, size, wgpu::TextureFormat::Rgba16Float, &data, 8);
    for linear in [false, true] {
        let p = Pyramid::new(&gpu, &spd, &view, size, linear).expect("a pyramid");
        let lum: Vec<f32> = rgb.iter().map(|&p| log_lum(p, linear)).collect();
        let cpu = pyramid(p.layout(), &lum);
        assert_close(
            p.layout(),
            &run(&gpu, &spd, &p, 1),
            &cpu,
            &format!("linear {linear}"),
        );
    }
}

#[test]
fn a_picture_too_large_has_no_pyramid() {
    let gpu = gpu();
    let spd = Spd::new(&gpu);
    let view = texture(&gpu, (8, 8), wgpu::TextureFormat::Bgra8Unorm, &[0; 256], 4);
    assert!(Pyramid::new(&gpu, &spd, &view, (5000, 8), false).is_none());
    assert!(Pyramid::new(&gpu, &spd, &view, (8, 8), false).is_some());
}

/// A NaN pixel in a half-float picture is left out on the GPU as on the CPU: every level finite and within
/// the tolerance of the twin, which averages the other pixels.
#[test]
fn a_nan_pixel_is_left_out_on_the_gpu_too() {
    let gpu = gpu();
    let spd = Spd::new(&gpu);
    let size = (150, 70);
    let mut rgb: Vec<[f32; 3]> = bytes(size, 11)
        .iter()
        .map(|p| p.map(|c| f32::from(c) / 256.0))
        .collect();
    let mut data: Vec<u8> = rgb
        .iter()
        .flat_map(|p| [p[0], p[1], p[2], 1.0])
        .flat_map(|v| half(v).to_le_bytes())
        .collect();
    // pixel 77 is a half-float NaN in every channel
    for ch in 0..3 {
        data[77 * 8 + ch * 2..77 * 8 + ch * 2 + 2].copy_from_slice(&0x7e00u16.to_le_bytes());
    }
    rgb[77] = [f32::NAN; 3];
    let view = texture(&gpu, size, wgpu::TextureFormat::Rgba16Float, &data, 8);
    let p = Pyramid::new(&gpu, &spd, &view, size, false).expect("a pyramid");
    let lum: Vec<f32> = rgb.iter().map(|&p| log_lum(p, false)).collect();
    let cpu = pyramid(p.layout(), &lum);
    let got = run(&gpu, &spd, &p, 1);
    assert!(got.iter().all(|v| v.is_finite()), "every level finite");
    assert_close(p.layout(), &got, &cpu, "a NaN pixel");
}
