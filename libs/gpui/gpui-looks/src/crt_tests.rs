//! The CRT family's rules, held as numbers: the beam's weights are the source's, the mask is the source's slanted
//! stripes, and a feed's bursts keep their schedule.

use super::*;

#[test]
fn the_beam_is_the_sources_constants_at_each_judged_line_count() {
    for lines in LINES {
        let beam = Beam::new(lines);
        assert_eq!(
            (
                beam.hard_scan,
                beam.hard_pix,
                beam.mask_dark,
                beam.mask_light
            ),
            (-10.0, -3.0, 0.5, 1.5),
            "crt_screenCS.hlsl:25, :30, :38-39"
        );
        assert!(!beam.mask);
        // Square texels: a 4:3 panel at 240 lines is 320 across.
        assert_eq!(
            beam.res((800, 600)),
            [(lines as f32 * 4.0 / 3.0).round(), lines as f32]
        );
    }
    assert_eq!(Beam::new(240).res((800, 600)), [320.0, 240.0]);
    // Out-of-range line counts are held to the range, never a zero-sized picture.
    let wild = Beam {
        lines: 0.0,
        ..Beam::new(160)
    };
    assert_eq!(wild.res((100, 100)), [LINES_MIN, LINES_MIN]);
}

#[test]
fn the_gaussian_is_two_to_the_scale_times_the_square() {
    assert_eq!(gaus(0.0, -10.0), 1.0);
    assert!((gaus(0.5, -10.0) - 2f32.powf(-2.5)).abs() < 1e-6);
    assert!((gaus(1.0, -3.0) - 0.125).abs() < 1e-6);
    // On a line's centre the lines above and below add almost nothing; between two lines both count alike.
    let beam = Beam::new(240);
    let on = beam.scan(0.0);
    assert_eq!(on[1], 1.0);
    assert!(on[0] < 0.002 && on[2] < 0.002, "{on:?}");
    let between = beam.scan(0.5);
    assert!((between[1] - between[0]).abs() < 1e-6, "{between:?}");
    // The gap between lines is darker than a line: the beam draws lines, not a blur.
    let lit = |w: [f32; 3]| w.iter().sum::<f32>();
    assert!(lit(between) < 0.4 * lit(on), "{between:?} against {on:?}");
    // Along a line the five weights are symmetric about the texel's centre.
    let across = beam.across(0.0);
    assert_eq!(across[2], 1.0);
    assert_eq!((across[0], across[1]), (across[4], across[3]));
}

#[test]
fn the_mask_is_two_pixel_stripes_slanted_three_pixels_a_row() {
    let (dark, light) = (0.5, 1.5);
    // Row 0: red red green green blue blue, then again.
    let row: Vec<usize> = (0..12)
        .map(|x| {
            mask(x, 0, dark, light)
                .iter()
                .position(|v| *v == light)
                .unwrap()
        })
        .collect();
    assert_eq!(row, [0, 0, 1, 1, 2, 2, 0, 0, 1, 1, 2, 2]);
    for (x, y) in [(0, 0), (5, 3), (17, 40), (1023, 767)] {
        let m = mask(x, y, dark, light);
        assert_eq!(m.iter().filter(|v| **v == light).count(), 1);
        assert_eq!(m.iter().filter(|v| **v == dark).count(), 2);
        // The row below is the same pattern three pixels along; two rows down it repeats.
        assert_eq!(mask(x + 3, y, dark, light), mask(x, y + 1, dark, light));
        assert_eq!(m, mask(x, y + 2, dark, light));
        assert_eq!(m, mask(x + 6, y, dark, light));
    }
    // The gain with the mask on makes up its mean (5/6 of the light).
    let mean: f32 = mask(0, 0, dark, light).iter().sum::<f32>() / 3.0;
    assert!((mean - 5.0 / 6.0).abs() < 1e-6);
    assert!(Beam::new(240).mask(true).gain > Beam::new(240).gain);
}

#[test]
fn a_flat_picture_under_the_beam_is_lines_and_keeps_its_hue() {
    let beam = Beam::new(160);
    let size = (640, 480);
    let grey = [0.6, 0.6, 0.6];
    // Three device pixels a line: the line's centre is brighter than its edge, every line alike.
    let column: Vec<f32> = (0..size.1)
        .map(|y| beam.flat(grey, 10, y, size)[1])
        .collect();
    assert!((column[4] - column[7]).abs() < 1e-5 && (column[4] - column[241]).abs() < 1e-5);
    // The first line has no line above it (off the picture is black): a hair darker, never brighter.
    assert!(column[1] <= column[4] && column[4] - column[1] < 1e-3);
    assert!(column[1] > column[0] + 0.1, "{:?}", &column[..6]);
    // Without the mask a grey stays grey; with it a pixel takes its stripe's channel.
    let p = beam.flat(grey, 10, 1, size);
    assert!(p[0] == p[1] && p[1] == p[2]);
    let masked = beam.mask(true).flat(grey, 0, 0, size);
    assert!(
        masked[0] > masked[1] && masked[1] == masked[2],
        "{masked:?}"
    );
    // Black stays black and nothing leaves 0..1.
    assert_eq!(beam.flat([0.0; 3], 3, 3, size), [0.0; 3]);
    for y in 0..size.1 {
        for c in beam.mask(true).flat([1.0; 3], y, y, size) {
            assert!((0.0..=1.0).contains(&c));
        }
    }
}

