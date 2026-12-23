//! The settings group's tests (the reading and the button row).

use super::*;
use crate::a11y::read_back;

fn row(key: &'static str, label: &'static str) -> Row {
    Row::new(key, label, Control::Switch { on: true })
}

fn look() -> Group {
    let tiles = |chosen: &'static str| Control::Tiles {
        choices: vec![
            Choice::new("halo", "Halo"),
            Choice::new("island", "Island").tag("LABS").worn(true),
        ],
        chosen: Some(chosen.into()),
        side: 40.0,
    };
    Group {
        name: "Look".into(),
        rows: vec![
            Row::new("body", "Body", tiles("island")),
            Row::new(
                "face",
                "Face",
                Control::Strip {
                    items: vec![("orb".into(), "Orb".into()), ("cast".into(), "Cast".into())],
                    chosen: "orb".into(),
                },
            ),
            Row::new("style", "Style", tiles("halo")),
            Row::new(
                "mood",
                "Mood color",
                Control::Swatches {
                    choices: vec![
                        Choice::new("", "Auto"),
                        Choice::new("wry", "wry").swatch(theme::rgb(0xbad66e)),
                    ],
                    chosen: Some("".into()),
                },
            ),
            Row::new(
                "opacity",
                "Face opacity",
                Control::Level {
                    value: 0.85,
                    min: 0.2,
                    max: 1.0,
                    step: 0.05,
                    words: "85 %".into(),
                },
            )
            .note("See your work through the face."),
            row("ring", "Ring light"),
        ],
    }
}

#[test]
fn rows_keep_their_order_and_every_row_is_labelled() {
    let group = look();
    assert_eq!(check(&group), Ok(()));
    let published = outline(&group);
    assert_eq!(
        published.iter().map(|o| o.key.as_ref()).collect::<Vec<_>>(),
        ["body", "face", "style", "mood", "opacity", "ring"]
    );
    assert!(published.iter().all(|o| !o.label.trim().is_empty()));
    // Each row is a group named by its label, its control named the same with the reading as its value.
    let on_set: OnSet = Rc::new(|_, _, _, _| {});
    for (row, expected) in group.rows.iter().zip(&published) {
        let node = read_back(row_element(
            &"look".into(),
            row,
            Layout::Stacked,
            SettingsInk::of(&Theme::fox()),
            on_set.clone(),
        ))
        .expect("a row publishes a node");
        assert_eq!(
            (node.role(), node.label(), node.value()),
            (
                Role::Group,
                Some(expected.label.as_ref()),
                Some(expected.value.as_ref())
            )
        );
    }
    assert_eq!(
        published.iter().map(|o| o.role).collect::<Vec<_>>(),
        [
            Role::RadioGroup,
            Role::RadioGroup,
            Role::RadioGroup,
            Role::RadioGroup,
            Role::Slider,
            Role::Switch
        ]
    );
    assert_eq!(
        published
            .iter()
            .map(|o| o.value.as_ref())
            .collect::<Vec<_>>(),
        ["Island", "Orb", "Halo", "Auto", "85 %", "on"]
    );
    let node = read_back(settings_group(
        "look",
        &group,
        Layout::Aside(120.0),
        SettingsInk::of(&Theme::fox()),
        on_set,
    ))
    .expect("the group publishes a node");
    assert_eq!((node.role(), node.label()), (Role::Group, Some("Look")));
}

#[test]
fn a_blank_label_or_a_repeated_key_is_refused() {
    let mut group = look();
    group.rows.push(row("theme", "  "));
    assert_eq!(check(&group), Err(Malformed::Unlabelled("theme".into())));
    let mut group = look();
    group.rows.push(row("face", "Face again"));
    assert_eq!(check(&group), Err(Malformed::Repeated("face".into())));
}

#[test]
fn a_level_lights_its_cells_up_to_its_value() {
    assert_eq!(level_cells(0.85, 0.2, 1.0, 0.05), (17, 14));
    assert_eq!(level_cells(0.2, 0.2, 1.0, 0.05), (17, 1));
    assert_eq!(level_cells(5.0, 0.2, 1.0, 0.05), (17, 17));
    assert_eq!(level_cells(0.5, 1.0, 1.0, 0.0), (1, 1));
}

