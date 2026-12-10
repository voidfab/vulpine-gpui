//! The cell grid drawn headless in IBM Plex Mono: real glyphs in their cells, a reveal in a cellfx order that rests
//! when it settles, and uploads only of what changed.

use super::*;
use crate::passes::{Gpu, FORMAT};
use vulpine_gpui_motion::cellfx::{Fx, Spread};
use vulpine_gpui_surface::offscreen::{render, Picture};

const INK: [u8; 3] = [0xe8, 0xf0, 0xff];
const SCALE: f32 = 2.0;

fn plex() -> Face {
    Face::new(PLEX_MONO.to_vec()).expect("Plex Mono loads")
}

fn cell_px() -> (u32, u32) {
    plex().metrics(GridStyle::default().font_pt * SCALE).cell
}

fn grid(gpu: &Gpu, rows: &[&str], cols: u16) -> CellGrid {
    let mut cells = Cells::new(cols, rows.len() as u16);
    for (y, row) in rows.iter().enumerate() {
        cells.write(0, y as u16, row, INK);
    }
    CellGrid::new(gpu, FORMAT, plex(), cells, GridStyle::default())
}

/// The view sized to the grid exactly (the grid's origin at 0, 0).
fn size(g: &CellGrid) -> (u32, u32) {
    let (w, h) = cell_px();
    (
        w * u32::from(g.cells().cols()),
        h * u32::from(g.cells().rows()),
    )
}

fn draw(gpu: &Gpu, g: &mut CellGrid, now: f64) -> Picture {
    let s = size(g);
    render(gpu, g, s, SCALE, now).expect("drawn")
}

/// How far cell (x, y)'s pixels are from the ground, summed (the largest channel's difference).
fn ink(p: &Picture, x: u32, y: u32) -> u32 {
    let (w, h) = cell_px();
    let ground = GridStyle::default().ground;
    let mut sum = 0;
    for py in y * h..(y + 1) * h {
        for px in x * w..(x + 1) * w {
            let c = p.pixel(px, py);
            sum += (0..3)
                .map(|k| u32::from(c[k].abs_diff(ground[k])))
                .max()
                .unwrap_or(0);
        }
    }
    sum
}

fn cell_pixels(p: &Picture, x: u32, y: u32) -> Vec<[u8; 4]> {
    let (w, h) = cell_px();
    let mut out = Vec::new();
    for py in y * h..(y + 1) * h {
        for px in x * w..(x + 1) * w {
            out.push(p.pixel(px, py));
        }
    }
    out
}

#[test]
fn the_shader_parses_and_validates_on_every_target() {
    let module = naga::front::wgsl::parse_str(crate::wgsl::CELLS).expect("parses");
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::default(),
    )
    .validate(&module)
    .expect("validates");
}

#[test]
fn a_letter_inks_its_cell_and_a_space_is_the_ground() {
    let gpu = Gpu::headless().expect("a Metal device");
    let mut g = grid(&gpu, &["M M"], 3);
    let p = draw(&gpu, &mut g, 0.0);
    assert_eq!(p.wake, Wake::Idle, "no reveal: one frame and rest");
    assert!(
        ink(&p, 0, 0) > 255 * 20,
        "M inks its cell: {}",
        ink(&p, 0, 0)
    );
    assert!(
        ink(&p, 1, 0) <= 3 * cell_px().0 * cell_px().1,
        "a space is the ground"
    );
    assert_eq!(
        cell_pixels(&p, 0, 0),
        cell_pixels(&p, 2, 0),
        "the same glyph draws the same pixels in every cell"
    );
}

#[test]
fn letters_draw_their_own_shapes_from_the_font() {
    let gpu = Gpu::headless().expect("a Metal device");
    let mut g = grid(&gpu, &["iWoc"], 4);
    let p = draw(&gpu, &mut g, 0.0);
    assert!(
        ink(&p, 1, 0) > ink(&p, 0, 0) * 3 / 2,
        "W carries more ink than i"
    );
    assert_ne!(cell_pixels(&p, 2, 0), cell_pixels(&p, 3, 0), "o is not c");
}

