//! The palette read from a picture, by luminance rank.

use super::*;
use crate::generating::presets::{chromium_flow, Polarity};

fn grey(v: u8) -> [u8; 4] {
    [v, v, v, 255]
}

#[test]
fn a_grey_ramp_gives_the_quantiles_in_the_presets_rank_order() {
    let ramp: Vec<[u8; 4]> = (0..=255u8).map(grey).collect();
    let preset = chromium_flow(Polarity::Dark).colors;
    let got = palette_from_image(&ramp, &preset).expect("a palette");
    // the ramp's 5th to 95th percentile in seven steps: round(q * 255) for q = 0.05, 0.20, ... 0.95
    let quantiles = [13u8, 51, 89, 128, 166, 204, 242];
    // Chromium Flow's dark slots by luma, equal ones in slot order: 0, 3, 5 (#0f0f0f), 6 (#2f2f2f), 1 (#4a4949),
    // 2 (#b9b9b9), 4 (#d8d8d8)
    let rank_order = [0usize, 3, 5, 6, 1, 2, 4];
    for (rank, slot) in rank_order.into_iter().enumerate() {
        let q = quantiles[rank];
        assert_eq!(
            got.colors[slot].to_u8(),
            [q, q, q],
            "slot {slot} (rank {rank}) takes the ramp's grey {q}"
        );
    }
    assert_eq!(got.card_bg.to_u8(), [128, 128, 128], "the ramp's mean");
}

#[test]
fn a_solid_picture_gives_seven_equal_slots() {
    let solid = vec![[200u8, 80, 30, 255]; 24 * 24];
    let got =
        palette_from_image(&solid, &chromium_flow(Polarity::Light).colors).expect("a palette");
    for slot in got.colors {
        assert_eq!(slot.to_u8(), [200, 80, 30]);
    }
    assert_eq!(got.card_bg.to_u8(), [200, 80, 30]);
}

#[test]
fn a_transparent_picture_has_no_palette_and_corners_are_skipped() {
    let clear = vec![[255u8, 0, 0, 0]; 16];
    assert_eq!(palette_from_image(&clear, &[Rgb::BLACK; 7]), None);
    let mut cornered = vec![[10u8, 20, 30, 255]; 16];
    cornered[0] = [255, 255, 255, 4];
    let got = palette_from_image(&cornered, &[Rgb::BLACK; 7]).unwrap();
    assert!(got.colors.iter().all(|c| c.to_u8() == [10, 20, 30]));
}

#[test]
fn the_downsample_is_a_box_filter_in_either_channel_order() {
    // 4 x 2, left half red, right half blue, in BGRA
    let mut bgra = Vec::new();
    for _ in 0..2 {
        for x in 0..4 {
            bgra.extend_from_slice(if x < 2 {
                &[0, 0, 255, 255]
            } else {
                &[255, 0, 0, 255]
            });
        }
    }
    let two = downsample(&bgra, 4, 2, ChannelOrder::Bgra, 2, 1);
    assert_eq!(two, vec![[255, 0, 0, 255], [0, 0, 255, 255]]);
    let one = downsample(&bgra, 4, 2, ChannelOrder::Bgra, 1, 1);
    assert_eq!(one, vec![[128, 0, 128, 255]]);
    assert!(
        downsample(&bgra[..8], 4, 2, ChannelOrder::Rgba, 1, 1).is_empty(),
        "short bytes"
    );
}

#[test]
fn degenerate_inputs_give_no_palette_or_one_colour() {
    assert_eq!(palette_from_image(&[], &[Rgb::BLACK; 7]), None, "0 x 0");
    let one =
        palette_from_image(&[[9u8, 8, 7, 255]], &chromium_flow(Polarity::Dark).colors).unwrap();
    assert!(one.colors.iter().all(|c| c.to_u8() == [9, 8, 7]), "1 x 1");
    let black = palette_from_image(
        &vec![[0u8, 0, 0, 255]; 576],
        &chromium_flow(Polarity::Dark).colors,
    )
    .unwrap();
    assert!(
        black.colors.iter().all(|c| c.to_u8() == [0, 0, 0]),
        "all black"
    );
    assert!(downsample(&[], 0, 0, ChannelOrder::Rgba, 24, 24).is_empty());
    assert_eq!(
        downsample(&[1, 2, 3, 255], 1, 1, ChannelOrder::Rgba, 24, 24).len(),
        24 * 24
    );
}

#[test]
fn a_large_picture_is_sampled_not_walked_and_keeps_flat_colour_exact() {
    // A 4000 x 2500 picture, left half one colour, right half another
    let (w, h) = (4000usize, 2500usize);
    let mut rgba = Vec::with_capacity(w * h * 4);
    for _ in 0..h {
        for x in 0..w {
            rgba.extend_from_slice(if x < w / 2 {
                &[200, 40, 20, 255]
            } else {
                &[20, 60, 220, 255]
            });
        }
    }
    let t = std::time::Instant::now();
    let out = downsample(&rgba, w, h, ChannelOrder::Rgba, 160, 100);
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(out[0], [200, 40, 20, 255]);
    assert_eq!(out[159], [20, 60, 220, 255]);
    assert!(ms < 100.0, "a bounded number of taps a cell: {ms:.1} ms");
}

#[test]
fn premultiplied_bgra_is_read_back_as_straight_colour() {
    // half-transparent red as GPUI holds it (B, G, R premultiplied, A), and an opaque and a clear pixel
    let px = [0u8, 0, 128, 128, 10, 20, 30, 255, 0, 0, 0, 0];
    let out = downsample(&px, 3, 1, ChannelOrder::BgraPremultiplied, 3, 1);
    assert_eq!(out, vec![[255, 0, 0, 128], [30, 20, 10, 255], [0, 0, 0, 0]]);
    let straight = downsample(&px, 3, 1, ChannelOrder::Bgra, 3, 1);
    assert_eq!(
        straight[0],
        [128, 0, 0, 128],
        "plain BGRA is taken as it is"
    );
}
