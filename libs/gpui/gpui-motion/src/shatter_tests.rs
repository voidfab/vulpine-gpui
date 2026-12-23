use super::*;

const SIZE: (f32, f32) = (320.0, 200.0);
const CYAN: [f32; 4] = [0.3, 0.85, 1.0, 1.0];
const FOX: [f32; 4] = [1.0, 0.48, 0.1, 1.0];

fn page_a() -> Vec<InkBox> {
    vec![
        InkBox {
            x: 10.0,
            y: 10.0,
            w: 300.0,
            h: 30.0,
            rgba: CYAN,
            kind: InkStyle::Stroke(1.0),
        },
        InkBox {
            x: 10.0,
            y: 60.0,
            w: 140.0,
            h: 120.0,
            rgba: FOX,
            kind: InkStyle::Stroke(1.0),
        },
        InkBox {
            x: 30.0,
            y: 80.0,
            w: 100.0,
            h: 8.0,
            rgba: CYAN,
            kind: InkStyle::Fill(1.0),
        },
    ]
}

fn page_b() -> Vec<InkBox> {
    vec![
        InkBox {
            x: 170.0,
            y: 60.0,
            w: 140.0,
            h: 120.0,
            rgba: CYAN,
            kind: InkStyle::Stroke(1.0),
        },
        InkBox {
            x: 190.0,
            y: 150.0,
            w: 100.0,
            h: 14.0,
            rgba: FOX,
            kind: InkStyle::Fill(1.0),
        },
    ]
}

/// A headless frame: each particle a square of its size, lighter-wins, as 8-bit RGB.
fn raster(particles: &[Shard]) -> Vec<u8> {
    let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
    let mut buf = vec![0u8; w * h * 3];
    for p in particles {
        let side = p.size.round().max(1.0) as i32;
        for dy in 0..side {
            for dx in 0..side {
                let (x, y) = (p.x.floor() as i32 + dx, p.y.floor() as i32 + dy);
                if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
                    continue;
                }
                let i = (y as usize * w + x as usize) * 3;
                for c in 0..3 {
                    let v = (p.rgba[c] * p.rgba[3] * 255.0).round().clamp(0.0, 255.0) as u8;
                    buf[i + c] = buf[i + c].max(v);
                }
            }
        }
    }
    buf
}

fn grains_frame(grains: &[Fleck]) -> Vec<u8> {
    let ps: Vec<Shard> = grains.iter().map(at_rest).collect();
    raster(&ps)
}

/// The share of pixels that differ by more than a small step in any channel.
fn differ(a: &[u8], b: &[u8]) -> f32 {
    let px = a.len() / 3;
    let off = (0..px)
        .filter(|i| (0..3).any(|c| a[i * 3 + c].abs_diff(b[i * 3 + c]) > 8))
        .count();
    off as f32 / px as f32
}

fn frame(shatter: &Shatter, p: f32) -> Vec<u8> {
    let mut out = Vec::new();
    shatter.particles(p, &mut out);
    raster(&out)
}

#[test]
fn a_shatter_starts_as_the_first_page_and_lands_as_the_next() {
    let a = sample_inks(&page_a(), 3.0, MAX_GRAINS);
    let b = sample_inks(&page_b(), 3.0, MAX_GRAINS);
    let shatter = Shatter::new(&a, &b, SIZE, 11);
    let (ref_a, ref_b) = (grains_frame(&a), grains_frame(&b));
    let start = frame(&shatter, 0.0);
    let mid = frame(&shatter, 0.5);
    let end = frame(&shatter, 1.0);
    assert_eq!(differ(&start, &ref_a), 0.0, "t=0 is page A");
    assert_eq!(differ(&end, &ref_b), 0.0, "t=1 is page B");
    let lit = |f: &[u8]| f.chunks(3).filter(|p| p.iter().any(|v| *v > 8)).count() as f32;
    let scale = lit(&ref_a).max(lit(&ref_b)) / (SIZE.0 * SIZE.1);
    assert!(
        differ(&mid, &ref_a) > scale * 0.5,
        "mid differs from page A"
    );
    assert!(
        differ(&mid, &ref_b) > scale * 0.5,
        "mid differs from page B"
    );
}

