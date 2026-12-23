use super::*;

const ACTIONS: &[&str] = &[
    "page.go",
    "arm.level",
    "ring.build",
    "plot.lose",
    "tilt.lift",
];

/// A cold open in the text form: plain for 2 s, then the arm and the instrument together, a staggered pair, a cue at
/// an absolute time inside an `all`, and a lay-flat at the end.
const SHEET: &str = "
# a small scene
cue plain      page.go    0 0   0
wait 2
all
  cue arm      arm.level  0 1   2.5 ease-in-out
  cue build    ring.build 0 1   1.5 ease-out
  at 1.0
    cue go     page.go    0 2   0.8
  end
end
stagger 0.4
  cue lose-a   plot.lose  0 1   0.6
  cue lose-b   plot.lose  0 1   0.6 linear
end
cue lift       tilt.lift  0 1   1.2 cubic-bezier(0.2,0,0,1)
wait 0.5
cue flat       tilt.lift  1 0   1.0
";

fn sheet() -> CueSheet {
    CueSheet::parse(SHEET, ACTIONS).expect("the sheet loads")
}

/// The same scene built in code, so the text form and the builder are held to one flow.
fn built() -> CueSheet {
    let cue = |name: &str, action: &str, from: f64, to: f64, secs: f64, easing: Easing| {
        SheetPart::Cue(SceneCue {
            name: name.into(),
            action: action.into(),
            from,
            to,
            secs,
            easing,
        })
    };
    CueSheet::build(
        SheetPart::Seq(vec![
            cue("plain", "page.go", 0.0, 0.0, 0.0, Easing::Linear),
            SheetPart::Wait(2.0),
            SheetPart::All(vec![
                cue("arm", "arm.level", 0.0, 1.0, 2.5, Easing::EaseInOut),
                cue("build", "ring.build", 0.0, 1.0, 1.5, Easing::EaseOut),
                SheetPart::At(
                    1.0,
                    vec![cue("go", "page.go", 0.0, 2.0, 0.8, Easing::Linear)],
                ),
            ]),
            SheetPart::Stagger(
                0.4,
                vec![
                    cue("lose-a", "plot.lose", 0.0, 1.0, 0.6, Easing::Linear),
                    cue("lose-b", "plot.lose", 0.0, 1.0, 0.6, Easing::Linear),
                ],
            ),
            cue(
                "lift",
                "tilt.lift",
                0.0,
                1.0,
                1.2,
                Easing::CubicBezier(0.2, 0.0, 0.0, 1.0),
            ),
            SheetPart::Wait(0.5),
            cue("flat", "tilt.lift", 1.0, 0.0, 1.0, Easing::Linear),
        ]),
        ACTIONS,
    )
    .expect("the sheet builds")
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn the_sheets_end_is_the_flows_own_rest_time() {
    // (1) 2 s wait, the `all` 2.5 s (its longest), the stagger 0.4 + 0.6, the lift 1.2, a 0.5 wait, the lay-flat 1.0
    let s = sheet();
    let rest = s.flow().duration().expect("a flow that rests");
    assert!(close(s.end(), rest), "end {} vs the flow's {rest}", s.end());
    assert!(
        close(s.end(), 2.0 + 2.5 + 1.0 + 1.2 + 0.5 + 1.0),
        "end {}",
        s.end()
    );
    assert!(s.needs_frame(s.end() - 1e-3) && !s.needs_frame(s.end()));
    // the text form and the builder make one flow
    let b = built();
    assert_eq!(s.flow(), b.flow());
    assert_eq!(s.cues(), b.cues());
    // each cue starts where the flow first writes its slot
    let starts: Vec<f64> = (0..s.cues().len()).map(|i| s.start(i)).collect();
    let want = [0.0, 2.0, 2.0, 3.0, 4.5, 4.9, 5.5, 7.2];
    for (got, want) in starts.iter().zip(want) {
        assert!(close(*got, want), "starts {starts:?}");
    }
    assert_eq!(s.index("lose-b"), Some(5));
}

#[test]
fn a_time_evaluated_twice_in_any_order_gives_the_same_cue_states() {
    // (2) five times, in order and then shuffled, through the pure read and through a playhead that seeks
    let s = sheet();
    let times = [0.0, 2.7, 4.6, 6.1, s.end() + 1.0];
    let first: Vec<Vec<CueState>> = times.iter().map(|t| s.state(*t)).collect();
    let mut head = FiredCues::new(&s);
    for &i in &[3usize, 0, 4, 1, 2, 2, 4, 0, 3, 1] {
        let again = s.state(times[i]);
        assert_eq!(again, first[i], "state at {} changed", times[i]);
        head.seek(&s, times[i]);
        let fired: Vec<bool> = again.iter().map(|c| c.fired).collect();
        assert_eq!(
            head.fired(),
            fired.as_slice(),
            "the playhead at {}",
            times[i]
        );
    }
    // the values are the flow's own: a cue's slot as `Choreography::at` writes it, `from` before it fires
    let at = 2.7;
    let mut out = vec![f64::NAN; s.cues().len()];
    s.flow().at(at, &mut out);
    for (i, c) in s.state(at).iter().enumerate() {
        assert_eq!(c.fired, !out[i].is_nan(), "cue {i}");
        let want = if c.fired { out[i] } else { s.cues()[i].from };
        assert!(close(c.value, want), "cue {i}: {} vs {want}", c.value);
        assert_eq!(c.fired, at >= s.start(i), "cue {i} fired by its start");
    }
    // mid-way, the arm is part of the way; at the end every cue has landed on its `to`
    let arm = s.state(3.0)[1];
    assert!(
        arm.fired && arm.progress > 0.0 && arm.progress < 1.0 && arm.value > 0.0 && arm.value < 1.0
    );
    for (c, cue) in s.state(s.end()).iter().zip(s.cues()) {
        assert!(
            c.fired && close(c.progress, 1.0) && close(c.value, cue.to),
            "{cue:?}"
        );
    }
}

#[test]
fn a_cue_scrubbed_back_over_is_unfired_and_fires_once_again() {
    // (3) no double fires: a cue fires once going forward, unfires once going back, and a repeated seek says nothing
    let s = sheet();
    let mut head = FiredCues::new(&s);
    // how many times each cue stands fired: never below 0 or above 1
    let lit = std::cell::RefCell::new(vec![0i32; s.cues().len()]);
    let seek = |head: &mut FiredCues, t: f64| -> Vec<CueEdge> {
        let edges = head.seek(&s, t);
        let mut lit = lit.borrow_mut();
        for e in &edges {
            lit[e.cue] += if e.fired { 1 } else { -1 };
            assert!(
                (0..=1).contains(&lit[e.cue]),
                "cue {} fired twice or unfired twice",
                e.cue
            );
        }
        edges
    };
    let fwd = seek(&mut head, 5.0);
    let names: Vec<&str> = fwd.iter().map(|e| s.cues()[e.cue].name.as_str()).collect();
    assert_eq!(names, ["plain", "arm", "build", "go", "lose-a", "lose-b"]);
    assert!(fwd.iter().all(|e| e.fired));
    assert!(
        seek(&mut head, 5.0).is_empty(),
        "the same time again fires nothing"
    );
    // back over both losses and the page throw: unfired latest first
    let back = seek(&mut head, 2.5);
    let names: Vec<(&str, bool)> = back
        .iter()
        .map(|e| (s.cues()[e.cue].name.as_str(), e.fired))
        .collect();
    assert_eq!(names, [("lose-b", false), ("lose-a", false), ("go", false)]);
    // forward again: each fires exactly once more
    let again = seek(&mut head, 5.0);
    let names: Vec<&str> = again
        .iter()
        .map(|e| s.cues()[e.cue].name.as_str())
        .collect();
    assert_eq!(names, ["go", "lose-a", "lose-b"]);
    // all the way back to before the start: everything unfires, and nothing is left lit
    seek(&mut head, -1.0);
    assert!(lit.borrow().iter().all(|n| *n == 0), "{:?}", lit.borrow());
    // a jump past the end fires every cue once
    let all = seek(&mut head, s.end() + 3.0);
    assert_eq!(all.len(), s.cues().len());
}

#[test]
fn an_unknown_action_key_is_refused_at_load_by_name() {
    // (4) the sheet names `tilt.lfit`; the host knows `tilt.lift`
    let text = SHEET.replace("cue lift       tilt.lift", "cue lift       tilt.lfit");
    let err = CueSheet::parse(&text, ACTIONS).expect_err("an unknown action");
    let said = err.to_string();
    assert!(
        said.contains("tilt.lfit") && said.contains("lift"),
        "{said}"
    );
    assert!(
        matches!(err, SheetError::UnknownAction { line: 16, .. }),
        "{err:?}"
    );
    // the builder refuses it the same way
    let part = SheetPart::Cue(SceneCue {
        name: "x".into(),
        action: "nope".into(),
        from: 0.0,
        to: 1.0,
        secs: 1.0,
        easing: Easing::Linear,
    });
    let err = CueSheet::build(part, ACTIONS).expect_err("an unknown action");
    assert!(err.to_string().contains("nope"), "{err}");
    // and the other mistakes a hand makes in the text: a name used twice, a block left open, a bad number, an easing
    for (bad, what) in [
        ("cue a page.go 0 1 1\ncue a page.go 0 1 1", "twice"),
        ("all\ncue a page.go 0 1 1", "end"),
        ("cue a page.go 0 one 1", "one"),
        ("cue a page.go 0 1 1 wobble", "wobble"),
        ("cue a page.go 0 1 -1", "-1"),
        ("end", "end"),
    ] {
        let said = CueSheet::parse(bad, ACTIONS).expect_err(bad).to_string();
        assert!(said.contains(what), "`{bad}`: {said}");
    }
}

#[test]
fn blocks_nest_sixty_four_deep_and_no_deeper() {
    let nested = |deep: usize| {
        format!(
            "{}cue a page.go 0 1 1\n{}",
            "seq\n".repeat(deep),
            "end\n".repeat(deep)
        )
    };
    let sheet = CueSheet::parse(&nested(64), ACTIONS).expect("64 deep loads");
    assert_eq!(sheet.end(), 1.0);
    for deep in [65, 100_000] {
        match CueSheet::parse(&nested(deep), ACTIONS) {
            Err(SheetError::Syntax { line, what }) => {
                assert_eq!(line, 65, "{deep} deep");
                assert!(what.contains("64"), "{what}");
            }
            other => panic!("{deep} deep: {}", other.is_ok()),
        }
    }
    // the same bound on a sheet built in code
    let built = |deep: usize| {
        let part = (0..deep).fold(SheetPart::Wait(1.0), |p, _| SheetPart::Seq(vec![p]));
        CueSheet::build(part, ACTIONS)
    };
    assert!(built(64).is_ok());
    assert!(matches!(built(70), Err(SheetError::Syntax { line: 0, .. })));
}
