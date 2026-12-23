//! The overlay's rules: a box is the sidecar's at a sample and between its neighbors elsewhere; the fit goes there and
//! back; tags never overlap over the whole clip; a paused feed is still; a lost track stops asking. That overlay and picture
//! share one clock is held against a real `Tape` in vulpine-gpui-surface (`tests/feed_overlay_tape.rs`), with the
//! committed clip's own sidecar.

use super::*;

/// A scene as the committed clip's sidecar has it (vulpine-gpui-surface's watch.tracks, held in that crate's
/// `tests/feed_overlay_tape.rs`): three things acquired one after another, the third lost in mid-picture and seen again
/// as a new track.
fn scene() -> TrackSheet {
    let mut sheet = crowd(4);
    let spans = [(12, 300), (27, 300), (42, 113), (147, 300)];
    let names = ["DISC", "SQUARE", "TRIANGLE", "TRIANGLE"];
    for (i, (t, (from, to))) in sheet.tracks.iter_mut().zip(spans).enumerate() {
        t.id = [1, 2, 3, 7][i];
        t.name = names[i].into();
        t.samples = (from..to)
            .map(|f| {
                let p = f as f32 / 300.0 * std::f32::consts::TAU + i as f32;
                TrackSample {
                    frame: f,
                    bounds: [300.0 + 170.0 * p.cos(), 160.0 + 90.0 * p.sin(), 34.0, 30.0],
                    score: 0.9,
                }
            })
            .collect();
    }
    sheet.views = (0..60)
        .map(|k| ViewSample {
            frame: k * 5,
            heading: (350.0 + k as f32) % 360.0,
            height: 120.0 + k as f32,
        })
        .collect();
    sheet
}

/// `n` tracks over a 640 x 360, 10 s clip, crossing one another, a box every other frame.
fn crowd(n: u32) -> TrackSheet {
    let tracks = (0..n)
        .map(|i| {
            let (a, b) = (i as f32 * 0.7, 1.0 + (i % 5) as f32 * 0.35);
            let first = i * 3;
            FeedTrack {
                id: 100 + i,
                name: format!("THING {i}"),
                samples: (first..300 - i * 4)
                    .step_by(2)
                    .map(|f| {
                        let p = f as f32 / 300.0 * std::f32::consts::TAU * b + a;
                        TrackSample {
                            frame: f,
                            bounds: [
                                300.0 + 280.0 * p.cos(),
                                165.0 + 150.0 * (p * 1.3 + a).sin(),
                                24.0 + i as f32,
                                20.0,
                            ],
                            score: 0.5 + (i % 7) as f32 * 0.07,
                        }
                    })
                    .collect(),
            }
        })
        .collect();
    TrackSheet {
        clip: SheetClip {
            width: 640.0,
            height: 360.0,
            fps: 30.0,
            frames: 300,
        },
        views: vec![],
        tracks,
    }
}

const TILE: [f32; 4] = [0.0, 0.0, 448.0, 214.0];
const AREA: [f32; 4] = [0.0, 22.0, 448.0, 168.0];

fn fit() -> FeedFit {
    FeedFit::contain((640.0, 360.0), TILE)
}

#[test]
fn a_box_is_the_sidecars_at_a_sample_and_between_its_neighbours_elsewhere() {
    for sheet in [scene(), crowd(12)] {
        let mut checked = 0;
        for (i, track) in sheet.tracks.iter().enumerate() {
            for pair in track.samples.windows(2) {
                let (a, b) = (&pair[0], &pair[1]);
                let at = |f: f64| f / sheet.clip.fps;
                let seen = sheet
                    .track_at(i, at(f64::from(a.frame)))
                    .expect("on a sample");
                assert_eq!(
                    seen.bounds, a.bounds,
                    "track {} frame {}",
                    track.id, a.frame
                );
                assert_eq!(seen.score, a.score);
                // a decoder's rounded timestamp still lands on the frame
                let rounded = (at(f64::from(a.frame)) * 600.0).round() / 600.0;
                assert_eq!(
                    sheet.track_at(i, rounded).expect("rounded").bounds,
                    a.bounds
                );
                for u in [0.1, 0.5, 0.83] {
                    let f = f64::from(a.frame) + u * f64::from(b.frame - a.frame);
                    let mid = sheet.track_at(i, at(f)).expect("between samples").bounds;
                    for (k, m) in mid.iter().enumerate() {
                        let (lo, hi) = (a.bounds[k].min(b.bounds[k]), a.bounds[k].max(b.bounds[k]));
                        assert!(*m >= lo - 1e-3 && *m <= hi + 1e-3, "{m} outside {lo}..{hi}");
                        if u == 0.5 {
                            assert!((m - (lo + hi) * 0.5).abs() < 1e-2);
                        }
                    }
                }
                checked += 1;
            }
            let first = f64::from(track.samples[0].frame) / sheet.clip.fps;
            assert!(
                sheet.track_at(i, first - 0.02).is_none(),
                "not before its first box"
            );
        }
        assert!(checked > 500, "{checked} pairs");
    }
}

