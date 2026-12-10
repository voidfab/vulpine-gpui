//! Shader parameter annotations (the technique of LWGUI's drawers, MIT, written fresh): a look author writes comment
//! lines in the WGSL header and the settings sheet (params, groups, show-if rules) comes out of them with no Rust.
//!
//! ```text
//! // @group glow "Glow"
//! // @choice mode "Mode" soft|hard|ring = soft
//! // @param intensity "Intensity" 0..2 step 0.05 = 0.8 @group glow
//! // @param radius "Radius" 0.5..3 step 0.1 = 1 @group glow @showif mode != ring
//! ```
//!
//! A `// @group id "Label"` line only names a group; `@group id` at the end of a param or choice files it there.
//! Groups keep their first-seen order. `@showif key op value` (`==`, `!=`, `<`, `<=`, `>`, `>=`; a number or a choice
//! word) may repeat: every rule must hold. Only lines whose first non-blank text is `// @param`, `// @choice` or
//! `// @group` count, so WGSL's own `@group(0)` attribute and ordinary comments are ignored. Every problem is reported
//! with its line, all together.
//!
//! The registry's static [`crate::registry::ParamDef`] schemas stay as they are; [`ParamSpec::matches`] says whether an
//! annotation and a Rust def describe the same number.

use std::collections::HashMap;
use std::fmt;

/// One number of an annotated sheet (the owned twin of [`crate::registry::ParamDef`]).
#[derive(Clone, Debug, PartialEq)]
pub struct ParamSpec {
    pub key: String,
    pub label: String,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub default: f32,
    pub group: Option<String>,
    pub show_if: Vec<ShowIf>,
}

impl ParamSpec {
    /// True when `def` names the same key and range, step and default.
    pub fn matches(&self, def: &crate::registry::ParamDef) -> bool {
        self.key == def.key
            && self.min == def.min
            && self.max == def.max
            && self.step == def.step
            && self.default == def.default
    }
}

/// One choice of an annotated sheet (the owned twin of [`crate::registry::ChoiceDef`]).
#[derive(Clone, Debug, PartialEq)]
pub struct ChoiceSpec {
    pub key: String,
    pub label: String,
    pub options: Vec<String>,
    pub default: String,
    pub group: Option<String>,
    pub show_if: Vec<ShowIf>,
}

/// A named run of controls, in first-seen order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ControlGroup {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShowIfTest {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

/// What a show-if rule compares against, or what a control currently holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Num(f32),
    Word(String),
}

/// `@showif key op value`: the control shows only while the rule holds.
#[derive(Clone, Debug, PartialEq)]
pub struct ShowIf {
    pub key: String,
    pub op: ShowIfTest,
    pub value: Value,
}

impl ShowIf {
    /// Whether the rule holds for `current` (a number against a word, or an order test on words, never holds).
    pub fn holds(&self, current: &Value) -> bool {
        match (current, &self.value) {
            (Value::Num(a), Value::Num(b)) => match self.op {
                ShowIfTest::Eq => a == b,
                ShowIfTest::Ne => a != b,
                ShowIfTest::Lt => a < b,
                ShowIfTest::Le => a <= b,
                ShowIfTest::Gt => a > b,
                ShowIfTest::Ge => a >= b,
            },
            (Value::Word(a), Value::Word(b)) => match self.op {
                ShowIfTest::Eq => a == b,
                ShowIfTest::Ne => a != b,
                _ => false,
            },
            _ => false,
        }
    }
}

/// One problem: the 1-based line of the source and what is wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnnotationError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for AnnotationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

/// The sheet a source's annotations describe.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParamSheet {
    pub params: Vec<ParamSpec>,
    pub choices: Vec<ChoiceSpec>,
    pub groups: Vec<ControlGroup>,
}

impl ParamSheet {
    pub fn is_empty(&self) -> bool {
        self.params.is_empty() && self.choices.is_empty()
    }

    fn rules(&self, key: &str) -> Option<&[ShowIf]> {
        self.params
            .iter()
            .find(|p| p.key == key)
            .map(|p| p.show_if.as_slice())
            .or_else(|| {
                self.choices
                    .iter()
                    .find(|c| c.key == key)
                    .map(|c| c.show_if.as_slice())
            })
    }

