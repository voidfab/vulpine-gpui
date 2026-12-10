//! The label atlas's bookkeeping under a full atlas, with no device: each string's mask is a block of one byte, its own
//! id, written into a texture in memory where the pass would `write_texture`, so a quad that reads another string's
//! cells is seen as the wrong id. The defect this holds shut: a full atlas reset mid-pass, and the quads already built
//! in that pass pointed at cells the next strings overwrote (one frame of wrong words).

use super::*;

/// A small atlas, so a handful of strings fills it.
const SIDE: u32 = 64;
/// Every string's mask (the atlas adds its pixel of gutter).
const W: u32 = 20;
const H: u32 = 10;

/// The atlas texture in memory and its bookkeeping.
struct Sim {
    atlas: Atlas,
    texels: Vec<u8>,
}

/// The id a string `s<n>` inks its mask with.
fn id_of(text: &str) -> u8 {
    let n: u32 = text.trim_start_matches('s').parse().expect("s<n>");
    (n % 250 + 1) as u8
}

impl Sim {
    fn new() -> Sim {
        Sim {
            atlas: Atlas::new(SIDE),
            texels: vec![0; (SIDE * SIDE) as usize],
        }
    }

    /// One frame (`frame` is its time) drawing the strings `s<n>` for `ns`, label `i` at x = 30 i: its quads.
    fn pass(&mut self, frame: u64, ns: &[u32]) -> Vec<Quad> {
        let labels: Vec<Label> = ns
            .iter()
            .enumerate()
            .map(|(i, n)| Label::new(format!("s{n}"), [30.0 * i as f32, 0.0]))
            .collect();
        let texels = &mut self.texels;
        self.atlas.quads(
            &labels,
            1.0,
            Some(frame as f64),
            &mut |text, _, _| {
                Some(Mask {
                    width: W,
                    height: H,
                    baseline: 8.0,
                    coverage: vec![id_of(text); (W * H) as usize],
                })
            },
            &mut |at, mask| {
                for y in 0..mask.height {
                    for x in 0..mask.width {
                        texels[((at[1] + y) * SIDE + at[0] + x) as usize] =
                            mask.coverage[(y * mask.width + x) as usize];
                    }
                }
            },
        )
    }

    /// Each quad's texels read back: every one must be its own string's id (label `i` stands at x = 30 i).
    fn mislabeled(&self, ns: &[u32], quads: &[Quad]) -> Vec<String> {
        let mut out = Vec::new();
        for q in quads {
            let i = (q.rect[0] / 30.0).round() as usize;
            let want = id_of(&format!("s{}", ns[i]));
            let side = SIDE as f32;
            let (x0, y0) = (
                (q.uv[0] * side).round() as u32,
                (q.uv[1] * side).round() as u32,
            );
            let (x1, y1) = (
                (q.uv[2] * side).round() as u32,
                (q.uv[3] * side).round() as u32,
            );
            let wrong = (y0..y1)
                .flat_map(|y| (x0..x1).map(move |x| (x, y)))
                .filter(|(x, y)| self.texels[(y * SIDE + x) as usize] != want)
                .count();
            if wrong > 0 {
                out.push(format!(
                    "label {i} (s{}) reads {wrong} texels of another string at [{x0},{y0}]",
                    ns[i]
                ));
            }
        }
        out
    }
}

/// How many strings of the test's size the atlas holds: one a frame until a new one costs an old one its cell.
fn capacity() -> usize {
    let mut sim = Sim::new();
    for i in 0..1000u32 {
        sim.pass(u64::from(i) + 1, &[i]);
        if sim.atlas.entries.len() <= i as usize {
            return i as usize;
        }
    }
    panic!("the atlas never filled");
}

