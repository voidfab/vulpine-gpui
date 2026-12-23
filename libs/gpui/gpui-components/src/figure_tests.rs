//! glyph-kit, tools/examples/metrics.json and reference/areas/metrics.md.
//! Copyright (c) 2026 Alexander Traykov, MIT (../LICENSE-glyph-kit.txt).

use crate::figure::{render, validate, FigureSpec};
use serde_json::{json, Value};

#[test]
fn director_figure_light_rounds_a_corner_without_double_exposing_the_crossing() {
    use crate::figure::{CellLight, LIVE_STEP_MS};
    let path = [(0, 0), (1, 0), (1, 1), (1, 2), (2, 2)];
    let mut light = CellLight::default();
    assert_eq!(LIVE_STEP_MS, 120);
    // Half a step beyond the bend. The leading cell gets 50% and the tail
    // is 3.2 cells long, independent of the spacing of redraws.
    light.packet(&path, 1.5);
    assert_eq!(light.glyph((0, 0)), Some('░'));
    assert_eq!(light.glyph((1, 0)), Some('▓'));
    assert_eq!(light.glyph((1, 1)), Some('░'));
    assert_eq!(light.glyph((1, 2)), None);
    light.packet(&path, 2.5);
    assert_eq!(light.glyph((0, 0)), Some('░'));
    assert_eq!(light.glyph((1, 0)), Some('▓'));
    assert_eq!(light.glyph((1, 1)), Some('▓'));
    let mut gone = CellLight::default();
    for at in [-2., 9., f32::NAN, f32::INFINITY] {
        gone.packet(&path, at);
    }
    assert!(path.iter().all(|p| gone.glyph(*p).is_none()));
}

fn example(kind: &str, data: Value, options: Value) -> FigureSpec {
    serde_json::from_value(json!({
        "kind": kind, "title": "Example", "source": "Sample data, made up for this example",
        "data": data, "options": options
    }))
    .unwrap()
}

#[test]
fn figure_refuses_unattributed_numbers_even_inside_a_series() {
    let mut spec = example(
        "sparkline",
        json!({"label":"requests","values":[0,1]}),
        json!({}),
    );
    for source in [None, Some("  ".into()), Some("\u{200b}".into())] {
        spec.source = source;
        assert!(validate(&spec).is_err());
        assert!(render(&spec, 80).is_err());
    }
}

#[test]
fn figure_sparkline_example() {
    let spec = example(
        "sparkline",
        json!({
            "label":"requests", "values":[3,4,4,6,9,7,8,12,15,14,18,21]
        }),
        json!({}),
    );
    assert_eq!(
        render(&spec, 80).unwrap().body(),
        "requests  ▁▁▁▂▃▃▃▅▆▅▇█  3 → 21\n\n                   SAMPLE DATA"
    );
}

#[test]
fn figure_heatmap_example() {
    let spec = example(
        "heatmap",
        json!([
            [0, 0.2, 0.4, 0.9, 1, 0.6, 0],
            [0.1, 0.3, 0.5, 1, 0.8, 0.4, 0],
            [0, 0, 0.2, 0.6, 0.7, 0.3, 0.1]
        ]),
        json!({"rowLabels":["wk 1","wk 2","wk 3"],"colLabels":"M T W T F S S "}),
    );
    assert_eq!(
        render(&spec, 80).unwrap().body(),
        concat!(
            "     M T W T F S S\n",
            "wk 1   ░░▒▒████▓▓\n",
            "wk 2 ░░▒▒▒▒████▒▒\n",
            "wk 3     ░░▓▓▓▓▒▒░░\n\n",
            "        SAMPLE DATA"
        )
    );
}

#[test]
fn figure_funnel_example() {
    let spec = example(
        "funnel",
        json!([
            {"label":"visited","value":12400}, {"label":"signed up","value":6100},
            {"label":"activated","value":2300}, {"label":"paid","value":610}
        ]),
        json!({}),
    );
    assert_eq!(
        render(&spec, 80).unwrap().body(),
        concat!(
            "visited    ██████████████████████████████  12,400  100%\n",
            "signed up  ██████████████▊                  6,100   49%  ▼ 49% kept\n",
            "activated  █████▋                           2,300   19%  ▼ 38% kept\n",
            "paid       █▌                                 610    5%  ▼ 27% kept\n\n",
            "                                                        SAMPLE DATA"
        )
    );
}

