//! The materials' geometry, tested as plain numbers: the capsule never leaves the corner, every rim is concentric with
//! the surface, a well is a bevel inverted, and flat is the card as it was.

use std::f32::consts::PI;

use super::*;

fn ground(l: f32) -> Hsla {
    Hsla {
        h: 0.6,
        s: 0.08,
        l,
        a: 1.0,
    }
}

#[cfg(target_os = "macos")]
#[test]
fn prism_chrome_is_the_only_material_that_can_catch_the_pills_metal() {
    use vulpine_gpui_components::metal;
    let surface = Surface::new(12., ground(0.1));
    metal::set_pills(None);
    assert!(Material::Chrome.liquid_edge(surface).is_none());
    metal::set_pills(Some(Default::default()));
    for m in Material::ALL {
        assert_eq!(m.liquid_edge(surface).is_some(), m == Material::Chrome);
    }
    let matte = Surface {
        specular: 0.,
        ..surface
    };
    assert!(Material::Chrome.liquid_edge(matte).is_none());
    metal::set_pills(None);
}

const RADII: std::ops::RangeInclusive<u32> = 4..=24;
const WIDTHS: [f32; 10] = [
    34.0, 36.0, 40.0, 48.0, 60.0, 80.0, 120.0, 200.0, 360.0, 420.0,
];
const HEIGHTS: [f32; 10] = [24.0, 25.0, 26.0, 28.0, 30.0, 36.0, 48.0, 64.0, 100.0, 180.0];

/// Whether a point is inside a rounded rect (its corner radius already no more than half a side), within a hair.
fn inside(x: f32, y: f32, rect: Rect, r: f32) -> bool {
    const EPS: f32 = 1e-3;
    if x < rect.x - EPS
        || y < rect.y - EPS
        || x > rect.x + rect.w + EPS
        || y > rect.y + rect.h + EPS
    {
        return false;
    }
    let r = r.min(rect.w * 0.5).min(rect.h * 0.5);
    let cx = x.clamp(rect.x + r, rect.x + rect.w - r);
    let cy = y.clamp(rect.y + r, rect.y + rect.h - r);
    ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() <= r + EPS
}