#[test]
fn a_full_atlas_never_relabels_a_string_drawn_earlier_in_the_same_pass() {
    let k = capacity();
    assert!(k >= 4, "the atlas holds {k} strings");
    let mut sim = Sim::new();
    // frame 1 fills the atlas exactly
    let first: Vec<u32> = (0..k as u32).collect();
    let quads = sim.pass(1, &first);
    assert_eq!(quads.len(), k);
    assert_eq!(sim.mislabeled(&first, &quads), Vec::<String>::new());
    // frame 2 asks for k + 1 new strings in one pass
    let second: Vec<u32> = (100..100 + k as u32 + 1).collect();
    let quads = sim.pass(2, &second);
    let wrong = sim.mislabeled(&second, &quads);
    assert!(
        wrong.is_empty(),
        "quads of the pass read cells written later in it:\n{}",
        wrong.join("\n")
    );
    // the current frame alone overfills the atlas: every string of frame 1 gave up its cell, the k strings asked
    // first are drawn and the last is left out of the frame (nothing drawn this frame is evicted, nothing reset)
    let c = sim.atlas.counts;
    assert_eq!(quads.len(), k, "k of the k + 1 labels are drawn");
    assert_eq!((c.evictions, c.unplaced, c.atlas_resets), (k as u64, 1, 0));
    // the same frame again keeps the same k strings where they are: no upload but the left-out string's retry
    let bytes = c.uploaded_bytes;
    let quads = sim.pass(3, &second);
    assert_eq!(quads.len(), k);
    assert_eq!(sim.mislabeled(&second, &quads), Vec::<String>::new());
    let c = sim.atlas.counts;
    assert_eq!((c.evictions, c.unplaced, c.atlas_resets), (k as u64, 2, 0));
    assert_eq!(c.uploaded_bytes, bytes, "no string moved");
}

#[test]
fn a_full_atlas_frees_the_oldest_string_not_drawn_this_frame() {
    let k = capacity();
    let mut sim = Sim::new();
    // one string a frame: s0 is the oldest, s1 the next
    for i in 0..k as u32 {
        sim.pass(u64::from(i) + 1, &[i]);
    }
    let before = sim.atlas.counts;
    // this frame draws s0 again and one new string: s1 gives up its cell, s0 (drawn this frame) keeps its own
    let now = [0, 500];
    let quads = sim.pass(k as u64 + 1, &now);
    assert_eq!(quads.len(), 2);
    assert_eq!(sim.mislabeled(&now, &quads), Vec::<String>::new());
    let c = sim.atlas.counts;
    assert_eq!(c.evictions - before.evictions, 1, "one string freed");
    assert_eq!(c.atlas_resets, 0);
    assert_eq!(
        c.rasterized - before.rasterized,
        1,
        "s0 was not drawn again"
    );
    let held = |n: u32| sim.atlas.entries.keys().any(|key| key.0 == format!("s{n}"));
    assert!(
        held(0) && held(500) && !held(1),
        "s1, the oldest not drawn, is the one freed"
    );
    assert!((2..k as u32).all(held), "the rest stay");
}

#[test]
fn a_string_wider_than_the_atlas_is_left_out_without_freeing_anything() {
    let mut sim = Sim::new();
    sim.pass(1, &[0, 1]);
    let labels = [Label::new("wide", [0.0, 0.0])];
    let quads = sim.atlas.quads(
        &labels,
        1.0,
        Some(2.0),
        &mut |_, _, _| {
            Some(Mask {
                width: SIDE,
                height: H,
                baseline: 8.0,
                coverage: vec![9; (SIDE * H) as usize],
            })
        },
        &mut |_, _| panic!("nothing to upload"),
    );
    assert!(quads.is_empty());
    let c = sim.atlas.counts;
    assert_eq!((c.evictions, c.unplaced, c.atlas_resets), (0, 1, 0));
    assert_eq!(sim.atlas.entries.len(), 2, "the strings already there stay");
}

#[test]
fn an_atlas_with_no_string_left_to_free_starts_again_from_empty() {
    let mut sim = Sim::new();
    // cells taken outside the entries (as a lost id would): nothing to evict, so the full atlas is reset
    while sim
        .atlas
        .alloc
        .allocate(etagere::size2(W as i32 + 1, H as i32 + 1))
        .is_some()
    {}
    let quads = sim.pass(1, &[7]);
    assert_eq!(quads.len(), 1);
    assert_eq!(sim.mislabeled(&[7], &quads), Vec::<String>::new());
    let c = sim.atlas.counts;
    assert_eq!((c.evictions, c.unplaced, c.atlas_resets), (0, 0, 1));
}

#[test]
fn two_draws_with_one_frame_time_are_one_frame() {
    let k = capacity();
    let mut sim = Sim::new();
    let first: Vec<u32> = (0..k as u32).collect();
    sim.pass(1, &first);
    // a second draw of the same frame (one encoder, one submit) must not free what the first drew
    let quads = sim.pass(1, &[900]);
    assert!(
        quads.is_empty(),
        "left out, not drawn over a string of this frame"
    );
    let c = sim.atlas.counts;
    assert_eq!((c.evictions, c.unplaced), (0, 1));
    // the next frame may
    let quads = sim.pass(2, &[900]);
    assert_eq!(quads.len(), 1);
    assert_eq!(sim.atlas.counts.evictions, 1);
}