#[test]
fn figure_forecast_example() {
    let spec = example(
        "forecast",
        json!([
            {"label":"Jul","measured":1,"text":"1.0×"}, {"label":"Aug","measured":2.3,"text":"2.3×"},
            {"label":"Sep","measured":4.1,"text":"4.1×"},
            {"label":"Oct","measured":2.5,"projected":2.5,"text":"on pace for ~5×"}
        ]),
        json!({"width":36,"max":5}),
    );
    assert_eq!(
        render(&spec, 80).unwrap().body(),
        concat!(
            "Jul ███████                               1.0×\n",
            "Aug █████████████████                     2.3×\n",
            "Sep ██████████████████████████████        4.1×\n",
            "Oct ██████████████████░░░░░░░░░░░░░░░░░░  on pace for ~5×\n",
            "░ = projected at the current pace\n\n",
            "                                              SAMPLE DATA"
        )
    );
}

#[test]
fn source_is_checked_before_layout_and_visible_even_with_a_custom_reading() {
    let mut spec: FigureSpec = serde_json::from_value(json!({
        "kind":"forecast", "data":[{"label":"Oct", "measured":2.5, "projected":2.5, "text":"about five"}],
        "label":"Orders", "title":"Autumn", "intent":"Estimate demand"
    })).unwrap();
    assert_eq!(validate(&spec), Err(crate::figure::FigureError::Source));
    for source in ["  iLLuStRaTiVe series", "sample: no measurements", "Sample"] {
        spec.source = Some(source.into());
        let g = render(&spec, 80).unwrap();
        assert!(g.is_sample());
        assert!(g.body().ends_with("SAMPLE DATA"));
        assert!(g.text().starts_with("Autumn\n\n"));
        assert!(g.text().ends_with(&format!("Source: {}", source.trim())));
        for part in [
            "Orders",
            "Estimate demand",
            "SAMPLE DATA",
            "2.5 measured",
            "2.5 projected",
            source.trim(),
        ] {
            assert!(g.label().contains(part), "{} lacks {part}", g.label());
        }
    }
    spec.source = Some("Survey, sampled in May".into());
    let g = render(&spec, 80).unwrap();
    assert!(!g.is_sample());
    assert!(!g.body().contains("SAMPLE DATA"));
    assert_eq!(g.source(), "Survey, sampled in May");
}

#[test]
fn unknown_kinds_unsafe_text_and_file_indirection_never_reach_the_grid() {
    for spec in [
        json!({"kind":"other","data":[]}),
        json!({"kind":"heatmap","data":[[1]],"html":"x"}),
    ] {
        assert!(serde_json::from_value::<FigureSpec>(spec).is_err());
    }
    for s in [
        "\u{1b}[2J",
        "\u{202e}Sample",
        "\u{200b}Sample",
        "a\rb",
        "a\nb",
        "a\tb",
        "a\u{301}",
        "界",
        "\u{ad}",
    ] {
        let mut spec = example("funnel", json!([{"label":s,"value":1}]), json!({}));
        assert!(validate(&spec).is_err(), "{s:?}");
        spec.data = json!([{"label":"a","value":1}]);
        spec.source = Some(s.into());
        assert!(render(&spec, 80).is_err(), "{s:?}");
    }
    let file = example("heatmap", json!("@data.json"), json!({}));
    assert!(validate(&file).is_err());
}

