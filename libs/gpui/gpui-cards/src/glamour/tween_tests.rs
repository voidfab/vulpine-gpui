use super::{decimals, unsigned_zero, value_between, value_tween, Word};

fn plain(v: f64) -> String {
    format!("{v}")
}

/// Every word of a move from `a` to `b` in `steps` even steps of `t`, both ends included.
fn run(
    a: Option<f64>,
    b: Option<f64>,
    steps: usize,
    format: impl Fn(f64) -> String + Copy,
) -> Vec<Word> {
    (0..=steps)
        .map(|n| value_tween(a, b, n as f32 / steps as f32, format))
        .collect()
}

#[test]
fn a_values_precision_is_the_fewest_decimals_that_write_it() {
    assert_eq!(decimals(7.0), 0);
    assert_eq!(decimals(6100.0), 0);
    assert_eq!(decimals(72.5), 1);
    assert_eq!(decimals(0.65), 2);
    assert_eq!(decimals(1.48), 2);
    assert_eq!(decimals(-0.02), 2);
    assert_eq!(decimals(f64::NAN), 0);
    assert_eq!(decimals(1.0 / 3.0), super::MAX_DECIMALS);
}

#[test]
fn both_ends_are_the_values_own_words() {
    let words = run(Some(68.25), Some(72.5), 8, |v| format!("{v:.1}°F"));
    assert_eq!(
        words[0].text, "68.2°F",
        "t 0: the old value as its formatter writes it"
    );
    assert_eq!(words[8].text, "72.5°F");
    assert!(words.iter().all(|w| w.alpha == 1.0));
}

#[test]
fn integers_count_through_integers() {
    for w in run(Some(6100.0), Some(7200.0), 54, plain) {
        assert!(!w.text.contains('.'), "{} is not an integer", w.text);
    }
    assert_eq!(
        value_tween(Some(6100.0), Some(7200.0), 0.5, plain).text,
        "6650"
    );
}

#[test]
fn a_tenth_keeps_its_one_decimal_and_its_unit() {
    let f = |v: f64| format!("{v}°F");
    assert_eq!(value_tween(Some(68.0), Some(72.5), 0.5, f).text, "70.3°F");
    for w in run(Some(68.0), Some(72.5), 54, f) {
        let figures = w.text.strip_suffix("°F").expect("the unit stays");
        let decimals = figures.split('.').nth(1).map_or(0, str::len);
        assert!(decimals <= 1, "{} has more than one decimal", w.text);
    }
}

#[test]
fn a_percentage_keeps_its_sign() {
    let f = |v: f64| format!("{v}%");
    assert_eq!(
        value_tween(Some(40.0), Some(61.0), 0.5, f).text,
        "51%",
        "half way, rounded to a whole percent"
    );
    assert!(run(Some(40.0), Some(61.0), 20, f)
        .iter()
        .all(|w| w.text.ends_with('%')));
}

#[test]
fn counting_runs_one_way() {
    let values: Vec<f64> = run(Some(0.65), Some(2.35), 54, plain)
        .iter()
        .map(|w| w.text.parse().unwrap())
        .collect();
    assert!(values.windows(2).all(|p| p[0] <= p[1]), "{values:?}");
    let down: Vec<f64> = run(Some(12.0), Some(-3.0), 54, plain)
        .iter()
        .map(|w| w.text.parse().unwrap())
        .collect();
    assert!(down.windows(2).all(|p| p[0] >= p[1]), "{down:?}");
}

#[test]
fn a_sign_change_passes_a_plain_zero() {
    let words = run(Some(-2.0), Some(2.0), 40, plain);
    assert!(words.iter().any(|w| w.text == "0"), "it passes zero");
    assert!(
        words.iter().all(|w| w.text != "-0"),
        "never a negative zero"
    );
    assert_eq!(value_tween(Some(-0.02), Some(0.06), 0.25, plain).text, "0");
}

#[test]
fn a_value_that_is_not_a_number_changes_at_the_end() {
    let f = |v: f64| {
        if v.is_finite() {
            format!("{v}")
        } else {
            "–".into()
        }
    };
    assert_eq!(value_tween(Some(f64::NAN), Some(5.0), 0.0, f).text, "–");
    assert_eq!(value_tween(Some(f64::NAN), Some(5.0), 0.99, f).text, "–");
    assert_eq!(value_tween(Some(f64::NAN), Some(5.0), 1.0, f).text, "5");
    assert_eq!(
        value_tween(Some(5.0), Some(f64::INFINITY), 0.5, f).text,
        "5"
    );
    assert_eq!(value_tween(Some(5.0), Some(f64::NAN), 1.0, f).text, "–");
}