#[test]
fn a_feed_never_drops_more_than_three_times_a_second_and_rests_between() {
    let feed = Feed::BROADCAST;
    let mut starts = Vec::new();
    let mut now = 0.0;
    while now < 600.0 {
        let next = feed.next_burst(now).expect("a broadcast drops");
        assert!(next >= now - 1e-9);
        // The next burst starts on a tick, and one is playing there (or the horizon was reached).
        assert!((next * TICKS_PER_SECOND - (next * TICKS_PER_SECOND).round()).abs() < 1e-9);
        if feed.burst_at(next + 1e-6).is_some() {
            starts.push(next);
            // Nothing plays between the end of the last burst and this start.
            let quiet = (next - 0.05).max(now);
            assert!(feed.burst_at(quiet).is_none() || quiet < now + BURST_SECONDS);
        }
        now = next + 1.0 / TICKS_PER_SECOND;
    }
    // 0.15 of 1,800 ticks: about 270 drops in ten minutes.
    assert!((200..350).contains(&starts.len()), "{}", starts.len());
    for pair in starts.windows(2) {
        assert!(pair[1] - pair[0] >= 1.0 / TICKS_PER_SECOND - 1e-9);
    }
    // A burst is shorter than its tick, so the picture is still before the next can start.
    const { assert!(BURST_SECONDS < 1.0 / TICKS_PER_SECOND) };
    let first = starts[0];
    assert!(feed.burst_at(first + BURST_SECONDS + 1e-3).is_none());
}

#[test]
fn a_burst_starts_and_ends_at_nothing_and_stays_on_the_picture() {
    let feed = Feed::TAPED_BROADCAST;
    let mut seen = 0;
    let mut now = 0.0;
    while seen < 40 {
        let start = feed.next_burst(now).unwrap();
        now = start + 1.0 / TICKS_PER_SECOND;
        let Some(edge) = feed.burst_at(start) else {
            continue;
        };
        seen += 1;
        assert!(edge.envelope.abs() < 1e-6, "a burst starts from nothing");
        let middle = feed.burst_at(start + BURST_SECONDS / 2.0).unwrap();
        assert!(middle.envelope > 0.99);
        let end = feed.burst_at(start + BURST_SECONDS - 1e-4).unwrap();
        assert!(end.envelope < 0.01, "and ends at nothing");
        // One burst keeps its bar and its tear: only the envelope and the snow change.
        assert_eq!(
            (edge.top, edge.height, edge.shift),
            (middle.top, middle.height, middle.shift)
        );
        assert!(middle.top >= 0.0 && middle.top + middle.height <= 1.0);
        assert!(middle.shift.abs() <= 0.15 && middle.shift != 0.0);
    }
}

#[test]
fn a_still_feed_and_a_plain_screen_never_ask_for_a_burst() {
    assert_eq!(Feed::VHS.next_burst(3.0), None);
    assert_eq!(Feed::VHS.burst_at(3.0), None);
    assert!(!Feed::VHS.drops() && Feed::BROADCAST.drops());
    assert_eq!(Feed::BROADCAST.burst_at(f64::NAN), None);
    assert_eq!(Feed::BROADCAST.burst_at(-1.0), None);
    assert!(Screen::PLAIN.is_plain());
    assert!(!Screen::PLAIN.feed(Feed::VHS).is_plain());
    assert!(!Screen::tube(Tube::Beam(Beam::new(240))).is_plain());
    assert_eq!(
        Tube::Beam(Beam::new(240).mask(true)).word(),
        "Beam 240 lines, mask"
    );
}

/// The classic tube carries `effect::Crt::DEFAULT`'s numbers, so the side by side compares today's look.
#[cfg(feature = "effect")]
#[test]
fn the_classic_tube_is_todays_crt_look() {
    let crt = crate::effect::Crt::DEFAULT;
    let classic = Classic::DEFAULT;
    assert_eq!(
        (
            classic.scanlines,
            classic.curvature,
            classic.aberration,
            classic.vignette,
            classic.glow
        ),
        (
            crt.scanlines,
            crt.curvature,
            crt.aberration,
            crt.vignette,
            crt.glow
        )
    );
}