#[test]
fn shape_range_and_budget_refusals_match_on_both_entry_points() {
    for (kind, data, options) in [
        ("funnel", json!([]), json!({})),
        (
            "funnel",
            json!([{"label":"a","value":1},{"label":"b","value":2}]),
            json!({}),
        ),
        ("funnel", json!([{"label":"a","value":-1}]), json!({})),
        ("funnel", json!([{"label":"a","value":0}]), json!({})),
        (
            "funnel",
            json!([{"label":"a","value":1,"color":"red"}]),
            json!({}),
        ),
        (
            "funnel",
            json!([{"label":"a","value":1}]),
            json!({"width":99999999}),
        ),
        ("funnel", json!([["a", 1]]), json!({})),
        ("forecast", json!([{"label":"a","measured":-1}]), json!({})),
        (
            "forecast",
            json!([{"label":"a","measured":1,"projected":-1}]),
            json!({}),
        ),
        (
            "forecast",
            json!([{"label":"a","measured":1,"projected":1}]),
            json!({"max":1.5}),
        ),
        ("forecast", json!([{"label":"a","projected":1}]), json!({})),
        (
            "forecast",
            json!([{"label":"a","measured":1}]),
            json!({"max":0}),
        ),
        (
            "forecast",
            json!([{"label":"a","measured":1}]),
            json!({"width":0}),
        ),
        ("heatmap", json!([[0], []]), json!({})),
        ("heatmap", json!([[]]), json!({})),
        ("heatmap", json!([[1.1]]), json!({})),
        ("heatmap", json!([[null]]), json!({})),
        ("heatmap", json!([[0], [1]]), json!({"rowLabels":["one"]})),
        ("heatmap", json!([[0]]), json!({"cellWidth":0})),
        ("heatmap", json!([[0]]), json!({"width":4})),
        ("heatmap", json!(vec![vec![0]; 17]), json!({})),
        ("heatmap", json!([vec![0; 81]]), json!({})),
        (
            "sparkline",
            json!({"label":"x","values":[1,"2"]}),
            json!({}),
        ),
        ("sparkline", json!({"label":"x","values":[null]}), json!({})),
        ("sparkline", json!({"label":"x","values":[]}), json!({})),
        ("sparkline", json!({"label":"x","values":[1e99]}), json!({})),
        ("sparkline", json!({"label":"x","values":[1]}), json!([])),
    ] {
        let spec = example(kind, data, options);
        let Err(problem) = validate(&spec) else {
            panic!("accepted {spec:?}")
        };
        assert_eq!(render(&spec, 80).unwrap_err(), problem);
    }
}

#[test]
fn fractional_bars_tiny_counts_zeros_and_gaps() {
    let funnel = example(
        "funnel",
        json!({"steps":[
            {"label":"start","value":1000}, {"label":"near","value":999},
            {"label":"tiny","value":1}, {"label":"zero","value":0}, {"label":"still","value":0}
        ]}),
        json!({"width":4}),
    );
    let g = render(&funnel, 80).unwrap();
    assert!(g.lines()[1].contains("████"));
    assert!(g.lines()[2].contains('▏'));
    assert!(!g.lines()[3].contains('▏'));
    assert!(g.lines()[4].contains("n/a kept"));
    assert!(g.label().contains("tiny: 1,"));
    let series = example(
        "sparkline",
        json!({"label":"Trend","values":[-2,null,0,2]}),
        json!({}),
    );
    let g = render(&series, 80).unwrap();
    assert_eq!(g.lines()[0], "Trend  ▁ ▅█  -2 → 2");
    assert!(g.label().contains("-2, gap, 0, 2"));
    let flat = example("sparkline", json!({"label":"x","values":[2,2]}), json!({}));
    assert!(render(&flat, 80).unwrap().body().contains("▁▁"));
}

#[test]
fn measured_plus_projected_is_rounded_once_and_both_values_survive_without_captions() {
    let spec = example(
        "forecast",
        json!([{"label":"day","measured":0.1,"projected":0.2}]),
        json!({"width":4,"max":0.3}),
    );
    let g = render(&spec, 80).unwrap();
    assert_eq!(g.lines()[0], "day █░░░  0.1 + 0.2");
    assert_eq!(g.lines()[1], "░ = projected at the current pace");
    assert_eq!(g.frame(0, false).lines[1], g.lines()[1]);
    let measured = example("forecast", json!([{"label":"day","measured":0}]), json!({}));
    let g = render(&measured, 80).unwrap();
    assert!(g.lines()[0].ends_with("  0"));
    assert!(!g.body().contains("projected"));
    assert_eq!(g.duration_ms(), 0);
    assert_eq!(g.frame(0, false).next_ms, None);
}