#[test]
fn the_fit_goes_to_the_tile_and_back_letterboxed_and_pillarboxed() {
    let clip = (640.0, 360.0);
    // wide, tall, exact, offset
    for (tile, bars) in [
        ([0.0, 0.0, 448.0, 214.0], "sides"),
        ([10.0, 20.0, 300.0, 400.0], "above"),
        ([5.0, 7.0, 640.0, 360.0], "none"),
    ] {
        let f = FeedFit::contain(clip, tile);
        let [x, y, w, h] = f.picture();
        assert!((w / h - 640.0 / 360.0).abs() < 1e-3, "its own shape");
        // centered, whole, touching two sides
        assert!((x - tile[0] - (tile[2] - w) * 0.5).abs() < 1e-3);
        assert!((y - tile[1] - (tile[3] - h) * 0.5).abs() < 1e-3);
        match bars {
            "sides" => assert!(x > tile[0] + 1.0 && (h - tile[3]).abs() < 1e-3),
            "above" => assert!(y > tile[1] + 1.0 && (w - tile[2]).abs() < 1e-3),
            _ => assert_eq!([x, y, w, h], tile),
        }
        for p in [(0.0, 0.0), (640.0, 360.0), (123.4, 210.9), (639.0, 1.0)] {
            let back = f.to_clip(f.to_tile(p)).expect("on the picture");
            assert!(
                (back.0 - p.0).abs() < 1e-2 && (back.1 - p.1).abs() < 1e-2,
                "{p:?} came back {back:?}"
            );
        }
        let b = f.box_to_tile([100.0, 50.0, 40.0, 30.0]);
        let (l, t) = f.to_tile((100.0, 50.0));
        let (r, foot) = f.to_tile((140.0, 80.0));
        assert!((b[0] - l).abs() < 1e-3 && (b[1] - t).abs() < 1e-3);
        assert!((b[0] + b[2] - r).abs() < 1e-3 && (b[1] + b[3] - foot).abs() < 1e-3);
        if bars != "none" {
            assert_eq!(
                f.to_clip((tile[0], tile[1])),
                None,
                "a bar is no clip point"
            );
        }
    }
    assert_eq!(
        FeedFit::contain(clip, [0.0, 0.0, 0.0, 10.0]).to_clip((0.0, 0.0)),
        None
    );
}

#[test]
fn tags_never_overlap_with_twelve_tracks_over_the_whole_clip() {
    let area = TagBox::new(AREA[0], AREA[1], AREA[2], AREA[3]);
    for (sheet, most) in [(crowd(12), 12), (scene(), 3), (crowd(40), 40)] {
        let mut overlay = FeedOverlay::new(sheet, OverlaySpec::default());
        let (mut seen_most, mut tagged_most) = (0, 0);
        for n in 0..1200 {
            let at = f64::from(n) / 120.0;
            let marks = overlay.marks(at, &fit(), AREA, 1.0);
            seen_most = seen_most.max(marks.boxes.len());
            tagged_most = tagged_most.max(marks.tags.len());
            assert_eq!(
                marks.tags.len() + marks.untagged,
                marks.boxes.len() + marks.gone.len()
            );
            if most <= 12 {
                assert_eq!(marks.untagged, 0, "twelve fit");
            }
            for (i, a) in marks.tags.iter().enumerate() {
                assert!(
                    area.holds(&a.placed.tag, 0.0),
                    "at {at}: {:?} outside",
                    a.placed.tag
                );
                for b in &marks.tags[i + 1..] {
                    assert!(
                        !a.placed.tag.overlaps(&b.placed.tag),
                        "at {at}: tags {} and {} overlap",
                        a.id,
                        b.id
                    );
                }
            }
        }
        assert!(seen_most >= most.min(12) - 1, "{seen_most} seen at once");
        assert!(tagged_most > 0);
    }
}