#[test]
fn a_shatter_is_a_pure_function_of_progress_and_seed() {
    let a = sample_inks(&page_a(), 3.0, MAX_GRAINS);
    let b = sample_inks(&page_b(), 3.0, MAX_GRAINS);
    let one = Shatter::new(&a, &b, SIZE, 3);
    let two = Shatter::new(&a, &b, SIZE, 3);
    assert_eq!(frame(&one, 0.37), frame(&two, 0.37));
    let (mut early, mut late) = (Vec::new(), Vec::new());
    one.particles(0.6, &mut early);
    one.particles(0.2, &mut late);
    one.particles(0.6, &mut late);
    assert_eq!(early, late, "scrubbing back and forth retraces");
}

#[test]
fn grains_fly_out_hot_and_stay_on_the_page_mostly() {
    let a = sample_inks(&page_a(), 3.0, MAX_GRAINS);
    let b = sample_inks(&page_b(), 3.0, MAX_GRAINS);
    let shatter = Shatter::new(&a, &b, SIZE, 5);
    let mut out = Vec::new();
    shatter.particles(0.5, &mut out);
    let bigger = out.iter().filter(|p| p.size > 1.5).count();
    assert!(bigger * 2 > out.len(), "most grains glow bigger mid-flight");
    let r = 0.5 * (SIZE.0.powi(2) + SIZE.1.powi(2)).sqrt();
    let far = out
        .iter()
        .filter(|p| ((p.x - 160.0).powi(2) + (p.y - 100.0).powi(2)).sqrt() > 1.6 * r)
        .count();
    assert_eq!(far, 0, "no grain leaves past the lift's reach");
}

#[test]
fn samples_respect_the_cap_and_land_on_ink() {
    let grains = sample_inks(&page_a(), 1.0, 500);
    assert_eq!(grains.len(), 500);
    for g in &grains {
        let on = page_a().iter().any(|i| {
            g.x >= i.x - 0.01
                && g.x <= i.x + i.w + 0.01
                && g.y >= i.y - 0.01
                && g.y <= i.y + i.h + 0.01
        });
        assert!(on, "a grain at {}, {} sits on an ink", g.x, g.y);
    }
}

#[test]
fn pixels_sample_into_grains_off_the_ground() {
    let (w, h) = (64u32, 32u32);
    let mut px = vec![0u8; (w * h * 4) as usize];
    for y in 8..24 {
        for x in 16..48 {
            let i = ((y * w + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&[255, 120, 20, 255]);
        }
    }
    let grains = sample_rgba(&px, w, h, 4, [0, 0, 0], 10_000);
    assert_eq!(grains.len(), 4 * 8, "one grain per 4 px over the lit box");
    assert!(grains.iter().all(|g| g.x >= 16.0 && g.y >= 8.0));
}

#[test]
fn a_blank_side_bursts_or_gathers_unlit() {
    let a = sample_inks(&page_a(), 3.0, MAX_GRAINS);
    let gone = Shatter::new(&a, &[], SIZE, 1);
    let mut out = Vec::new();
    gone.particles(1.0, &mut out);
    assert!(out.iter().all(|p| p.rgba[3] == 0.0));
    assert!(Shatter::new(&[], &[], SIZE, 1).is_empty());
}

#[test]
fn blocks_average_their_cells() {
    let grains = [
        Fleck {
            x: 1.0,
            y: 1.0,
            rgba: [1.0, 0.0, 0.0, 1.0],
        },
        Fleck {
            x: 2.0,
            y: 2.0,
            rgba: [0.0, 0.0, 1.0, 1.0],
        },
        Fleck {
            x: 30.0,
            y: 2.0,
            rgba: [0.0, 1.0, 0.0, 1.0],
        },
    ];
    let mut out = Vec::new();
    blocks(&grains, (40.0, 10.0), 10.0, 2.0, &mut out);
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].rgba, [0.5, 0.0, 0.5, 1.0]);
    assert_eq!(out[1].x, 30.0);
    assert_eq!(out[1].rgba[3], 0.5);
}

