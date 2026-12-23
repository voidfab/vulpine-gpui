use super::planet::*;
use super::{Gpu, Wake, FORMAT};
use vulpine_gpui_surface::offscreen::Offscreen;

#[test]
fn planet_greenwich_noon_and_solstices() {
    // 20 March 2026, noon UTC. Apparent noon differs by the equation of time.
    let [x, y, z] = sun_dir(1_774_008_000);
    assert!(x.atan2(z).to_degrees().abs() < 2.1);
    assert!(y.asin().to_degrees().abs() < 1.);
    for (utc, declination) in [(1_782_043_200, 23.44), (1_797_854_400, -23.44)] {
        let sun = sun_dir(utc);
        assert!((sun[1].asin().to_degrees() - declination).abs() < 0.1);
        assert!((sun.iter().map(|n| n * n).sum::<f32>() - 1.).abs() < 1e-6);
        assert!(sun_dir(utc - 21_600)[0] > 0.9);
        assert!(sun_dir(utc + 21_600)[0] < -0.9);
    }
}

#[test]
fn planet_mask_is_north_up_and_east_positive() {
    let land = |lat: i32, lon: i32| {
        let i = ((90 - lat) * 256 / 180 * 512 + (lon + 180) * 512 / 360) as usize;
        LAND[i / 8] & (1 << (i % 8)) != 0
    };
    assert!(land(40, -100) && land(-23, 135));
    assert!(!land(0, -150) && !land(-30, -18));
    // Scanlines crossing the date line must not invert the entire planet.
    assert!(land(67, -150) && land(67, 105), "Alaska and Siberia");
    assert!(!land(67, -25) && !land(-16, -113), "Atlantic and Pacific");
    assert!(land(-89, 11), "Antarctic cap");
    for rows in LAND.windows(128).step_by(64) {
        let changes = rows[..64]
            .iter()
            .zip(&rows[64..])
            .map(|(a, b)| (a ^ b).count_ones())
            .sum::<u32>();
        assert!(changes < 150, "inverted coast: {changes} cells");
    }
}

#[test]
fn planet_print_has_five_inks_and_unmarked_type_area() {
    let gpu = Gpu::headless().unwrap();
    let target = Offscreen::new(&gpu, (480, 320));
    for (paper, accent) in [(0x050819, 0x41d9fe), (0xfffbe7, 0xc84615)] {
        let ink = inks(gpui::rgb(paper), gpui::rgb(accent));
        let planet = Planet {
            land: LAND,
            sun: sun_dir(1_774_008_000),
            ink,
            calm: [195., 100., 310., 231.],
        };
        let mut scene = PlanetPass::new(&gpu, FORMAT, planet, 1);
        assert_eq!(target.draw(&gpu, &mut scene, 0., 1.), Wake::Idle);
        let rgba = target.read_rgba(&gpu);
        let mut used = [0; 5];
        for (i, pixel) in rgba.as_chunks::<4>().0.iter().enumerate() {
            let n = ink
                .iter()
                .position(|c| {
                    [c.r, c.g, c.b, 1.]
                        .into_iter()
                        .zip(pixel)
                        .all(|(v, &b)| (v * 255. - f32::from(b)).abs() <= 1.)
                })
                .expect("not one of the five inks");
            if (195..=310).contains(&(i % 480)) && (100..=231).contains(&(i / 480)) {
                assert_eq!(n, 0, "ink behind text");
            }
            used[n] += 1;
        }
        assert!(used.iter().all(|n| *n > 8), "{used:?}");
        assert_eq!(target.draw(&gpu, &mut scene, 600., 1.), Wake::Idle);
        assert_eq!(target.read_rgba(&gpu), rgba);
        scene.sun = sun_dir(1_774_008_000 + 43200);
        target.draw(&gpu, &mut scene, 600., 1.);
        let changed = target
            .read_rgba(&gpu)
            .iter()
            .zip(rgba)
            .filter(|(a, b)| **a != *b)
            .count();
        assert!(changed > 20_000, "night has not fallen: {changed}");
    }
    assert_eq!(gpu.errors(), 0);
}