#[test]
fn a_worn_labs_choice_says_so_and_the_fox_ink_is_the_gateway_apps() {
    let ink = SettingsInk::of(&Theme::fox());
    assert_eq!(ink.accent, theme::rgb(0xff7a3d));
    let on_set: OnSet = Rc::new(|_, _, _, _| {});
    let node = read_back(tile(
        "t".into(),
        &"body".into(),
        &Choice::new("island", "Island").tag("LABS").worn(true),
        true,
        controls::PictureGrid {
            side: 40.,
            tags: false,
        },
        ink,
        on_set,
    ))
    .expect("a tile");
    assert_eq!(
        (node.role(), node.label(), node.value(), node.description()),
        (
            Role::RadioButton,
            Some("Island"),
            Some("chosen"),
            Some("a Labs choice, kept because it is worn")
        )
    );
}

#[test]
fn a_reading_says_its_words_and_a_button_row_names_each_press_and_why_one_is_not_offered() {
    let group = Group {
        name: "App".into(),
        rows: vec![
            Row::new(
                "version",
                "Version",
                Control::Words {
                    words: "0.1.0".into(),
                    warn: false,
                },
            ),
            Row::new(
                "update",
                "Updates",
                Control::Buttons {
                    presses: vec![
                        Press::new("check", "Check now")
                            .not_now(Some("off: this build has no update feed")),
                        Press::new("quit", "Quit").not_now(None::<&str>),
                    ],
                },
            ),
        ],
    };
    assert_eq!(check(&group), Ok(()));
    let published = outline(&group);
    assert_eq!(
        published
            .iter()
            .map(|o| (o.role, o.value.as_ref()))
            .collect::<Vec<_>>(),
        [(Role::Label, "0.1.0"), (Role::Toolbar, "Check now, Quit")]
    );
    let ink = SettingsInk::of(&Theme::fox());
    let on_set: OnSet = Rc::new(|_, _, _, _| {});
    let quiet = read_back(press_button(
        "p".into(),
        &"update".into(),
        &group.rows[1].control_presses()[0],
        ink,
        on_set.clone(),
    ))
    .expect("a button");
    assert_eq!(
        (
            quiet.role(),
            quiet.label(),
            quiet.value(),
            quiet.description()
        ),
        (
            Role::Button,
            Some("Check now"),
            Some("unavailable"),
            Some("off: this build has no update feed")
        )
    );
    let offered = read_back(press_button(
        "q".into(),
        &"update".into(),
        &group.rows[1].control_presses()[1],
        ink,
        on_set,
    ))
    .expect("a button");
    assert_eq!((offered.label(), offered.value()), (Some("Quit"), None));
}

impl Row {
    fn control_presses(&self) -> Vec<Press> {
        match &self.control {
            Control::Buttons { presses } => presses.clone(),
            _ => Vec::new(),
        }
    }
}

/// The one-column page's rows (`Layout::Split`: the name and its note at the left, the control at the right edge)
/// publish what the other layouts do: a group named by the label, the reading its value, the note its description.
#[test]
fn a_split_row_publishes_what_an_aside_row_does() {
    let on_set: OnSet = Rc::new(|_, _, _, _| {});
    let ink = SettingsInk::of(&Theme::fox());
    let row = Row::new("ring", "Ring light", Control::Switch { on: true })
        .note("A soft ring while the assistant listens.");
    let split = read_back(row_element(
        &"look".into(),
        &row,
        Layout::Split,
        ink,
        on_set.clone(),
    ))
    .expect("a split row publishes a node");
    let aside = read_back(row_element(
        &"look".into(),
        &row,
        Layout::Aside(120.0),
        ink,
        on_set,
    ))
    .expect("an aside row publishes a node");
    assert_eq!(
        (
            split.role(),
            split.label(),
            split.value(),
            split.description()
        ),
        (
            Role::Group,
            Some("Ring light"),
            Some("on"),
            Some("A soft ring while the assistant listens.")
        )
    );
    assert_eq!(
        (split.label(), split.value(), split.description()),
        (aside.label(), aside.value(), aside.description())
    );
}

