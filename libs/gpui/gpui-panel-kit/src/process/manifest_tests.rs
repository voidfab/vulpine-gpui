//! The first test, after pi-gpui's `manifest_validation` (plugins.rs): a good manifest reads; a protocol that does not
//! match, a `contributes` key this host does not know and an empty `run` are each refused, in words.

use super::*;
use serde_json::json;

fn good() -> Value {
    json!({
        "id": "clock",
        "name": "Clock",
        "version": "0.1.0",
        "protocol": PROTOCOL,
        "run": ["python3", "panel.py"],
        "contributes": {
            "panels": [
                {"id": "clock", "label": "Clock", "line": "The time, drawn by a script", "feeds": ["get_admin_health"]},
                {"id": "clock-world", "label": "World clock", "line": "Other cities"}
            ],
            "status": [{"id": "beat", "label": "Beat"}, {"id": "zones", "label": "Zones", "panel": "clock-world"}],
            "views": [{"id": "face", "title": "Face", "width": 320, "height": 120}]
        }
    })
}

fn parse(value: &Value) -> Result<ProcessManifest, Vec<String>> {
    ProcessManifest::parse(&value.to_string())
}

#[test]
fn a_good_manifest_reads_with_its_defaults() {
    let m = parse(&good()).expect("a good manifest");
    assert_eq!(
        (m.id.as_str(), m.name.as_str(), m.protocol),
        ("clock", "Clock", 1)
    );
    assert_eq!(m.run, ["python3", "panel.py"]);
    assert_eq!(m.contributes.panels.len(), 2);
    assert_eq!(m.contributes.panels[0].feeds, ["get_admin_health"]);
    assert!(m.contributes.panels[1].feeds.is_empty());
    // A status or a picture that names no panel is the first panel's.
    assert_eq!(m.contributes.status[0].panel, "clock");
    assert_eq!(m.contributes.status[1].panel, "clock-world");
    assert_eq!(m.views_of("clock").count(), 1);
    assert_eq!(
        m.status_of("clock-world")
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["zones"]
    );
    assert_eq!(m.first_panel(), "clock");
}

#[test]
fn a_protocol_this_host_does_not_speak_is_not_loaded() {
    let mut v = good();
    v["protocol"] = json!(99);
    let problems = parse(&v).unwrap_err();
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert!(
        problems[0].contains("protocol 99") && problems[0].contains("speaks protocol 1"),
        "{}",
        problems[0]
    );
    v["protocol"] = json!("1");
    assert!(parse(&v).unwrap_err()[0].contains("protocol ?"));
}

#[test]
fn an_unknown_contribution_is_refused() {
    let mut v = good();
    v["contributes"]["commands"] = json!([{"id": "clock.go"}]);
    let problems = parse(&v).unwrap_err();
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert!(
        problems[0].starts_with("contributes.commands:"),
        "{}",
        problems[0]
    );
}

#[test]
fn an_empty_run_is_refused() {
    for run in [
        json!([]),
        json!([""]),
        json!("python3 panel.py"),
        Value::Null,
    ] {
        let mut v = good();
        v["run"] = run.clone();
        let problems = parse(&v).unwrap_err();
        assert!(
            problems.iter().any(|p| p.starts_with("run:")),
            "{run}: {problems:#?}"
        );
    }
}

#[test]
fn a_run_that_leaves_the_panel_folder_is_refused() {
    // A parent folder, spelled at run time (the library boundary refuses a literal one).
    let up = |rest: &str| [".", ".", "/", rest].concat();
    for run in [
        json!([up("x")]),
        json!(["python3", "./a/../../b.py"]),
        json!(["/bin/sh", up("up.sh")]),
    ] {
        let mut v = good();
        v["run"] = run.clone();
        let problems = parse(&v).unwrap_err();
        assert!(
            problems
                .iter()
                .any(|p| p.contains("leaves the panel folder")),
            "{run}: {problems:#?}"
        );
    }
    // An absolute program is the one the person named (documented); a bare one is found on PATH.
    let mut v = good();
    v["run"] = json!(["/usr/bin/python3", "./panel.py"]);
    assert!(parse(&v).is_ok());
}

