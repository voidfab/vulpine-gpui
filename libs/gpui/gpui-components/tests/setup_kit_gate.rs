//! The setup widgets' native gate: `vulpine_gpui_components::checklist::gallery::SetupGallery` (a step rail, three
//! download bars, a grouped checklist) drawn headless on Metal and held against the blessed set
//! `tests/visual/kit-setup/metal-darwin` (suite `native-kit-setup`): at rest, a detail opened, a fix pressed, and the
//! keyboard's focus on a step (the ring must show). The tree test names every control, keeps waiting steps off the Tab
//! order, presses by role and name, and holds a window at rest to 0 asked frames.
//!
//! the native gate runs it with the kit's other gate tests; `VULPINE_NATIVE_GATE=update` blesses the set (refused under
//! CI). The captures land in `.t/native-gate/native-kit-setup` under the test target's temp folder.

#[path = "support/headless.rs"]
mod support;

use std::path::PathBuf;

use vulpine_gpui_components::checklist::gallery::{self, SetupGallery};
use vulpine_gpui_components::gpui::{AnyWindowHandle, AppContext, WindowHandle};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_gate::gate::{out_dir, BaselinePolicy, BaselineSet, Headless, Outcome};

const WIDTH: f32 = 1280.0;
const HEIGHT: f32 = 800.0;

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn open(gate: &mut Headless) -> (WindowHandle<Root>, AnyWindowHandle) {
    let handle = gate
        .open("vulpine · setup kit", WIDTH, HEIGHT, |window, cx| {
            let view = gallery::open(cx);
            cx.new(|cx| Root::new(view, window, cx))
        })
        .expect("the setup gallery opens headless");
    (handle, handle.into())
}

fn read<T>(
    gate: &mut Headless,
    handle: &WindowHandle<Root>,
    f: impl FnOnce(&SetupGallery) -> T,
) -> T {
    gate.app()
        .read_window(handle, |root, cx| {
            let view = root
                .read(cx)
                .view()
                .clone()
                .downcast::<SetupGallery>()
                .expect("the gallery view");
            f(view.read(cx))
        })
        .expect("read the window")
}

/// How many frames the window asked for since it last drew.
fn asked_frames(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("frames")
}

#[test]
fn the_setup_gallery_states_match_their_baselines() {
    let policy = BaselinePolicy::from_env().expect("VULPINE_NATIVE_GATE");
    let mut set = BaselineSet::open(
        crate_dir().join("tests/visual/kit-setup/metal-darwin"),
        out_dir(
            std::path::Path::new(env!("CARGO_TARGET_TMPDIR")),
            "native-kit-setup",
        ),
        "native-kit-setup",
        policy,
    )
    .expect("the set opens");
    let mut findings = Vec::new();
    let mut shoot = |gate: &mut Headless, window: AnyWindowHandle, name: &str| {
        let shot = gate.capture(window).expect("capture");
        assert_eq!(shot.dimensions(), (2560, 1600), "{name}: scale 2");
        match set.apply(name, &shot) {
            Ok(Outcome::Matched(c)) => eprintln!("{name}: matched ({} pixels moved)", c.differing),
            Ok(other) => eprintln!("{name}: {other:?}"),
            Err(e) => findings.push(e),
        }
    };
    // Each state in a fresh window, so one state's focus does not ride into the next one's pixels.
    let mut gate = support::headless();
    let (_, window) = open(&mut gate);
    shoot(&mut gate, window, "setup-rest@1280");

    let (_, window) = open(&mut gate);
    gate.activate(window, "Button", "Details for brain:provider")
        .expect("open the detail");
    shoot(&mut gate, window, "setup-detail@1280");

    let (_, window) = open(&mut gate);
    gate.activate(window, "Button", "Start the gateway, launchd:gateway")
        .expect("press the fix");
    shoot(&mut gate, window, "setup-fixed@1280");

    let (_, window) = open(&mut gate);
    gate.tab(window).expect("Tab");
    shoot(&mut gate, window, "setup-focus@1280");

    if let Err(e) = set.finish() {
        findings.push(e);
    }
    assert!(
        findings.is_empty(),
        "visual findings:\n{}",
        findings.join("\n")
    );
}

#[test]
fn the_setup_tree_names_every_control_skips_waiting_steps_and_rests_at_zero_frames() {
    let mut gate = support::headless();
    let (handle, window) = open(&mut gate);
    let tree = gate.tree(window).expect("a tree");
    assert_eq!(tree.unnamed_controls(), Vec::<String>::new());
    assert_eq!(
        tree.one("List", "Setup steps").unwrap().value.as_deref(),
        Some("Step 5 of 7")
    );
    assert_eq!(
        tree.one("List", "The doctor").unwrap().value.as_deref(),
        Some("3 of 6 ready")
    );
    assert_eq!(
        tree.one("ProgressIndicator", "Qwen3-TTS talker")
            .unwrap()
            .value
            .as_deref(),
        Some("612 MB of 993 MB (61 %), resumed at 400 MB")
    );
    // Reached steps are buttons; the two waiting ones are list items, never a Tab stop.
    for done in ["Welcome", "Permissions", "Runtime", "Models", "Doctor"] {
        assert!(tree.one("Button", done).is_ok(), "{done} is a button");
    }
    for waiting in ["First turn", "Done"] {
        assert!(
            tree.one("ListItem", waiting).is_ok(),
            "{waiting} is an item"
        );
    }
    let stops = tree.tab_stop_count as usize;
    let walk = gate.tab_walk(window, stops).expect("Tab walk");
    for stop in &walk {
        let node = stop.node.as_ref().expect("a focused node");
        assert!(node.named(), "{} without a name", node.role);
        assert_ne!(node.role, "ListItem", "a waiting step took the focus");
    }

    // At rest: drawn again, nothing changed, no frame asked.
    for _ in 0..3 {
        gate.draw(window).unwrap();
        assert_eq!(
            asked_frames(&mut gate, window),
            0,
            "a gallery at rest asks no frame"
        );
    }

    // A press by role and name reaches the view: the fix turns its row and its follower ready.
    gate.activate(window, "Button", "Start the gateway, launchd:gateway")
        .unwrap();
    assert_eq!(
        read(&mut gate, &handle, |g| g
            .pressed()
            .iter()
            .map(|k| k.to_string())
            .collect::<Vec<_>>()),
        vec!["launchd:gateway".to_string()]
    );
    let tree = gate.tree(window).unwrap();
    assert_eq!(
        tree.one("List", "The doctor").unwrap().value.as_deref(),
        Some("5 of 6 ready")
    );
    assert!(tree
        .one("Button", "Start the gateway, launchd:gateway")
        .is_err());
    // A reached step goes back; a waiting one cannot be pressed.
    gate.activate(window, "Button", "Models").unwrap();
    assert_eq!(
        read(&mut gate, &handle, |g| g.looking_at().clone()),
        "models"
    );
    assert!(gate.activate(window, "Button", "First turn").is_err());
    gate.draw(window).unwrap();
    assert_eq!(
        asked_frames(&mut gate, window),
        0,
        "still at rest after the presses"
    );
}
