//! A two-surface ghost lands where the optics says, the catalog prescriptions read, a bake has light that moves with
//! its source, and a resting source bakes once.

use super::*;

fn plate(t: f32, sensor: f32) -> Lens {
    let flat = |thickness: f32, ior: f32| Surface {
        radius: 0.0,
        thickness,
        ior,
        abbe: 0.0,
        semi_aperture: 50.0,
        coated: false,
        stop: false,
    };
    Lens {
        name: "plate".into(),
        focal_length: 0.0,
        surfaces: vec![flat(t, 1.5), flat(sensor, 1.0)],
    }
}

/// A plane-parallel plate of glass (index 1.5, 5 mm) and a sensor 20 mm behind it: the ghost of its two faces leaves
/// at the angle it came in, shifted by the two extra crossings of the plate. Where it lands and how much light it
/// carries are both known in closed form.
#[test]
fn a_two_surface_ghost_lands_at_the_known_position() {
    let (t, sensor) = (5.0_f32, 20.0_f32);
    let lens = plate(t, sensor);
    let theta = 0.1_f32;
    let dir = [theta.tan(), 0.0, 1.0];
    let ray = Ray {
        origin: [2.0, 0.0, -5.0],
        dir,
    };
    let hit = trace_ghost(&lens, ray, (0, 1), 550.0).expect("the ghost lands");
    let inside = (theta.sin() / 1.5).asin();
    let want = 2.0 + 5.0 * theta.tan() + 3.0 * t * inside.tan() + sensor * theta.tan();
    assert!((hit.x - want).abs() < 1e-3, "x {} want {want}", hit.x);
    assert!(hit.y.abs() < 1e-6);
    // two internal reflections of about 4 % each, and the two passes out
    let r = reflectance(1.5, 1.0, inside.cos(), 550.0, false);
    let tr = 1.0 - reflectance(1.0, 1.5, theta.cos(), 550.0, false);
    let want_w = tr * r * r * (1.0 - r);
    assert!(
        (hit.weight - want_w).abs() < 1e-6,
        "weight {} want {want_w}",
        hit.weight
    );
    // a pair the wrong way round, or past the last surface, is no ghost
    assert!(trace_ghost(&lens, ray, (1, 0), 550.0).is_none());
    assert!(trace_ghost(&lens, ray, (0, 2), 550.0).is_none());
}

#[test]
fn a_coating_cuts_the_reflection_most_at_its_design_wavelength() {
    let bare = reflectance(1.0, 1.5, 1.0, 550.0, false);
    let coated = reflectance(1.0, 1.5, 1.0, 550.0, true);
    assert!((bare - 0.04).abs() < 1e-3, "{bare}");
    assert!(coated < 0.016 && coated > 0.01, "{coated}");
    assert!(reflectance(1.0, 1.5, 1.0, 420.0, true) > coated);
    assert!(reflectance(1.0, 1.5, 1.0, 700.0, true) > coated);
}

#[test]
fn the_catalog_prescriptions_read() {
    let lenses: Vec<Lens> = LENSES
        .iter()
        .map(|(id, text)| Lens::parse(text).unwrap_or_else(|e| panic!("{id}: {e}")))
        .collect();
    let surfaces: Vec<usize> = lenses.iter().map(|l| l.surfaces.len()).collect();
    assert_eq!(surfaces, [8, 10, 14]);
    for lens in &lenses {
        assert_eq!(
            lens.surfaces.iter().filter(|s| s.stop).count(),
            1,
            "{}",
            lens.name
        );
        assert!(lens.focal_length > 0.0);
    }
    let glass = |l: &Lens| l.surfaces.iter().filter(|s| s.ior > 1.0).count();
    assert_eq!(glass(&lenses[1]), 6, "the Sonnar has six elements");
    assert_eq!(Lens::parse("surfaces:\n 1 2 3\n"), Err(LensError::Row(2)));
    assert_eq!(Lens::parse("name: x\n"), Err(LensError::Empty));
    // dispersion: a crown glass bends blue more than red
    assert!(index_at(1.5168, 64.17, 460.0) > index_at(1.5168, 64.17, 650.0));
    assert_eq!(index_at(1.0, 0.0, 460.0), 1.0);
}

/// Every catalog lens could be made: no semi-aperture is over its surface's radius (a full diameter in that column is),
/// and no two neighbors cross anywhere inside the height both reach.
#[test]
fn no_catalog_rim_is_wider_than_its_sphere_and_no_neighbors_cross() {
    let sag = |s: &Surface, h: f32| {
        if s.radius == 0.0 {
            0.0
        } else {
            s.radius - (s.radius * s.radius - h * h).sqrt().copysign(s.radius)
        }
    };
    for (id, text) in LENSES {
        let lens = Lens::parse(text).expect("a catalog lens");
        for (i, s) in lens.surfaces.iter().enumerate() {
            assert!(
                s.radius == 0.0 || s.semi_aperture <= s.radius.abs(),
                "{id}: surface {i}, {s:?}"
            );
        }
        for (i, pair) in lens.surfaces.windows(2).enumerate() {
            let reach = pair[0].semi_aperture.min(pair[1].semi_aperture);
            for k in 0..=32 {
                let h = reach * k as f32 / 32.0;
                let gap = pair[0].thickness + sag(&pair[1], h) - sag(&pair[0], h);
                assert!(gap >= 0.0, "{id}: surfaces {i} and {} at {h} mm", i + 1);
            }
        }
    }
}

