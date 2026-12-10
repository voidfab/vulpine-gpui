//! Mercury live and quiet (listening, the mic on, nobody talking) reshapes, and does not pulse or breathe. All light is
//! measured on the liquid alone (inside the glass band).
//!
//! - the ball's size holds within 1 % (nothing swells);
//! - its light never swings as a whole. A pulse is the whole picture brightening or dimming together; a mass of mirror
//!   changing shape moves light from place to place, and its mean wanders as dark shoulders lengthen and shorten. So:
//!   from one tenth of a second to the next the mean moves under 1.5 % (a voice-driven pulse swings several per cent in
//!   that time); half a second apart, the change of the mean is a small part of the change there is (together-ness: 1
//!   is a pure pulse, 0 pure motion); and over 40 s the mean has no periodic part between 0.1 and 1 Hz as deep as half
//!   of a 10 % breath (the same measure is shown to see such a breath when one is put on the series). The mean's whole
//!   wander over 20 s is printed and held under two fifths as a backstop only: it is slow and not periodic (masses
//!   crossing between the ball's bright and dark sides), which the three checks above are what tell from a pulse;
//! - the liquid's features travel: blocks of the picture are found shifted from one second to the next;
//! - it reshapes at blob scale, judged against the same shader's own two ends: a frozen picture (correlation 1, what
//!   Idle draws) and two pictures 20 s and more apart (unrelated arrangements).
//!
//! At Idle the orb rests (the registry's house rule: its clocks stop, 0 frames), a still frame; so under Reduce Motion.

use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
use crate::{find, FaceInputs, OrbFace, Phase};

const SIDE: u32 = 128;
const HZ: f64 = 60.0;

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    let mut future = std::pin::pin!(future);
    loop {
        if let std::task::Poll::Ready(out) = future.as_mut().poll(&mut cx) {
            return out;
        }
        std::thread::yield_now();
    }
}

fn luma(p: &[u8]) -> f64 {
    0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2])
}

/// The picture's luma as a grid (the body's pixels only; the rest 0).
fn grid(rgba: &[u8]) -> Vec<f64> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .map(|p| if p[3] >= 252 { luma(p) } else { 0.0 })
        .collect()
}

/// The liquid's mean luma: the pixels within 46 px of the centre (at 128 px the liquid ends 50.7 px out; the glass
/// band, the rim line and the halo beyond it are left out, so the shell's steady light does not dilute a swing).
fn liquid_light(rgba: &[u8]) -> f64 {
    let side = SIDE as i32;
    let (mut sum, mut count) = (0.0, 0.0);
    for (i, p) in rgba.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (i as i32 % side - side / 2, i as i32 / side - side / 2);
        if x * x + y * y <= 46 * 46 {
            sum += luma(p);
            count += 1.0;
        }
    }
    sum / count
}

/// The deepest periodic part of `series` (sampled `rate` times a second) between `low` and `high` Hz, as a share of
/// its mean: the straight-line trend is taken off, the rest is weighed by a Hann window (so a slow wander below the
/// band does not leak into it) and read at every whole number of cycles in the run that falls in the band; a pure
/// sine of amplitude a reads a.
fn deepest_period(series: &[f64], rate: f64, low: f64, high: f64) -> (f64, f64) {
    let n = series.len() as f64;
    let mean = series.iter().sum::<f64>() / n;
    // least squares line
    let mid = (n - 1.0) / 2.0;
    let (mut num, mut den) = (0.0, 0.0);
    for (i, v) in series.iter().enumerate() {
        num += (i as f64 - mid) * (v - mean);
        den += (i as f64 - mid) * (i as f64 - mid);
    }
    let slope = num / den;
    let tau = std::f64::consts::TAU;
    let (mut best, mut at) = (0.0, 0.0);
    let mut cycles = 1.0;
    while cycles * rate / n <= high {
        let hz = cycles * rate / n;
        if hz >= low {
            let (mut re, mut im, mut weight) = (0.0, 0.0, 0.0);
            for (i, v) in series.iter().enumerate() {
                let i = i as f64;
                let hann = 0.5 - 0.5 * (tau * i / (n - 1.0)).cos();
                let x = v - mean - slope * (i - mid);
                re += hann * x * (tau * cycles * i / n).cos();
                im += hann * x * (tau * cycles * i / n).sin();
                weight += hann;
            }
            let depth = 2.0 * (re * re + im * im).sqrt() / weight / mean;
            if depth > best {
                (best, at) = (depth, hz);
            }
        }
        cycles += 1.0;
    }
    (best, at)
}

