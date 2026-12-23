use super::*;

fn grains() -> Vec<Fleck> {
    (0..40)
        .map(|i| Fleck {
            x: 100.0 + (i % 8) as f32 * 10.0,
            y: 50.0 + (i / 8) as f32 * 10.0,
            rgba: [0.3 + 0.017 * i as f32, 0.8, 1.0 - 0.02 * i as f32, 1.0],
        })
        .collect()
}

#[test]
fn a_flat_relief_leaves_every_grain_where_it_was() {
    let g = grains();
    let mut out = Vec::new();
    let flat = Relief {
        from: (135.0, 70.0),
        to: (135.0, 70.0),
        ..Relief::FLAT
    };
    flat.project(&g, &mut out);
    assert_eq!(out.len(), g.len());
    for s in &out {
        assert!(g
            .iter()
            .any(|f| (f.x - s.x).abs() < 1e-4 && (f.y - s.y).abs() < 1e-4));
        assert!((s.size - 1.0).abs() < 1e-6);
    }
}

#[test]
fn a_quarter_turn_without_depth_folds_the_picture_onto_its_middle_line() {
    let g = grains();
    let mut out = Vec::new();
    let r = Relief {
        yaw: std::f32::consts::FRAC_PI_2,
        from: (135.0, 70.0),
        to: (400.0, 300.0),
        ..Relief::FLAT
    };
    r.project(&g, &mut out);
    assert!(
        out.iter().all(|s| (s.x - 400.0).abs() < 1e-3),
        "edge on: one vertical line"
    );
}

#[test]
fn depth_brings_bright_grains_forward_and_draws_them_last() {
    let mut g = grains();
    g[0].rgba = [1.0, 1.0, 1.0, 1.0];
    g[1].rgba = [0.05, 0.05, 0.05, 1.0];
    let r = Relief {
        depth: 120.0,
        pitch: 0.3,
        from: (135.0, 70.0),
        to: (135.0, 70.0),
        ..Relief::FLAT
    };
    assert!(r.height(&g[0]) > 100.0 && r.height(&g[1]) < 0.0);
    let mut out = Vec::new();
    r.project(&g, &mut out);
    let near = out.iter().map(|s| s.size).fold(0.0f32, f32::max);
    assert_eq!(out.last().map(|s| s.size), Some(near), "nearest last");
    assert!(near > 1.05);
}