#[test]
fn a_paused_feed_gives_a_still_overlay_and_no_frame() {
    let mut overlay = FeedOverlay::new(scene(), OverlaySpec::default());
    // mid-appear, three in view, one just lost, late in the clip
    for at in [0.6, 1.7, 4.2, 8.0] {
        let first = overlay.marks(at, &fit(), AREA, 1.0);
        assert!(!first.boxes.is_empty(), "at {at}");
        assert_eq!(first.at, at);
        for _ in 0..50 {
            assert_eq!(overlay.marks(at, &fit(), AREA, 1.0), first, "at {at}");
        }
        assert!(!overlay.needs_frame(at, false), "paused at {at}");
        assert!(overlay.needs_frame(at, true), "running at {at}");
    }
}

#[test]
fn a_lost_track_goes_dashed_and_stops_asking_after_its_fade() {
    let mut sheet = scene();
    // the triangle alone: it goes under the slab in mid-picture
    sheet
        .tracks
        .retain(|t| t.name == "TRIANGLE" && t.samples.last().expect("a box").frame < 200);
    assert_eq!(sheet.tracks.len(), 1);
    let last = *sheet.tracks[0].samples.last().expect("a box");
    let end = f64::from(last.frame) / sheet.clip.fps;
    let mut overlay = FeedOverlay::new(sheet, OverlaySpec::default());
    let fade = overlay.spec.gone_secs;
    let on = overlay.marks(end, &fit(), AREA, 1.0);
    assert_eq!((on.boxes.len(), on.gone.len()), (1, 0));
    let lost = overlay.marks(end + 0.1, &fit(), AREA, 1.0);
    assert_eq!((lost.boxes.len(), lost.gone.len()), (0, 1));
    assert_eq!(
        lost.gone[0].bounds,
        fit().box_to_tile(last.bounds),
        "where it was last seen"
    );
    assert!(lost.gone[0].dashes.len() > 8, "dashed round");
    assert!(lost.tags[0].gone);
    assert!(overlay.needs_frame(end + 0.1, true));
    assert!(overlay.needs_frame(end + fade - 0.05, true));
    // its light only falls
    let mut light = 1.1;
    for k in 1..24 {
        let m = overlay.marks(end + fade * f64::from(k) / 24.0, &fit(), AREA, 1.0);
        assert!(m.gone[0].alpha <= light + 1e-6);
        light = m.gone[0].alpha;
    }
    assert!(light < 0.05, "gone faded to {light}");
    let after = overlay.marks(end + fade + 0.05, &fit(), AREA, 1.0);
    assert!(after.boxes.is_empty() && after.gone.is_empty());
    assert!(after.tags.is_empty() && after.trails.is_empty());
    assert_eq!(overlay.asking(end + fade + 0.05), 0);
    assert!(
        !overlay.needs_frame(end + fade + 0.05, true),
        "it asks for nothing more"
    );
}

#[test]
fn brackets_close_onto_a_new_thing_and_a_reveal_holds_them_open() {
    let mut overlay = FeedOverlay::new(scene(), OverlaySpec::default());
    let born = f64::from(overlay.sheet.tracks[0].samples[0].frame) / 30.0;
    let mut wide = f32::MAX;
    for k in 0..=30 {
        let m = overlay.marks(born + f64::from(k) * 0.015, &fit(), AREA, 1.0);
        let b = m.boxes[0];
        let off = b.bounds[0] - b.brackets[0];
        assert!(off <= wide + 1e-4 && off >= overlay.spec.stand_off - 1e-3);
        assert_eq!(b.segments().len(), 8);
        wide = off;
    }
    assert!(
        (wide - overlay.spec.stand_off).abs() < 1e-2,
        "closed: {wide}"
    );
    let held = overlay.marks(born + 2.0, &fit(), AREA, 0.0);
    assert!(held
        .boxes
        .iter()
        .all(|b| b.alpha == 0.0 && b.bracket_alpha == 0.0));
    assert!(held.tags.iter().all(|t| t.alpha == 0.0) && held.trails.is_empty());
}

#[test]
fn a_press_picks_the_smallest_thing_under_it() {
    let mut sheet = crowd(2);
    for (t, b) in sheet
        .tracks
        .iter_mut()
        .zip([[100.0, 100.0, 80.0, 80.0], [130.0, 130.0, 20.0, 20.0]])
    {
        t.samples = vec![
            TrackSample {
                frame: 0,
                bounds: b,
                score: 0.9,
            },
            TrackSample {
                frame: 299,
                bounds: b,
                score: 0.9,
            },
        ];
    }
    let overlay = FeedOverlay::new(sheet, OverlaySpec::default());
    let f = fit();
    assert_eq!(
        overlay.pick(1.0, &f, f.to_tile((140.0, 140.0)), 0.0),
        Some(101)
    );
    assert_eq!(
        overlay.pick(1.0, &f, f.to_tile((110.0, 110.0)), 0.0),
        Some(100)
    );
    assert_eq!(overlay.pick(1.0, &f, f.to_tile((300.0, 110.0)), 2.0), None);
    let b = overlay.box_of(101, 1.0, &f).expect("in view");
    assert_eq!(b, f.box_to_tile([130.0, 130.0, 20.0, 20.0]));
    assert_eq!(overlay.box_of(7, 1.0, &f), None);
}

