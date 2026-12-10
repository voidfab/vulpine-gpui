use super::{RowCache, Stats};

/// One pass over `rows` (key, input), building each into its input's text.
fn pass(cache: &mut RowCache<u32, (u32, String), String>, rows: &[(u32, String)]) -> Vec<String> {
    cache.begin();
    let out = rows
        .iter()
        .map(|(k, words)| {
            cache
                .row(k, &(*k, words.clone()), |(k, w)| format!("{k}: {w}"))
                .clone()
        })
        .collect();
    cache.end();
    out
}

fn fixture(n: u32) -> Vec<(u32, String)> {
    (0..n).map(|k| (k, format!("event {k}"))).collect()
}

/// The first test: a warm repaint of a 10k-row fixture rebuilds only the changed rows.
#[test]
fn a_warm_pass_over_ten_thousand_rows_rebuilds_only_the_changed_row() {
    let mut cache = RowCache::new();
    let mut rows = fixture(10_000);
    let first = pass(&mut cache, &rows);
    assert_eq!(first[42], "42: event 42");
    assert_eq!(
        cache.take_stats(),
        Stats {
            built: 10_000,
            reused: 0,
            dropped: 0
        }
    );
    pass(&mut cache, &rows);
    assert_eq!(
        cache.take_stats(),
        Stats {
            built: 0,
            reused: 10_000,
            dropped: 0
        },
        "an unchanged pass builds nothing"
    );
    rows[7_000].1 = "event 7000, changed".into();
    let third = pass(&mut cache, &rows);
    assert_eq!(
        cache.take_stats(),
        Stats {
            built: 1,
            reused: 9_999,
            dropped: 0
        }
    );
    assert_eq!(
        third[7_000], "7000: event 7000, changed",
        "the changed row is drawn as it is now"
    );
}

#[test]
fn rows_no_longer_listed_are_dropped_and_new_ones_built() {
    let mut cache = RowCache::new();
    let rows = fixture(100);
    pass(&mut cache, &rows);
    cache.take_stats();
    // the log moved on: the oldest ten left, ten new ones came
    let moved: Vec<(u32, String)> = (10..110).map(|k| (k, format!("event {k}"))).collect();
    pass(&mut cache, &moved);
    assert_eq!(
        cache.take_stats(),
        Stats {
            built: 10,
            reused: 90,
            dropped: 10
        }
    );
    assert_eq!(
        cache.len(),
        100,
        "the cache holds what is listed and nothing else"
    );
    cache.clear();
    assert!(cache.is_empty());
}

#[test]
fn a_row_asked_twice_in_a_pass_is_built_once() {
    let mut cache: RowCache<&str, u8, u8> = RowCache::new();
    cache.begin();
    let mut builds = 0;
    for _ in 0..3 {
        cache.row(&"a", &1, |v| {
            builds += 1;
            *v
        });
    }
    assert_eq!(cache.end(), 0);
    assert_eq!(builds, 1);
    assert_eq!(
        cache.stats(),
        Stats {
            built: 1,
            reused: 2,
            dropped: 0
        }
    );
}
