//! The burst accents' numbers, the shader's edge and the face's wiring.

use super::*;
use crate::delight::{BOUNCE, GAP, HOLD};
use crate::{FaceInputs, OrbFace, Phase};

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

/// The band's opacity is the colour's alpha at its centre line and 0 outside its thickness (the anti-aliased edge sits
/// inside it), and never rises with the distance.
#[test]
fn a_band_is_the_colours_alpha_at_its_centre_and_nothing_outside_its_thickness() {
    let (half, alpha, aa) = (0.04, 0.8, 0.01);
    assert!(
        close(band_opacity(0.0, half, alpha, aa), alpha),
        "the centre is the colour's alpha"
    );
    for d in [half, half + 1e-4, 0.1, 0.5, 2.0] {
        assert_eq!(
            band_opacity(d, half, alpha, aa),
            0.0,
            "{d} is outside the thickness"
        );
        assert_eq!(
            band_opacity(-d, half, alpha, aa),
            0.0,
            "either side of the line"
        );
    }
    let falling: Vec<f32> = (0..=40)
        .map(|k| band_opacity(k as f32 * half / 40.0, half, alpha, aa))
        .collect();
    assert!(
        falling.windows(2).all(|w| w[1] <= w[0] + 1e-6),
        "monotone: {falling:?}"
    );
}

/// `ends_at` is the latest end among the parts, closed form, whatever the start.
#[test]
fn a_burst_ends_at_the_latest_end_of_its_parts() {
    for start in [0.0, 3.25, 1e3] {
        let pop = Burst::new(BurstKind::Pop, start);
        assert!(close(pop.ends_at() as f32, (start + 0.6) as f32));
        let triple = Burst::new(BurstKind::Triple, start);
        let latest = triple
            .kind
            .parts()
            .iter()
            .map(|p| start + p.at + p.dur)
            .fold(0.0, f64::max);
        assert_eq!(triple.ends_at(), latest);
        assert_eq!(triple.ends_at(), start + 2.0 * GAP + 0.5);
        for b in [pop, triple] {
            assert!(b.rings(b.ends_at()).is_none(), "nothing at the end");
            assert!(
                b.rings(b.start - 0.01).is_none(),
                "nothing before the start"
            );
            assert!(
                b.rings(b.ends_at() - 1e-3).is_some(),
                "still there just before it"
            );
        }
    }
}

/// A ring opens outward on an ease-out, thins, is dark before it starts and after it ends, and its petals trail it.
#[test]
fn a_ring_opens_thins_and_fades() {
    let part = BurstKind::Pop.parts()[0];
    assert_eq!(part.key(-0.1), RingKey::default());
    assert_eq!(part.key(part.dur), RingKey::default());
    let keys: Vec<RingKey> = (1..60)
        .map(|k| part.key(k as f64 * part.dur / 60.0))
        .collect();
    assert!(keys.windows(2).all(|w| w[1].radius > w[0].radius), "opens");
    assert!(
        keys.windows(2)
            .all(|w| w[1].half_thickness < w[0].half_thickness),
        "thins"
    );
    assert!(
        keys.windows(2).all(|w| w[1].reach < w[0].reach),
        "the petals shorten"
    );
    assert!(keys
        .iter()
        .all(|k| k.radius <= 0.92 + 1e-6 && k.alpha <= 1.0));
    let peak = keys.iter().map(|k| k.alpha).fold(0.0, f32::max);
    assert!(peak > 0.9, "bright at its peak: {peak}");
    assert!(keys.last().unwrap().alpha < 0.05, "gone by its end");
}

/// Triple's rings start a delight bounce apart: three a second at most (WCAG 2.3.1), each fainter.
#[test]
fn triple_rings_follow_the_bounces_and_never_flash_faster_than_three_a_second() {
    let parts = BurstKind::Triple.parts();
    assert_eq!(parts.len(), 3);
    for pair in parts.windows(2) {
        assert!(
            pair[1].at - pair[0].at >= 1.0 / 3.0,
            "a ring every {} s",
            pair[1].at - pair[0].at
        );
        assert!(pair[1].alpha < pair[0].alpha);
    }
    assert!(
        BurstKind::Triple.duration() <= HOLD + 1e-9,
        "over by the time the beat settles"
    );
    let _ = BOUNCE;
}

#[test]
fn the_block_carries_the_rings_the_ink_and_the_petals() {
    let rings = Burst::new(BurstKind::Triple, 0.0).rings(GAP + 0.1).unwrap();
    let u = uniforms(&rings, [255, 0, 51]);
    assert_eq!(u.len(), BURST_FLOATS);
    assert_eq!(u[2], PETALS as f32);
    assert!(close(u[4], 1.0) && close(u[5], 0.0) && close(u[6], 0.2));
    assert!(
        u[10] > 0.0 && u[14] > 0.0 && u[18] == 0.0,
        "two rings alive, the third not yet"
    );
    assert!(close(u[21], rings[1].turn) && rings[1].turn > 0.0);
}

