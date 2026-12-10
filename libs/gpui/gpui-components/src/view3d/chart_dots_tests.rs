//! A chart drawn as a dot matrix: the grid's lanes in the uniform block, round LEDs in whole pixels with a dark gap
//! between, every cell covering the same pixels, a value's dots at one of five levels, and the smooth chart unchanged
//! when the dots are off.

use super::{
    set_focus_opacity, uniform_floats, ChartBody, ChartScene, Dots, PlotColors, Tiling, Unveil,
};
use vulpine_gpui_surface::offscreen::{render, Picture};
use vulpine_gpui_surface::{Gpu, FORMAT};

fn palette() -> PlotColors {
    let ink = PlotColors::rgb(0xffbe00);
    PlotColors {
        ground: PlotColors::rgb(0x0b1430),
        grid: PlotColors::rgb(0x1c2440),
        ink,
        quiet: PlotColors::rgb(0x46506a),
        cool: PlotColors::rgb(0x46d9ff),
        mild: PlotColors::rgb(0x5dff8a),
        warm: PlotColors::rgb(0xff4d3a),
        empty: PlotColors::rgb(0x111a36),
        heat: ink,
        mark: PlotColors::rgb(0x46506a),
        series: [ink; 6],
    }
}

fn heat() -> ChartBody {
    ChartBody::Heatmap {
        rows: 1,
        cols: 4,
        values: vec![1.0, 1.0, 1.0, 1.0],
        peak: None,
    }
}

fn dots() -> Tiling {
    Tiling {
        radius: 0.0,
        gap: 0.0,
        dots: Some(Dots {
            pitch: 4.0,
            dot: 3.0,
        }),
    }
}

fn draw(gpu: &Gpu, shape: Tiling) -> Picture {
    let mut scene = ChartScene::new(gpu, FORMAT, heat(), palette(), shape, Unveil::Still);
    render(gpu, &mut scene, (96, 32), 2.0, 0.0).expect("drawn")
}

#[test]
fn the_dot_grid_rides_in_whole_device_pixels() {
    let u = uniform_floats(&heat(), &palette(), dots(), (96, 32), 2.0, 1.0);
    assert_eq!((u[62], u[63]), (8.0, 6.0), "4 pt and 3 pt at 2x");
    let mut faded = u;
    set_focus_opacity(&mut faded, 0.25);
    assert_eq!(faded[67], 0.25);
    faded[67] = u[67];
    assert_eq!(
        faded, u,
        "focus cannot overwrite dot-grid or other settings"
    );
    let odd = Tiling {
        dots: Some(Dots {
            pitch: 2.3,
            dot: 9.0,
        }),
        ..dots()
    };
    let u = uniform_floats(&heat(), &palette(), odd, (96, 32), 1.0, 1.0);
    assert_eq!(
        (u[62], u[63]),
        (2.0, 2.0),
        "rounded, the dot held to the pitch"
    );
    let smooth = uniform_floats(&heat(), &palette(), Tiling::default(), (96, 32), 2.0, 1.0);
    assert_eq!((smooth[62], smooth[63]), (0.0, 0.0), "no dots, no grid");
}

#[test]
fn a_heatmap_drawn_as_leds_with_a_gap_and_one_pattern_per_cell() {
    let gpu = Gpu::headless().expect("a Metal device");
    let p = draw(&gpu, dots());
    // 8 px cells: the center lit, the corner the dark gap
    let lit = p.pixel(12, 12);
    let gap = p.pixel(8, 8);
    assert!(lit[0] > 150, "a lit LED: {lit:?}");
    assert!(gap[0] < 40 && gap[0] < lit[0] / 3, "the gap: {gap:?}");
    let cell = |cx: u32, cy: u32| -> Vec<u8> {
        (0..8)
            .flat_map(|y| (0..8).map(move |x| (x, y)))
            .map(|(x, y)| u8::from(p.pixel(cx * 8 + x, cy * 8 + y)[0] > 100))
            .collect()
    };
    let first = cell(1, 1);
    for (cx, cy) in [(2, 1), (5, 2), (9, 1)] {
        assert_eq!(cell(cx, cy), first, "cell {cx},{cy} covers the same pixels");
    }
    let smooth = draw(&gpu, Tiling::default());
    assert_ne!(smooth.rgba, p.rgba, "off, the chart is the smooth one");
}
