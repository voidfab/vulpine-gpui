//! A centered, mirrored chart can still be wrong if it samples straight past the only spike.
use super::*;

fn row(chart: &dyn Chart) -> String {
    let pitch = look::AsciiTune::DEFAULT.cell;
    chart
        .shapes(PaintMode::Ascii, 6.0 * pitch.0, pitch.1)
        .into_iter()
        .filter_map(|shape| match shape {
            Figure::Text { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

#[test]
fn narrow_spikes_keep_the_peak_and_trough_even_in_the_same_bucket() {
    for i in 0..12 {
        let mut data = vec![0.5; 12];
        data[i] = 1.0;
        data[i ^ 1] = 0.0;
        let text = row(&SpikeBars::new(data, 1.0, fox()));
        assert!(
            text.contains('█') && text.contains(' '),
            "index {i}: {text:?}"
        );
        assert_eq!(
            text.find('█') < text.find(' '),
            i.is_multiple_of(2),
            "{i}: {text:?}"
        );
    }
}

#[test]
fn narrow_histogram_sees_every_bin() {
    for i in 0..12 {
        let mut data = vec![0.25; 12];
        data[i] = 1.0;
        assert!(
            row(&Histo::new(data, fox(), track())).contains('█'),
            "bin {i}"
        );
    }
}

#[test]
fn narrow_steps_preserve_extremes_but_never_reveal_a_future_peak() {
    for i in 0..12 {
        let mut data = vec![0.5; 12];
        data[i] = 1.0;
        data[i ^ 1] = 0.0;
        let chart = StepArea::new(data, (0.0, 1.0), fox());
        let text = row(&chart);
        assert!(
            text.contains('█') && text.contains(' '),
            "index {i}: {text:?}"
        );
        let top = |r: f32| {
            chart
                .clone()
                .reveal(r)
                .shapes(PaintMode::Pixel, 36.0, 60.0)
                .iter()
                .any(|shape| matches!(shape, Figure::Rect{y,..} if *y<1.0))
        };
        assert!(top(1.0), "lost step {i}");
        assert!(!top(i as f32 / 12.0), "revealed step {i} too soon");
    }
}

#[test]
fn narrow_dot_grids_keep_a_single_hot_cell_in_any_row_and_column() {
    for i in 0..36 {
        let mut data = vec![0.0; 36];
        data[i] = 1.0;
        assert!(
            row(&DotGrid::new(3, 12, data, track(), fox())).contains('█'),
            "hot cell {i}"
        );
    }
}

#[test]
fn narrow_dial_reserves_the_newest_period_and_keeps_an_earlier_peak() {
    let mut data = vec![0.25; 12];
    data[0] = 1.0;
    data[11] = 0.5;
    let text = row(&Dial::new(data, fox(), fox(), track()));
    assert!(text.contains('█') && text.ends_with('▄'), "{text:?}");
}

#[test]
fn a_small_positive_latest_period_gets_an_accent_but_zero_gets_none() {
    let accent = rgb(0xefa941);
    for look in [PaintMode::Pixel, PaintMode::DotMatrix, PaintMode::Dither] {
        for w in [54.0, 44.0, 77.25, 95.0] {
            for n in [12, 24, 48] {
                let has_accent = |latest, sweep| {
                    let mut shares = vec![0.8; n];
                    shares[n - 1] = latest;
                    Dial::new(shares, fox(), accent, track())
                        .sweep(sweep)
                        .shapes(look, w, 94.0)
                        .iter()
                        .any(|s| mark(s).color == tint(accent))
                };
                assert!(has_accent(0.43, 1.0), "{look:?} {w} {n}: dropped latest");
                assert!(
                    has_accent(0.01, 1.0),
                    "{look:?} {w} {n}: small positive latest"
                );
                assert!(!has_accent(0.0, 1.0));
                assert!(!has_accent(1.0, 0.35));
            }
        }
    }
}

#[test]
fn crt_hex_glass_has_the_kits_faint_raster_under_the_cells() {
    let shapes = HexMeter::spiral(2, 0.9).shapes(PaintMode::Crt, 141.0, 94.0);
    let mut rows = 0;
    let mut cell = false;
    for shape in shapes {
        match shape {
            Figure::Rect { color, h, .. } => {
                assert!(
                    color.a <= look::CrtTune::DEFAULT.raster && h <= 0.5,
                    "heavy scanline {color:?} height {h}"
                );
                rows += 1;
            }
            Figure::Area { color, .. } if color.a > 0.5 => {
                assert!(rows > 0, "raster belongs under the data, not over it");
                cell = true;
            }
            _ => {}
        }
    }
    assert!(cell && rows > 0);
}

#[test]
fn a_crowded_dial_cannot_skip_an_isolated_earlier_peak() {
    let accent = rgb(0xefa941);
    for look in [PaintMode::Pixel, PaintMode::DotMatrix, PaintMode::Dither] {
        for i in 0..47 {
            let mut shares = vec![0.0; 48];
            shares[i] = 1.0;
            shares[47] = 0.43;
            let shapes = Dial::new(shares, fox(), accent, track()).shapes(look, 54.0, 94.0);
            for color in [fox(), accent] {
                assert!(
                    shapes.iter().any(|s| mark(s).color == tint(color)),
                    "{look:?} missed peak {i} or latest"
                );
            }
        }
    }
}

#[test]
fn fine_steps_do_not_drop_an_isolated_peak_between_led_or_dither_columns() {
    for look in [PaintMode::Dither, PaintMode::DotMatrix, PaintMode::Pixel] {
        for i in 0..36 {
            let mut values = vec![0.25; 36];
            values[i] = 1.0;
            let shapes = StepArea::new(values, (0.0, 1.0), fox()).shapes(look, 54.0, 60.0);
            assert!(
                shapes.iter().any(|shape| match shape {
                    Figure::Rect { y, .. } => *y < 3.0,
                    Figure::Dot { y, color, .. } => *y < 3.0 && *color == fox(),
                    _ => false,
                }),
                "{look:?} step {i}"
            );
        }
    }
}

#[test]
fn six_column_review_plate_carries_the_actual_eighth_period_peak() {
    let values = vec![
        0.25, 0.35, 0.3, 0.55, 0.8, 0.45, 0.7, 0.95, 0.7, 0.62, 0.28, 0.43,
    ];
    let chart = SpikeBars::new(values, 1.0, fox()).spike(6, 8, track());
    let shapes = chart.shapes(PaintMode::Ascii, 54.0, 94.0);
    let Figure::Text { text, y, .. } = &shapes[0] else {
        panic!("expected a glyph row")
    };
    assert_eq!(text.chars().count(), 6);
    assert_eq!(*y, 14.0);
    assert_eq!(
        text.chars().nth(3),
        Some('▆'),
        "95% of five rows, not the 80% runner-up"
    );
}

#[test]
fn compressed_rows_keep_both_extremes_and_never_invent_a_reading() {
    use crate::chart::cell_grid;
    for n in 3..=65 {
        let samples: Vec<_> = (0..n).map(|i| ((i * 37 + 17) % 67) as f32 / 67.0).collect();
        for width in 2..n {
            let out = cell_grid::envelope(n, width, |i| samples[i]);
            assert_eq!(out.len(), width);
            assert!(out.contains(samples.iter().max_by(|x, y| x.total_cmp(y)).unwrap()));
            assert!(out.contains(samples.iter().min_by(|x, y| x.total_cmp(y)).unwrap()));
            let source = |v| samples.iter().position(|&s| s == v).unwrap();
            assert!(
                out.windows(2)
                    .all(|pair| source(pair[0]) <= source(pair[1])),
                "{n} into {width}: {out:?}"
            );
            if width >= 4 {
                let mirrored = cell_grid::envelope(n, width, |i| samples[i.min(n - 1 - i)]);
                assert!(
                    mirrored.iter().eq(mirrored.iter().rev()),
                    "{n} into {width}: {mirrored:?}"
                );
            }
        }
    }
}
