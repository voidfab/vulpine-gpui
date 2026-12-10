//! The inline reader's cases: the marks drawn, the marks left literal, and the source map.

use super::*;

fn marked(inline: &Inline, m: impl Fn(&Marks) -> bool) -> Vec<&str> {
    inline
        .spans
        .iter()
        .filter(|(_, marks)| m(marks))
        .map(|(r, _)| &inline.text[r.clone()])
        .collect()
}

#[test]
fn a_reply_line_loses_its_marks_and_keeps_one_range_each() {
    let got = parse("Set **Signal** look, see `fox --look` or [docs](https://x)");
    assert_eq!(got.text, "Set Signal look, see fox --look or docs");
    assert_eq!(marked(&got, |m| m.bold), ["Signal"]);
    assert_eq!(marked(&got, |m| m.code), ["fox --look"]);
    assert_eq!(marked(&got, |m| m.link), ["docs"]);
    assert_eq!(got.links.len(), 1);
    assert_eq!(&got.text[got.links[0].0.clone()], "docs");
    assert_eq!(got.links[0].1, "https://x");
    assert_eq!(got.spans.len(), 3, "{:?}", got.spans);
}

#[test]
fn nested_marks_compose() {
    let got = parse("***x***");
    assert_eq!(got.text, "x");
    assert_eq!(
        got.spans,
        [(
            0..1,
            Marks {
                bold: true,
                italic: true,
                ..Marks::default()
            }
        )]
    );
    let got = parse("**bold *both* bold**");
    assert_eq!(got.text, "bold both bold");
    assert_eq!(marked(&got, |m| m.bold), ["bold ", "both", " bold"]);
    assert_eq!(marked(&got, |m| m.italic), ["both"]);
    let got = parse("_a ~~gone~~ word_ and [**big** link](https://x.org/a)");
    assert_eq!(got.text, "a gone word and big link");
    assert_eq!(marked(&got, |m| m.strike), ["gone"]);
    assert_eq!(marked(&got, |m| m.italic && m.strike), ["gone"]);
    assert_eq!(marked(&got, |m| m.link && m.bold), ["big"]);
    assert_eq!(&got.text[got.links[0].0.clone()], "big link");
}

#[test]
fn an_unclosed_mark_stays_literal_while_the_reply_streams() {
    for part in [
        "Set **Sig",
        "Set **Signal*",
        "see `fox --lo",
        "or [docs](https://x",
        "~~gon",
    ] {
        let got = parse(part);
        assert_eq!(got.text, part, "{part}");
        assert!(got.is_plain(), "{part}: {:?}", got.spans);
    }
    // Every prefix of a marked line: the drawn text is a mark-free reading of that prefix and never holds a mark
    // that its source has not closed yet.
    let whole = "Set **Signal** look, see `fox --look` or [docs](https://x).";
    for end in 1..=whole.len() {
        let got = parse(&whole[..end]);
        if end < 14 {
            assert!(marked(&got, |m| m.bold).is_empty(), "{end}");
        } else {
            assert_eq!(marked(&got, |m| m.bold), ["Signal"], "{end}");
        }
        // The link opens only once its `)` is in: never the bare address first.
        assert_eq!(
            got.links.is_empty(),
            end < whole.len() - 1,
            "{end}: {:?}",
            got.links
        );
    }
}

#[test]
fn words_with_underscores_and_lone_stars_are_text() {
    for plain in [
        "the fox_look_name key",
        "2 * 3 * 4",
        "a * b",
        "snake_case_word",
        "price: $5",
        "a ~ b",
    ] {
        let got = parse(plain);
        assert_eq!(got.text, plain);
        assert!(got.is_plain(), "{plain}: {:?}", got.spans);
    }
    let got = parse(r"not \*marked\* here");
    assert_eq!(got.text, "not *marked* here");
    assert!(got.spans.is_empty());
}

#[test]
fn only_web_and_mail_links_open() {
    let got = parse("[open](file:///etc/passwd) and [mail](mailto:a@b.c)");
    assert_eq!(got.text, "open and mail");
    assert_eq!(got.links.len(), 1);
    assert_eq!(got.links[0].1, "mailto:a@b.c");
    assert_eq!(marked(&got, |m| m.link), ["mail"]);
}

#[test]
fn bare_and_angle_addresses_are_links() {
    let got = parse("See https://example.org/a_(b). Or <https://x.y/z>!");
    assert_eq!(got.text, "See https://example.org/a_(b). Or https://x.y/z!");
    let urls: Vec<&str> = got.links.iter().map(|(_, u)| u.as_str()).collect();
    assert_eq!(urls, ["https://example.org/a_(b)", "https://x.y/z"]);
    let got = parse("(see https://x.org/p)");
    assert_eq!(got.links[0].1, "https://x.org/p");
    assert!(parse("xhttps://a.b").links.is_empty());
}

#[test]
fn code_spans_hold_their_marks_literally() {
    let got = parse("run `` a `**b**` `` now");
    assert_eq!(got.text, "run a `**b**` now");
    assert_eq!(marked(&got, |m| m.code), ["a `**b**`"]);
    assert!(marked(&got, |m| m.bold).is_empty());
}