/// The six-element Sonnar at 64 x 64 pupil samples: the ghosts carry light, stay mostly on the sprite, and move as
/// the source moves; an on-axis source's ghosts sit on the axis.
#[test]
fn a_bake_has_light_that_moves_with_its_source() {
    let lens = Lens::parse(LENSES[1].1).expect("sonnar");
    let opts = BakeOptions {
        pupil: 32,
        ..BakeOptions::default()
    };
    let centroid = |s: &FlareSprite| {
        let (mut sx, mut sy, mut sw) = (0.0, 0.0, 0.0);
        for y in 0..s.size {
            for x in 0..s.size {
                let p = s.at(x, y);
                let w = p[0] + p[1] + p[2];
                sx += w * x as f32;
                sy += w * y as f32;
                sw += w;
            }
        }
        (sx / sw, sy / sw)
    };
    let axis = bake_with(&lens, [0.0, 0.0], 64, opts).expect("baked");
    assert!(axis.energy() > 0.0, "the ghosts carry light");
    let (cx, cy) = centroid(&axis);
    assert!(
        (cx - 31.5).abs() < 1.0 && (cy - 31.5).abs() < 1.0,
        "on the axis: {cx} {cy}"
    );
    let off = bake_with(&lens, [0.08, 0.0], 64, opts).expect("baked");
    let (ox, oy) = centroid(&off);
    assert!(
        (ox - cx).abs() > 1.0,
        "the ghosts move across: {ox} vs {cx}"
    );
    assert!((oy - cy).abs() < 1.0);
    assert_ne!(axis, off);
}

#[test]
fn a_resting_source_bakes_once() {
    let lens = Lens::parse(LENSES[0].1).expect("tessar");
    let mut cache = FlareCache::default();
    for _ in 0..5 {
        let s = cache.sprite(&lens, [0.05, 0.02], 32).expect("baked");
        assert_eq!(s.size, 32);
    }
    assert_eq!(cache.bakes(), 1, "no bake per frame");
    cache.sprite(&lens, [0.06, 0.02], 32).expect("baked");
    assert_eq!(cache.bakes(), 2, "a moved source bakes again");
}

/// The cache is keyed by the prescription, not the name: two lenses with no name line are two lenses.
#[test]
fn the_cache_keys_on_the_prescription_not_the_name() {
    let mut a = Lens::parse(LENSES[0].1).expect("tessar");
    let mut b = Lens::parse(LENSES[1].1).expect("sonnar");
    a.name.clear();
    b.name.clear();
    assert_ne!(a.digest(), b.digest());
    let mut cache = FlareCache::default();
    let first = cache.sprite(&a, [0.05, 0.0], 32).expect("baked").clone();
    let second = cache.sprite(&b, [0.05, 0.0], 32).expect("baked").clone();
    assert_eq!(cache.bakes(), 2, "the second lens bakes its own");
    assert_ne!(first, second);
}

/// A lens with no surfaces (built by hand: the fields are public) is an error, never a panic.
#[test]
fn a_lens_with_no_surfaces_is_an_error() {
    let empty = Lens {
        name: "nothing".into(),
        focal_length: 50.0,
        surfaces: Vec::new(),
    };
    assert_eq!(bake(&empty, [0.0, 0.0], 16), Err(LensError::Empty));
    assert_eq!(
        FlareCache::default().sprite(&empty, [0.0, 0.0], 16).err(),
        Some(LensError::Empty)
    );
}

#[test]
fn a_sprite_composites_additively_at_its_point() {
    let sprite = FlareSprite {
        size: 2,
        rgba: [1.0_f32, 0.5, 0.25, 0.6]
            .repeat(4)
            .into_iter()
            .map(f32_to_f16)
            .collect(),
    };
    let mut target = vec![0.1_f32; 4 * 4 * 4];
    composite(&mut target, 4, 4, &sprite, [2.0, 2.0], 2.0);
    // the sprite's 2 x 2 lands on pixels (1..3, 1..3)
    let px = |x: usize, y: usize| &target[(y * 4 + x) * 4..(y * 4 + x) * 4 + 4];
    assert_eq!(px(0, 0), [0.1, 0.1, 0.1, 0.1]);
    assert!((px(1, 1)[0] - 2.1).abs() < 1e-3 && (px(2, 2)[2] - 0.6).abs() < 1e-3);
    assert!((px(1, 1)[3] - 1.0).abs() < 1e-6, "alpha capped at 1");
}

#[test]
fn half_floats_round_trip() {
    for v in [0.0_f32, 1.0, -2.5, 0.000_1, 65504.0, 1e-7, 0.333_33] {
        let back = f16_to_f32(f32_to_f16(v));
        let tol = (v.abs() * 1e-3).max(6e-8);
        assert!((back - v).abs() <= tol, "{v} -> {back}");
    }
    assert!(f16_to_f32(f32_to_f16(1e6)).is_infinite());
}
