use super::*;

fn palette() -> TimingPalette {
    use vulpine_gpui_components::theme::rgb;
    TimingPalette {
        text: rgb(0xffffff),
        secondary: rgb(0x888888),
        track: rgb(0x444444),
        data: rgb(0x77eeff),
        pin: rgb(0xff8844),
    }
}

const LOOKS: [PaintMode; 6] = [
    PaintMode::Flat,
    PaintMode::Crt,
    PaintMode::Pixel,
    PaintMode::Ascii,
    PaintMode::Dither,
    PaintMode::DotMatrix,
];

#[test]
fn director_intervals_ink_stays_in_the_named_lane_even_during_overlap() {
    let ink = palette();
    let spans = [(0, 400), (200, 800), (800, 800), (700, 1000)];
    let stages = ["Commit", "First text", "Request", "Audio"];
    let trace = WaitTrace::new(&stages, &spans, 1000, Some(1)).unwrap();
    let silent = trace.path(ink, 1., None);
    assert!(silent.lanes.lanes.iter().all(|lane| !lane.muted));
    assert!(silent.scan.is_none());
    let active = trace.path(ink, 0.1, Some(0.5));
    assert_eq!(active.lanes.reveal, 500.);
    for (i, lane) in active.lanes.lanes.iter().enumerate() {
        assert_eq!(lane.muted, i != 1);
    }
    let focus = &active.lanes.lanes[1];
    assert_eq!(focus.color, ink.pin);
    assert_eq!(active.lanes.cut(focus, 200.), [(40., 60.)]);
    for mode in LOOKS {
        let base = active.lanes.shapes(mode, 200., 104.);
        let result = active.shapes(mode, 200., 104.);
        assert!(result.starts_with(&base));
        let pen = &result[base.len()..];
        assert_eq!(trace.head(0.5), Some(500.));
        assert!(pen
            .iter()
            .any(|p| matches!(p, Figure::Rect {color, ..} if *color == ink.text)));
        assert!(pen.iter().any(|p| matches!(p, Figure::Dot { .. })));
        for shape in pen {
            match *shape {
                Figure::Dot { x, y, r, .. } => {
                    assert_eq!(y, 39.);
                    assert!(x > 91. && x + r <= 98.001 && r < 6.4);
                }
                Figure::Rect { x, y, w, h, .. } => {
                    assert!(x >= 42. && x + w <= 98. && y >= 32. && y + h <= 46.);
                }
                _ => panic!("unexpected light geometry"),
            }
        }
        let settled = trace.path(ink, 1., Some(0.5)).shapes(mode, 200., 104.);
        assert!(
            matches!(settled.last(), Some(Figure::Dot { x, y, .. }) if (*x - 100.).abs() < 0.001 && *y == 39.)
        );
    }
    let instant = WaitTrace::new(&stages, &spans, 1000, Some(2)).unwrap();
    let empty = instant.path(ink, 1., Some(0.9));
    assert!(empty.scan.is_none());
    assert!(empty.lanes.lanes.iter().all(|lane| !lane.muted));
}

#[test]
fn director_intervals_only_a_measured_zero_leaves_a_mark_on_the_baseline() {
    let ink = palette();
    let mut plot = History {
        bars: Bars::new(vec![45., 0., 80.], 80., ink.data).lit(2, ink.pin),
        hidden: 2,
        ink,
    };
    for mode in LOOKS {
        plot.hidden = 2;
        let first = plot.shapes(mode, 300., 80.);
        assert!(
            !first.iter().any(|mark| match mark {
                Figure::Dot { x, .. } => *x < 200.,
                // A full-width CRT raster belongs to the glass, not the data.
                Figure::Rect { x, w, .. } => *x < 200. && *w < 300.,
                _ => false,
            }),
            "{mode:?} painted the unopened slots"
        );
        plot.hidden = 1;
        let next = plot.shapes(mode, 300., 80.);
        assert!(
            next.contains(&Figure::Line {
                points: vec![(118., 79.), (182., 79.)],
                width: 2.,
                dashed: false,
                color: ink.data,
            }),
            "{mode:?} lost the recorded zero"
        );
        assert!(
            next.contains(&Figure::Line {
                points: vec![(218., 1.), (282., 1.)],
                width: 2.,
                dashed: false,
                color: ink.text,
            }),
            "{mode:?} moved the anchor"
        );
    }
}

#[test]
fn director_intervals_reveal_offsets_not_a_cumulative_total() {
    let names = ["Gate", "First", "Audio"];
    let ranges = [(0, 400), (200, 200), (200, 500)];
    let trace = WaitTrace::new(&names, &ranges, 500, Some(2)).unwrap();
    assert!(trace.reading().contains("First: 0 ms (200 ms → 200 ms)"));
    assert!(trace.reading().contains("500 ms"));
    assert_eq!(trace.head(0.), Some(200.));
    assert_eq!(trace.head(0.5), Some(350.));
    assert_eq!(trace.head(1.), Some(500.));
    assert_eq!(trace.head(2.), Some(500.));
    assert_eq!(trace.head(f32::NAN), None);
    let still = WaitTrace::new(&names, &ranges, 500, None).unwrap();
    assert_eq!(still.head(0.5), None);
    assert_eq!(still.reading(), trace.reading());
    assert_eq!(
        WaitTrace::new(&names, &ranges, 500, Some(1))
            .unwrap()
            .head(0.6),
        None
    );
}

#[test]
fn director_intervals_never_fabricate_a_range_or_a_focus() {
    assert!(WaitTrace::new(&[], &[], 10, None).is_none());
    assert!(WaitTrace::new(&["One"], &[], 10, None).is_none());
    assert!(WaitTrace::new(&["One"], &[(1, 0)], 10, None).is_none());
    assert!(WaitTrace::new(&["One"], &[(0, 11)], 10, None).is_none());
    assert!(WaitTrace::new(&["One"], &[(0, 10)], 10, Some(1)).is_none());
    assert!(WaitTrace::new(&["One"], &[(0, 0)], 0, None)
        .unwrap()
        .reading()
        .contains("0 ms"));
}

#[test]
fn director_intervals_unfold_only_real_predecessors_from_the_pin() {
    let c = PinnedHistory::new(940, &[770, 1250, 0, 940]).unwrap();
    assert_eq!(c.chronological(), [940, 0, 1250, 770, 940]);
    assert_eq!(c.domain(), 1250);
    assert_eq!(c.revealed(0.), 1);
    assert_eq!(c.revealed(1.), 5);
    assert!(c.reading().contains("1 earlier: 770 ms"));
    assert!(c.reading().contains("3 earlier: 0 ms"));
    assert!(c.reading().contains("This reply: 940 ms"));
    assert!(PinnedHistory::new(0, &[]).is_none());
    let maximum = PinnedHistory::new(3400, &[750]).unwrap();
    assert_eq!(maximum.domain(), 3400);
    assert_eq!(maximum.revealed(0.), 1);
    assert_eq!(maximum.revealed(0.49), 1);
    assert_eq!(maximum.revealed(0.5), 2);
    assert_eq!(maximum.revealed(1.), 2);
    assert_eq!(c.revealed(0.875), 5);
}