/// A frame's pixels: ground everywhere, a 1 px stroke (a letter's stem) and a filled box, at 2 px per picture unit with
/// the picture's corner at (10, 6) px.
fn text_frame() -> (Vec<u8>, u32, u32) {
    let (w, h) = (110u32, 70u32);
    let mut px = vec![0u8; (w * h * 4) as usize];
    for p in px.as_chunks_mut::<4>().0 {
        p.copy_from_slice(&[4, 5, 9, 255]);
    }
    let mut put = |x: u32, y: u32, c: [u8; 4]| {
        let i = ((y * w + x) * 4) as usize;
        px[i..i + 4].copy_from_slice(&c);
    };
    for y in 10..40 {
        put(20, y, [230, 240, 255, 255]);
    }
    for y in 30..50 {
        for x in 60..90 {
            put(x, y, [255, 120, 30, 255]);
        }
    }
    (px, w, h)
}

const REGION: Region = Region {
    x: 10.0,
    y: 6.0,
    w: 100.0,
    h: 60.0,
    scale: 2.0,
};

#[test]
fn cells_carry_a_thin_strokes_light_in_picture_units() {
    let (px, w, h) = text_frame();
    let grains = sample_rgba_cells(&px, w, h, REGION, 3.0, [4, 5, 9], 10_000);
    // the stem at x = 20 px is (20 - 10) / 2 = 5 units in: every grain on it sits in the cell column 3..6
    let stem: Vec<&Fleck> = grains.iter().filter(|g| g.x < 10.0).collect();
    assert!(!stem.is_empty(), "a 1 px stroke still makes grains");
    for g in &stem {
        assert!((3.0..6.0).contains(&g.x), "a stem grain at x {}", g.x);
        assert!(
            g.rgba[0] > 0.85 && g.rgba[2] > 0.95,
            "the stroke's own light"
        );
        assert!(
            g.rgba[3] > 0.0 && g.rgba[3] < 1.0,
            "a partly covered cell is partly lit"
        );
    }
    // a cell wholly inside the fill is the fill's color, fully lit
    let full = grains
        .iter()
        .find(|g| g.x > 27.0 && g.x < 37.0 && g.y > 15.0 && g.y < 20.0)
        .expect("a grain inside the box");
    assert_eq!(full.rgba[3], 1.0);
    assert!((full.rgba[1] - 120.0 / 255.0).abs() < 1e-3);
    // nothing on the ground
    assert!(grains.iter().all(|g| g.x < 10.0 || g.x > 24.0));
}

#[test]
fn a_full_frame_thins_to_the_cap_without_stripes() {
    let (w, h) = (300u32, 300u32);
    let px = vec![200u8; (w * h * 4) as usize];
    let region = Region {
        x: 0.0,
        y: 0.0,
        w: 300.0,
        h: 300.0,
        scale: 1.0,
    };
    let grains = sample_rgba_cells(&px, w, h, region, 3.0, [0, 0, 0], 2_000);
    assert_eq!(grains.len(), 2_000);
    // every column of 3-unit cells keeps some grains: no column dropped whole, as a stride would
    let mut cols = [0usize; 100];
    for g in &grains {
        cols[(g.x / 3.0) as usize] += 1;
    }
    assert!(cols.iter().all(|&c| c > 4), "columns {:?}", &cols[..12]);
}

#[test]
fn departed_grains_leave_the_resting_ones_to_the_page() {
    let a = sample_inks(&page_a(), 3.0, MAX_GRAINS);
    let b = sample_inks(&page_b(), 3.0, MAX_GRAINS);
    let s = Shatter::new(&a, &b, SIZE, 3);
    let mut all = Vec::new();
    let mut gone = Vec::new();
    s.particles_departed(0.0, &mut gone);
    assert!(gone.is_empty(), "nothing has left at the start");
    s.particles_departed(0.1, &mut gone);
    s.particles(0.1, &mut all);
    assert!(!gone.is_empty() && gone.len() < all.len());
    s.particles_departed(1.0, &mut gone);
    s.particles(1.0, &mut all);
    assert_eq!(gone, all, "landed grains stay");
}