#[test]
fn a_radial_reveal_lights_the_middle_first_then_every_cell_and_rests() {
    let gpu = Gpu::headless().expect("a Metal device");
    let rows = vec!["#".repeat(21); 9];
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    let mut g = grid(&gpu, &rows, 21);
    g.reveal_from(Fx::reveal(1.0, Spread::radial()), 0.0);
    let start = draw(&gpu, &mut g, 0.0);
    assert_eq!(start.wake, Wake::Frame);
    assert!(
        ink(&start, 10, 4) < ink(&draw(&gpu, &mut grid(&gpu, &rows, 21), 0.0), 10, 4) / 8,
        "dark at 0"
    );
    let mid = draw(&gpu, &mut g, 0.4);
    assert_eq!(mid.wake, Wake::Frame, "it runs");
    assert!(
        ink(&mid, 10, 4) > ink(&mid, 0, 0) * 4 + 100,
        "the middle before the corner: {} vs {}",
        ink(&mid, 10, 4),
        ink(&mid, 0, 0)
    );
    let end = draw(&gpu, &mut g, 1.0);
    assert_eq!(end.wake, Wake::Idle, "it rests at its settle");
    let full = draw(&gpu, &mut grid(&gpu, &rows, 21), 0.0);
    assert_eq!(
        end.rgba, full.rgba,
        "settled, every cell is as it is with no reveal"
    );
}

#[test]
fn a_spiral_is_its_own_order_and_its_front_glows_behind_the_glyphs() {
    let gpu = Gpu::headless().expect("a Metal device");
    let rows = vec!["# # # # # # # # # # #".to_string(); 9];
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    let mut spiral = grid(&gpu, &rows, 21);
    spiral.reveal_from(Fx::reveal(1.0, Spread::spiral()), 0.0);
    let mut radial = grid(&gpu, &rows, 21);
    radial.reveal_from(Fx::reveal(1.0, Spread::radial()), 0.0);
    let (s, r) = (draw(&gpu, &mut spiral, 0.5), draw(&gpu, &mut radial, 0.5));
    assert_ne!(s.rgba, r.rgba, "the spiral is not the rings");
    // a space part-way through its reveal is not the ground: the front glows there
    let lit_spaces = (0..9u32)
        .flat_map(|y| (0..10u32).map(move |x| (2 * x + 1, y)))
        .filter(|(x, y)| ink(&s, *x, *y) > 200)
        .count();
    assert!(lit_spaces > 0, "the front shows on the spaces it crosses");
}

#[test]
fn reduce_motion_draws_the_end_at_once_and_rests() {
    let gpu = Gpu::headless().expect("a Metal device");
    let mut g = grid(&gpu, &["hello there"], 11);
    g.set_reduce_motion(true);
    g.reveal(Fx::reveal(2.0, Spread::spiral()));
    let p = draw(&gpu, &mut g, 0.0);
    assert_eq!(p.wake, Wake::Idle);
    let plain = draw(&gpu, &mut grid(&gpu, &["hello there"], 11), 0.0);
    assert_eq!(p.rgba, plain.rgba);
    assert!(!g.revealing(0.0));
}

#[test]
fn a_frame_with_nothing_changed_uploads_nothing() {
    let gpu = Gpu::headless().expect("a Metal device");
    let rows: Vec<String> = (0..24)
        .map(|r| format!("{r:02} the quick brown fox jumps over the lazy dog"))
        .collect();
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    let mut g = grid(&gpu, &rows, 80);
    draw(&gpu, &mut g, 0.0);
    let first = g.counts();
    assert_eq!(
        first.uploaded_bytes,
        80 * 24 * 8,
        "the first frame uploads every cell once"
    );
    assert_eq!(first.uploads, 1, "in one write");
    assert_eq!(first.drawn_glyphs, 95, "printable ASCII, drawn once");
    draw(&gpu, &mut g, 1.0);
    let again = g.counts();
    assert_eq!(again.frames, first.frames + 1);
    assert_eq!(
        again.uploaded_bytes, first.uploaded_bytes,
        "nothing changed, nothing uploaded"
    );
    assert_eq!(again.drawn_glyphs, first.drawn_glyphs);
}

