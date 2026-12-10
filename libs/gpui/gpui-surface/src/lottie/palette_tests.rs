//! The palette remap on a two-fill Lottie we author (tests/fixtures/two-fill.json).

use super::*;

const TWO_FILL: &[u8] = include_bytes!("../../tests/fixtures/two-fill.json");

fn doc() -> Value {
    parse(TWO_FILL, MAX_BYTES).expect("the fixture is a Lottie")
}

const DOT: Rgb = [0.2, 0.4, 0.9];
const GROUND: Rgb = [0.95, 0.6, 0.2];

#[test]
fn recolour_returns_two_and_colours_equal_the_tokens() {
    let mut doc = doc();
    assert_eq!(colours(&doc), vec![DOT, GROUND]);
    let tones: [Rgb; 2] = [[0.1, 0.8, 0.5], [0.9, 0.9, 0.95]];
    let map = from_tokens(&doc, &tones);
    assert_eq!(map, vec![(DOT, tones[0]), (GROUND, tones[1])]);
    assert_eq!(recolour(&mut doc, &map), 2);
    assert_eq!(colours(&doc), tones.to_vec());
}

/// A document of `n` fills, each its own colour.
fn many_fills(n: usize) -> Value {
    let shapes: Vec<Value> = (0..n)
        .map(|i| {
            let c = [
                (i % 256) as f64 / 255.0,
                ((i / 256) % 256) as f64 / 255.0,
                ((i / 65_536) % 256) as f64 / 255.0,
            ];
            serde_json::json!({"ty": "fl", "c": {"a": 0, "k": [c[0], c[1], c[2], 1]}})
        })
        .collect();
    serde_json::json!({"v": "5.7.4", "fr": 30, "ip": 0, "op": 30, "w": 8, "h": 8,
        "layers": [{"ty": 4, "shapes": shapes}]})
}

#[test]
fn a_document_of_many_colours_is_capped_and_walked_once() {
    let mut doc = many_fills(40_000);
    let found = colours(&doc);
    assert_eq!(found.len(), MAX_COLOURS, "capped, not one entry per fill");
    let white = [1.0, 1.0, 1.0];
    let map: Vec<(Rgb, Rgb)> = found.iter().map(|c| (*c, white)).collect();
    // every fill whose colour is in the map is rewritten by a hash lookup, not a scan of the map
    assert_eq!(recolour(&mut doc, &map), MAX_COLOURS);
    let start = std::time::Instant::now();
    let all: Vec<(Rgb, Rgb)> = (0..40_000)
        .map(|i| {
            let c = [
                (i % 256) as f32 / 255.0,
                ((i / 256) % 256) as f32 / 255.0,
                ((i / 65_536) % 256) as f32 / 255.0,
            ];
            (c, white)
        })
        .collect();
    let mut doc = many_fills(40_000);
    assert_eq!(recolour(&mut doc, &all), 40_000);
    assert!(start.elapsed().as_secs_f64() < 5.0, "{:?}", start.elapsed());
}

#[test]
fn tones_wrap_by_index() {
    let doc = doc();
    let one: [Rgb; 1] = [[0.5, 0.5, 0.5]];
    let map = from_tokens(&doc, &one);
    assert_eq!(map, vec![(DOT, one[0]), (GROUND, one[0])]);
    assert!(from_tokens(&doc, &[]).is_empty());
}

#[test]
fn a_recolour_is_lossless_and_resettable() {
    let mut kept = Recoloured::new(doc()).expect("a Lottie");
    assert_eq!(kept.set_tones(&[[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]]), 2);
    assert_eq!(
        colours(&kept.document()),
        vec![[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]]
    );
    assert_eq!(kept.original(), &doc(), "the original stays");
    kept.reset();
    assert_eq!(kept.document(), doc());
}

#[test]
fn animated_gradient_and_solid_colours_are_walked() {
    let mut doc: Value = serde_json::json!({
        "v": "5.7.4", "fr": 30, "ip": 0, "op": 30, "w": 10, "h": 10,
        "layers": [
            {"ty": 1, "sc": "#ff0000", "ip": 0, "op": 30},
            {"ty": 4, "shapes": [
                {"ty": "st", "c": {"a": 1, "k": [
                    {"t": 0, "s": [0, 1, 0, 1], "e": [0, 0, 1, 1]},
                    {"t": 30, "s": [0, 0, 1, 1]}
                ]}},
                {"ty": "gf", "g": {"p": 2, "k": {"a": 0, "k": [0, 1, 1, 0, 1, 0, 1, 1, 0, 1, 1, 0.5]}}}
            ]}
        ]
    });
    assert_eq!(
        colours(&doc),
        vec![
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 1.0]
        ]
    );
    let white = [1.0, 1.0, 1.0];
    let map: Vec<(Rgb, Rgb)> = colours(&doc).into_iter().map(|c| (c, white)).collect();
    // the solid, three keyframe values, two gradient stops
    assert_eq!(recolour(&mut doc, &map), 6);
    assert_eq!(colours(&doc), vec![white]);
    assert_eq!(doc["layers"][0]["sc"], "#ffffff");
    // the gradient's alpha stops stay
    assert_eq!(doc["layers"][1]["shapes"][1]["g"]["k"]["k"][8], 0);
    assert_eq!(doc["layers"][1]["shapes"][1]["g"]["k"]["k"][11], 0.5);
}

#[test]
fn validate_refuses_what_is_not_a_lottie() {
    assert!(matches!(
        parse(b"[1, 2]", MAX_BYTES),
        Err(PaletteError::NotLottie(_))
    ));
    assert!(matches!(
        parse(b"{\"v\": \"5\"}", MAX_BYTES),
        Err(PaletteError::NotLottie(_))
    ));
    assert!(matches!(
        parse(b"{\"v\": \"5\", \"layers\": []}", MAX_BYTES),
        Err(PaletteError::NotLottie(_))
    ));
    assert!(parse(b"{\"v\": \"5\", \"layers\": [], \"fr\": 30}", MAX_BYTES).is_ok());
    assert!(matches!(
        parse(b"nope", MAX_BYTES),
        Err(PaletteError::NotJson(_))
    ));
    assert_eq!(parse(TWO_FILL, 16), Err(PaletteError::TooLarge(16)));
}