/// The best shift (dx, dy within 4 px) of a 12 px block at (x, y) from `a` into `b`, by the sum of differences.
fn best_shift(a: &[f64], b: &[f64], x: i32, y: i32) -> (i32, i32, f64, f64) {
    let side = SIDE as i32;
    let sad = |dx: i32, dy: i32| -> f64 {
        let mut s = 0.0;
        for j in 0..12 {
            for i in 0..12 {
                let (ax, ay) = (x + i, y + j);
                let (bx, by) = (ax + dx, ay + dy);
                s += (a[(ay * side + ax) as usize] - b[(by * side + bx) as usize]).abs();
            }
        }
        s
    };
    let still = sad(0, 0);
    let mut best = (0, 0, still);
    for dy in -4..=4 {
        for dx in -4..=4 {
            let s = sad(dx, dy);
            if s < best.2 {
                best = (dx, dy, s);
            }
        }
    }
    (best.0, best.1, best.2, still)
}

#[test]
fn mercury_mixes_slowly_and_never_pulses_over_20_s_live_and_quiet() {
    let style = find("mercury").expect("mercury");
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("an adapter");
    let (device, queue) =
        block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("a device");
    let renderer = StyleRenderer::new(&device, &queue, PICTURE_FORMAT, style);
    // a live, quiet orb (listening, the mic on, nobody talking): the mix runs as other looks' live motion does
    let inputs = FaceInputs {
        style,
        phase: Phase::Listening,
        audio_enabled: true,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&inputs, 0.0);
    let (mut radii, mut lights, mut frames) = (Vec::new(), Vec::new(), Vec::new());
    // 2 s to settle into idle, then 20 s, a picture every tenth of a second
    let mut now = 0.0;
    for k in 0..(22.0 * HZ) as usize {
        now += 1.0 / HZ;
        let u = face.step(&inputs, now, [SIDE as f32; 2]).uniforms;
        if k < (2.0 * HZ) as usize || k % 6 != 0 {
            continue;
        }
        let rgba = picture(&device, &queue, &renderer, &u, (SIDE, SIDE));
        let body: Vec<&[u8; 4]> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] >= 252)
            .collect();
        radii.push((body.len() as f64 / std::f64::consts::PI).sqrt());
        lights.push(liquid_light(&rgba));
        frames.push(grid(&rgba));
    }
    let spread = |v: &[f64]| {
        let (lo, hi) = v
            .iter()
            .fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(*x), hi.max(*x)));
        let mean = v.iter().sum::<f64>() / v.len() as f64;
        (hi - lo) / mean
    };
    let (r, l) = (spread(&radii), spread(&lights));
    let mean_light = lights.iter().sum::<f64>() / lights.len() as f64;
    let step = lights
        .windows(2)
        .map(|w| (w[1] - w[0]).abs() / mean_light)
        .fold(0.0, f64::max);
    let series: Vec<String> = lights
        .iter()
        .step_by(10)
        .map(|v| format!("{v:.2}"))
        .collect();
    eprintln!("mercury mean light each second: {}", series.join(" "));
    // features travel: blocks inside the liquid found shifted one second later
    let (mut moved, mut blocks, mut shift) = (0, 0, 0.0);
    for pair in frames.windows(11).step_by(10) {
        let (a, b) = (&pair[0], &pair[10]);
        for by in (34..82).step_by(12) {
            for bx in (34..82).step_by(12) {
                let (dx, dy, best, still) = best_shift(a, b, bx, by);
                blocks += 1;
                shift += f64::from(dx * dx + dy * dy).sqrt();
                if (dx, dy) != (0, 0) && best < 0.8 * still {
                    moved += 1;
                }
            }
        }
    }
    let mean_shift = shift / f64::from(blocks.max(1));
    // together-ness, half a second apart: the mean cell's signed change over the mean cell's absolute change
    let (mut together, mut spans) = (0.0, 0.0);
    for pair in frames.windows(6).step_by(5) {
        let (a, b) = (blob_cells(&pair[0], 0.0), blob_cells(&pair[5], 0.0));
        let signed = a.iter().zip(&b).map(|(x, y)| y - x).sum::<f64>();
        let absolute = a.iter().zip(&b).map(|(x, y)| (y - x).abs()).sum::<f64>();
        together += signed.abs() / absolute.max(1e-9);
        spans += 1.0;
    }
    let together = together / spans;
    eprintln!(
        "mercury live and quiet 20 s: radius spread {:.4} %, mean light drift {:.4} %, largest step a tenth of a second {:.4} %, together-ness {together:.3}, blocks moved {moved} of {blocks}, mean shift {mean_shift:.2} px a second",
        r * 100.0,
        l * 100.0,
        step * 100.0
    );
    assert!(
        r < 0.01,
        "the ball's size holds (spread {:.3} %)",
        r * 100.0
    );
    assert!(
        step < 0.015,
        "its mean light never jumps: no pulse (largest step {:.3} %)",
        step * 100.0
    );
    assert!(
        l < 0.4,
        "a backstop on the mean light's whole wander (over 20 s {:.3} %)",
        l * 100.0
    );
    assert!(
        together < 0.33,
        "the picture changes by moving light about, not by brightening together ({together:.3})"
    );
    assert!(
        mean_shift > 0.3,
        "the liquid's features travel ({mean_shift:.2} px a second)"
    );
    assert!(moved * 4 > blocks, "most of it moves ({moved} of {blocks})");
}

