use crate::pen::{release, LineTiming, Release, StrokeTime};

fn near(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
}

#[test]
fn director_pen_release_three_spoken_lines_nine_marks() {
    let lines = [
        LineTiming::measured(0., 3.2),
        LineTiming::measured(3.4, 3.8),
        LineTiming::open(5., 13),
    ];
    let items: Vec<_> = (0..9)
        .map(|i| StrokeTime {
            line: Some(i / 3),
            seconds: 0.5,
        })
        .collect();
    // First line consumes the available time less the 120 ms tail.
    // The next cannot fit; the last is still open to more marks.
    let mut free = 0.;
    for (i, (time, duration)) in [
        (0.08, 1.),
        (1.12, 0.98),
        (2.14, 0.94),
        (3.48, 0.175),
        (3.695, 0.175),
        (3.91, 0.175),
        (5.08, 0.65),
        (5.77, 0.65),
        (6.46, 0.65),
    ]
    .into_iter()
    .enumerate()
    {
        let remaining = &items[i..];
        let (early, same) = release(&lines, remaining, time - 0.001, free);
        assert!(early.is_empty());
        near(same, free);
        let (due, next) = release(&lines, remaining, time + 1e-12, free);
        let [Release { start, seconds }] = due.as_slice() else {
            panic!("expected just mark {i}: {due:?}");
        };
        near(*start, time);
        near(*seconds, duration);
        near(next, time + duration + 0.04);
        free = next;
    }
    assert_eq!(release(&lines, &[], 20., free), (vec![], free));
}

#[test]
fn director_pen_release_waits_for_audio_but_not_for_an_uncaptioned_mark() {
    let mark = StrokeTime {
        line: Some(0),
        seconds: 0.3,
    };
    assert_eq!(release(&[], &[mark], 8., 1.), (vec![], 1.));
    let (due, _) = release(&[], &[StrokeTime { line: None, ..mark }], 8., 1.);
    assert_eq!(
        due,
        [Release {
            start: 8.,
            seconds: 0.3
        }]
    );
    let (due, _) = release(&[LineTiming::open(0., 1)], &[mark], 0.5, 0.);
    near(due[0].seconds, 0.18);
    let (due, _) = release(&[LineTiming::open(0., 13)], &[mark], 4.6, 0.);
    near(due[0].seconds, 0.28);
}

#[test]
fn director_pen_keeps_completed_geometry_when_speech_is_interrupted() {
    use crate::pen::{BrushStroke, DrawingScore, InkShape, SpokenBeat};
    use gpui::rgb;
    use vulpine_gpui_motion::Wake;
    let mark = |shape| BrushStroke::new(shape, rgb(0x80efff), 2.);
    let line = InkShape::Line([10., 20.], [70., 20.]);
    let curve = InkShape::Curve([[70., 20.], [120., 20.], [120., 100.], [180., 100.]]);
    let label = InkShape::Text {
        at: [0., 0.],
        text: "Outlet".into(),
        size: 14.,
    };
    let mut program = DrawingScore::new(vec![
        SpokenBeat {
            say: "Draw a piston.".into(),
            marks: vec![mark(line), mark(curve)],
        },
        SpokenBeat {
            say: "The valve opens.".into(),
            marks: vec![mark(label)],
        },
    ])
    .unwrap();
    let lines = [LineTiming::measured(0., 0.8)];
    assert_eq!(program.advance(&[], 0.), Wake::Idle);
    assert_eq!(program.advance(&lines, 0.), Wake::At(0.08));
    assert_eq!(program.advance(&lines, 0.08), Wake::Frame);
    program.advance(&lines, 0.7);
    program.advance(&lines, 0.72);
    assert_eq!(program.progress(0), 1.);
    assert!((0.001..1.).contains(&program.progress(1)));
    assert_eq!(program.progress(2), 0.);
    let partial = program.progress(1);
    program.interrupt();
    assert_eq!(program.advance(&lines, 20.), Wake::Idle);
    assert_eq!(program.progress(1), partial);
    assert_eq!(program.progress(2), 0.);
    program.settle();
    assert_eq!(program.advance(&lines, 25.), Wake::Idle);
    assert!((0..3).all(|index| program.progress(index) == 1.));
}

#[test]
fn director_pen_rejects_unbounded_or_nonfinite_drawings() {
    use crate::pen::{BrushStroke, DrawingScore, InkShape, SpokenBeat};
    let make = |marks| {
        DrawingScore::new(vec![SpokenBeat {
            say: "Test.".into(),
            marks,
        }])
    };
    let line = |x| BrushStroke::new(InkShape::Line([0., 0.], [x, 1.]), gpui::rgb(0xff9911), 1.);
    assert!(make(vec![line(f32::NAN)]).is_err());
    assert!(make((0..2001).map(|_| line(1.)).collect()).is_err());
}
