//! The LED boards drawn headless: a lit dot, a dark LED and the gap between; the halo; snapped dots covering the same
//! pixels at a fractional zoom where loose ones do not; sized dots; cores past white on a linear layer; the ease to a
//! new level and the rest after it.

use super::{Board, Dot, DotColors, DotMatrix, Layout, Panel, Snap};
use crate::passes::edr_pass::SOURCE_FORMAT;
use crate::passes::{Gpu, Wake, FORMAT};
use vulpine_gpui_surface::offscreen::{render, render_float, Picture};

fn row(levels: &[f32]) -> Board {
    let mut b = Board::new(levels.len() as u16, 1);
    for (c, v) in levels.iter().enumerate() {
        b.set(c as i32, 0, *v);
    }
    b
}

fn scene(gpu: &Gpu, panel: Panel, glow: f32) -> DotMatrix {
    let mut s = DotMatrix::new(gpu, FORMAT);
    s.set(Layout {
        panels: vec![panel],
        glow,
        ..Layout::default()
    });
    s
}

fn red(p: &Picture, x: u32, y: u32) -> u8 {
    p.pixel(x, y)[0]
}

#[test]
fn a_lit_dot_a_dark_led_and_the_gap() {
    let gpu = Gpu::headless().expect("a Metal device");
    let panel = Panel::new(row(&[1.0, 0.0, 1.0]), [0.0, 0.0], 10.0, DotColors::amber()).dot_pt(6.0);
    let mut s = scene(&gpu, panel, 0.0);
    let p = render(&gpu, &mut s, (30, 10), 1.0, 0.0).expect("drawn");
    assert_eq!(
        p.wake,
        Wake::Idle,
        "a first layout is drawn at its levels and rests"
    );
    let lit = p.pixel(5, 5);
    assert!(
        lit[0] > 230 && lit[1] > 150 && lit[2] < 60,
        "amber: {lit:?}"
    );
    let dark = p.pixel(15, 5);
    assert!(dark[2] > dark[0] && dark[0] < 40, "a dark LED: {dark:?}");
    let gap = p.pixel(0, 0);
    assert!(
        gap.iter().take(3).all(|c| *c < 30),
        "the gap is the ground: {gap:?}"
    );
}

#[test]
fn the_halo_lights_the_neighbors_of_a_lit_dot() {
    let gpu = Gpu::headless().expect("a Metal device");
    let panel = Panel::new(row(&[1.0, 0.0, 0.0]), [0.0, 0.0], 10.0, DotColors::amber()).dot_pt(5.0);
    let plain = render(
        &gpu,
        &mut scene(&gpu, panel.clone(), 0.0),
        (30, 10),
        1.0,
        0.0,
    )
    .expect("drawn");
    let glow = render(&gpu, &mut scene(&gpu, panel, 1.0), (30, 10), 1.0, 0.0).expect("drawn");
    assert!(
        red(&glow, 11, 5) > red(&plain, 11, 5) + 8,
        "the next cell's edge catches the light: {} vs {}",
        red(&glow, 11, 5),
        red(&plain, 11, 5)
    );
    assert!(red(&glow, 11, 5) > red(&glow, 25, 5), "the halo falls off");
}

/// The green channel (the phosphor's) across row `y` of each of `cells` cells `pitch` px wide from x 0.
fn cell_rows(p: &Picture, cells: u32, pitch: u32, y: u32) -> Vec<Vec<u8>> {
    (0..cells)
        .map(|c| (0..pitch).map(|x| p.pixel(c * pitch + x, y)[1]).collect())
        .collect()
}

