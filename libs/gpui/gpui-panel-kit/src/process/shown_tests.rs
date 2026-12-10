use super::*;
use serde_json::json;

fn manifest() -> ProcessManifest {
    ProcessManifest::parse(
        &json!({
            "id": "sky", "name": "Night sky", "protocol": 1, "run": ["./sky"],
            "contributes": {
                "panels": [{"id": "sky", "label": "Night sky", "line": "Stars"}, {"id": "sky-2", "label": "Two", "line": "More"}],
                "status": [{"id": "count", "label": "Stars"}],
                "views": [{"id": "dome", "title": "The dome"}]
            }
        })
        .to_string(),
    )
    .unwrap()
}

fn status(text: &str) -> Out {
    Out::Status {
        id: "count".into(),
        text: text.into(),
        tone: Tone::Good,
        busy: false,
    }
}

#[test]
fn a_declared_status_changes_and_an_undeclared_one_is_ignored() {
    let mut shown: Shown<u32> = Shown::new(&manifest());
    assert_eq!(
        shown.words("sky"),
        [
            "Stars",
            "waiting",
            "The dome",
            "No picture yet.",
            "Night sky runs as its own program. It starts when this page opens."
        ]
    );
    shown.started();
    assert!(shown.apply(status("9 shining")));
    assert!(
        !shown.apply(status("9 shining")),
        "the same words again change nothing"
    );
    assert!(!shown.apply(Out::Status {
        id: "other".into(),
        text: "x".into(),
        tone: Tone::Plain,
        busy: false
    }));
    assert!(!shown.apply(Out::Unknown("view.splat".into())));
    assert!(!shown.apply(Out::Log {
        message: "hi".into()
    }));
    assert_eq!(
        shown.statuses("sky").next().unwrap().text.as_deref(),
        Some("9 shining")
    );
    assert_eq!(shown.statuses("sky-2").count(), 0);
    assert!(shown.apply(Out::StatusClear { id: "count".into() }));
    assert!(!shown.apply(Out::StatusClear { id: "count".into() }));
}

#[test]
fn a_frame_replaces_the_last_and_returns_it_to_be_freed() {
    let mut shown: Shown<u32> = Shown::new(&manifest());
    assert_eq!(shown.set_frame("dome", 1), Ok(None));
    assert_eq!(shown.set_frame("dome", 2), Ok(Some(1)));
    assert_eq!(shown.set_frame("nowhere", 3), Err(3));
    assert!(!shown.words("sky").contains(&NO_PICTURE.to_string()));
}

#[test]
fn tables_replace_by_id_go_to_their_panel_and_are_bounded() {
    let mut shown: Shown<u32> = Shown::new(&manifest());
    let rows = |n: usize| {
        (0..n)
            .map(|i| Row {
                label: format!("r{i}"),
                value: String::new(),
                tone: Tone::Plain,
            })
            .collect()
    };
    assert!(shown.apply(Out::Rows {
        id: "a".into(),
        panel: None,
        title: "A".into(),
        rows: rows(1)
    }));
    assert!(!shown.apply(Out::Rows {
        id: "a".into(),
        panel: None,
        title: "A".into(),
        rows: rows(1)
    }));
    assert!(shown.apply(Out::Rows {
        id: "a".into(),
        panel: None,
        title: "A".into(),
        rows: rows(2)
    }));
    assert!(shown.apply(Out::Rows {
        id: "b".into(),
        panel: Some("sky-2".into()),
        title: "B".into(),
        rows: rows(1)
    }));
    assert_eq!(shown.tables("sky").count(), 1);
    assert_eq!(shown.tables("sky-2").count(), 1);
    for i in 0..20 {
        shown.apply(Out::Rows {
            id: format!("t{i}"),
            panel: None,
            title: String::new(),
            rows: rows(1),
        });
    }
    assert_eq!(
        shown.tables("sky").count() + shown.tables("sky-2").count(),
        super::super::wire::MAX_TABLES
    );
}

#[test]
fn on_exit_everything_shown_is_dropped_and_a_crash_is_one_notice() {
    let mut shown: Shown<u32> = Shown::new(&manifest());
    shown.started();
    shown.apply(status("9 shining"));
    shown.apply(Out::Rows {
        id: "a".into(),
        panel: None,
        title: "A".into(),
        rows: Vec::new(),
    });
    shown.set_frame("dome", 7).unwrap();
    let freed = shown.on_exit_clear(
        false,
        Some(1),
        "starting\nTraceback (most recent call last):\nValueError: bad star\n\n",
    );
    assert_eq!(freed, [7]);
    assert_eq!(shown.run, RunState::Crashed);
    assert_eq!(
        shown.notice().unwrap().text,
        "Night sky stopped with an error (exit 1): ValueError: bad star"
    );
    assert_eq!(shown.notice().unwrap().tone, Tone::Bad);
    assert_eq!(
        shown.words("sky"),
        [
            "Stars",
            "waiting",
            "The dome",
            "No picture yet.",
            "Night sky stopped with an error (exit 1): ValueError: bad star",
            "It starts again when this page opens.",
        ]
    );
    // A start clears the notice; a clean exit leaves none.
    shown.started();
    assert!(shown.notice().is_none());
    shown.apply(status("again"));
    assert!(shown.on_exit_clear(true, Some(0), "").is_empty());
    assert_eq!(
        (shown.run.clone(), shown.notice()),
        (RunState::Stopped, None)
    );
    assert_eq!(shown.statuses("sky").next().unwrap().text, None);
    shown.could_not_start("no such file");
    assert_eq!(
        shown.notice().unwrap().text,
        "Night sky could not start: no such file"
    );
}