    /// Whether `key` shows under `values` (a key missing from `values` fails its rule). None for an unknown key.
    pub fn visible(&self, key: &str, values: &HashMap<String, Value>) -> Option<bool> {
        let rules = self.rules(key)?;
        Some(
            rules
                .iter()
                .all(|r| values.get(&r.key).is_some_and(|v| r.holds(v))),
        )
    }
}

/// Split `text` into words; a double-quoted run is one word (kept with its quotes).
fn words(text: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else if c == '"' {
            let mut w = String::from('"');
            chars.next();
            loop {
                match chars.next() {
                    Some('"') => break,
                    Some(c) => w.push(c),
                    None => return Err("a quote is never closed".into()),
                }
            }
            w.push('"');
            out.push(w);
        } else {
            let mut w = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                w.push(c);
                chars.next();
            }
            out.push(w);
        }
    }
    Ok(out)
}

fn unquote(w: &str) -> Option<&str> {
    w.strip_prefix('"')?.strip_suffix('"')
}

fn num(w: &str, what: &str) -> Result<f32, String> {
    w.parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("{what} `{w}` is not a number"))
}

fn parse_show_if(args: &[String]) -> Result<ShowIf, String> {
    let [key, op, value] = args else {
        return Err("@showif needs `key op value`".into());
    };
    let op = match op.as_str() {
        "==" => ShowIfTest::Eq,
        "!=" => ShowIfTest::Ne,
        "<" => ShowIfTest::Lt,
        "<=" => ShowIfTest::Le,
        ">" => ShowIfTest::Gt,
        ">=" => ShowIfTest::Ge,
        other => return Err(format!("unknown operator `{other}` (use == != < <= > >=)")),
    };
    let value = value
        .parse::<f32>()
        .map_or_else(|_| Value::Word(value.clone()), Value::Num);
    Ok(ShowIf {
        key: key.clone(),
        op,
        value,
    })
}

/// The trailing `@group id` and `@showif ...` tags of a param or choice line.
fn tags(rest: &[String]) -> Result<(Option<String>, Vec<ShowIf>), String> {
    let mut group = None;
    let mut rules = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        let tag = rest[i].as_str();
        let end = rest[i + 1..]
            .iter()
            .position(|w| w.starts_with('@'))
            .map_or(rest.len(), |p| i + 1 + p);
        let args = &rest[i + 1..end];
        match tag {
            "@group" => match args {
                [id] => group = Some(id.clone()),
                _ => return Err("@group needs one id".into()),
            },
            "@showif" => rules.push(parse_show_if(args)?),
            other => return Err(format!("unknown tag `{other}`")),
        }
        i = end;
    }
    Ok((group, rules))
}

enum Entry {
    Param(ParamSpec),
    Choice(ChoiceSpec),
    ControlGroup(ControlGroup),
}

/// `key "Label" min..max step S = default tags...`
fn parse_param(args: &[String]) -> Result<ParamSpec, String> {
    let key = args
        .first()
        .filter(|k| !k.starts_with('@'))
        .ok_or("missing key")?;
    let err = |m: String| Err(format!("{key}: {m}"));
    let Some(label) = args.get(1).filter(|w| !w.starts_with('@')) else {
        return err("missing label".into());
    };
    let Some(label) = unquote(label) else {
        return err("label must be in double quotes".into());
    };
    let Some((min, max)) = args.get(2).and_then(|r| r.split_once("..")) else {
        return err("missing range `min..max`".into());
    };
    let (min, max) = match (num(min, "min"), num(max, "max")) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return err(e),
    };
    if args.get(3).map(String::as_str) != Some("step") {
        return err("missing `step S`".into());
    }
    let step = match args.get(4).map(|s| num(s, "step")) {
        Some(Ok(v)) => v,
        Some(Err(e)) => return err(e),
        None => return err("missing `step S`".into()),
    };
    if args.get(5).map(String::as_str) != Some("=") {
        return err("missing `= default`".into());
    }
    let default = match args.get(6).map(|s| num(s, "default")) {
        Some(Ok(v)) => v,
        Some(Err(e)) => return err(e),
        None => return err("missing `= default`".into()),
    };
    if min >= max {
        return err(format!(
            "range {}..{} must have min < max",
            args[2].split("..").next().unwrap_or(""),
            args[2].split("..").nth(1).unwrap_or("")
        ));
    }
    if step <= 0.0 {
        return err("step must be above 0".into());
    }
    if default < min || default > max {
        return err(format!("default {} is outside {}..{}", args[6], min, max));
    }
    let (group, show_if) = tags(&args[7..]).map_err(|e| format!("{key}: {e}"))?;
    Ok(ParamSpec {
        key: key.clone(),
        label: label.into(),
        min,
        max,
        step,
        default,
        group,
        show_if,
    })
}