#[test]
fn the_burst_fragment_is_valid_wgsl_with_its_entry_points() {
    let module = naga::front::wgsl::parse_str(BURST_WGSL).expect("the burst's WGSL parses");
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .expect("the burst's WGSL is valid");
    for entry in ["vs", "fs"] {
        assert!(
            module.entry_points.iter().any(|e| e.name == entry),
            "{entry}"
        );
    }
    naga::back::msl::write_string(
        &module,
        &info,
        &naga::back::msl::Options::default(),
        &naga::back::msl::PipelineOptions::default(),
    )
    .expect("and to Metal");
}

const DT: f64 = 1.0 / 60.0;
const RES: [f32; 2] = [96.0, 96.0];

fn run(face: &mut OrbFace, inputs: &FaceInputs, from: f64, seconds: f64) -> Vec<(bool, bool)> {
    (0..(seconds / DT).round() as usize)
        .map(|k| {
            let now = from + k as f64 * DT;
            let out = face.step(inputs, now, RES);
            (out.settled, face.burst_block(now).is_some())
        })
        .collect()
}

/// The delight beat fires the triple burst: the face is not at rest while it plays and draws nothing after it; the
/// frames of the burst end where `ends_at` says, and a face that was not asked draws none.
#[test]
fn the_delight_beat_fires_a_triple_burst_and_the_face_rests_after_it() {
    let rest = FaceInputs::default();
    let mut face = OrbFace::new(&rest, 0.0);
    assert!(
        run(&mut face, &rest, 0.0, 0.5)
            .iter()
            .all(|&(settled, burst)| settled && !burst),
        "not asked: at rest, no burst"
    );
    let asked = FaceInputs { delight: 1, ..rest };
    let frames = run(&mut face, &asked, 0.5, 6.0);
    let drawn = frames.iter().take_while(|f| f.1).count();
    assert!(drawn > 0, "the beat draws a burst");
    let seconds = drawn as f64 * DT;
    assert!(
        (seconds - BurstKind::Triple.duration()).abs() < 2.0 * DT,
        "the burst plays {seconds} s"
    );
    assert!(frames[drawn..].iter().all(|f| !f.1), "none after it ends");
    assert!(
        frames[..drawn].iter().all(|f| !f.0),
        "never at rest while it plays"
    );
    assert!(frames.last().unwrap().0, "at rest again: 0 frames");
}

/// A beat dropped mid-burst (the mic off, the face busy) takes its burst with it: no block on the next frame.
#[test]
fn a_dropped_beat_takes_its_burst_with_it() {
    for (name, dropped) in [
        (
            "mic off",
            FaceInputs {
                delight: 1,
                audio_enabled: false,
                ..FaceInputs::default()
            },
        ),
        (
            "thinking",
            FaceInputs {
                delight: 1,
                phase: Phase::Thinking,
                ..FaceInputs::default()
            },
        ),
    ] {
        let mut face = OrbFace::new(&FaceInputs::default(), 0.0);
        let asked = FaceInputs {
            delight: 1,
            ..FaceInputs::default()
        };
        let early = run(&mut face, &asked, 0.0, 0.2);
        assert!(early.last().unwrap().1, "{name}: the burst plays at 0.2 s");
        let after = run(&mut face, &dropped, 0.2, 1.5);
        assert!(
            after.iter().all(|f| !f.1),
            "{name}: no burst once the beat is dropped"
        );
    }
}

/// Under Reduce Motion the beat holds still and no burst is drawn; the mic off drops the ask and with it the burst.
#[test]
fn reduce_motion_and_the_mic_off_draw_no_burst() {
    for inputs in [
        FaceInputs {
            delight: 1,
            reduced_motion: true,
            ..FaceInputs::default()
        },
        FaceInputs {
            delight: 1,
            audio_enabled: false,
            ..FaceInputs::default()
        },
        FaceInputs {
            delight: 1,
            phase: Phase::Speaking,
            ..FaceInputs::default()
        },
    ] {
        let mut face = OrbFace::new(&FaceInputs::default(), 0.0);
        let frames = run(&mut face, &inputs, 0.0, 2.0);
        assert!(frames.iter().all(|f| !f.1), "{inputs:?}");
    }
}