#[test]
fn the_sidecar_reads_back_and_a_bad_one_is_refused_by_line() {
    let sheet = scene();
    assert_eq!((sheet.clip.width, sheet.clip.height), (640.0, 360.0));
    assert_eq!((sheet.clip.fps, sheet.clip.frames), (30.0, 300));
    assert_eq!(sheet.tracks.len(), 4);
    // the heading goes the short way round, through north
    assert_eq!(sheet.view_at(0.0), Some((350.0, 120.0)));
    let (heading, height) = sheet.view_at(52.5 / 30.0).expect("a view");
    assert!((heading - 0.5).abs() < 1e-3 && (height - 130.5).abs() < 1e-3);
    assert_eq!(TrackSheet::parse(&sheet.to_text()), Ok(sheet));
    let head = "feed-tracks 1\nclip 640 360 30 300\n";
    for (text, line, why) in [
        ("feed-tracks 2\n".to_string(), 1, "feed-tracks 1"),
        (String::new(), 1, "feed-tracks 1"),
        ("feed-tracks 1\nclip 640 0 30 300\n".into(), 2, "above 0"),
        (format!("{head}box 0 1 1 1 1 1\n"), 3, "before any track"),
        (
            format!("{head}track 1 A\nbox 300 1 1 1 1 1\n"),
            4,
            "frame 300",
        ),
        (format!("{head}track 1 A\nbox 0 1 1 1 1 2\n"), 4, "score"),
        (
            format!("{head}track 1 A\nbox 0 1 1 NaN 1 1\n"),
            4,
            "not a number",
        ),
        (
            format!("{head}track 1 A\nbox 4 1 1 1 1 1\nbox 4 1 1 1 1 1\n"),
            5,
            "frame order",
        ),
        (
            format!("{head}track 1 A\nbox 4 1 1 1 1 1\ntrack 1 B\n"),
            5,
            "twice",
        ),
        (format!("{head}track 1 A\n"), 3, "no box"),
        (format!("{head}face 1\n"), 3, "`face`"),
    ] {
        let e = TrackSheet::parse(&text).expect_err(&text);
        assert_eq!(e.line, line, "{e}");
        assert!(e.why.contains(why), "{e}");
    }
}

#[test]
fn the_strip_slides_under_its_cursor_and_its_wheels_carry() {
    let spec = RulerSpec {
        width: 200.0,
        per_unit: 4.0,
        step: 5.0,
        major: 3,
        wrap: Some(360.0),
        clear: 0.0,
    };
    let ticks = ruler(&spec, 2.0);
    assert!(ticks.iter().all(|t| (0.0..=200.0).contains(&t.x)));
    assert!(ticks
        .windows(2)
        .all(|w| (w[1].x - w[0].x - 20.0).abs() < 1e-3));
    let numbered: Vec<f32> = ticks.iter().filter_map(|t| t.value).collect();
    assert_eq!(numbered, [345.0, 0.0, 15.0], "round the circle");
    // half a unit on, every tick moves half a unit back
    let next = ruler(&spec, 2.5);
    assert!((next[1].x - ticks[1].x + 2.0).abs() < 1e-3);

    assert_eq!(odometer(127.0, 3), [1.0, 2.0, 7.0]);
    assert_eq!(odometer(7.0, 3), [0.0, 0.0, 7.0]);
    let near = |v: Vec<f32>, want: [f32; 3]| {
        assert!(
            v.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3),
            "{v:?} is not {want:?}"
        );
    };
    near(odometer(128.25, 3), [1.0, 2.0, 8.25]);
    near(odometer(129.5, 3), [1.0, 2.5, 9.5]);
    near(odometer(199.5, 3), [1.5, 9.5, 9.5]);
}

