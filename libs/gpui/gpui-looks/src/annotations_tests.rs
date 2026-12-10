//! The annotation parser: a fixture header into the expected sheet, show-if evaluation, malformed lines with clear
//! errors, and no change to the registry's looks.

use std::collections::HashMap;

use super::*;

const FIXTURE: &str = r#"// A look's header.
// @group glow "Glow"
// @group shape
// @choice mode "Mode" soft|hard|ring = soft
// @param intensity "Intensity" 0..2 step 0.05 = 0.8 @group glow
// @param radius "Radius (px)" 0.5..3 step 0.1 = 1 @group glow @showif mode != ring
// @param ring_width "Ring width" 1..16 step 1 = 4 @group shape @showif mode == ring @showif intensity >= 0.5
// @param gain "Gain" -1..1 step 0.25 = 0
@group(0) @binding(0) var<uniform> u: vec4f;
// a plain comment mentioning @param in prose is not an annotation
fn main() {}
"#;

fn n(v: f32) -> Value {
    Value::Num(v)
}

fn w(s: &str) -> Value {
    Value::Word(s.into())
}

#[test]
fn fixture_header_parses_into_params_groups_and_rules() {
    let sheet = parse(FIXTURE).expect("fixture parses");
    assert_eq!(
        sheet.groups,
        vec![
            ControlGroup {
                id: "glow".into(),
                label: "Glow".into()
            },
            ControlGroup {
                id: "shape".into(),
                label: "shape".into()
            },
        ]
    );
    assert_eq!(sheet.choices.len(), 1);
    assert_eq!(sheet.choices[0].options, vec!["soft", "hard", "ring"]);
    assert_eq!(sheet.choices[0].default, "soft");
    let keys: Vec<_> = sheet.params.iter().map(|p| p.key.as_str()).collect();
    assert_eq!(keys, ["intensity", "radius", "ring_width", "gain"]);
    let i = &sheet.params[0];
    assert_eq!(
        (i.label.as_str(), i.min, i.max, i.step, i.default),
        ("Intensity", 0.0, 2.0, 0.05, 0.8)
    );
    assert_eq!(i.group.as_deref(), Some("glow"));
    assert!(i.show_if.is_empty());
    assert_eq!(sheet.params[1].label, "Radius (px)");
    assert_eq!(
        sheet.params[1].show_if,
        vec![ShowIf {
            key: "mode".into(),
            op: ShowIfTest::Ne,
            value: w("ring")
        }]
    );
    assert_eq!(sheet.params[2].show_if.len(), 2);
    assert_eq!(
        sheet.params[2].show_if[1],
        ShowIf {
            key: "intensity".into(),
            op: ShowIfTest::Ge,
            value: n(0.5)
        }
    );
    assert_eq!(
        (sheet.params[3].min, sheet.params[3].group.clone()),
        (-1.0, None)
    );
}

#[test]
fn show_if_follows_the_current_values() {
    let sheet = parse(FIXTURE).unwrap();
    let mut v: HashMap<String, Value> = HashMap::new();
    v.insert("mode".into(), w("soft"));
    v.insert("intensity".into(), n(1.0));
    assert_eq!(sheet.visible("radius", &v), Some(true));
    assert_eq!(sheet.visible("ring_width", &v), Some(false));
    v.insert("mode".into(), w("ring"));
    assert_eq!(sheet.visible("radius", &v), Some(false));
    assert_eq!(sheet.visible("ring_width", &v), Some(true));
    v.insert("intensity".into(), n(0.25));
    assert_eq!(sheet.visible("ring_width", &v), Some(false));
    assert_eq!(sheet.visible("gain", &HashMap::new()), Some(true));
    assert_eq!(sheet.visible("nope", &v), None);
}

fn errors(src: &str) -> Vec<String> {
    parse(src)
        .expect_err("should fail")
        .iter()
        .map(|e| e.to_string())
        .collect()
}

