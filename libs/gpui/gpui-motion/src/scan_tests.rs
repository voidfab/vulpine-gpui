use super::*;

const H: f32 = 900.0;

fn grain(x: f32, y: f32) -> Fleck {
    Fleck {
        x,
        y,
        rgba: [0.2, 0.6, 1.0, 1.0],
    }
}

#[test]
fn the_line_enters_above_the_top_crosses_the_middle_at_half_time_and_leaves_below_the_bottom() {
    let s = Scan::new(H);
    let at = |p: f32| s.sweep(p).expect("crossing").y;
    assert!((at(0.0) + s.margin).abs() < 1e-4, "starts a margin above");
    assert!((at(0.5) - H * 0.5).abs() < 1e-3, "the middle at half time");
    assert!(at(0.9999) > H + s.margin - 0.01, "ends a margin below");
    // eased: it moves down every step, slowly at the ends and fastest in the middle
    let ys: Vec<f32> = (0..=100).map(|i| at(i as f32 / 100.0 * 0.9999)).collect();
    assert!(ys.windows(2).all(|w| w[1] > w[0]), "always moving down");
    let step = |i: usize| ys[i + 1] - ys[i];
    assert!(step(49) > 4.0 * step(0) && step(49) > 4.0 * step(98));
}

#[test]
fn the_line_is_lit_until_the_last_fifth_then_fades_to_nothing() {
    let s = Scan::new(H);
    for p in [0.0, 0.3, 0.6, 0.8] {
        assert_eq!(s.sweep(p).expect("crossing").fade, 1.0, "lit at {p}");
    }
    let f = |p: f32| s.sweep(p).expect("crossing").fade;
    assert!(f(0.85) < 1.0 && f(0.85) > f(0.95) && f(0.95) > f(0.999));
    assert!(f(0.9999) < 1e-3);
}

#[test]
fn a_scan_asks_frames_only_while_it_crosses() {
    let s = Scan::new(H);
    assert!(s.sweep(-0.01).is_none() && s.sweep(1.0).is_none() && s.sweep(1.5).is_none());
    assert!(!s.needs_frame(-0.01));
    assert!(s.needs_frame(0.0) && s.needs_frame(f64::from(SCAN_SECS) * 0.99));
    assert!(!s.needs_frame(f64::from(SCAN_SECS)) && !s.needs_frame(10.0));
    assert!((s.progress(f64::from(SCAN_SECS) * 0.5) - 0.5).abs() < 1e-6);
}

#[test]
fn a_grain_on_the_line_glints_brightest_and_largest_and_dims_up_its_trail() {
    let s = Scan::new(H);
    let sweep = Scanline {
        y: 400.0,
        fade: 1.0,
    };
    // grains whose index the hash lets glint (the share is a half, so the first few hold some)
    let lit: Vec<usize> = (0..64u32)
        .filter(|i| hash01(*i, s.seed) <= s.share)
        .map(|i| i as usize)
        .collect();
    assert!(lit.len() >= 2);
    let mut grains = vec![grain(0.0, -1000.0); 64];
    grains[lit[0]] = grain(10.0, 400.0);
    grains[lit[1]] = grain(20.0, 400.0 - s.band * 0.5);
    let mut out = Vec::new();
    s.glints(sweep, &grains, &mut out);
    assert_eq!(out.len(), 2, "only the two near the line");
    let (on, trail) = (out[0], out[1]);
    assert_eq!((on.x, on.y), (10.0, 400.0));
    assert!(on.side > trail.side && on.rgba[3] > trail.rgba[3]);
    // lifted toward white by the lift on the line
    assert!((on.rgba[0] - (0.2 + 0.8 * s.lift)).abs() < 1e-5);
    assert!(on.rgba[0] > trail.rgba[0]);
}

#[test]
fn grains_far_from_the_line_stay_dark_and_about_the_share_of_a_row_on_it_glints() {
    let s = Scan::new(H);
    let sweep = Scanline {
        y: 400.0,
        fade: 1.0,
    };
    let mut out = Vec::new();
    // grains the hash would light, a hair past the lead below the line and past the band above it
    let lit: Vec<usize> = (0..64u32)
        .filter(|i| hash01(*i, s.seed) <= s.share)
        .map(|i| i as usize)
        .collect();
    let mut far = vec![grain(0.0, 400.0 + s.lead + 0.5); 64];
    for (n, i) in lit.iter().enumerate() {
        if n % 2 == 1 {
            far[*i] = grain(0.0, 400.0 - s.band - 0.5);
        }
    }
    s.glints(sweep, &far, &mut out);
    assert!(out.is_empty(), "nothing below the lead or above the band");
    let row: Vec<Fleck> = (0..2000).map(|i| grain(i as f32, 400.0)).collect();
    s.glints(sweep, &row, &mut out);
    let share = out.len() as f32 / row.len() as f32;
    assert!((share - s.share).abs() < 0.05, "share {share}");
    let mut again = Vec::new();
    s.glints(sweep, &row, &mut again);
    assert_eq!(out, again, "the same grains every time");
}

#[test]
fn the_marks_span_the_surface_with_a_bracket_at_each_end_and_fade_with_the_line() {
    let s = Scan::new(H);
    let stripes = s.stripes(
        Scanline {
            y: 300.0,
            fade: 0.5,
        },
        1440.0,
    );
    let line = stripes
        .iter()
        .find(|b| b.kind == StripeKind::Line)
        .expect("a line");
    assert_eq!((line.x, line.w), (0.0, 1440.0));
    assert!(
        (line.y + line.h * 0.5 - 300.0).abs() < 1e-4,
        "centred on the sweep"
    );
    let brackets: Vec<&Stripe> = stripes
        .iter()
        .filter(|b| b.kind == StripeKind::Bracket)
        .collect();
    assert_eq!(brackets.len(), 4);
    assert!(brackets.iter().any(|b| b.x == 0.0));
    assert!(brackets.iter().any(|b| (b.x + b.w - 1440.0).abs() < 1e-4));
    assert!(
        (line.alpha - 0.35).abs() < 1e-6,
        "the line's 0.7 at half fade"
    );
}
