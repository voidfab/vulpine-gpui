use crate::chart::{bars::Bars, chart};
use gpui::{AppContext, Context, IntoElement, Render, Styled, Window};
use vulpine_gpui_components::theme::rgb;
use vulpine_gpui_gate::gate::Headless;
use vulpine_gpui_looks::paint::PaintMode;

struct Field(PaintMode);
impl Render for Field {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        chart(
            "field",
            "Field",
            "",
            self.0,
            Bars::new(vec![0.8; 40], 1.0, rgb(0x57d1a5)).lit(17, rgb(0xdb6826)),
        )
        .size_full()
    }
}

#[test]
fn a_dense_chart_submits_no_per_cell_quads() {
    let mut gate = Headless::with_init(vulpine_gpui_components::init);
    for look in [PaintMode::Pixel, PaintMode::Dither] {
        let window = gate
            .open("field", 480.0, 260.0, |_, cx| cx.new(|_| Field(look)))
            .unwrap()
            .into();
        gate.draw(window).unwrap();
        let quads = gate
            .app()
            .update_window(window, |_, window, _| window.painted_quads().len())
            .unwrap();
        assert!(
            quads <= 1,
            "{look:?}: {quads} quads instead of one path per ink"
        );
        let frame = gate.capture(window).unwrap();
        assert!(frame.pixels().any(|p| p[1] > p[0]), "missing field");
        assert!(
            frame.pixels().any(|p| p[0] > p[1]),
            "missing highlighted bar"
        );
    }
}

#[test]
fn one_path_per_exact_ink_even_when_ground_and_grain_interleave() {
    use crate::chart::{cell_paint, quad_batch, Chart};
    use vulpine_gpui_components::look::Figure;
    for look in [PaintMode::Pixel, PaintMode::Dither] {
        let shapes = quad_batch::heat().shapes(look, 900.0, 600.0);
        let paths = cell_paint::paths(&shapes, (0.2, 0.75), 2.0);
        let mut colors = Vec::new();
        for shape in &shapes {
            let Figure::Rect { color, .. } = shape else {
                panic!("unexpected shape")
            };
            if !colors.contains(color) {
                colors.push(*color);
            }
        }
        assert_eq!(
            paths.len(),
            colors.len(),
            "{look:?}: {} cells",
            shapes.len()
        );
        for (ink, path) in paths {
            let count = shapes
                .iter()
                .filter(|s| matches!(s,Figure::Rect{color,..} if *color==ink))
                .count();
            assert_eq!(path.vertices.len(), 6 * count);
            for vertex in path.vertices {
                let p = vertex.xy_position;
                assert_eq!((f32::from(p.x) * 2.0).fract(), 0.0);
                assert_eq!((f32::from(p.y) * 2.0).fract(), 0.0);
            }
        }
    }
}

#[test]
fn overlapping_translucent_marks_cannot_be_flattened_or_reordered() {
    use crate::chart::cell_paint;
    use vulpine_gpui_components::look::{with_alpha, Figure};
    let a = with_alpha(rgb(0xff9022), 0.4);
    let b = with_alpha(a, 0.4001);
    let mark = |x, color| Figure::Rect {
        x,
        y: 0.0,
        w: 8.0,
        h: 4.0,
        radius: 0.0,
        color,
    };
    let shapes = [mark(0.0, a), mark(4.0, b), mark(9.0, a), mark(10.0, a)];
    let paths = cell_paint::paths(&shapes, (0.0, 0.0), 1.0);
    assert_eq!(paths.iter().map(|p| p.0).collect::<Vec<_>>(), [a, b, a, a]);
}