fn pair_row(note: Option<&'static str>) -> Row {
    let row = Row::new(
        "pair",
        "Pair",
        Control::Buttons {
            presses: vec![
                Press::new("pair", "Pair").not_now(Some("pairing needs a gateway first")),
                Press::new("clear", "Clear").not_now(Some("nothing is paired yet")),
            ],
        },
    );
    match note {
        Some(n) => row.note(n),
        None => row,
    }
}

/// A grayed button's reason is drawn, not only published: the row's own note wins, else the reasons.
#[test]
fn a_grayed_buttons_reason_is_drawn_as_the_rows_note_when_it_has_none() {
    assert_eq!(
        drawn_note(&pair_row(None)).as_deref(),
        Some("pairing needs a gateway first. nothing is paired yet")
    );
    assert_eq!(
        drawn_note(&pair_row(Some("Pair a phone."))).as_deref(),
        Some("Pair a phone.")
    );
    // A row with nothing to say, and buttons all offered, draw no note.
    assert_eq!(drawn_note(&row("ring", "Ring")), None);
    let offered = Row::new(
        "b",
        "B",
        Control::Buttons {
            presses: vec![Press::new("go", "Go")],
        },
    );
    assert_eq!(drawn_note(&offered), None);
    // The same reason is said once.
    let twice = Row::new(
        "b",
        "B",
        Control::Buttons {
            presses: vec![
                Press::new("a", "A").not_now(Some("no gateway")),
                Press::new("b", "B").not_now(Some("no gateway")),
            ],
        },
    );
    assert_eq!(drawn_note(&twice).as_deref(), Some("no gateway"));
    assert_eq!(press_tip(&Press::new("a", "A")), None);
    assert_eq!(
        press_tip(&Press::new("a", "A").not_now(Some("why"))).as_deref(),
        Some("why")
    );
}

/// A value that needs more than one line goes under its name, full width; a short one stays beside.
#[test]
fn a_long_reading_goes_under_its_name_and_a_short_one_stays_beside() {
    let words = |w: &'static str| {
        Row::new(
            "v",
            "V",
            Control::Words {
                words: w.into(),
                warn: false,
            },
        )
    };
    assert_eq!(value_place(&words("0.1.13")), ValuePlace::Beside);
    assert_eq!(
        value_place(&words(
            "paired as host-a, now directly, 4 ms; reachable on the local network"
        )),
        ValuePlace::Below
    );
    assert_eq!(value_place(&words("a\nb")), ValuePlace::Below);
    assert_eq!(value_place(&row("ring", "Ring")), ValuePlace::Beside);
}

/// A note under a small control runs the row's full width; under a wide control it stays in the name's column.
#[test]
fn a_note_under_a_small_control_runs_full_width() {
    assert_eq!(note_span(&row("ring", "Ring")), NoteSpan::Full);
    assert_eq!(note_span(&pair_row(None)), NoteSpan::Full);
    let level = Row::new(
        "o",
        "O",
        Control::Level {
            value: 0.5,
            min: 0.0,
            max: 1.0,
            step: 0.1,
            words: "50 %".into(),
        },
    );
    assert_eq!(note_span(&level), NoteSpan::Column);
    assert_eq!(note_span(&look().rows[0]), NoteSpan::Column);
    assert_eq!(NOTE_LINES, 2);
}

/// The open item: a refused row carries a warn mark, set by row key.
#[test]
fn a_refused_row_carries_a_warn_mark_set_by_its_key() {
    let mut group = look();
    assert!(group.rows.iter().all(|r| !r.warned));
    assert!(group.warn_row("ring", true));
    assert!(!group.warn_row("nope", true));
    assert_eq!(
        group
            .rows
            .iter()
            .filter(|r| r.warned)
            .map(|r| r.key.as_ref())
            .collect::<Vec<_>>(),
        ["ring"]
    );
    let on_set: OnSet = Rc::new(|_, _, _, _| {});
    let node = read_back(row_element(
        &"look".into(),
        &group.rows[5],
        Layout::Split,
        SettingsInk::of(&Theme::fox()),
        on_set,
    ))
    .expect("a row");
    assert_eq!(node.description(), Some("needs attention"));
    group.warn_row("ring", false);
    assert!(!group.rows[5].warned);
}