#[test]
fn every_drawn_byte_maps_back_to_its_source() {
    let src = "Set **Signal** look, see `fox --look` or [docs](https://x) and \\* done";
    let got = parse(src);
    for (i, ch) in got.text.char_indices() {
        let at = got.source_offset(i);
        assert_eq!(
            src[at..].chars().next(),
            Some(ch),
            "drawn {i} -> source {at}"
        );
    }
    let plain = parse("nothing marked");
    assert!(plain.is_plain());
    assert_eq!(plain.source_offset(5), 5);
}

#[test]
fn many_bytes_of_text_and_multibyte_words_parse() {
    let got = parse("é **ü** – `ß` 🦊 _ñ_");
    assert_eq!(got.text, "é ü – ß 🦊 ñ");
    assert_eq!(marked(&got, |m| m.bold), ["ü"]);
    assert_eq!(marked(&got, |m| m.italic), ["ñ"]);
}

/// Shapes that once cost a scan per character parse an 8 KiB tail block in bounded time.
#[test]
fn long_runs_of_closers_and_openers_parse_in_bounded_time() {
    let shapes = [
        format!("https://a{}", ")".repeat(8000)),
        format!("https://a{}", ".".repeat(8000)),
        "[".repeat(8192),
        "[a](x".repeat(1640),
        "[a *b _c ~~d ".repeat(630),
        "*a **b ".repeat(1170),
    ];
    for src in &shapes {
        let started = std::time::Instant::now();
        let got = parse(src);
        let took = started.elapsed();
        assert!(
            took < std::time::Duration::from_millis(250),
            "{} bytes starting {:?} took {took:?}",
            src.len(),
            &src[..12]
        );
        assert!(got.text.len() <= src.len());
    }
    let got = parse(&shapes[0]);
    assert_eq!(got.links[0].1, "https://a");
}

/// A destination may hold balanced parens, as CommonMark's does.
#[test]
fn a_link_address_may_hold_balanced_parens() {
    let got = parse("see [Foo](https://en.wikipedia.org/wiki/Foo_(bar)) now");
    assert_eq!(got.text, "see Foo now");
    assert_eq!(got.links.len(), 1);
    assert_eq!(got.links[0].1, "https://en.wikipedia.org/wiki/Foo_(bar)");
    assert_eq!(&got.text[got.links[0].0.clone()], "Foo");
    // Unbalanced, the address is still streaming: nothing links yet.
    let got = parse("see [Foo](https://en.wikipedia.org/wiki/Foo_(bar)");
    assert!(got.links.is_empty(), "{:?}", got.links);
}

/// Two marks may close on one run of stars.
#[test]
fn two_marks_close_on_one_run() {
    let got = parse("**bold *italic***");
    assert_eq!(got.text, "bold italic");
    assert_eq!(marked(&got, |m| m.bold), ["bold ", "italic"]);
    assert_eq!(marked(&got, |m| m.italic), ["italic"]);
    let got = parse("*italic **bold***");
    assert_eq!(got.text, "italic bold");
    assert_eq!(marked(&got, |m| m.italic), ["italic ", "bold"]);
    assert_eq!(marked(&got, |m| m.bold), ["bold"]);
    let got = parse("***a** b*");
    assert_eq!(got.text, "a b");
    assert_eq!(marked(&got, |m| m.bold), ["a"]);
    assert_eq!(marked(&got, |m| m.italic), ["a", " b"]);
    let got = parse("***a* b**");
    assert_eq!(got.text, "a b");
    assert_eq!(marked(&got, |m| m.italic), ["a"]);
    assert_eq!(marked(&got, |m| m.bold), ["a", " b"]);
}

/// A closer that found no opener must not hide openers pushed after the stack shrank.
#[test]
fn an_opener_pushed_after_a_match_is_still_found() {
    let got = parse("_u a* b_ and *c*");
    assert_eq!(got.text, "u a* b and c");
    assert_eq!(marked(&got, |m| m.italic), ["u a* b", "c"]);
}

/// The cost read: one parse of a long tail block, in release (`cargo test --release -- --ignored inline_cost`).
#[test]
#[ignore = "a timing read: run in release"]
fn inline_cost() {
    let line =
        "Set **Signal** look, see `fox --look` or [docs](https://x) and plain words after it. ";
    for size in [256usize, 2048, 8192] {
        let src: String = line.chars().cycle().take(size).collect();
        let rounds = 2000;
        let started = std::time::Instant::now();
        let mut kept = 0usize;
        for _ in 0..rounds {
            kept += std::hint::black_box(parse(std::hint::black_box(&src)))
                .text
                .len();
        }
        let each = started.elapsed().as_nanos() as f64 / rounds as f64;
        eprintln!(
            "inline_cost bytes={size} ns_per_parse={each:.0} ns_per_byte={:.2} kept={kept}",
            each / size as f64
        );
    }
    // The worst shapes: openers that never close, brackets that never close, closers trailing an address.
    for (name, src) in [
        (
            "unclosed",
            "[a *b _c ~~d "
                .chars()
                .cycle()
                .take(8192)
                .collect::<String>(),
        ),
        ("brackets", "[".repeat(8192)),
        ("dests", "[a](x".repeat(1640)),
        ("parens", format!("https://a{}", ")".repeat(8183))),
    ] {
        let started = std::time::Instant::now();
        for _ in 0..20 {
            std::hint::black_box(parse(std::hint::black_box(&src)));
        }
        let each = started.elapsed().as_nanos() as f64 / 20.0;
        eprintln!(
            "inline_cost {name} bytes={} ns_per_parse={each:.0}",
            src.len()
        );
    }
}