#[test]
fn snapped_dots_cover_the_same_pixels_at_a_fractional_zoom() {
    let gpu = Gpu::headless().expect("a Metal device");
    let board = row(&[1.0; 5]);
    let zoomed = |snap: Snap| {
        let mut s = DotMatrix::new(&gpu, FORMAT);
        s.set(Layout {
            panels: vec![
                Panel::new(board.clone(), [0.3, 0.0], 7.0, DotColors::phosphor())
                    .dot_pt(4.0)
                    .snap(snap),
            ],
            glow: 0.0,
            zoom: 1.13,
            ..Layout::default()
        });
        render(&gpu, &mut s, (48, 10), 1.0, 0.0).expect("drawn")
    };
    // snapped: the origin rounds to 0, the pitch to 8 px, the dot to 5 px
    let snapped = cell_rows(&zoomed(Snap::Device), 5, 8, 4);
    assert!(snapped.iter().all(|r| r == &snapped[0]), "{snapped:?}");
    assert!(snapped[0].iter().any(|v| *v > 200), "lit");
    // loose: a 7.91 px pitch from 0.34 px; cut on whole 8 px cells the dots fall at a different phase each
    let loose = cell_rows(&zoomed(Snap::Loose), 5, 8, 4);
    assert!(loose.iter().any(|r| r != &loose[0]), "{loose:?}");
}

#[test]
fn a_sized_dot_grows_with_its_level() {
    let gpu = Gpu::headless().expect("a Metal device");
    let panel = Panel::new(row(&[0.25, 1.0]), [0.0, 0.0], 16.0, DotColors::signal())
        .dot_pt(14.0)
        .shaped(Dot::Sized);
    let p = render(&gpu, &mut scene(&gpu, panel, 0.0), (32, 16), 1.0, 0.0).expect("drawn");
    let lit = |left: u32| {
        (0..16)
            .flat_map(|y| (left..left + 16).map(move |x| (x, y)))
            .filter(|(x, y)| p.pixel(*x, *y)[2] > 150)
            .count()
    };
    let (small, big) = (lit(0), lit(16));
    assert!(small > 4 && big > small * 3, "{small} vs {big} lit pixels");
}

#[test]
fn cores_pass_white_on_a_linear_layer() {
    let gpu = Gpu::headless().expect("a Metal device");
    let mut s = DotMatrix::new(&gpu, SOURCE_FORMAT);
    s.set(Layout {
        panels: vec![Panel::new(
            row(&[1.0]),
            [0.0, 0.0],
            12.0,
            DotColors::amber(),
        )],
        glow: 0.0,
        peak: 2.5,
        ..Layout::default()
    });
    let p = render_float(&gpu, &mut s, (12, 12), 1.0, 0.0).expect("drawn");
    let core = p.rgba[6 * 12 + 6];
    assert!(core[0] > 1.5, "an amber core past white: {core:?}");
}

#[test]
fn a_new_level_eases_in_and_then_the_board_rests() {
    let gpu = Gpu::headless().expect("a Metal device");
    let panel = |v: f32| Panel::new(row(&[v, v]), [0.0, 0.0], 10.0, DotColors::amber());
    let mut s = scene(&gpu, panel(0.0), 0.6);
    assert_eq!(
        render(&gpu, &mut s, (20, 10), 1.0, 0.0)
            .expect("drawn")
            .wake,
        Wake::Idle
    );
    let mut next = s.layout().clone();
    next.panels = vec![panel(1.0)];
    s.set(next);
    let start = render(&gpu, &mut s, (20, 10), 1.0, 1.0).expect("drawn");
    assert_eq!(start.wake, Wake::Frame, "the new level eases in");
    assert!(red(&start, 5, 5) < 120, "still dark at the start");
    let mid = render(&gpu, &mut s, (20, 10), 1.0, 1.03).expect("drawn");
    assert_eq!(mid.wake, Wake::Frame);
    assert!(red(&mid, 5, 5) > red(&start, 5, 5), "lighting");
    let end = render(&gpu, &mut s, (20, 10), 1.0, 2.0).expect("drawn");
    assert_eq!(end.wake, Wake::Idle, "at its level, at rest");
    assert!(red(&end, 5, 5) > 230);
}
