//! A hexagon page change, frame by frame at 60 Hz, with no window. One page change is one sweep of a front across the
//! box (an earlier version ran two: the cover arrived from the left edge, then left from it); it takes at least a
//! second, eases in and out, moves its cover's edge at most [`PEAK_PX`] a frame on a 1280 px box, and nothing on its
//! boundary flashes near white (the glints and lock flashes did). The test prints the numbers.

use super::*;

const BOX: (f32, f32) = (1280.0, 800.0);
/// The most the cover's edge may move in one 60 Hz frame on [`BOX`], px, averaged over 100 ms (the moves 47 at its
/// fastest; the moved 114).
const PEAK_PX: f32 = 50.0;

fn flat() -> CoverColors {
    let c = Rgba {
        r: 0.06,
        g: 0.09,
        b: 0.16,
        a: 1.0,
    };
    CoverColors {
        from: c,
        to: c,
        ink: c,
    }
}

fn page_duration(pass: Pass) -> f64 {
    Kind::Hexagons.duration_of(pass)
}

/// The frames of a hexagon page change running as `pass`, 60 a second.
fn frames(pass: Pass) -> Vec<Drawn> {
    let n = (page_duration(pass) * 60.0).round() as usize;
    let mut cover = Cover::default();
    (0..=n)
        .map(|i| {
            let frame = Crossing {
                kind: Kind::Hexagons,
                progress: i as f32 / n as f32,
                tick: 0,
                pass,
            };
            cover.drawn(&frame, BOX, Kind::Hexagons.cells()[0], &flat())
        })
        .collect()
}

/// The frames of the hexagon page change (the base), as its cover drew them: 800 ms, [`hexagons_pass`] on a plan from
/// the left edge, the grit marks. The test judges it too, so each check is seen failing.
fn handover_frames(pass: Pass) -> Vec<Drawn> {
    let n = (Kind::Hexagons.duration() * 60.0).round() as usize;
    let plan = crate::hex_cover::plan_from_left(BOX, Kind::Hexagons.cells()[0]);
    (0..=n)
        .map(|i| {
            let p = i as f32 / n as f32;
            let (clock, direction, covered) = hexagons_pass(p, pass);
            let at = crate::hex_cover::frame_at(&plan, clock, direction, Ease::Linear);
            let style = crate::hex_cover::style();
            let cells = crate::hex_cover::cells_styled(&plan, &at, flat().to, covered, &style);
            Drawn {
                rects: Vec::new(),
                tris: vec![cells.cover, cells.marks],
            }
        })
        .collect()
}

fn area([a, b, c]: &hex_grit::Triangle) -> f32 {
    ((b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1)).abs() / 2.0
}

/// How much of the box the cover hides, px², each piece weighted by its opacity.
fn coverage(drawn: &Drawn) -> f32 {
    let rects: f32 = drawn.rects.iter().map(|r| r.w * r.h * r.color.a).sum();
    let cells: f32 = drawn.tris.first().map_or(0.0, |t| {
        t.fills
            .values()
            .map(|(c, tris)| c.a * tris.iter().map(area).sum::<f32>())
            .sum()
    });
    rects + cells
}

/// The front: the boundary marks' area-weighted middle along x (none when no boundary is drawn).
fn front(drawn: &Drawn) -> Option<f32> {
    let marks = drawn.tris.get(1)?;
    let (mut sum, mut total) = (0.0, 0.0);
    for (_, tris) in marks.fills.values() {
        for t in tris {
            let a = area(t);
            sum += (t[0].0 + t[1].0 + t[2].0) / 3.0 * a;
            total += a;
        }
    }
    (total > 0.0).then(|| sum / total)
}

/// The sweeps a page change runs: each stretch of frames with a front, as how far that front travelled along x.
fn sweeps(frames: &[Drawn]) -> Vec<f32> {
    let mut out = Vec::new();
    let mut run: Option<(f32, f32)> = None;
    for x in frames.iter().map(front).chain([None]) {
        run = match (run, x) {
            (Some((lo, hi)), Some(x)) => Some((lo.min(x), hi.max(x))),
            (None, Some(x)) => Some((x, x)),
            (Some((lo, hi)), None) => {
                out.push(hi - lo);
                None
            }
            (None, None) => None,
        };
    }
    out
}