/// A slow breath is a pulse too. Live and quiet for 40 s, the liquid's mean light ten times a second has no periodic
/// part between 0.1 Hz and 1 Hz (a swing every 1 s to 10 s) deeper than 5 % of the mean: half the depth of the 10 %
/// breath the guard is for. The control puts that breath (10 %, every 5.5 s) on the same series and the measure must
/// read it, at its own rate: a guard that cannot see the fault guards nothing. A wander slower than the band (masses
/// crossing the bright side of the room over tens of seconds) is not a breath and is left to the wander bound.
#[test]
fn mercury_has_no_breath_in_its_mean_light_over_40_s_live_and_quiet() {
    let style = find("mercury").expect("mercury");
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("an adapter");
    let (device, queue) =
        block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("a device");
    let renderer = StyleRenderer::new(&device, &queue, PICTURE_FORMAT, style);
    let inputs = FaceInputs {
        style,
        phase: Phase::Listening,
        audio_enabled: true,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&inputs, 0.0);
    let mut lights = Vec::new();
    let mut now = 0.0;
    for k in 0..(42.0 * HZ) as usize {
        now += 1.0 / HZ;
        let u = face.step(&inputs, now, [SIDE as f32; 2]).uniforms;
        if k >= (2.0 * HZ) as usize && k % 6 == 0 {
            lights.push(liquid_light(&picture(
                &device,
                &queue,
                &renderer,
                &u,
                (SIDE, SIDE),
            )));
        }
    }
    let (depth, at) = deepest_period(&lights, 10.0, 0.1, 1.0);
    let breathing: Vec<f64> = lights
        .iter()
        .enumerate()
        .map(|(i, v)| v * (1.0 + 0.10 * (std::f64::consts::TAU * i as f64 / 10.0 / 5.5).sin()))
        .collect();
    let (seen, seen_at) = deepest_period(&breathing, 10.0, 0.1, 1.0);
    eprintln!(
        "mercury breath over 40 s: deepest periodic part {:.2} % of the mean at {at:.3} Hz; with a 10 % breath every 5.5 s put on it the measure reads {:.2} % at {seen_at:.3} Hz",
        depth * 100.0,
        seen * 100.0
    );
    assert!(
        seen > 0.08 && (seen_at - 1.0 / 5.5).abs() < 0.03,
        "the measure sees a 10 % breath every 5.5 s ({:.2} % at {seen_at:.3} Hz)",
        seen * 100.0
    );
    assert!(
        depth < 0.05,
        "no breath: the deepest periodic part is {:.2} % of the mean at {at:.3} Hz",
        depth * 100.0
    );
}

#[test]
fn mercury_at_idle_rests_on_a_still_frame() {
    let style = find("mercury").expect("mercury");
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("an adapter");
    let (device, queue) =
        block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("a device");
    let renderer = StyleRenderer::new(&device, &queue, PICTURE_FORMAT, style);
    let inputs = FaceInputs {
        style,
        phase: Phase::Idle,
        audio_enabled: true,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&inputs, 0.0);
    let mut shots = Vec::new();
    for k in 1..=(6.0 * HZ) as usize {
        let u = face.step(&inputs, k as f64 / HZ, [SIDE as f32; 2]).uniforms;
        if k == (4.0 * HZ) as usize || k == (6.0 * HZ) as usize {
            shots.push(picture(&device, &queue, &renderer, &u, (SIDE, SIDE)));
        }
    }
    assert!(shots[0] == shots[1], "a resting orb holds its frame");
}

