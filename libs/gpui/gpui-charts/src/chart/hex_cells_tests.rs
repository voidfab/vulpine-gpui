use super::*;
use crate::chart::fx;
use vulpine_gpui_components::theme::rgb;
use vulpine_gpui_surface::hex::Orientation;

fn ink() -> Rgba {
    rgb(0xff7a1a)
}

fn track() -> Rgba {
    rgb(0x1b2333)
}

/// A spiral of radius 3 centred in a 160 x 120 box, lit to `level`, the centre cell glowing.
fn comb(level: f32) -> Honeycomb {
    let layout = Layout::new(Orientation::Pointy, 10.0, (80.0, 60.0));
    let marks = Hex::ORIGIN
        .spiral(3)
        .into_iter()
        .map(|h| {
            let m = HexMark::lit(h, level, ink(), track());
            if h == Hex::ORIGIN {
                m.glowing(1.0)
            } else {
                m
            }
        })
        .collect();
    Honeycomb::new(layout, marks, track())
}

#[test]
fn a_point_is_inside_its_hexagon_at_its_scale_and_not_its_neighbours() {
    for orientation in [Orientation::Pointy, Orientation::Flat] {
        let layout = Layout::new(orientation, 10.0, (0.0, 0.0));
        assert!(inside(&layout, Hex::ORIGIN, 1.0, 0.0, 0.0));
        // Every corner of the full cell sits on the edge; pulled in a little it is inside the cell, outside half of it.
        for (x, y) in layout.corners(Hex::ORIGIN, 0.98) {
            assert!(inside(&layout, Hex::ORIGIN, 1.0, x, y), "{orientation:?}");
            assert!(!inside(&layout, Hex::ORIGIN, 0.5, x, y), "{orientation:?}");
        }
        let (nx, ny) = layout.center(Hex::new(1, 0));
        assert!(!inside(&layout, Hex::ORIGIN, 1.0, nx, ny));
    }
}

#[test]
fn every_look_paints_inside_the_box_and_an_empty_box_paints_nothing() {
    let (w, h) = (160.0, 120.0);
    for level in [0.0, 0.5, 1.0] {
        for look in PaintMode::ALL {
            let paint = comb(level).grain(0.25).paint(look, w, h);
            let shapes = paint.clone().into_shapes();
            assert!(!shapes.is_empty(), "{look:?} at {level} paints nothing");
            fx::inside(&shapes, w, h).unwrap_or_else(|e| panic!("{look:?} at {level}: {e}"));
            assert!(comb(level).paint(look, 0.0, h).into_shapes().is_empty());
        }
    }
}

#[test]
fn the_flat_look_glows_only_the_marked_cells() {
    let paint = comb(1.0).paint(PaintMode::Flat, 160.0, 120.0);
    assert_eq!(paint.cells.len(), 37);
    assert_eq!(paint.under.len(), 1, "one glowing cell, one halo");
    assert_eq!(paint.under[0].hex, Hex::ORIGIN);
    assert!(paint.under[0].scale > paint.cells[0].scale);
}

#[test]
fn a_brighter_honeycomb_dithers_denser_and_lights_brighter_leds() {
    let lit = |level: f32| -> usize {
        comb(level)
            .paint(PaintMode::Dither, 160.0, 120.0)
            .shapes
            .iter()
            .filter(|s| matches!(s, Figure::Rect { color, .. } if color.a > 0.9))
            .count()
    };
    assert!(
        lit(0.2) < lit(0.6) && lit(0.6) < lit(1.0),
        "{} {} {}",
        lit(0.2),
        lit(0.6),
        lit(1.0)
    );
    let alpha = |level: f32| -> f32 {
        let paint = comb(level).paint(PaintMode::DotMatrix, 160.0, 120.0);
        paint
            .shapes
            .iter()
            .filter_map(|s| match s {
                Figure::Dot { color, .. } => Some(color.a),
                _ => None,
            })
            .next_back()
            .unwrap_or(0.0)
    };
    assert!(alpha(0.3) < alpha(0.9));
}

#[test]
fn ascii_writes_denser_glyphs_for_brighter_cells_and_a_grain_only_when_asked() {
    let glyphs = |comb: Honeycomb| -> String {
        comb.paint(PaintMode::Ascii, 160.0, 120.0)
            .shapes
            .iter()
            .filter_map(|s| match s {
                Figure::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    };
    let dim = glyphs(comb(0.2));
    let bright = glyphs(comb(1.0));
    assert!(
        bright.contains('@') && !dim.contains('@'),
        "{dim:?} / {bright:?}"
    );
    assert!(glyphs(comb(0.0)).trim().is_empty());
    assert!(glyphs(comb(0.0).grain(0.3)).contains('·'));
}

#[test]
fn pixels_step_each_hexagon_on_the_pixel_grid() {
    let paint = comb(1.0).paint(PaintMode::Pixel, 160.0, 120.0);
    assert!(paint.shapes.len() > 37 * 2);
    let grid = look::Cells::square(look::PIXEL, 160.0, 120.0);
    for s in &paint.shapes {
        let Figure::Rect { x, y, .. } = s else {
            panic!("a pixel is a rect: {s:?}")
        };
        assert_eq!(
            (
                ((x - grid.x0) / look::PIXEL).fract(),
                ((y - grid.y0) / look::PIXEL).fract()
            ),
            (0.0, 0.0)
        );
    }
}