/// Points along a rounded rect's outline: each corner's arc, densely (the sides are the chords between them, and the
/// container is convex, so the arcs decide).
fn outline(rect: Rect, r: f32) -> Vec<(f32, f32)> {
    let r = r.min(rect.w * 0.5).min(rect.h * 0.5);
    let (l, t, rt, b) = (
        rect.x + r,
        rect.y + r,
        rect.x + rect.w - r,
        rect.y + rect.h - r,
    );
    let corners = [
        (l, t, PI),
        (rt, t, 1.5 * PI),
        (rt, b, 0.0),
        (l, b, 0.5 * PI),
    ];
    let mut points = Vec::new();
    for (cx, cy, from) in corners {
        for step in 0..=48 {
            let a = from + 0.5 * PI * step as f32 / 48.0;
            points.push((cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    points
}

fn outer(w: f32, h: f32) -> Rect {
    Rect {
        x: 0.0,
        y: 0.0,
        w,
        h,
    }
}

#[test]
fn the_capsule_never_leaves_the_corner() {
    let mut drawn = 0;
    for r in RADII {
        let r = r as f32;
        for w in WIDTHS {
            for h in HEIGHTS {
                let surface = Surface::new(r, ground(0.12));
                for material in [Material::Glass, Material::Clay, Material::Chrome] {
                    let planned = layers(w, h, &surface, material);
                    let rim = planned.iter().find(|l| l.part == Part::Rim).expect("a rim");
                    let Some(cap) = planned.iter().find(|l| l.part == Part::Capsule) else {
                        continue;
                    };
                    drawn += 1;
                    assert!(
                        rim.rect.w >= CAPSULE_MIN.0 && rim.rect.h >= CAPSULE_MIN.1,
                        "{material:?} r{r} {w}x{h}: a capsule on a surface too small for one"
                    );
                    let corner = r.min(w * 0.5).min(h * 0.5);
                    for (x, y) in outline(cap.rect, cap.radius) {
                        assert!(
                            inside(x, y, outer(w, h), corner),
                            "{material:?} r{r} {w}x{h}: ({x:.2}, {y:.2}) leaves the surface"
                        );
                        assert!(
                            inside(x, y, rim.rect, rim.radius),
                            "{material:?} r{r} {w}x{h}: ({x:.2}, {y:.2}) leaves the rim"
                        );
                    }
                }
            }
        }
    }
    // every radius and every size from 36 x 26 up holds a capsule (the 34 x 24 surface is 32 x 22 inside its border)
    assert!(drawn > 3 * 21 * 60, "only {drawn} capsules were drawn");
}

/// The control: the same capsule pulled in by a fixed 3 points instead of the chord distance pokes out of a 24 pt
/// corner, so the test above can fail.
#[test]
fn without_the_chord_inset_the_capsule_pokes_out() {
    let (w, h, r) = (200.0, 80.0, 24.0);
    let surface = Surface::new(r, ground(0.12));
    let planned = layers(w, h, &surface, Material::Glass);
    let rim = planned.iter().find(|l| l.part == Part::Rim).expect("a rim");
    let cap = planned
        .iter()
        .find(|l| l.part == Part::Capsule)
        .expect("a capsule");
    let naive = Rect {
        x: rim.rect.x + 5.0,
        w: rim.rect.w - 10.0,
        ..cap.rect
    };
    assert!(
        outline(naive, cap.radius)
            .into_iter()
            .any(|(x, y)| !inside(x, y, rim.rect, rim.radius)),
        "a capsule without the chord inset should leave a 24 pt corner"
    );
    assert!(cap.rect.x > naive.x, "the chord pulls the capsule in");
}

#[test]
fn chord_inset_is_on_the_corner_circle() {
    for r in RADII {
        let r = r as f32;
        let c = chord_inset(r, CAPSULE_PAD);
        let on = ((r - c).powi(2) + (r - CAPSULE_PAD).powi(2)).sqrt();
        assert!(
            (on - r).abs() < 1e-3,
            "r{r}: ({c}, {CAPSULE_PAD}) is {on} from the centre"
        );
    }
    assert_eq!(
        chord_inset(1.5, CAPSULE_PAD),
        0.0,
        "below a small corner the side is straight"
    );
    assert_eq!(chord_inset(0.0, CAPSULE_PAD), 0.0);
}

#[test]
fn every_rim_is_concentric() {
    let mut rims = 0;
    for material in Material::ALL {
        for r in RADII {
            let r = r as f32;
            for w in WIDTHS {
                for h in HEIGHTS {
                    for border in [0.0, 1.0, 1.5] {
                        let surface = Surface {
                            border,
                            ..Surface::new(r, ground(0.85))
                        };
                        for l in layers(w, h, &surface, material) {
                            if l.part != Part::Rim {
                                continue;
                            }
                            rims += 1;
                            let k = l.rect.x;
                            assert_eq!(l.rect.y, k, "{material:?}: an even inset");
                            assert!((l.rect.w - (w - 2.0 * k)).abs() < 1e-4);
                            assert!((l.rect.h - (h - 2.0 * k)).abs() < 1e-4);
                            let expected = (r.min(h / 2.0).min(w / 2.0) - k).max(0.0);
                            assert!(
                                (l.radius - expected).abs() < 1e-4,
                                "{material:?} r{r} {w}x{h} inset {k}: radius {} not {expected}",
                                l.radius
                            );
                            assert_eq!(l.radius, concentric_radius(r, w, h, k));
                        }
                    }
                }
            }
        }
    }
    assert!(rims > 0);
}

#[test]
fn a_well_is_a_bevel_inverted() {
    for l in [0.1, 0.12, 0.88, 0.95] {
        let surface = Surface::new(16.0, ground(l));
        let bevel = layers(320.0, 120.0, &surface, Material::Bevel);
        let well = layers(320.0, 120.0, &surface, Material::Well);
        assert_eq!((bevel.len(), well.len()), (2, 2), "two rims each");
        for i in 0..2 {
            assert_eq!(bevel[i].sides, well[i].sides, "the same sides");
            assert_eq!(bevel[i].rect, well[i].rect);
        }
        assert_eq!(
            bevel[0].sides.top, bevel[0].sides.left,
            "top and left first"
        );
        assert_eq!(bevel[0].sides.bottom, 0.0);
        assert_eq!(bevel[0].color, well[1].color, "ground {l}: the colors swap");
        assert_eq!(bevel[1].color, well[0].color, "ground {l}: the colors swap");
        assert!(
            bevel[0].color.l > bevel[1].color.l,
            "a bevel is lit from the top left"
        );
        assert!(
            well[0].color.l < well[1].color.l,
            "a well is shaded at the top left"
        );
    }
}

#[test]
fn flat_is_the_card_as_it_was() {
    let surface = Surface::new(18.0, ground(0.12));
    assert!(layers(400.0, 200.0, &surface, Material::Flat).is_empty());
    assert!(shadows(Material::Flat, ground(0.12)).is_empty());
    for material in [
        Material::Satin,
        Material::Glass,
        Material::Bevel,
        Material::Well,
    ] {
        assert!(
            shadows(material, ground(0.12)).is_empty(),
            "{material:?} wears no shadow"
        );
    }
    for material in [Material::Neumorphic, Material::Clay, Material::Chrome] {
        for l in [0.12, 0.9] {
            let stack = shadows(material, ground(l));
            assert_eq!(stack.len(), 2, "{material:?}");
            assert!(stack.iter().all(|s| !s.inset && s.color.a > 0.0));
        }
    }
    for material in Material::ALL {
        assert!(
            layers(2.0, 2.0, &surface, material).is_empty(),
            "too small for a rim"
        );
        if material != Material::Flat {
            assert!(
                !layers(400.0, 200.0, &surface, material).is_empty(),
                "{material:?} paints"
            );
        }
    }
}

#[test]
fn materials_parse_by_their_ids() {
    assert_eq!(Material::ALL.len(), 8);
    for m in Material::ALL {
        assert_eq!(Material::parse(m.id()), Some(m));
    }
    assert_eq!(Material::default(), Material::Flat);
    assert_eq!(Material::parse("neon"), None);
    assert_eq!(Material::Neumorphic.words(), "Neumorphic");
    assert_eq!(Material::parse("satin"), Some(Material::Satin));
    assert_eq!(Material::Satin.words(), "Satin");
}

/// Satin: a soft sheen and a faint catchlight along the top, no rim on the other sides, no capsule and no shadow,
/// fainter than glass on every ground.
#[test]
fn satins_bands_stay_inside_the_corner_at_every_size() {
    for r in RADII {
        let surface = Surface::new(r as f32, ground(0.12));
        for w in WIDTHS {
            for h in HEIGHTS {
                for q in layers(w, h, &surface, Material::Satin) {
                    if q.part != Part::Wash {
                        continue;
                    }
                    let ctx = format!("r{r} {w}x{h}: {q:?}");
                    assert!(
                        q.rect.y >= 1.0 - 1e-4 && q.rect.y + q.rect.h <= h - 1.0 + 1e-4,
                        "{ctx}"
                    );
                    assert!(
                        q.rect.h + 1e-4 >= q.radius,
                        "{ctx}: square corners below the arc"
                    );
                    assert_eq!(q.radius, concentric_radius(r as f32, w, h, 1.0), "{ctx}");
                }
            }
        }
    }
}

#[test]
fn satin_is_a_soft_sheen_with_no_hard_rim() {
    for l in [0.1, 0.12, 0.5, 0.88, 0.95] {
        let surface = Surface::new(16.0, ground(l));
        let satin = layers(320.0, 120.0, &surface, Material::Satin);
        let glass = layers(320.0, 120.0, &surface, Material::Glass);
        assert!(shadows(Material::Satin, ground(l)).is_empty(), "no shadow");
        assert!(
            satin.iter().all(|q| q.part != Part::Capsule),
            "ground {l}: no capsule"
        );
        // No gradient anywhere: the renderer dithers a gradient with per-pixel noise, which a PNG cannot compress
        // (the Admin's stills went over the gate's byte budget with one). The sheen is flat bands.
        assert!(
            satin.iter().all(|q| !matches!(q.fill, Fill::Fade { .. })),
            "ground {l}: no gradient"
        );
        let washes: Vec<_> = satin.iter().filter(|q| q.part == Part::Wash).collect();
        assert_eq!(
            washes.len(),
            SATIN_LIGHT_STEPS + SATIN_SHADE_STEPS,
            "ground {l}: a stepped sheen"
        );
        for q in &washes {
            assert!(
                q.rect.h + 1e-4 >= q.radius,
                "ground {l}: a band's square corners sit below the arc: {q:?}"
            );
            match q.round {
                Round::Top => assert_eq!(q.rect.y, 1.0, "ground {l}: hung from the top"),
                Round::Bottom => assert!(
                    (q.rect.y + q.rect.h - 119.0).abs() < 1e-4,
                    "ground {l}: standing on the bottom"
                ),
                Round::All => panic!("ground {l}: a band rounds only its own edge"),
            }
        }
        let tops: Vec<f32> = washes
            .iter()
            .filter(|q| q.round == Round::Top)
            .map(|q| q.rect.h)
            .collect();
        assert!(
            tops.windows(2).all(|p| p[0] > p[1]),
            "ground {l}: the light steps down: {tops:?}"
        );
        let lit: f32 = washes
            .iter()
            .filter(|q| matches!(q.fill, Fill::Solid(c) if c.l > 0.5))
            .map(|q| match q.fill {
                Fill::Solid(c) => c.a,
                _ => 0.0,
            })
            .sum();
        assert!(lit > 0.0 && lit <= 0.3, "ground {l}: soft: {lit}");
        if surface.light() {
            assert!(
                lit <= 0.10,
                "the wash must not bleach dark header ink: {lit}"
            );
        }
        assert!(
            washes
                .iter()
                .all(|q| q.rect.x >= 0.0 && q.rect.x + q.rect.w <= 320.0),
            "ground {l}: inside the card"
        );
        let edges: Vec<_> = satin
            .iter()
            .filter(|q| q.part == Part::Rim && q.fill == Fill::None)
            .collect();
        assert_eq!(edges.len(), 1, "ground {l}: one catchlight");
        let edge = edges[0];
        assert_eq!(
            (edge.sides.right, edge.sides.bottom, edge.sides.left),
            (0.0, 0.0, 0.0),
            "ground {l}: the top only"
        );
        assert!(edge.sides.top <= 1.0, "ground {l}: a hairline");
        let glass_top = glass
            .iter()
            .map(|q| q.sides.top * q.color.a)
            .fold(0.0, f32::max);
        assert!(
            edge.sides.top * edge.color.a < glass_top,
            "ground {l}: fainter than glass's catchlight"
        );
    }
}

/// A surface's rims follow a continuous corner unless it says its corner is circular; saying so changes nothing else,
/// so the same layers are laid out either way.
#[test]
fn a_surface_is_continuous_unless_it_says_circular() {
    let surface = Surface::new(12.0, ground(0.2));
    assert!(surface.continuous);
    let circular = surface.circular();
    assert!(!circular.continuous);
    assert_eq!(
        Surface {
            continuous: true,
            ..circular
        },
        surface,
        "only the corner's kind differs"
    );
    for material in Material::ALL {
        assert_eq!(
            layers(200.0, 100.0, &surface, material),
            layers(200.0, 100.0, &circular, material),
            "{material:?}: the same quads"
        );
    }
}