/// Whether a drawn color is a flash: nearly white and mostly opaque.
fn flashes(drawn: &Drawn) -> bool {
    drawn.tris.iter().any(|t| {
        t.fills.values().any(|(c, _)| {
            let luma = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
            luma > 0.8 && c.a > 0.5
        })
    })
}

/// What keeps `frames` (a page change of `seconds` running as `pass`) from being calm: more or fewer than one sweep,
/// under a second, the cover's edge past [`PEAK_PX`] a frame (read off the hexagon frames: a veil's frames dim, they
/// move no edge), a sweep that starts at more than half its peak speed, or a frame that flashes. Printed for the
/// report: the edge's peak speed, the first moving frame's and the veil's steepest step in opacity.
fn calm_faults(name: &str, pass: Pass, seconds: f64, frames: &[Drawn]) -> Vec<String> {
    let mut faults = Vec::new();
    let swept: Vec<f32> = sweeps(frames)
        .into_iter()
        .filter(|travel| *travel > BOX.0 * 0.5)
        .collect();
    // The edge's speed averaged over 100 ms (six frames): the grid's columns change whole, so a single frame's step
    // is a column's width or two, not the speed the eye follows.
    // In box widths: the cells overhang the box and overlap a hair, so their whole cover is more than the box.
    let cells = |d: &Drawn| d.rects.is_empty() && !d.tris.is_empty();
    let whole = frames
        .iter()
        .filter(|d| cells(d))
        .map(coverage)
        .fold(0.0, f32::max);
    let travel: Vec<f32> = frames
        .windows(7)
        .filter(|w| w.iter().all(cells))
        .map(|w| (coverage(&w[6]) - coverage(&w[0])).abs() / whole * BOX.0 / 6.0)
        .collect();
    let peak = travel.iter().copied().fold(0.0, f32::max);
    let first = travel.iter().copied().find(|t| *t > 0.5).unwrap_or(0.0);
    let veil = frames
        .windows(2)
        .filter(|w| !cells(&w[0]) && !cells(&w[1]))
        .map(|w| (coverage(&w[1]) - coverage(&w[0])).abs() / (BOX.0 * BOX.1))
        .fold(0.0, f32::max);
    let flashing = frames.iter().filter(|d| flashes(d)).count();
    eprintln!(
        "calm {name} {pass:?}: {} ms, {} sweep(s) {swept:?} px, edge peak {peak:.1} px/frame at 60 Hz on {} px, \
         first moving frame {first:.1} px, veil steepest {:.1} % a frame, {flashing} frame(s) flash",
        (seconds * 1000.0).round(),
        swept.len(),
        BOX.0,
        veil * 100.0
    );
    if swept.len() != 1 {
        faults.push(format!("{name} {pass:?}: {} sweeps", swept.len()));
    }
    if seconds < 1.0 {
        faults.push(format!("{name} {pass:?}: lasts {seconds} s"));
    }
    if peak > PEAK_PX {
        faults.push(format!("{name} {pass:?}: peak {peak} px a frame"));
    }
    if first > peak * 0.5 {
        faults.push(format!(
            "{name} {pass:?}: starts at {first} px a frame of {peak}"
        ));
    }
    if flashing > 0 {
        faults.push(format!("{name} {pass:?}: {flashing} frames flash"));
    }
    faults
}

/// One page change is one calm sweep. Before the fix (the frames, judged here too so the checks are seen failing): two
/// sweeps a page change (the cover arriving behind a front, then leaving behind another), 800 ms, the edge at 114 px a
/// frame at its fastest, and glints near white on the front in 40 of its 49 frames. (The soft-start check does not
/// catch: its cells' own passages ramp its cover in too; it guards the new sweep's ease.)
#[test]
fn a_hexagon_page_change_sweeps_once_slowly_and_softly() {
    let mut faults = Vec::new();
    let mut base = Vec::new();
    for pass in [Pass::Forward, Pass::Backward] {
        faults.extend(calm_faults(
            "calm page change",
            pass,
            page_duration(pass),
            &frames(pass),
        ));
        base.extend(calm_faults(
            "page change",
            pass,
            Kind::Hexagons.duration(),
            &handover_frames(pass),
        ));
    }
    assert!(faults.is_empty(), "{faults:#?}");
    for check in ["sweeps", "lasts", "peak", "flash"] {
        assert!(
            base.iter().any(|f| f.contains(check)),
            "the {check:?} check passes the page change: {base:#?}"
        );
    }
}

