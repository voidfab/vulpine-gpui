use super::*;

/// A small deterministic generator (no dependency): xorshift.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// A million samples of a noisy wave with planted spikes up and down; the spikes' indices.
fn million() -> (Stream, Vec<usize>) {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let n = 1_000_000;
    let mut s = Stream::with_capacity(n);
    let mut spikes = Vec::new();
    for i in 0..n {
        let mut y = (i as f32 * 0.001).sin() * 10.0 + rng.unit();
        // A spike every 61,000 samples, up then down: further apart than any bucket the tests cut.
        if i % 61_000 == 1_234 {
            y += if spikes.len() % 2 == 0 { 400.0 } else { -400.0 };
            spikes.push(i);
        }
        assert!(s.push(i as f64 * 0.5, y));
    }
    (s, spikes)
}

#[test]
fn decimate_keeps_every_min_and_max_of_a_million_samples_at_two_px_a_bucket() {
    let (s, spikes) = million();
    assert!(spikes.len() >= 5, "the series has spikes to keep");
    let x = s.x_range().unwrap();
    for width in [800.0_f32, 333.0, 2.0] {
        let out = s.decimate_px(x, width, 2.0);
        let buckets = s.buckets(x, (width / 2.0).ceil() as usize);
        assert!(out.len() <= buckets.len() * 2);
        let mut at = 0;
        for (a, b) in buckets {
            let Some(want) = s.scan(a, b) else { continue };
            let (lo, hi) = (s.get(want.min).unwrap(), s.get(want.max).unwrap());
            // The bucket's two points, in x order, are its true min and max.
            let got: Vec<_> = out[at..]
                .iter()
                .take(if want.min == want.max { 1 } else { 2 })
                .copied()
                .collect();
            assert!(
                got.contains(&lo) && got.contains(&hi),
                "width {width}, bucket {a}..{b}"
            );
            at += got.len();
        }
        assert_eq!(at, out.len());
        if width >= 300.0 {
            for &i in &spikes {
                assert!(
                    out.contains(&s.get(i).unwrap()),
                    "spike {i} kept at {width} px"
                );
            }
        }
        assert!(out.windows(2).all(|w| w[0].0 <= w[1].0), "x order");
    }
}

#[test]
fn every_zoom_keeps_the_peaks_inside_it() {
    let (s, spikes) = million();
    let (lo, hi) = s.x_range().unwrap();
    let mut rng = Rng(7);
    for _ in 0..40 {
        let a = lo + (hi - lo) * f64::from(rng.unit());
        let b = a + (hi - a) * f64::from(rng.unit());
        let out = s.decimate_px((a, b), 640.0, 2.0);
        for &i in &spikes {
            let p = s.get(i).unwrap();
            if p.0 >= a && p.0 <= b {
                assert!(out.contains(&p), "spike {i} in {a}..{b}");
            }
        }
    }
}

#[test]
fn the_pyramid_agrees_with_a_full_scan_on_any_range() {
    let mut s = Stream::new();
    let mut rng = Rng(42);
    for i in 0..10_000 {
        s.push(f64::from(i), rng.unit() * 100.0);
    }
    assert_eq!(
        s.levels(),
        8,
        "10,000 / 64 = 156 blocks: levels of 156, 78, 39, 19, 9, 4, 2, 1"
    );
    for _ in 0..500 {
        let a = (rng.next() % 10_000) as usize;
        let b = a + (rng.next() % (10_001 - a as u64)) as usize;
        assert_eq!(s.extent(a, b), s.scan(a, b), "{a}..{b}");
    }
    assert_eq!(s.extent(5, 5), None);
}

#[test]
fn a_range_query_reads_whole_blocks_not_every_sample() {
    let (s, _) = million();
    assert_eq!(s.levels(), 14);
    // Whole blocks plus the two ragged ends, far under the range's 999,997 samples.
    let (extent, reads) = s.walk(3, 1_000_000);
    assert_eq!(extent, s.scan(3, 1_000_000));
    assert!(reads < 200, "{reads} reads");
}

#[test]
fn x_never_goes_back_and_non_numbers_are_refused() {
    let mut s = Stream::new();
    assert!(s.push(1.0, 1.0));
    assert!(s.push(1.0, 2.0), "an equal x is kept");
    assert!(!s.push(0.5, 1.0));
    assert!(!s.push(2.0, f32::NAN));
    assert!(!s.push(f64::INFINITY, 1.0));
    assert_eq!(s.len(), 2);
    assert_eq!(s.y_range(), Some((1.0, 2.0)));
}

#[test]
fn an_empty_or_broken_range_decimates_to_nothing() {
    let mut s = Stream::new();
    assert!(s.decimate((0.0, 1.0), 10).is_empty());
    s.push(0.0, 1.0);
    assert!(s.decimate((1.0, 0.0), 10).is_empty());
    assert!(s.decimate((0.0, f64::NAN), 10).is_empty());
    assert_eq!(s.decimate((0.0, 0.0), 4), vec![(0.0, 1.0)]);
}

#[test]
fn a_series_is_a_plot_line_offset_from_the_range_start() {
    let mut s = Stream::new();
    for i in 0..100 {
        s.push(1.0e9 + f64::from(i), i as f32);
    }
    let line = s.series((1.0e9, 1.0e9 + 99.0), 20.0, gpui::Rgba::default(), 1.0);
    assert_eq!(line.points.first(), Some(&(0.0, 0.0)));
    assert_eq!(line.points.last(), Some(&(99.0, 99.0)));
}

/// Run by name, release: `cargo test --release -p vulpine-gpui-components --lib stream_bench -- --ignored --nocapture`.
#[test]
#[ignore = "a bench, run by name"]
fn stream_bench() {
    use std::time::Instant;
    let (s, _) = million();
    let x = s.x_range().unwrap();
    let rounds = 200;
    let times = |f: &dyn Fn() -> usize| {
        let mut ms: Vec<f64> = (0..rounds)
            .map(|_| {
                let t = Instant::now();
                std::hint::black_box(f());
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        ms.sort_by(f64::total_cmp);
        (ms[rounds / 2], ms[rounds * 95 / 100])
    };
    let pyramid = times(&|| s.decimate_px(x, 800.0, 2.0).len());
    let naive = times(&|| {
        s.buckets(x, 400)
            .into_iter()
            .filter_map(|(a, b)| s.scan(a, b))
            .count()
    });
    let push = {
        let t = Instant::now();
        let _ = million();
        t.elapsed().as_secs_f64() * 1e3
    };
    println!(
        "stream_bench: samples 1000000, buckets 400, rounds {rounds}; pyramid p50 {:.3} ms p95 {:.3} ms; full scan p50 {:.3} ms p95 {:.3} ms; build (generate + push) {push:.1} ms; levels {}",
        pyramid.0, pyramid.1, naive.0, naive.1, s.levels()
    );
}
