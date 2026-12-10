//! The reveal's ends (the mosaic at progress 0, the picture pixel for pixel at 1), the card's rest, the recolouring and
//! the grid.

use super::*;
use crate::generating::compose::{compose, Picture};
use crate::generating::presets::{chromium_flow, gradient_sweep, nebula, Polarity};

/// A 160 x 100 picture, RGBA: a warm gradient with a cool disc, so no cell is flat.
fn picture() -> (Vec<u8>, usize, usize) {
    let (w, h) = (160usize, 100usize);
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let d = ((x as f32 - 100.0).powi(2) + (y as f32 - 40.0).powi(2)).sqrt();
            if d < 24.0 {
                rgba.extend_from_slice(&[40, 120, 220, 255]);
            } else {
                rgba.extend_from_slice(&[(90 + x) as u8, (40 + y) as u8, 30, 255]);
            }
        }
    }
    (rgba, w, h)
}

const BORN: f64 = 5.0;
/// One second into the card's life: a loading tick, so the loading and the arrived card read the same field time.
const ARRIVE: f64 = BORN + 1.0;

fn cards(params: Params) -> (Card, Card) {
    let (rgba, w, h) = picture();
    let loading = Card::new(params.clone(), 7, BORN);
    let mut arrived = Card::new(params, 7, BORN);
    arrived.arrive(ARRIVE, &rgba, w, h, Order::Rgba);
    (loading, arrived)
}

#[test]
fn the_reveal_at_progress_0_is_the_mosaic() {
    let (rgba, w, h) = picture();
    let pic = Some(Picture {
        rgba: &rgba,
        width: w,
        height: h,
    });
    for params in [
        chromium_flow(Polarity::Dark),
        nebula(Polarity::Dark),
        gradient_sweep(Polarity::Light),
    ] {
        let name = params.effect.name();
        let (mut loading, mut arrived) = cards(params);
        let mosaic = loading.frame(ARRIVE, w as f32, h as f32);
        let at_zero = arrived.frame(ARRIVE, w as f32, h as f32);
        assert!(!at_zero.whole, "{name}: not yet the picture");
        assert!(
            at_zero.cells.iter().all(|c| c.shown == 0.0),
            "{name}: no cell shows the picture at progress 0"
        );
        let a = compose(mosaic, None, 1.0);
        let b = compose(at_zero, pic, 1.0);
        assert_eq!(
            a, b,
            "{name}: progress 0 draws the loading mosaic, pixel for pixel"
        );
        assert_ne!(b.2, rgba, "{name}: and the mosaic is not the picture");
    }
}

#[test]
fn the_reveal_at_progress_1_is_the_picture_pixel_for_pixel() {
    let (rgba, w, h) = picture();
    let pic = Some(Picture {
        rgba: &rgba,
        width: w,
        height: h,
    });
    for params in [
        chromium_flow(Polarity::Dark),
        nebula(Polarity::Light),
        gradient_sweep(Polarity::Dark),
    ] {
        let name = params.effect.name();
        let settle = f64::from(params.settle_secs());
        let (_, mut arrived) = cards(params);
        // on the way: some moment is part mosaic and part picture, and the picture's share never falls back
        let mut last = 0.0f32;
        let mut partial = false;
        for k in 1..20 {
            let mid = arrived.frame(ARRIVE + settle * f64::from(k) / 20.0, w as f32, h as f32);
            let shown = mid.cells.iter().map(|c| c.shown).sum::<f32>() / mid.cells.len() as f32;
            partial |= shown > 0.05 && shown < 0.95;
            assert!(
                shown + 0.1 >= last,
                "{name}: the reveal goes one way: {last} then {shown}"
            );
            last = last.max(shown);
        }
        assert!(
            partial,
            "{name}: some moment of the reveal is part mosaic, part picture"
        );
        let end = arrived.frame(ARRIVE + settle, w as f32, h as f32);
        assert!(
            end.whole,
            "{name}: at progress 1 the card is the picture alone"
        );
        let (cw, ch, out) = compose(end, pic, 1.0);
        assert_eq!((cw, ch), (w, h));
        assert!(
            out == rgba,
            "{name}: progress 1 is the picture, pixel for pixel"
        );
    }
}

#[test]
fn a_card_asks_for_no_frame_once_the_picture_stands() {
    let params = chromium_flow(Polarity::Dark);
    let settle = f64::from(params.settle_secs());
    let (loading, arrived) = cards(params.clone());
    let tick = loading.wake(BORN + 0.25).expect("loading asks for frames");
    assert!(
        (tick - 0.1).abs() < 1e-9,
        "a loading card wants ten frames a second: {tick}"
    );
    assert_eq!(arrived.phase(ARRIVE + 0.1), Phase::Resolving);
    assert!(
        arrived.wake(ARRIVE + 0.1).is_some(),
        "resolving asks for frames"
    );
    assert_eq!(arrived.phase(ARRIVE + settle), Phase::Shown);
    assert_eq!(arrived.wake(ARRIVE + settle), None, "at rest: 0 frames");
    assert_eq!(arrived.wake(ARRIVE + settle + 60.0), None);

    let (rgba, w, h) = picture();
    let mut still = Card::new(params, 3, BORN).reduced(true);
    assert_eq!(
        still.wake(BORN + 3.0),
        None,
        "Reduce Motion: a still mosaic asks for nothing"
    );
    let a = still.frame(BORN + 1.0, 80.0, 50.0).clone();
    let b = still.frame(BORN + 9.0, 80.0, 50.0).clone();
    assert_eq!(a, b, "the still does not move");
    still.arrive(ARRIVE, &rgba, w, h, Order::Rgba);
    assert!(still.wake(ARRIVE + 0.1).is_some(), "the plain fade runs");
    let half = still.frame(ARRIVE + FADE_SECS / 2.0, 80.0, 50.0);
    assert!(
        half.cells
            .iter()
            .all(|c| (c.shown - 0.5).abs() < 1e-3 && c.block == 0.0),
        "a plain fade: every cell half way, no blocks"
    );
    assert_eq!(still.wake(ARRIVE + FADE_SECS), None);
    assert!(still.frame(ARRIVE + FADE_SECS, 80.0, 50.0).whole);
}