/// A host's own call (a verb landed) fires a pop, whatever the phase, and a second ask during a beat restarts it.
#[test]
fn a_host_can_fire_a_pop() {
    let rest = FaceInputs::default();
    let mut face = OrbFace::new(&rest, 0.0);
    face.burst(BurstKind::Pop, 0.0);
    let frames = run(&mut face, &rest, 0.0, 1.0);
    let drawn = frames.iter().take_while(|f| f.1).count();
    assert!(((drawn as f64 * DT) - 0.6).abs() < 2.0 * DT);
    assert!(frames[drawn..].iter().all(|f| f.0 && !f.1));
    let still = FaceInputs {
        reduced_motion: true,
        ..rest
    };
    face.burst(BurstKind::Pop, 2.0);
    assert!(
        run(&mut face, &still, 2.0, 1.0).iter().all(|f| !f.1 && f.0),
        "Reduce Motion: none"
    );
}

/// The delight beat's own ask counts: a second beat is a second burst.
#[test]
fn a_second_ask_is_a_second_burst() {
    let mut face = OrbFace::new(&FaceInputs::default(), 0.0);
    let one = FaceInputs {
        delight: 1,
        ..FaceInputs::default()
    };
    let first = run(&mut face, &one, 0.0, 3.0)
        .iter()
        .filter(|f| f.1)
        .count();
    let two = FaceInputs {
        delight: 2,
        ..FaceInputs::default()
    };
    let second = run(&mut face, &two, 3.0, 3.0)
        .iter()
        .filter(|f| f.1)
        .count();
    assert!(
        first > 0 && first.abs_diff(second) <= 1,
        "{first} then {second}"
    );
}

#[cfg(feature = "wgpu")]
mod gpu {
    use super::*;
    use crate::render::{burst_picture, BurstPass, PICTURE_FORMAT};

    fn device() -> (wgpu::Device, wgpu::Queue) {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::METAL,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter =
            pollster_free(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .expect("a Metal adapter");
        pollster_free(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("a Metal device")
    }

    fn pollster_free<F: std::future::Future>(future: F) -> F::Output {
        use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
        fn raw() -> RawWaker {
            RawWaker::new(std::ptr::null(), &VTABLE)
        }
        static VTABLE: RawWakerVTable = RawWakerVTable::new(|_| raw(), |_| {}, |_| {}, |_| {});
        // SAFETY: the vtable's functions ignore the data pointer, so a null one is never read.
        let waker = unsafe { Waker::from_raw(raw()) };
        let mut cx = Context::from_waker(&waker);
        let mut future = std::pin::pin!(future);
        loop {
            if let Poll::Ready(out) = future.as_mut().poll(&mut cx) {
                return out;
            }
            std::thread::yield_now();
        }
    }

    /// The shader draws what `band_opacity` says: on a ring's centre line the pixel's alpha is the ring's alpha, well
    /// outside its thickness (and clear of the petals) it is 0, and a frame with no ring is empty.
    #[test]
    fn the_pass_draws_the_ring_at_its_alpha_and_nothing_outside_it() {
        let (device, queue) = device();
        let pass = BurstPass::new(&device, PICTURE_FORMAT);
        let side = 128u32;
        let ring = RingKey {
            radius: 0.6,
            half_thickness: 0.05,
            alpha: 0.8,
            reach: 0.0,
            turn: 0.0,
        };
        let block = uniforms(
            &[ring, RingKey::default(), RingKey::default()],
            [255, 255, 255],
        );
        let px = burst_picture(&device, &queue, &pass, &block, (side, side));
        let alpha_at = |x: u32, y: u32| f32::from(px[((y * side + x) * 4 + 3) as usize]) / 255.0;
        let mid = side / 2;
        // the centre line: radius 0.6 of the half side, to the right of the middle
        let on = mid + (0.6 * f32::from(mid as u16)).round() as u32;
        assert!(
            (alpha_at(on, mid) - 0.8).abs() < 0.03,
            "centre: {}",
            alpha_at(on, mid)
        );
        let off = mid
            + (0.6 * f32::from(mid as u16)).round() as u32
            + (0.12 * f32::from(mid as u16)).round() as u32;
        assert_eq!(alpha_at(off, mid), 0.0, "outside the thickness");
        assert_eq!(alpha_at(mid, mid), 0.0, "inside the ring");
        let empty = burst_picture(
            &device,
            &queue,
            &pass,
            &uniforms(&[RingKey::default(); RINGS], [255; 3]),
            (side, side),
        );
        assert!(empty.iter().all(|&b| b == 0), "no ring, no pixels");
        let petals = RingKey { reach: 0.2, ..ring };
        let with = burst_picture(
            &device,
            &queue,
            &pass,
            &uniforms(&[petals, RingKey::default(), RingKey::default()], [255; 3]),
            (side, side),
        );
        let lit = |px: &[u8]| px.chunks(4).filter(|p| p[3] > 0).count();
        let (a, b) = (lit(&px), lit(&with));
        assert!(b > a + 100, "petals add pixels: {a} then {b}");
    }
}