#[test]
fn malformed_annotations_give_clear_errors_with_lines() {
    let e = errors("// @param a \"A\" 0..1 step 0.1\n");
    assert_eq!(e, ["line 1: @param a: missing `= default`"]);
    let e = errors("\n// @param a \"A\" 1..0 step 0.1 = 0.5\n");
    assert_eq!(e, ["line 2: @param a: range 1..0 must have min < max"]);
    let e = errors("// @param a \"A\" 0..1 step 0 = 0.5\n");
    assert_eq!(e, ["line 1: @param a: step must be above 0"]);
    let e = errors("// @param a \"A\" 0..1 step 0.1 = 3\n");
    assert_eq!(e, ["line 1: @param a: default 3 is outside 0..1"]);
    let e = errors("// @param a A 0..1 step 0.1 = 0.5\n");
    assert_eq!(e, ["line 1: @param a: label must be in double quotes"]);
    let e = errors("// @param\n");
    assert_eq!(e, ["line 1: @param: missing key"]);
    let e = errors("// @param a \"A\" 0..1 step 0.1 = 0.5 @bogus x\n");
    assert_eq!(e, ["line 1: @param a: unknown tag `@bogus`"]);
    let e = errors("// @param a \"A\" 0..1 step 0.1 = 0.5 @showif b\n");
    assert_eq!(e, ["line 1: @param a: @showif needs `key op value`"]);
    let e = errors("// @param a \"A\" 0..1 step 0.1 = 0.5 @showif b ~ 1\n");
    assert_eq!(
        e,
        ["line 1: @param a: unknown operator `~` (use == != < <= > >=)"]
    );
    let e = errors("// @frob x\n");
    assert_eq!(e, ["line 1: unknown annotation `@frob`"]);
}

#[test]
fn cross_line_problems_are_found() {
    let src = "// @param a \"A\" 0..1 step 0.1 = 0.5\n// @param a \"B\" 0..1 step 0.1 = 0.5\n";
    assert_eq!(
        errors(src),
        ["line 2: @param a: key already declared on line 1"]
    );
    let src = "// @param a \"A\" 0..1 step 0.1 = 0.5 @showif ghost == 1\n";
    assert_eq!(
        errors(src),
        ["line 1: @param a: @showif names `ghost`, which no annotation declares"]
    );
    let src = "// @param a \"A\" 0..1 step 0.1 = 0.5 @showif a == 1\n";
    assert_eq!(errors(src), ["line 1: @param a: @showif refers to itself"]);
    let src = "// @choice m \"M\" x|y = z\n";
    assert_eq!(
        errors(src),
        ["line 1: @choice m: default `z` is not one of x|y"]
    );
    let src = "// @choice m \"M\" x|y = x\n// @param a \"A\" 0..1 step 0.1 = 0.5 @showif m == q\n";
    assert_eq!(
        errors(src),
        ["line 2: @param a: @showif `m == q`: `q` is not one of x|y"]
    );
    // two problems on two lines are both reported
    let src = "// @param a \"A\" 0..1 step 0 = 0.5\n// @frob\n";
    assert_eq!(errors(src).len(), 2);
}

#[test]
fn a_source_without_annotations_is_an_empty_sheet() {
    let sheet = parse("@group(0) @binding(0) var<uniform> u: vec4f;\n// @group(1) is WGSL's\n// plain @param prose\n").unwrap();
    assert!(sheet.is_empty());
}

#[test]
fn the_registrys_own_looks_carry_no_annotations() {
    for s in crate::registry::STYLES {
        if let Some(src) = s.source {
            let sheet = parse(src).unwrap_or_else(|e| panic!("{}: {e:?}", s.id));
            assert!(
                sheet.is_empty(),
                "{} declares annotations beside its Rust schema",
                s.id
            );
        }
    }
}

#[test]
fn an_annotation_matches_the_rust_def_it_describes() {
    let sheet = parse("// @param cell_pt \"Cell (pt)\" 1..12 step 0.5 = 2\n").unwrap();
    let def = crate::registry::ParamDef::new("cell_pt", "Cell (pt)", 1.0, 12.0, 0.5, 2.0);
    assert!(sheet.params[0].matches(&def));
    let other = crate::registry::ParamDef::new("cell_pt", "Cell (pt)", 1.0, 12.0, 0.5, 3.0);
    assert!(!sheet.params[0].matches(&other));
}