/// The blob-scale picture: the luma averaged over a 16 px box (a sixth of the liquid's width at 128 px, the size of one
/// blob's shoulder) at every lattice point 8 px apart inside the liquid, the lattice turned by `turn` radians about
/// the centre first (0 for the picture as it is).
fn blob_cells(luma: &[f64], turn: f64) -> Vec<f64> {
    let side = SIDE as i32;
    let mid = f64::from(SIDE) / 2.0;
    let (sn, cs) = turn.sin_cos();
    let mut cells = Vec::new();
    for gy in (-40..=40).step_by(8) {
        for gx in (-40..=40).step_by(8) {
            // inside the liquid with the box clear of the shell (the liquid's edge is 50 px out at 128 px)
            if gx * gx + gy * gy > 38 * 38 {
                continue;
            }
            let (x, y) = (f64::from(gx), f64::from(gy));
            let cx = (mid + cs * x - sn * y).round() as i32;
            let cy = (mid + sn * x + cs * y).round() as i32;
            let mut sum = 0.0;
            for j in -8..8 {
                for i in -8..8 {
                    let (px, py) = ((cx + i).clamp(0, side - 1), (cy + j).clamp(0, side - 1));
                    sum += luma[(py * side + px) as usize];
                }
            }
            cells.push(sum / 256.0);
        }
    }
    cells
}

/// Pearson's correlation of two cell lists (1 the same picture, 0 unrelated).
fn correlation(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len() as f64;
    let (ma, mb) = (a.iter().sum::<f64>() / n, b.iter().sum::<f64>() / n);
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        ab += (x - ma) * (y - mb);
        aa += (x - ma) * (x - ma);
        bb += (y - mb) * (y - mb);
    }
    ab / (aa * bb).sqrt().max(1e-9)
}

