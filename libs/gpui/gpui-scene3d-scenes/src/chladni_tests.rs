//! The Chladni look's mode mapping, the sand gathering on the nodal lines (the grain buffer read back on a headless
//! Metal device) and the settle to rest.

use super::{modes_for, radius_for, Chladni, ChladniControl, Eigenmode, BAND_HZ, GRAINS, MODES};
use vulpine_gpui_surface::offscreen::{render, Offscreen};
use vulpine_gpui_surface::{wgpu, Gpu, Wake, FORMAT};

#[test]
fn the_frequency_maps_to_a_rising_mode_radius() {
    let (lo, hi) = (radius_for(BAND_HZ.0), radius_for(BAND_HZ.1));
    assert!(lo < radius_for(440.0) && radius_for(440.0) < hi);
    assert_eq!(radius_for(1.0), lo, "below the band holds the low end");
    assert_eq!(radius_for(1e6), hi, "above the band holds the high end");
}

#[test]
fn a_drive_excites_mirrored_modes_near_its_radius() {
    let m = modes_for(radius_for(600.0));
    let used: Vec<&Eigenmode> = m.iter().filter(|x| x.weight > 0.0).collect();
    assert!(used.len() >= 2 && used.len() <= MODES);
    for pair in used.chunks(2) {
        if let [a, b] = pair
            && a.m != a.n
        {
            assert_eq!((a.m, a.n), (b.n, b.m), "each mode comes with its mirror");
        }
    }
}

/// The plate's field at (x, y) under `modes`.
fn field(modes: &[Eigenmode; MODES], x: f32, y: f32) -> f32 {
    let pi = std::f32::consts::PI;
    modes
        .iter()
        .map(|m| m.weight * (m.m as f32 * pi * x).sin() * (m.n as f32 * pi * y).sin())
        .sum()
}

fn grains_of(gpu: &Gpu, scene: &Chladni) -> Vec<[f32; 4]> {
    let size = scene.grains.size();
    let read = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("grains read"),
        size,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut enc = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    enc.copy_buffer_to_buffer(&scene.grains, 0, &read, 0, size);
    gpu.queue.submit([enc.finish()]);
    let slice = read.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.expect("mapped"));
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    let data = slice.get_mapped_range().expect("mapped range");
    data.as_chunks::<16>()
        .0
        .iter()
        .map(|c| {
            std::array::from_fn(|i| f32::from_le_bytes(c[i * 4..i * 4 + 4].try_into().unwrap()))
        })
        .collect()
}

fn mean_abs_field(modes: &[Eigenmode; MODES], grains: &[[f32; 4]]) -> f32 {
    grains
        .iter()
        .map(|g| field(modes, g[0], g[1]).abs())
        .sum::<f32>()
        / grains.len() as f32
}

#[test]
fn the_sand_gathers_on_the_nodal_lines_and_regathers_when_retuned() {
    let gpu = Gpu::headless().expect("a Metal device");
    let control = ChladniControl::new();
    control.set_frequency(600.0);
    control.set_level(0.5);
    let mut scene = Chladni::new(&gpu, FORMAT, control.clone());
    let target = Offscreen::new(&gpu, (256, 256));
    let modes = modes_for(radius_for(600.0));
    let start = mean_abs_field(&modes, &grains_of(&gpu, &scene));
    for n in 0..240 {
        target.draw(&gpu, &mut scene, n as f64 / 120.0, 1.0);
    }
    let gathered = mean_abs_field(&modes, &grains_of(&gpu, &scene));
    assert!(
        gathered < start * 0.5,
        "grains settle toward |w| = 0: {start} -> {gathered}"
    );
    // Retune: the old figure's lines are not the new figure's, so |w_new| rises, then falls again.
    control.set_frequency(1800.0);
    let new = modes_for(radius_for(1800.0));
    let before = mean_abs_field(&new, &grains_of(&gpu, &scene));
    for n in 240..720 {
        target.draw(&gpu, &mut scene, n as f64 / 120.0, 1.0);
    }
    let after = mean_abs_field(&new, &grains_of(&gpu, &scene));
    assert!(
        after < before * 0.7,
        "the sand re-forms on the new figure: {before} -> {after}"
    );
    assert_eq!(grains_of(&gpu, &scene).len(), GRAINS as usize);
}

#[test]
fn the_plate_rests_after_the_voice_stops() {
    let gpu = Gpu::headless().expect("a Metal device");
    let control = ChladniControl::new();
    control.set_level(0.6);
    let mut scene = Chladni::with_grains(&gpu, FORMAT, control.clone(), 2_000);
    let first = render(&gpu, &mut scene, (64, 64), 1.0, 0.0).expect("drawn");
    assert_eq!(first.wake, Wake::Frame, "a driven plate draws");
    control.set_level(0.0);
    let mut wake = Wake::Frame;
    for n in 1..=400 {
        wake = render(&gpu, &mut scene, (64, 64), 1.0, n as f64 / 120.0)
            .expect("drawn")
            .wake;
    }
    assert_eq!(
        wake,
        Wake::Idle,
        "after the settle the scene asks for nothing"
    );
}