/// The one sweep keeps the directions (forward from the left edge, back from the right one), the page swaps under the
/// whole cover, and the cover is gone at the end.
#[test]
fn the_one_sweep_runs_from_its_edge_and_the_page_swaps_under_a_whole_cover() {
    for pass in [Pass::Forward, Pass::Backward] {
        let frames = frames(pass);
        let n = frames.len() - 1;
        let fronts: Vec<f32> = frames.iter().filter_map(front).collect();
        let (start, end) = (fronts[0], fronts[fronts.len() - 1]);
        match pass {
            Pass::Backward => assert!(start > end + BOX.0 * 0.5, "back: {start} to {end}"),
            _ => assert!(end > start + BOX.0 * 0.5, "forward: {start} to {end}"),
        }
        let swap = Kind::Hexagons.swap(pass);
        let whole = BOX.0 * BOX.1;
        let at_swap = coverage(&frames[(swap * n as f32).ceil() as usize]);
        assert!(
            at_swap >= whole * 0.999,
            "{pass:?}: {at_swap} of {whole} at the swap"
        );
        assert!(
            coverage(&frames[n]) < 1.0,
            "{pass:?}: cover left at the end"
        );
        assert!(
            coverage(&frames[0]) < whole * 0.01,
            "{pass:?}: a jump at the start"
        );
    }
}

/// A page change turned around mid-sweep starts from the cover it has, not from nothing: the frame after the turn hides
/// about as much of the box as the frame before it.
#[test]
fn a_page_change_turned_around_mid_sweep_keeps_its_cover() {
    let mut h: Handover<u8> = Handover::new(Kind::Hexagons, false);
    let mut cover = Cover::default();
    let mut drawn_at = |h: &Handover<u8>| {
        h.frame().map_or(0.0, |f| {
            coverage(&cover.drawn(&f, BOX, Kind::Hexagons.cells()[0], &flat()))
        })
    };
    h.show(&0, 0.0);
    h.show_as(&1, Pass::Forward, 1.0);
    h.step(1.0 + page_duration(Pass::Forward) * 0.6);
    let before = drawn_at(&h);
    h.show_as(&2, Pass::Forward, 1.0 + page_duration(Pass::Forward) * 0.6);
    let after = drawn_at(&h);
    let whole = BOX.0 * BOX.1;
    assert!(
        before > whole * 0.1 && (after - before).abs() < whole * 0.25,
        "{before} hidden before the turn, {after} after"
    );
    assert_eq!(
        h.drawn(),
        Some(&1),
        "the page shown is still drawn under the returning cover"
    );
}

/// At 2x a hexagon page change and its preview rest in half their length, at 1x they still move then; out-of-range
/// speeds are held.
#[test]
fn a_speed_shortens_the_hand_over_by_its_factor() {
    let half = page_duration(Pass::Forward) / 2.0;
    let mut moving = Vec::new();
    for speed in SPEEDS {
        let mut h: Handover<u8> = Handover::new(Kind::Hexagons, false);
        h.set_speed(speed);
        h.show_as(&0, Pass::Forward, 0.0);
        h.show_as(&1, Pass::Forward, 1.0);
        h.step(1.0 + half + 0.02);
        moving.push(h.moving());
        h.step(1.0 + 2.0 * half + 0.02);
        assert!(!h.moving(), "{speed}x: moves past its whole length");
    }
    assert_eq!(
        moving,
        [true, true, false],
        "half way: 1x and 1.5x move, 2x rests"
    );
    let mut h: Handover<u8> = Handover::new(Kind::Hexagons, false);
    h.set_speed(2.0);
    h.show(&0, 0.0);
    h.replay(1.0);
    h.step(1.0 + Kind::Hexagons.duration() / 2.0 + 0.02);
    assert!(!h.moving(), "the preview plays at the speed too");
    for (asked, held) in [(0.0, 0.25), (9.0, 4.0), (f64::NAN, 1.0), (1.5, 1.5)] {
        h.set_speed(asked);
        assert_eq!(h.speed(), held, "{asked}");
    }
}