#[test]
fn a_number_is_gone_before_it_reaches_the_boxed_reading() {
    let spec = RulerSpec {
        width: 200.0,
        per_unit: 4.0,
        step: 5.0,
        major: 3,
        wrap: Some(360.0),
        clear: 24.0,
    };
    let mut last: Option<f32> = None;
    for n in 0..=600 {
        let value = 80.0 + n as f32 * 0.05;
        for t in ruler(&spec, value) {
            let off = (t.x - 100.0).abs();
            assert!(t.value_alpha <= t.alpha + 1e-6);
            if off <= 24.0 {
                assert_eq!(t.value_alpha, 0.0, "{off} from the middle");
            }
            if t.value == Some(90.0) {
                // it fades, it does not blink
                if let Some(a) = last {
                    assert!((t.value_alpha - a).abs() < 0.08, "{a} to {}", t.value_alpha);
                }
                last = Some(t.value_alpha);
            }
        }
        // clear of the middle and of the ends a number is as lit as its tick
        let lit = |t: &RulerTick| (45.0..65.0).contains(&(t.x - 100.0).abs());
        assert!(ruler(&spec, value)
            .iter()
            .filter(|t| lit(t))
            .all(|t| t.value_alpha == t.alpha));
    }
}

#[test]
fn a_settled_wheel_rests_on_its_digit_and_turns_at_the_end_of_its_step() {
    for (at, want) in [
        (4.0, 4.0),
        (4.5, 4.0),
        (4.69, 4.0),
        (4.85, 4.5),
        (9.85, 9.5),
    ] {
        let got = settled(at, 0.3);
        assert!((got - want).abs() < 2e-2, "{at}: {got}, not {want}");
    }
    let mut last = settled(3.0, 0.3);
    for n in 1..=1000 {
        let v = settled(3.0 + n as f32 * 0.002, 0.3);
        assert!(v >= last && v - last < 0.02, "{last} to {v}");
        last = v;
    }
    assert!((last - 5.0).abs() < 1e-3);
}

#[test]
fn a_tag_steps_off_its_own_thing_at_either_edge() {
    // one thing drifts across the whole clip, low, in the middle and high
    for y in [20.0, 170.0, 300.0] {
        let mut sheet = crowd(1);
        sheet.tracks[0].samples = (0..300)
            .map(|f| TrackSample {
                frame: f,
                bounds: [f as f32 * 2.0, y, 34.0, 34.0],
                score: 0.9,
            })
            .collect();
        let mut overlay = FeedOverlay::new(sheet, OverlaySpec::default());
        let mut last: Option<(Side, f32)> = None;
        let mut level = 0;
        for n in 0..1190 {
            let marks = overlay.marks(f64::from(n) / 120.0, &fit(), AREA, 1.0);
            let ([b], [t]) = (&marks.boxes[..], &marks.tags[..]) else {
                panic!("one box, one tag")
            };
            let [x, y, w, h] = b.bounds;
            let (own, tag) = (TagBox::new(x, y, w, h), t.placed.tag);
            assert!(!tag.overlaps(&own), "frame {n}: {tag:?} on {own:?}");
            // its leader still starts on the thing
            assert_eq!(t.placed.leader[0], (x + w * 0.5, y + h * 0.5));
            level += usize::from((tag.y + tag.h * 0.5 - y - h * 0.5).abs() < 1e-3);
            if let Some((side, was)) = last.filter(|l| l.0 == t.placed.side) {
                assert!(
                    (tag.y - was).abs() < 2.0,
                    "{side:?}: jumped {was} to {}",
                    tag.y
                );
            }
            last = Some((t.placed.side, tag.y));
        }
        if y == 170.0 {
            assert!(
                level > 300,
                "level with its thing away from the edges: {level}"
            );
        }
    }
}

#[test]
fn twelve_tracks_cost_well_under_a_millisecond() {
    let mut overlay = FeedOverlay::new(crowd(12), OverlaySpec::default());
    let mut ms: Vec<f64> = (0..600)
        .map(|n| {
            let t0 = std::time::Instant::now();
            let m = overlay.marks(1.5 + f64::from(n) / 120.0, &fit(), AREA, 1.0);
            std::hint::black_box(&m);
            t0.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    println!(
        "feed overlay, 12 tracks, n=600: median {:.4} ms p95 {:.4} ms",
        ms[300], ms[570]
    );
    assert!(ms[300] < 1.0, "median {} ms", ms[300]);
}

/// A ruler with no scale and no step asks for a tick at every value there is: it gets an end.
#[test]
fn a_ruler_with_no_scale_has_an_end() {
    let spec = RulerSpec {
        width: 400.0,
        per_unit: 0.0,
        step: 0.05,
        major: 1,
        wrap: None,
        clear: 0.0,
    };
    let ticks = ruler(&spec, 0.0).len();
    assert!(ticks <= 10_000, "{ticks}");
}