#[test]
fn one_changed_cell_uploads_one_chunk() {
    let gpu = Gpu::headless().expect("a Metal device");
    let rows = vec![" ".repeat(80); 24];
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    let mut g = grid(&gpu, &rows, 80);
    draw(&gpu, &mut g, 0.0);
    let before = g.counts();
    g.cells_mut().set(5, 5, Cell::new('Z', INK));
    let p = draw(&gpu, &mut g, 0.0);
    let after = g.counts();
    assert_eq!(
        after.uploaded_bytes - before.uploaded_bytes,
        (CHUNK * Instance::BYTES) as u64
    );
    assert_eq!(after.uploads - before.uploads, 1);
    assert!(ink(&p, 5, 5) > 255 * 10, "the new cell shows");
}

#[test]
fn a_new_character_is_drawn_into_the_atlas_once() {
    let gpu = Gpu::headless().expect("a Metal device");
    let mut g = grid(&gpu, &["café → fin", "é"], 10);
    let p = draw(&gpu, &mut g, 0.0);
    assert_eq!(g.counts().drawn_glyphs, 95 + 2, "é and → once each");
    assert!(ink(&p, 3, 0) > 255 * 10, "é shows");
    assert_eq!(
        cell_pixels(&p, 3, 0),
        cell_pixels(&p, 0, 1),
        "both é cells draw the same glyph"
    );
    draw(&gpu, &mut g, 0.0);
    assert_eq!(g.counts().drawn_glyphs, 97);
}

#[test]
fn a_full_atlas_gives_up_its_oldest_slot_and_counts_it() {
    let gpu = Gpu::headless().expect("a Metal device");
    let mut g = grid(&gpu, &["é"], 2).with_slots(slots::ASCII_SLOTS + 1);
    draw(&gpu, &mut g, 0.0);
    g.cells_mut().write(0, 0, "ñ", INK);
    let p = draw(&gpu, &mut g, 0.0);
    assert_eq!(g.counts().evicted, 1);
    assert!(ink(&p, 0, 0) > 255 * 5, "ñ shows in é's old slot");
}

#[test]
fn a_full_atlas_never_takes_a_slot_used_in_the_same_frame() {
    // one region slot (96 in all) and two new characters in one frame: ñ must not overwrite é's slot, or é's cell draws
    // ñ. é and ñ: Plex Mono draws both (it has no Greek, so α and β would both be its missing-glyph box and prove
    // nothing).
    let gpu = Gpu::headless().expect("a Metal device");
    let alone = draw(&gpu, &mut grid(&gpu, &["é?"], 2), 0.0);
    let mut g = grid(&gpu, &["éñ"], 2).with_slots(slots::ASCII_SLOTS + 1);
    let first = draw(&gpu, &mut g, 0.0);
    assert_eq!(
        cell_pixels(&first, 0, 0),
        cell_pixels(&alone, 0, 0),
        "é keeps é's pixels"
    );
    assert_eq!(
        cell_pixels(&first, 1, 0),
        cell_pixels(&alone, 1, 0),
        "ñ, with no slot it may take this frame, draws the fallback"
    );
    let again = draw(&gpu, &mut g, 0.0);
    assert_eq!(
        first.rgba, again.rgba,
        "the next frame draws the same picture"
    );
    let c = g.counts();
    assert_eq!(
        (c.overflowed, c.evicted),
        (2, 0),
        "one overflow a frame, nothing given up"
    );
}