/// (The design: large soft blobs that visibly reshape, merge and pull apart, no pinwheel, something to see in the first
/// two seconds). Live and quiet from the first frame, 40 s, judged against the shader's own two ends rather than a
/// number picked beside the measurement:
///
/// - the frozen end is correlation 1 (the same picture: what Idle and Reduce Motion draw, held by their own tests);
/// - the unrelated end is the correlation of pictures 20 s to 30 s apart (two arrangements of the same liquid in the
///   same ball: the round outline, the room and the mass's liking for the middle keep it above 0);
/// - three seconds apart the blob-scale picture has gone at least half of the way from the frozen end to the unrelated
///   end;
/// - no pinwheel: under the best turn of the earlier picture (every 6 degrees through the half circle either way) it
///   has still gone at least half of the way from 1 to what the best turn gives two unrelated pictures (a wheel going
///   round would be given back whole by a turn);
/// - in the first two seconds a tenth of the liquid's light has already moved at blob scale;
/// - the contrast metal needs is there (a tenth of the liquid at least is dark, a tenth bright).
#[test]
fn mercury_reshapes_at_blob_scale_from_the_first_seconds_and_is_no_pinwheel() {
    let style = find("mercury").expect("mercury");
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("an adapter");
    let (device, queue) =
        block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("a device");
    let renderer = StyleRenderer::new(&device, &queue, PICTURE_FORMAT, style);
    let inputs = FaceInputs {
        style,
        phase: Phase::Listening,
        audio_enabled: true,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&inputs, 0.0);
    // 40 s from the first frame (no settling: the film starts here), a picture every half second
    let mut lumas = Vec::new();
    let mut now = 0.0;
    for k in 0..=(40.0 * HZ) as usize {
        now += 1.0 / HZ;
        let u = face.step(&inputs, now, [SIDE as f32; 2]).uniforms;
        if k % 30 == 0 {
            lumas.push(grid(&picture(&device, &queue, &renderer, &u, (SIDE, SIDE))));
        }
    }
    let cells: Vec<Vec<f64>> = lumas.iter().map(|l| blob_cells(l, 0.0)).collect();
    // the first two seconds: how much of the blob-scale light has moved, as a share of the mean light
    let mean = cells[0].iter().sum::<f64>() / cells[0].len() as f64;
    let early = cells[0]
        .iter()
        .zip(&cells[4])
        .map(|(a, b)| (a - b).abs())
        .sum::<f64>()
        / cells[0].len() as f64
        / mean;
    // the mean correlation of pictures `lag` half seconds apart, as they are
    let plain_at = |lag: usize| -> f64 {
        let pairs = lumas.len() - lag;
        (0..pairs)
            .map(|k| correlation(&cells[k], &cells[k + lag]))
            .sum::<f64>()
            / pairs as f64
    };
    // and under the best turn of the earlier one (every `every`th pair: 61 turns each)
    let turned_at = |lag: usize, every: usize| -> f64 {
        let ks: Vec<usize> = (0..lumas.len() - lag).step_by(every).collect();
        ks.iter()
            .map(|&k| {
                (-30..=30)
                    .map(|step| {
                        let rotated = blob_cells(&lumas[k], f64::from(step) * 6.0_f64.to_radians());
                        correlation(&rotated, &cells[k + lag])
                    })
                    .fold(f64::MIN, f64::max)
            })
            .sum::<f64>()
            / ks.len() as f64
    };
    let curve: Vec<String> = [2, 4, 6, 10, 16, 24, 40, 60]
        .iter()
        .map(|&lag| format!("{} s {:.3}", lag / 2, plain_at(lag)))
        .collect();
    eprintln!(
        "mercury blob-scale correlation by time apart: {}",
        curve.join(", ")
    );
    let (plain, turned) = (plain_at(6), turned_at(6, 2));
    // the unrelated end: 20 s, 25 s and 30 s apart
    let far = (plain_at(40) + plain_at(50) + plain_at(60)) / 3.0;
    let far_turned = (turned_at(40, 4) + turned_at(50, 4) + turned_at(60, 4)) / 3.0;
    let (ceiling, turned_ceiling) = ((1.0 + far) / 2.0, (1.0 + far_turned) / 2.0);
    // the contrast: the tenth and the ninetieth percentile of the liquid's own pixels, of 255
    let mut body: Vec<f64> = lumas[20].iter().copied().filter(|v| *v > 0.0).collect();
    body.sort_by(f64::total_cmp);
    let (dark, bright) = (body[body.len() / 10], body[body.len() * 9 / 10]);
    eprintln!(
        "mercury reshaping: first 2 s moved {:.2} % of the light at blob scale; 3 s apart correlation {plain:.3} (unrelated pictures {far:.3}, so the ceiling is {ceiling:.3}, margin {:.3}); under the best turn {turned:.3} (unrelated {far_turned:.3}, ceiling {turned_ceiling:.3}, margin {:.3}); liquid 10th percentile {dark:.0}, 90th {bright:.0} of 255",
        early * 100.0,
        ceiling - plain,
        turned_ceiling - turned
    );
    assert!(
        early > 0.10,
        "something to see in the first two seconds ({:.2} % of the light moved)",
        early * 100.0
    );
    assert!(
        plain < ceiling,
        "three seconds on, the picture is at least half way to an unrelated one (correlation {plain:.3}, ceiling {ceiling:.3})"
    );
    assert!(
        turned < turned_ceiling,
        "and no turn of the old picture gives the new one: no pinwheel (best {turned:.3}, ceiling {turned_ceiling:.3})"
    );
    assert!(
        dark < 90.0 && bright > 190.0,
        "chrome's dark and bright are both there (10th {dark:.0}, 90th {bright:.0})"
    );
}

/// Reduce Motion: Mercury live under it is one still frame.
#[test]
fn mercury_under_reduce_motion_is_a_still() {
    let style = find("mercury").expect("mercury");
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("an adapter");
    let (device, queue) =
        block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("a device");
    let renderer = StyleRenderer::new(&device, &queue, PICTURE_FORMAT, style);
    let inputs = FaceInputs {
        style,
        phase: Phase::Listening,
        audio_enabled: true,
        reduced_motion: true,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&inputs, 0.0);
    let mut shots = Vec::new();
    for k in 1..=(6.0 * HZ) as usize {
        let u = face.step(&inputs, k as f64 / HZ, [SIDE as f32; 2]).uniforms;
        if k == (3.0 * HZ) as usize || k == (6.0 * HZ) as usize {
            shots.push(picture(&device, &queue, &renderer, &u, (SIDE, SIDE)));
        }
    }
    assert!(
        shots[0] == shots[1],
        "under Reduce Motion it holds one frame"
    );
}