/// `key "Label" a|b|c = a tags...`
fn parse_choice(args: &[String]) -> Result<ChoiceSpec, String> {
    let key = args
        .first()
        .filter(|k| !k.starts_with('@'))
        .ok_or("missing key")?;
    let err = |m: String| Err(format!("{key}: {m}"));
    let Some(label) = args.get(1).and_then(|l| unquote(l)) else {
        return err("label must be in double quotes".into());
    };
    let Some(options) = args.get(2).filter(|o| !o.starts_with('@')) else {
        return err("missing options `a|b|c`".into());
    };
    let options: Vec<String> = options.split('|').map(str::to_owned).collect();
    if options.iter().any(String::is_empty) {
        return err("options `a|b|c` must not be empty".into());
    }
    if args.get(3).map(String::as_str) != Some("=") {
        return err("missing `= default`".into());
    }
    let Some(default) = args.get(4).filter(|d| !d.starts_with('@')) else {
        return err("missing `= default`".into());
    };
    if !options.contains(default) {
        return err(format!(
            "default `{default}` is not one of {}",
            options.join("|")
        ));
    }
    let (group, show_if) = tags(&args[5..]).map_err(|e| format!("{key}: {e}"))?;
    Ok(ChoiceSpec {
        key: key.clone(),
        label: label.into(),
        options: options.clone(),
        default: default.clone(),
        group,
        show_if,
    })
}

/// `id "Label"` or `id`.
fn parse_group(args: &[String]) -> Result<ControlGroup, String> {
    match args {
        [id] if !id.starts_with('@') => Ok(ControlGroup {
            id: id.clone(),
            label: id.clone(),
        }),
        [id, label] => match unquote(label) {
            Some(l) if !id.starts_with('@') => Ok(ControlGroup {
                id: id.clone(),
                label: l.into(),
            }),
            _ => Err(format!("{id}: label must be in double quotes")),
        },
        _ => Err("@group needs `id` or `id \"Label\"`".into()),
    }
}

fn parse_line(body: &str) -> Option<Result<Entry, String>> {
    let rest = body.trim_start().strip_prefix("//")?.trim_start();
    let (name, args) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let kind = name.strip_prefix('@')?;
    // WGSL's own `@group(0)` is no tag of ours: a tag is `@` and lowercase letters alone.
    if kind.is_empty() || !kind.chars().all(|c| c.is_ascii_lowercase()) {
        return None;
    }
    let prefixed = |m: String| format!("@{kind} {m}");
    let args = match words(args) {
        Ok(a) => a,
        Err(e) => return Some(Err(prefixed(e))),
    };
    Some(match kind {
        "param" => parse_param(&args).map(Entry::Param).map_err(|m| {
            if args.is_empty() {
                "@param: missing key".into()
            } else {
                prefixed(m)
            }
        }),
        "choice" => parse_choice(&args).map(Entry::Choice).map_err(|m| {
            if args.is_empty() {
                "@choice: missing key".into()
            } else {
                prefixed(m)
            }
        }),
        "group" => parse_group(&args)
            .map(Entry::ControlGroup)
            .map_err(prefixed),
        other => Err(format!("unknown annotation `@{other}`")),
    })
}