#[test]
fn a_value_that_appears_fades_in_and_one_that_goes_fades_out() {
    let w = value_tween(None, Some(8000.0), 0.25, plain);
    assert_eq!(
        (w.text.as_str(), w.alpha),
        ("8000", 0.25),
        "the new word, fading in"
    );
    let w = value_tween(Some(8000.0), None, 0.25, plain);
    assert_eq!(
        (w.text.as_str(), w.alpha),
        ("8000", 0.75),
        "the old word, fading out"
    );
    assert_eq!(
        value_tween(Some(8000.0), None, 1.0, plain).alpha,
        0.0,
        "gone at the end"
    );
    assert_eq!(
        value_tween(None, None, 0.5, plain),
        Word {
            text: String::new(),
            alpha: 0.0
        }
    );
}

#[test]
fn t_outside_the_move_is_held_to_its_ends() {
    assert_eq!(value_tween(Some(1.0), Some(9.0), -1.0, plain).text, "1");
    assert_eq!(value_tween(Some(1.0), Some(9.0), 2.0, plain).text, "9");
    assert_eq!(
        value_tween(Some(1.0), Some(9.0), f32::NAN, plain).text,
        "9",
        "a broken clock lands on the new value"
    );
}

#[test]
fn values_too_far_apart_to_mix_take_an_end_never_nan() {
    let v = value_between(-f64::MAX, f64::MAX, 0.5);
    assert!(v.is_finite(), "{v}");
    let v = value_between(f64::MAX, f64::MAX / 2.0, 0.25);
    assert!(v.is_finite(), "{v}");
    let v = value_between(1e303, 0.5, 0.5);
    assert!(v.is_finite(), "rounding 1e303 to a tenth: {v}");
    for k in 0..=10 {
        let w = value_tween(Some(-f64::MAX), Some(f64::MAX), k as f32 / 10.0, plain);
        assert!(
            !w.text.contains("NaN") && !w.text.contains("inf"),
            "{}",
            w.text
        );
    }
}

#[test]
fn a_formatter_coarser_than_the_values_holds_its_word() {
    let whole = |v: f64| format!("{v:.0}");
    let words = run(Some(72.0), Some(72.5), 54, whole);
    assert!(
        words.iter().all(|w| w.text == words[54].text),
        "one word: {words:?}"
    );
    let kilo = |v: f64| format!("{:.1}k", v / 1000.0);
    assert!(run(Some(72.0), Some(72.5), 54, kilo)
        .iter()
        .all(|w| w.text == "0.1k"));
    let counted: Vec<i64> = run(Some(70.0), Some(75.0), 54, whole)
        .iter()
        .map(|w| w.text.parse().unwrap())
        .collect();
    assert!(counted.windows(2).all(|p| p[0] <= p[1]), "{counted:?}");
    assert_eq!(counted[54], 75);
}

#[test]
fn a_negative_zero_loses_its_sign_once_formatted() {
    let tenth_k = |v: f64| format!("{v:.1}k");
    for w in run(Some(-0.04), Some(0.04), 20, tenth_k) {
        assert_eq!(w.text, "0.0k", "never -0.0k");
    }
    let minus = |v: f64| format!("\u{2212}{:.1}", v.abs());
    assert_eq!(
        value_tween(Some(-0.01), Some(-0.02), 0.0, minus).text,
        "0.0"
    );
    assert_eq!(unsigned_zero("\u{2212}$0".into()), "$0");
    assert_eq!(unsigned_zero("-0.5".into()), "-0.5");
    assert_eq!(unsigned_zero("-inf".into()), "-inf");
    assert_eq!(unsigned_zero("–".into()), "–");
}

#[test]
fn a_readout_can_count_tenths_to_a_whole_target_and_format_once_at_rest() {
    struct Tenths;
    impl super::ValueFormatter for Tenths {
        fn format(&self, v: f64) -> String {
            format!("{v:.1}°")
        }
        fn precision(&self, _: f64) -> u32 {
            1
        }
    }
    assert_eq!(value_tween(Some(7.), Some(8.), 0.5, Tenths).text, "7.5°");
    let calls = std::cell::Cell::new(0);
    let write = |v| {
        calls.set(calls.get() + 1);
        plain(v)
    };
    assert_eq!(value_tween(Some(7.), Some(8.), 1., write).text, "8");
    assert_eq!(calls.get(), 1);
}