#[test]
fn lines_and_fills_draw_in_their_cells() {
    let gpu = Gpu::headless().expect("a Metal device");
    let mut cells = Cells::new(3, 1);
    cells.set(
        0,
        0,
        Cell {
            underline: true,
            ..Cell::new(' ', INK)
        },
    );
    cells.set(
        1,
        0,
        Cell {
            fill: Some([200, 40, 40]),
            ..Cell::BLANK
        },
    );
    let mut g = CellGrid::new(&gpu, FORMAT, plex(), cells, GridStyle::default());
    let p = draw(&gpu, &mut g, 0.0);
    assert!(ink(&p, 0, 0) > 0, "an underlined space draws its line");
    let (w, h) = cell_px();
    let c = p.pixel(w + w / 2, h / 2);
    assert!(c[0] > 180 && c[1] < 70 && c[2] < 70, "the fill: {c:?}");
    assert!(ink(&p, 2, 0) <= 3 * w * h, "an empty cell is the ground");
}

#[test]
fn a_new_backing_scale_draws_the_atlas_again() {
    let gpu = Gpu::headless().expect("a Metal device");
    let mut g = grid(&gpu, &["ab"], 2);
    render(&gpu, &mut g, (64, 64), 1.0, 0.0).expect("drawn");
    render(&gpu, &mut g, (64, 64), 2.0, 0.0).expect("drawn");
    let c = g.counts();
    assert_eq!(c.atlases, 2);
    assert_eq!(c.drawn_glyphs, 2 * 95);
    assert_eq!(g.cell_px(), Some(cell_px()));
}

#[test]
fn a_settled_reveal_then_a_frame_with_nothing_changed_uploads_nothing() {
    let gpu = Gpu::headless().expect("a Metal device");
    let rows = vec!["the quick brown fox".to_string(); 6];
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    let mut g = grid(&gpu, &rows, 20);
    g.reveal_from(Fx::reveal(1.0, Spread::spiral()), 0.0);
    assert_eq!(draw(&gpu, &mut g, 0.5).wake, Wake::Frame);
    assert_eq!(draw(&gpu, &mut g, 1.0).wake, Wake::Idle, "settled");
    let settled = g.counts();
    let p = draw(&gpu, &mut g, 2.0);
    let after = g.counts();
    assert_eq!(p.wake, Wake::Idle);
    assert_eq!(after.frames, settled.frames + 1);
    assert_eq!(
        after.uploaded_bytes, settled.uploaded_bytes,
        "no instance bytes"
    );
    assert_eq!(after.uploads, settled.uploads);
    assert_eq!(
        after.uniform_writes, settled.uniform_writes,
        "no uniform write"
    );
    assert_eq!(
        settled.uniform_writes, 1,
        "one uniform write for the whole reveal at one size"
    );
}

#[test]
fn a_face_too_big_for_the_device_is_drawn_smaller_not_refused() {
    let gpu = Gpu::headless().expect("a Metal device");
    let mut cells = Cells::new(2, 1);
    cells.write(0, 0, "Mé", INK);
    let style = GridStyle {
        font_pt: 2000.0,
        ..GridStyle::default()
    };
    let mut g = CellGrid::new(&gpu, FORMAT, plex(), cells, style);
    let p = render(&gpu, &mut g, (256, 256), 2.0, 0.0).expect("drawn, no validation error");
    assert_eq!(p.wake, Wake::Idle);
    let (w, h) = g.cell_px().expect("an atlas");
    let max = gpu.device.limits().max_texture_dimension_2d;
    assert!(h * 32 <= max && w <= max, "{w} x {h} against {max}");
    assert!(
        u64::from(w) * u64::from(h) * u64::from(SLOTS) <= atlas::ATLAS_BYTES,
        "{w} x {h} x {SLOTS}"
    );
    assert!(h > 100, "still a large face: {h}");
}
