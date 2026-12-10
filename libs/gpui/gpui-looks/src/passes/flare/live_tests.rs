//! The banded bake is the serial bake to rounding and the same every run; the baker hands over the newest ask and
//! sleeps between asks; a follow bakes coarse while the light moves and fine once, where it rests.

use std::time::{Duration, Instant};

use super::super::{bake_banded, bake_with, BakeOptions, Lens, LENSES};
use super::*;

fn sonnar() -> Arc<Lens> {
    Arc::new(Lens::parse(LENSES[1].1).expect("the catalog's Sonnar"))
}

/// A small bake, so the suite stays quick: a 16 x 16 grid into 64 px.
const SMALL: Quality = Quality {
    px: 64,
    opts: MeshOptions {
        grid: 16,
        sensor_half: 18.0,
        gain: 10_000.0,
        soften: 1,
        iris: Iris::ROUND,
        edge: 2,
        widest: f32::INFINITY,
    },
};
const SMALLER: Quality = Quality {
    px: 32,
    opts: MeshOptions {
        grid: 8,
        sensor_half: 18.0,
        gain: 10_000.0,
        soften: 1,
        iris: Iris::ROUND,
        edge: 2,
        widest: f32::INFINITY,
    },
};

/// Waits for the baker's next finished bake (a bake this small takes milliseconds; ten seconds is a hung worker).
fn wait(baker: &Baker) -> Baked {
    let started = Instant::now();
    loop {
        if let Some(baked) = baker.take() {
            return baked;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the worker never finished"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn the_banded_bake_is_the_serial_bake_to_rounding_and_the_same_every_run() {
    let lens = sonnar();
    let dir = [5_f32.to_radians(), 3_f32.to_radians()];
    let points = BakeOptions {
        pupil: 16,
        soften: 2,
        ..BakeOptions::default()
    };
    let serial = bake_with(&lens, dir, SMALL.px, points).expect("baked");
    let banded = bake_banded(&lens, dir, SMALL.px, points).expect("baked");
    assert_eq!(banded.size, serial.size);
    assert!(serial.energy() > 0.0, "the flare has light");
    let off = (banded.energy() - serial.energy()).abs() / serial.energy();
    assert!(off < 1e-3, "the same light: off by {off}");
    // pixel by pixel: the sums are added in another order, nothing more
    let worst = serial
        .rgba
        .iter()
        .zip(&banded.rgba)
        .map(|(a, b)| (super::super::f16_to_f32(*a) - super::super::f16_to_f32(*b)).abs())
        .fold(0.0, f32::max);
    let peak = serial
        .rgba
        .iter()
        .map(|v| super::super::f16_to_f32(*v))
        .fold(0.0, f32::max);
    assert!(
        worst <= peak * 2e-3,
        "worst pixel off by {worst} of a peak of {peak}"
    );
    assert_eq!(
        bake_banded(&lens, dir, SMALL.px, points).expect("baked"),
        banded,
        "the same sprite every run"
    );
    // a pupil with fewer rows than bands still bakes every row once
    let thin = BakeOptions { pupil: 3, ..points };
    let a = bake_with(&lens, dir, 32, thin).expect("baked").energy();
    let b = bake_banded(&lens, dir, 32, thin).expect("baked").energy();
    assert!((a - b).abs() <= a * 1e-3, "{a} and {b}");
    assert!(bake_banded(
        &Lens {
            name: String::new(),
            focal_length: 0.0,
            surfaces: Vec::new()
        },
        dir,
        32,
        thin
    )
    .is_err());
}

#[test]
fn a_point_on_the_picture_aims_the_light_and_comes_back() {
    let lens = sonnar();
    for image in [[0.0, 0.0], [9.0, -4.5], [-17.0, 11.0]] {
        let dir = lens.aim(image);
        let back = lens.image_of(dir);
        assert!((back[0] - image[0]).abs() < 1e-3 && (back[1] - image[1]).abs() < 1e-3);
    }
    // 100 mm: 17.6 mm off the axis is ten degrees
    let ten = lens.aim([100.0 * 10_f32.to_radians().tan(), 0.0]);
    assert!((ten[0].to_degrees() - 10.0).abs() < 1e-3, "{ten:?}");
}

/// Where a ray from a far source at `src_dir` that enters at the front vertex lands on the sensor: refracted at every
/// surface, no reflection (the picture's own light, not a ghost).
fn through(lens: &Lens, src_dir: [f32; 2]) -> [f32; 2] {
    use super::super::{add, hit_iris, normalize, refract, scale, Ray};
    let (at, sensor) = lens.vertices();
    let dir = normalize([src_dir[0].tan(), src_dir[1].tan(), 1.0]);
    let mut ray = Ray {
        origin: scale(dir, -5.0 / dir[2]),
        dir,
    };
    for i in 0..lens.surfaces.len() {
        let (p, normal) =
            hit_iris(lens, &at, i, &ray, &Iris::ROUND).expect("inside every aperture");
        let before = lens.index_after(i.checked_sub(1), 550.0);
        let after = lens.index_after(Some(i), 550.0);
        if before != after {
            ray.dir = refract(ray.dir, normal, before, after).expect("no total reflection");
        }
        ray.origin = p;
    }
    let p = add(
        ray.origin,
        scale(ray.dir, (sensor - ray.origin[2]) / ray.dir[2]),
    );
    [p[0], p[1]]
}

/// The glare is drawn where [`Lens::image_of`] says the light is: a real ray through each catalog lens lands there
/// (to the lens's own aberrations), on the side the paraxial image says.
#[test]
fn the_paraxial_image_is_where_a_real_ray_lands() {
    for (id, text) in LENSES {
        let lens = Lens::parse(text).expect("a catalog lens");
        for image in [[6.0_f32, 0.0], [-4.0, 3.0], [0.0, -8.0]] {
            let dir = lens.aim(image);
            let lands = through(&lens, dir);
            let off = (lands[0] - image[0]).hypot(lands[1] - image[1]);
            assert!(off < 1.0, "{id}: aimed at {image:?}, lands at {lands:?}");
        }
    }
}

/// A light on the horizontal throws a flare that is the same above and below the axis, and a light on the other side
/// throws its mirror image.
#[test]
fn a_flare_is_mirrored_with_its_light() {
    let lens = sonnar();
    let quality = Quality {
        px: 64,
        opts: MeshOptions {
            grid: 32,
            ..SMALL.opts
        },
    };
    // the light in the left, right, top and bottom halves of a sprite
    let halves = |image: [f32; 2]| {
        let sprite = bake_mesh(&lens, lens.aim(image), quality.px, quality.opts).expect("baked");
        let mut sums = [0.0_f32; 4];
        let half = quality.px / 2;
        for y in 0..quality.px {
            for x in 0..quality.px {
                let lum = sprite.at(x, y)[3];
                sums[usize::from(x >= half)] += lum;
                sums[2 + usize::from(y >= half)] += lum;
            }
        }
        let total = sums[0] + sums[1];
        assert!(total > 0.0);
        sums.map(|s| s / total)
    };
    let (right, left) = (halves([12.0, 0.0]), halves([-12.0, 0.0]));
    assert!(
        (right[2] - right[3]).abs() < 0.08,
        "the same above and below: {right:?}"
    );
    assert!(
        (right[0] - left[1]).abs() < 0.08 && (right[1] - left[0]).abs() < 0.08,
        "mirrored: {right:?} and {left:?}"
    );
}

#[test]
fn the_baker_hands_over_what_it_was_asked_and_then_sleeps() {
    let baker = Baker::new();
    assert!(!baker.busy() && baker.take().is_none() && baker.bakes() == 0);
    let ask = Ask {
        lens: sonnar(),
        src_dir: [0.05, 0.02],
        quality: SMALL,
    };
    baker.ask(ask.clone());
    let baked = wait(&baker);
    assert_eq!(baked.ask, ask);
    assert_eq!(
        baked.sprite,
        bake_mesh(&ask.lens, ask.src_dir, SMALL.px, SMALL.opts).expect("baked"),
        "the worker's sprite is the mesh bake"
    );
    assert!(baked.p99 > 0.0 && baked.ms > 0.0);
    assert_eq!(percentile(&baked.sprite, 0.99), baked.p99);
    assert!(percentile(&baked.sprite, 0.5) <= baked.p99);
    assert_eq!(baker.bakes(), 1);
    assert!(baker.take().is_none(), "a bake is handed over once");
    assert!(!baker.busy(), "nothing waits and nothing bakes: it sleeps");
}

#[test]
fn the_newest_ask_wins() {
    let baker = Baker::new();
    let lens = sonnar();
    // a slow first bake, then a run of asks behind it: only the last of the run is baked
    let slow = Quality {
        px: 128,
        opts: MeshOptions {
            grid: 64,
            ..SMALL.opts
        },
    };
    baker.ask(Ask {
        lens: lens.clone(),
        src_dir: [0.0, 0.0],
        quality: slow,
    });
    let last = 0.01 * 9.0;
    for step in 1..=9 {
        baker.ask(Ask {
            lens: lens.clone(),
            src_dir: [0.01 * step as f32, 0.0],
            quality: SMALL,
        });
    }
    let started = Instant::now();
    let newest = loop {
        if let Some(baked) = baker.take()
            && baked.ask.src_dir[0] == last
        {
            break baked;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "never baked");
        std::thread::sleep(Duration::from_millis(1));
    };
    assert_eq!(newest.ask.quality, SMALL);
    while baker.busy() {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(
        baker.bakes() + baker.dropped() == 10 && baker.dropped() >= 1,
        "{} baked, {} dropped",
        baker.bakes(),
        baker.dropped()
    );
    assert!(baker.take().is_none());
}

#[test]
fn an_inline_baker_bakes_inside_the_ask() {
    let baker = Baker::inline();
    let ask = Ask {
        lens: sonnar(),
        src_dir: [0.03, -0.01],
        quality: SMALLER,
    };
    baker.ask(ask.clone());
    assert!(!baker.busy());
    let baked = baker.take().expect("baked before the ask returned");
    assert_eq!(baked.ask, ask);
    assert_eq!(baker.bakes(), 1);
}

#[test]
fn a_follow_bakes_coarse_while_the_light_moves_and_fine_once_where_it_rests() {
    let mut follow = Follow::new(Baker::inline(), SMALLER, SMALL);
    assert!(follow.settled() && follow.poll().is_none(), "nothing aimed");
    let lens = sonnar();
    // the light moves: each place is baked coarse, and the place it left is never refined
    follow.aim(&lens, [0.01, 0.0]);
    assert!(!follow.settled());
    follow.aim(&lens, [0.02, 0.0]);
    let coarse = follow.poll().expect("the newest coarse bake");
    assert_eq!(coarse.ask.quality, SMALLER);
    assert_eq!(coarse.ask.src_dir, [0.02, 0.0]);
    assert!(!follow.settled(), "its fine bake is on the way");
    // it rests: the same place again asks nothing, and the fine bake of that place settles it
    follow.aim(&lens, [0.02, 0.0]);
    let fine = follow.poll().expect("the fine bake");
    assert_eq!(fine.ask.quality, SMALL);
    assert_eq!(fine.ask.src_dir, [0.02, 0.0]);
    assert!(follow.settled());
    assert!(follow.poll().is_none(), "and nothing more comes");
    assert_eq!(follow.baker().bakes(), 3, "two coarse and one fine");
    // another lens at the same place is another flare
    let nikkor = Arc::new(Lens::parse(LENSES[0].1).expect("the catalog's Nikkor"));
    follow.aim(&nikkor, [0.02, 0.0]);
    assert!(!follow.settled());
    assert_eq!(follow.poll().expect("coarse").ask.lens.name, nikkor.name);
    // one quality for both: one bake a place
    let mut one = Follow::new(Baker::inline(), SMALL, SMALL);
    one.aim(&lens, [0.0, 0.03]);
    assert!(one.poll().is_some() && one.settled());
    assert_eq!(one.baker().bakes(), 1);
}

#[test]
fn a_follow_on_a_thread_settles_and_a_stale_bake_does_not_settle_it() {
    let mut follow = Follow::new(Baker::new(), SMALLER, SMALL);
    let lens = sonnar();
    follow.aim(&lens, [0.01, 0.0]);
    follow.aim(&lens, [0.04, 0.01]);
    let started = Instant::now();
    let mut shown = Vec::new();
    while !follow.settled() {
        if let Some(baked) = follow.poll() {
            shown.push((baked.ask.src_dir, baked.ask.quality));
        }
        assert!(started.elapsed() < Duration::from_secs(20), "never settled");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(shown.last(), Some(&([0.04, 0.01], SMALL)), "{shown:?}");
    assert!(
        !shown.contains(&([0.01, 0.0], SMALL)),
        "the place it left is never refined: {shown:?}"
    );
    assert!(!follow.baker().busy());
}