#[test]
fn the_mosaic_wears_the_pictures_colours_as_it_resolves() {
    let (_, mut arrived) = cards(chromium_flow(Polarity::Dark));
    let sampled = arrived.sampled().expect("a palette from the picture");
    let start = arrived.frame(ARRIVE, 160.0, 100.0).clone();
    assert_eq!(
        start.ground,
        chromium_flow(Polarity::Dark).card_bg,
        "the preset's ground at first"
    );
    let worn = arrived.frame(ARRIVE + RECOLOR_SECS, 160.0, 100.0);
    assert_eq!(
        worn.ground.to_u8(),
        sampled.card_bg.to_u8(),
        "then the picture's mean"
    );
    let blocks: Vec<Rgb> = worn.cells.iter().map(|c| c.block_color).collect();
    assert!(
        blocks
            .iter()
            .any(|b| b.to_u8() == [40, 120, 220] || b.b > 0.6),
        "the blocks carry the picture's own colours"
    );
}

#[test]
fn cells_keep_their_size_so_a_larger_card_gets_more() {
    assert_eq!(grid_counts(0.22, 320.0, 320.0), (22, 22));
    assert_eq!(grid_counts(0.22, 640.0, 320.0), (44, 22));
    assert_eq!(grid_counts(0.22, 10.0, 10.0), (2, 2), "never under two");
    let mut card = Card::new(nebula(Polarity::Dark), 1, 0.0);
    let frame = card.frame(0.0, 333.0, 200.0);
    let (xs, ys) = frame.edges(2.0);
    assert_eq!((xs.len(), ys.len()), (frame.cols + 1, frame.rows + 1));
    assert!(
        xs.iter().chain(&ys).all(|v| (v * 2.0).fract() == 0.0),
        "edges on device pixels"
    );
    assert_eq!((*xs.last().unwrap(), *ys.last().unwrap()), (333.0, 200.0));
}

#[test]
fn a_big_card_keeps_its_cell_count_bounded() {
    // A zoomed or full-width picture must not grow the quads without bound
    for (w, h) in [
        (1600.0, 1000.0),
        (3840.0, 2160.0),
        (100_000.0, 50.0),
        (50.0, 100_000.0),
    ] {
        let (c, r) = grid_counts(0.22, w, h);
        assert!(c <= 64 && r <= 64, "{w}x{h}: {c}x{r} cells");
        assert!(c >= 2 && r >= 2, "{w}x{h}: {c}x{r} cells");
    }
    let (c, r) = grid_counts(0.22, 3840.0, 2160.0);
    let ratio = (c as f32 / r as f32) / (3840.0 / 2160.0);
    assert!(
        (ratio - 1.0).abs() < 0.1,
        "the cap keeps the cells square: {c}x{r}"
    );
    assert_eq!(
        grid_counts(0.22, 640.0, 320.0),
        (44, 22),
        "under the cap nothing changes"
    );
}

#[test]
fn a_fetch_that_never_answers_stills_after_a_minute() {
    // A request the gateway never answers must not animate forever
    let mut card = Card::new(chromium_flow(Polarity::Dark), 5, BORN);
    assert!(card.wake(BORN + 59.0).is_some());
    assert_eq!(
        card.wake(BORN + 61.0),
        None,
        "a minute of mosaic, then a still"
    );
    let a = card.frame(BORN + 61.0, 120.0, 80.0).clone();
    let b = card.frame(BORN + 300.0, 120.0, 80.0).clone();
    assert_eq!(a, b, "the still does not move");
    let (rgba, w, h) = picture();
    card.arrive(BORN + 400.0, &rgba, w, h, Order::Rgba);
    assert!(
        card.wake(BORN + 400.1).is_some(),
        "a late picture still resolves"
    );
    assert_eq!(card.wake(BORN + 404.0), None);
}

#[test]
fn degenerate_pictures_arrive_without_trouble() {
    // 0 x 0: no palette, and the frames still draw and settle
    let mut empty = Card::new(nebula(Polarity::Dark), 1, BORN);
    empty.arrive(ARRIVE, &[], 0, 0, Order::Rgba);
    assert!(empty.has_arrived() && empty.sampled().is_none());
    assert!(!empty.frame(ARRIVE + 0.5, 80.0, 50.0).cells.is_empty());
    assert!(empty.frame(ARRIVE + 10.0, 80.0, 50.0).whole);
    // 1 x 1: seven slots of its one colour
    let mut one = Card::new(nebula(Polarity::Dark), 2, BORN);
    one.arrive(ARRIVE, &[10, 200, 30, 255], 1, 1, Order::Rgba);
    let s = one.sampled().expect("a palette from one pixel");
    assert!(s.colors.iter().all(|c| c.to_u8() == [10, 200, 30]));
    assert!(!one.frame(ARRIVE + 0.5, 80.0, 50.0).cells.is_empty());
    // all black: seven black slots
    let mut black = Card::new(chromium_flow(Polarity::Dark), 3, BORN);
    black.arrive(ARRIVE, &[0, 0, 0, 255].repeat(64 * 40), 64, 40, Order::Rgba);
    let s = black.sampled().expect("a palette from black");
    assert!(s.colors.iter().all(|c| c.to_u8() == [0, 0, 0]));
    assert_eq!(s.card_bg.to_u8(), [0, 0, 0]);
}