/// Parse every annotation in `source`; all problems come back together.
pub fn parse(source: &str) -> Result<ParamSheet, Vec<AnnotationError>> {
    let mut sheet = ParamSheet::default();
    let mut errors: Vec<AnnotationError> = Vec::new();
    let mut lines: HashMap<String, usize> = HashMap::new();
    let mut at: Vec<(usize, bool, String)> = Vec::new(); // (line, is_param, key) in sheet order
    let mut declared: HashMap<String, usize> = HashMap::new();
    let mut group_labels: Vec<ControlGroup> = Vec::new();
    let mut group_use: Vec<(String, usize)> = Vec::new();
    for (idx, text) in source.lines().enumerate() {
        let line = idx + 1;
        let Some(result) = parse_line(text) else {
            continue;
        };
        match result {
            Err(message) => errors.push(AnnotationError { line, message }),
            Ok(Entry::ControlGroup(g)) => {
                if let Some(old) = group_labels.iter_mut().find(|x| x.id == g.id) {
                    old.label = g.label;
                } else {
                    group_labels.push(g);
                }
            }
            Ok(Entry::Param(p)) => {
                if let Some(first) = declared.get(&p.key) {
                    errors.push(AnnotationError {
                        line,
                        message: format!("@param {}: key already declared on line {first}", p.key),
                    });
                    continue;
                }
                declared.insert(p.key.clone(), line);
                lines.insert(p.key.clone(), line);
                at.push((line, true, p.key.clone()));
                if let Some(g) = &p.group {
                    group_use.push((g.clone(), line));
                }
                sheet.params.push(p);
            }
            Ok(Entry::Choice(c)) => {
                if let Some(first) = declared.get(&c.key) {
                    errors.push(AnnotationError {
                        line,
                        message: format!("@choice {}: key already declared on line {first}", c.key),
                    });
                    continue;
                }
                declared.insert(c.key.clone(), line);
                lines.insert(c.key.clone(), line);
                at.push((line, false, c.key.clone()));
                if let Some(g) = &c.group {
                    group_use.push((g.clone(), line));
                }
                sheet.choices.push(c);
            }
        }
    }
    // Groups in first-seen order: declared lines and uses, whichever came first.
    for (id, _) in &group_use {
        if !group_labels.iter().any(|g| &g.id == id) {
            group_labels.push(ControlGroup {
                id: id.clone(),
                label: id.clone(),
            });
        }
    }
    sheet.groups = group_labels;
    // Show-if rules must name a declared key, not their own, and (for a choice) one of its words.
    let rules: Vec<(usize, String, &'static str, &Vec<ShowIf>)> = at
        .iter()
        .map(|(line, is_param, key)| {
            if *is_param {
                let p = sheet
                    .params
                    .iter()
                    .find(|p| &p.key == key)
                    .expect("declared");
                (*line, key.clone(), "@param", &p.show_if)
            } else {
                let c = sheet
                    .choices
                    .iter()
                    .find(|c| &c.key == key)
                    .expect("declared");
                (*line, key.clone(), "@choice", &c.show_if)
            }
        })
        .collect();
    for (line, key, kind, show_if) in rules {
        for r in show_if {
            let message = if r.key == key {
                format!("{kind} {key}: @showif refers to itself")
            } else if !declared.contains_key(&r.key) {
                format!(
                    "{kind} {key}: @showif names `{}`, which no annotation declares",
                    r.key
                )
            } else if let (Some(c), Value::Word(w)) =
                (sheet.choices.iter().find(|c| c.key == r.key), &r.value)
            {
                if c.options.contains(w) {
                    continue;
                }
                format!(
                    "{kind} {key}: @showif `{} {} {w}`: `{w}` is not one of {}",
                    r.key,
                    op_text(r.op),
                    c.options.join("|")
                )
            } else {
                continue;
            };
            errors.push(AnnotationError { line, message });
        }
    }
    if errors.is_empty() {
        Ok(sheet)
    } else {
        errors.sort_by_key(|e| e.line);
        Err(errors)
    }
}

fn op_text(op: ShowIfTest) -> &'static str {
    match op {
        ShowIfTest::Eq => "==",
        ShowIfTest::Ne => "!=",
        ShowIfTest::Lt => "<",
        ShowIfTest::Le => "<=",
        ShowIfTest::Gt => ">",
        ShowIfTest::Ge => ">=",
    }
}

#[cfg(test)]
#[path = "annotations_tests.rs"]
mod tests;
