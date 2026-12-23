//! The frames' sizes, words and names, without a window. Where each control is drawn against the content rect is read
//! off a drawn window by the fox window's tests, the frames' first user.

use std::rc::Rc;

use gpui::SharedString;

use super::*;
use crate::a11y::read_back;

#[cfg(all(feature = "gate-capture", target_os = "macos"))]
#[path = "frame_inlay_tests.rs"]
mod inlay;

fn chrome(frame: Housing, full: bool, shown: bool) -> Chrome {
    let (width, height) = frame.size(full);
    Chrome {
        frame,
        width,
        height,
        full,
        ground: Ground::Dark,
        glow: GlowMode::Rest,
        shown,
        keyboard: false,
        list: false,
        title: "two".into(),
        picker: "Look".into(),
        picks: vec![
            Pick::new("one", "One", "One look"),
            Pick {
                off: Some("Two cannot open: no files".into()),
                tip: Some("Show two".into()),
                ..Pick::new("two", "Two", "Two look")
            },
        ],
        current: "two".into(),
        options: Vec::new(),
        status: Vec::new(),
        close: "Close panel".into(),
        palette: HousingColors::default(),
        on_pick: Rc::new(|_: &SharedString, _, _| {}),
        on_close: Rc::new(|_, _| {}),
        on_frame: Rc::new(|_, _| {}),
        on_hover: Rc::new(|_, _, _| {}),
        on_list: Rc::new(|_, _, _| {}),
        mover: None,
    }
}

#[test]
fn a_frame_keeps_its_aspect_whatever_the_picker_holds() {
    for frame in Housing::ALL {
        let (w0, h0) = frame.size(false);
        let (w1, h1) = frame.size(true);
        assert!(w1 > w0 && h1 > h0, "{frame:?}: the full size is larger");
        let (a0, a1) = (w0 / h0, w1 / h1);
        assert!((a0 - a1).abs() < 0.12, "{frame:?}: {a0:.2} against {a1:.2}");
    }
    assert_eq!(
        Housing::default(),
        Housing::Glass,
        "the glass card is the default"
    );
}

#[test]
fn a_frame_word_reads_back_and_the_choice_cycles_through_all_three() {
    for frame in Housing::ALL {
        assert_eq!(Housing::parse(frame.word()), Some(frame));
    }
    assert_eq!(Housing::parse("card"), None);
    let mut seen = vec![Housing::Glass];
    let mut f = Housing::Glass.next();
    while f != Housing::Glass {
        seen.push(f);
        f = f.next();
    }
    assert_eq!(seen, Housing::ALL);
}

#[test]
fn the_frame_choice_says_which_frame_it_wears_and_the_close_is_named_by_the_caller() {
    let ch = chrome(Housing::Stage, false, true);
    let node =
        read_back(ch.frame_button(c(0xffffff, 1.0), c(0, 1.0), Skin::Round)).expect("a node");
    assert_eq!(node.label(), Some("Panel frame"));
    assert_eq!(node.value(), Some("Open stage"));
    assert!(
        node.description().is_some_and(|d| d.contains("device")),
        "{:?}",
        node.description()
    );
    let close =
        read_back(ch.close_button(c(0xffffff, 1.0), c(0, 1.0), Skin::Round)).expect("a node");
    assert_eq!(close.label(), Some("Close panel"));
}

#[test]
fn the_glass_cards_chip_names_the_picker_and_reads_the_chosen_label() {
    let mut ch = chrome(Housing::Glass, false, false);
    assert_eq!(ch.current_label().as_ref(), "Two");
    let chip = read_back(ch.chip_button(c(0xffffff, 1.0), c(0, 1.0))).expect("a node");
    assert_eq!((chip.label(), chip.value()), (Some("Look"), Some("Two")));
    ch.current = "gone".into();
    assert_eq!(
        ch.current_label().as_ref(),
        "gone",
        "no pick holds it: the key itself"
    );
}

#[test]
fn a_choice_that_cannot_open_says_why_and_a_chosen_one_says_so() {
    let mut ch = chrome(Housing::Glass, true, true);
    let picks = ch.picks.clone();
    assert_eq!(
        picks[1].tooltip().as_deref(),
        Some("Two cannot open: no files"),
        "the reason before the tip"
    );
    assert_eq!(
        Pick {
            off: None,
            ..picks[1].clone()
        }
        .tooltip()
        .as_deref(),
        Some("Show two")
    );
    ch.current = "one".into();
    let off = read_back(ch.choice(&picks[1], labeled("t", Role::RadioButton, "Two look")))
        .expect("a node");
    assert_eq!(off.description(), Some("Two cannot open: no files"));
    let on = read_back(ch.choice(&picks[0], labeled("o", Role::RadioButton, "One look")))
        .expect("a node");
    assert_eq!(on.value(), Some("selected"));
}

#[test]
fn rects_meet_only_where_they_share_area() {
    let a = Rect {
        x: 0.0,
        y: 0.0,
        w: 10.0,
        h: 10.0,
    };
    assert!(a.meets(&Rect {
        x: 9.0,
        y: 9.0,
        w: 5.0,
        h: 5.0
    }));
    assert!(
        !a.meets(&Rect {
            x: 10.0,
            y: 0.0,
            w: 5.0,
            h: 5.0
        }),
        "touching edges share no area"
    );
    assert_eq!(
        Ground::of(gpui::WindowAppearance::VibrantLight),
        Ground::Light
    );
    assert_eq!(Ground::of(gpui::WindowAppearance::Dark), Ground::Dark);
}