#[test]
fn heat_density_uses_the_upper_bucket_and_records_the_exact_readings() {
    let spec = example(
        "heatmap",
        json!([[0, 0.01, 0.25, 0.26, 0.5, 0.75, 1]]),
        json!({"cellWidth":1}),
    );
    let g = render(&spec, 80).unwrap();
    assert_eq!(g.lines()[0], " ░░▒▒▓█");
    assert!(g
        .label()
        .contains("Row 1: 0, 0.01, 0.25, 0.26, 0.5, 0.75, 1"));
    assert!(g.delays_ms()[6] < g.delays_ms()[5]);
    assert!(g.delays_ms()[5] < g.delays_ms()[3]);
    assert!(g.delays_ms()[3] < g.delays_ms()[1]);
}

#[test]
fn layout_never_clips_a_stamp_value_or_scale_to_fit() {
    let spec = example(
        "funnel",
        json!([{"label":"in","value":4000},{"label":"out","value":40}]),
        json!({}),
    );
    for width in 0..=100 {
        if let Ok(g) = render(&spec, width) {
            assert!(g.cols() <= width.min(80));
            assert!(g.lines().iter().all(|l| l.chars().count() <= g.cols()));
            assert!(g.lines()[1].ends_with("▼ 1% kept"));
            assert!(g.lines().last().unwrap().ends_with("SAMPLE DATA"));
        }
    }
    assert!(render(&spec, 36).is_ok());
    assert_eq!(render(&spec, usize::MAX), render(&spec, 80));
    let small = example("heatmap", json!([[0]]), json!({}));
    assert!(render(&small, 10).is_err());
    assert_eq!(render(&small, 11).unwrap().body(), "\n\nSAMPLE DATA");
}

#[test]
fn seekable_arrival_uses_actual_events_and_keeps_the_stamp_in_every_frame() {
    use crate::figure::{arrive, MAX_MS, STEP_MS};
    for len in [1, 5, 60] {
        let spec = example(
            "sparkline",
            json!({"label":"x","values":(0..len).collect::<Vec<_>>()}),
            json!({}),
        );
        let g = render(&spec, 80).unwrap();
        let delays = arrive(&g);
        assert_eq!(delays.len(), g.cols() * g.rows());
        assert!(delays.iter().all(|d| d.is_multiple_of(STEP_MS)));
        assert_eq!(delays[3], 40);
        if len == 5 {
            assert_eq!(&delays[3..8], &[40, 120, 160, 240, 360]);
        }
        if len == 60 {
            assert_eq!(g.duration_ms(), 600);
        }
        assert_eq!(g.duration_ms(), delays.iter().max().unwrap() + 80);
        assert!(g.duration_ms() <= MAX_MS);
        let first = g.frame(0, false);
        assert!(first.lines[0].starts_with("x   "));
        assert!(g.frame(40, false).lines[0].starts_with("x  ░"));
        assert!(g.frame(80, false).lines[0].starts_with("x  ▒"));
        assert!(g.frame(120, false).lines[0].starts_with("x  ▁"));
        let mut at = 0;
        let mut frame = first.clone();
        while let Some(next) = frame.next_ms {
            assert!(next > at && next <= g.duration_ms());
            assert_eq!(g.frame(next - 1, false), frame);
            assert_eq!(frame.lines.last(), g.lines().last());
            at = next;
            let after = g.frame(at, false);
            assert_ne!(after.lines, frame.lines);
            frame = after;
        }
        assert_eq!(at, g.duration_ms());
        assert_eq!(frame.lines, g.lines());
        assert_eq!(g.frame(0, true), frame);
        assert_eq!(g.frame(u64::MAX, false), frame);
        assert_eq!(g.frame(0, false), first);
    }
}
