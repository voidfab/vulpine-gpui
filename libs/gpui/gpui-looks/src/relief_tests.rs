//! The relief material. The first test: the normals of a flat disc point at the viewer at its centre (a pillow is flat
//! on top), lean outward toward its rim, and the form is drawn only where the outline is.

use super::*;

const N: usize = 96;

/// A disc of radius `r` (design units) at the frame's centre.
fn disc(r: f32) -> Vec<u8> {
    let points: Vec<[f32; 2]> = (0..96)
        .map(|i| {
            let a = i as f32 / 96.0 * std::f32::consts::TAU;
            [50.0 + r * a.cos(), 50.0 + r * a.sin()]
        })
        .collect();
    coverage(&[&points], N)
}

fn at(n: usize, x: usize, y: usize) -> usize {
    y * n + x
}

#[test]
fn a_flat_disc_faces_the_viewer_at_its_centre() {
    let form = HeightField::build(&disc(36.0), N, 6.0);
    let c = at(N, N / 2, N / 2);
    let [nx, ny, nz] = form.normal[c];
    assert!(nz > 0.995, "the centre faces the viewer: {nx} {ny} {nz}");
    assert!(form.height[c] > 0.0, "the pillow rises in the middle");
    let peak = form.height.iter().copied().fold(0.0f32, f32::max);
    assert!(form.height[c] >= peak * 0.98, "and is highest there");
}

#[test]
fn the_normals_lean_outward_toward_the_rim() {
    let form = HeightField::build(&disc(36.0), N, 6.0);
    // A third of the way out to the right, to the left, below, above.
    let k = N / 2;
    let off = N / 6;
    assert!(
        form.normal[at(N, k + off, k)][0] > 0.2,
        "right side leans right"
    );
    assert!(
        form.normal[at(N, k - off, k)][0] < -0.2,
        "left side leans left"
    );
    assert!(
        form.normal[at(N, k, k + off)][1] > 0.2,
        "lower side leans down"
    );
    assert!(
        form.normal[at(N, k, k - off)][1] < -0.2,
        "upper side leans up"
    );
}

#[test]
fn the_form_is_drawn_only_inside_its_outline() {
    let cov = disc(30.0);
    let form = HeightField::build(&cov, N, 6.0);
    assert_eq!(form.height[at(N, 2, 2)], 0.0, "flat outside");
    let mat = Matcap::new(&Material::PLASTIC, Light::default());
    let px = shade(&form, &mat, |_| [0.2, 0.4, 0.9]);
    assert_eq!(px.len(), N * N * 4);
    assert_eq!(px[at(N, 2, 2) * 4 + 3], 0, "transparent outside");
    assert_eq!(px[at(N, N / 2, N / 2) * 4 + 3], 255, "opaque inside");
    // Coverage is the disc's area within a few percent.
    let area: f32 =
        cov.iter().map(|&c| f32::from(c) / 255.0).sum::<f32>() * (SPAN / N as f32).powi(2);
    let want = std::f32::consts::PI * 30.0 * 30.0;
    assert!(
        (area / want - 1.0).abs() < 0.03,
        "area {area} against {want}"
    );
}

#[test]
fn the_occlusion_is_open_on_top_and_darker_at_the_foot_and_in_a_valley() {
    // One dome: its top sees the whole sky; just inside its edge the foot is darker.
    let form = HeightField::build(&disc(30.0), N, 6.0);
    let unit = SPAN / N as f32;
    let cell = |x: f32, y: f32| at(N, ((x + PAD) / unit) as usize, ((y + PAD) / unit) as usize);
    let top = form.ao[cell(50.0, 50.0)];
    let foot = form.ao[cell(50.0 + 29.0, 50.0)];
    assert!(top > 0.98, "a top sees the sky: {top}");
    assert!(foot < top - 0.05, "the foot is darker: {foot} < {top}");
    // Two domes touching: their waist is a saddle, higher ground either side of it shuts out some sky.
    let a: Vec<[f32; 2]> = (0..64)
        .map(|i| {
            let t = i as f32 / 64.0 * std::f32::consts::TAU;
            [34.0 + 20.0 * t.cos(), 50.0 + 20.0 * t.sin()]
        })
        .collect();
    let b: Vec<[f32; 2]> = a.iter().map(|p| [p[0] + 32.0, p[1]]).collect();
    let pair = HeightField::build(&coverage(&[&a, &b], N), N, 6.0);
    let waist = pair.ao[cell(50.0, 50.0)];
    assert!(waist < 0.995, "the waist is occluded: {waist}");
}

#[test]
fn the_matcap_is_lit_toward_its_light_and_turns_with_it() {
    let light = Light::default();
    let mat = Matcap::new(&Material::PLASTIC, light);
    assert_eq!(mat.cells.len(), MATCAP * MATCAP);
    // The cell whose normal points at the light is brighter than the one facing away.
    let toward = mat.at(light.direction()[0] * 0.7, light.direction()[1] * 0.7);
    let away = mat.at(-light.direction()[0] * 0.7, -light.direction()[1] * 0.7);
    assert!(toward.diffuse > away.diffuse + 0.2);
    let turned = Matcap::new(&Material::PLASTIC, light.turned(std::f32::consts::PI));
    let back = turned.at(-light.direction()[0] * 0.7, -light.direction()[1] * 0.7);
    assert!(
        (back.diffuse - toward.diffuse).abs() < 0.02,
        "turned half round, the lit side is opposite"
    );
    // Opal adds a sheen that changes with the angle; plastic has none.
    let opal = Matcap::new(&Material::OPAL, light);
    assert!(opal.at(0.9, 0.0).sheen != opal.at(0.0, 0.0).sheen);
    assert_eq!(mat.at(0.9, 0.0).sheen, [0.0; 3]);
}