#[test]
fn every_other_rule_is_named() {
    let v = json!({
        "id": "clock",
        "name": "",
        "protocol": PROTOCOL,
        "run": ["./panel.py"],
        "contributes": {
            "panels": [
                {"id": "weather", "label": "Weather", "line": "Not this process's"},
                {"id": "clock-2", "label": "", "line": "ok", "feeds": ["Bad Feed", "get_admin_health", "get_admin_health"]}
            ],
            "status": [{"id": "s", "label": "S", "panel": "nowhere"}, {"id": "s", "label": "Again"}],
            "views": [{"id": "face", "title": "Face", "width": 4, "height": 120}]
        }
    });
    let problems = parse(&v).unwrap_err();
    let wanted = [
        "name is empty",
        "panel \"weather\": its id starts with the process's",
        "panel \"clock-2\": label is empty",
        "panel \"clock-2\": feed \"Bad Feed\"",
        "panel \"clock-2\": feed \"get_admin_health\" is listed twice",
        "status \"s\": no panel \"nowhere\"",
        "status \"s\" is listed twice",
        "view \"face\": width 4",
    ];
    for want in wanted {
        assert!(
            problems.iter().any(|p| p.starts_with(want)),
            "{want}: {problems:#?}"
        );
    }
    assert_eq!(problems.len(), wanted.len(), "{problems:#?}");
    let mut bad_id = good();
    bad_id["id"] = json!("Clock");
    let problems = parse(&bad_id).unwrap_err();
    assert!(problems[0].starts_with("id \"Clock\""), "{problems:#?}");
    assert_eq!(
        problems.len(),
        1,
        "a bad process id is one problem, not one per panel: {problems:#?}"
    );
    assert!(
        parse(&json!({"id": "x", "protocol": 1, "run": ["x"], "contributes": {"panels": []}}))
            .unwrap_err()
            .iter()
            .any(|p| p.contains("at least one panel"))
    );
    assert!(ProcessManifest::parse("not json").unwrap_err()[0].starts_with("panel.json:"));
}

#[test]
fn a_folder_is_named_by_its_process() {
    let root = std::env::temp_dir().join(format!("gpui-panel-kit-process-{}", std::process::id()));
    let dir = root.join("other");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(MANIFEST_FILE), good().to_string()).unwrap();
    let problems = ProcessManifest::read(&dir).unwrap_err();
    assert!(
        problems[0].contains("name the folder by its id"),
        "{problems:#?}"
    );
    let named = root.join("clock");
    std::fs::create_dir_all(&named).unwrap();
    std::fs::write(named.join(MANIFEST_FILE), good().to_string()).unwrap();
    assert_eq!(ProcessManifest::read(&named).unwrap().id, "clock");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn discover_reads_each_manifest_folder_and_names_each_broken_one() {
    let root = std::env::temp_dir().join(format!("gpui-panel-kit-discover-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (name, text) in [
        ("clock", good().to_string()),
        ("broken", "{".to_string()),
        ("_draft", good().to_string()),
    ] {
        std::fs::create_dir_all(root.join(name)).unwrap();
        std::fs::write(root.join(name).join(MANIFEST_FILE), text).unwrap();
    }
    std::fs::create_dir_all(root.join("compiled")).unwrap();
    std::fs::write(root.join("compiled/panel.rs"), "").unwrap();
    let (found, problems) = discover(&root);
    assert_eq!(
        found
            .iter()
            .map(|f| f.manifest.id.as_str())
            .collect::<Vec<_>>(),
        ["clock"]
    );
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert!(
        problems[0].starts_with("broken: panel.json:"),
        "{}",
        problems[0]
    );
    assert_eq!(discover(&root.join("none")), (Vec::new(), Vec::new()));
    std::fs::remove_dir_all(&root).ok();
}
