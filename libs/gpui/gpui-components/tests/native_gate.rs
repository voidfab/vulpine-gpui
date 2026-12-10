//! The native gate over the kit: the kit gallery drawn headless on Metal and held against its blessed set, its
//! accessibility tree read in process, and the cached-view defect other GPUI apps showed (OneTerm's
//! `cached_unless_a11y`; gpui-pre 0.3.7/0.3.9 drop a reused cached view's nodes).
//!
//! the native gate runs it (`cargo test --release --test native_gate`); `VULPINE_NATIVE_GATE=update` blesses the set
//! (`tests/visual/baselines/metal-darwin`), refused under CI. The captures land in `<VULPINE_NATIVE_GATE_OUT>/kit`
//! when that is set, else in cargo's target tmp folder.

#[path = "support/headless.rs"]
mod support;

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use vulpine_gpui_components::a11y::labeled;
use vulpine_gpui_components::gallery::Gallery;
use vulpine_gpui_components::gpui::{
    div, AnyView, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    Render, Role, StatefulInteractiveElement, StyleRefinement, Styled, Window,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_gate::gate::{
    name_changes, out_dir, BaselinePolicy, BaselineSet, Headless, Outcome,
};

const WIDTH: f32 = 1280.0;
const HEIGHT: f32 = 800.0;

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn open_gallery(
    gate: &mut Headless,
) -> (
    vulpine_gpui_components::gpui::WindowHandle<Root>,
    vulpine_gpui_components::gpui::AnyWindowHandle,
) {
    let handle = gate
        .open("vulpine · native kit", WIDTH, HEIGHT, |window, cx| {
            let gallery = cx.new(|_| Gallery::new(None));
            cx.new(|cx| Root::new(gallery, window, cx))
        })
        .expect("the gallery opens headless");
    (handle, handle.into())
}

/// Every kit-gallery state against the blessed set: at rest, the rows compacted, a row added. The states are
/// reached through the tree (by role and name), not by poking the view, so the driver is exercised with the pixels.
#[test]
fn the_kit_gallery_states_match_their_baselines() {
    let policy = BaselinePolicy::from_env().expect("VULPINE_NATIVE_GATE");
    let mut set = BaselineSet::open(
        crate_dir().join("tests/visual/baselines/metal-darwin"),
        out_dir(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")), "kit"),
        "native-kit",
        policy,
    )
    .expect("the set opens");
    let mut gate = support::headless();
    let (_, window) = open_gallery(&mut gate);
    let mut findings = Vec::new();
    let mut shoot = |gate: &mut Headless, set: &mut BaselineSet, name: &str| {
        let shot = gate.capture(window).expect("capture");
        assert_eq!(
            shot.dimensions(),
            (2560, 1600),
            "the test window draws at scale 2"
        );
        match set.apply(name, &shot) {
            Ok(Outcome::Matched(c)) => {
                eprintln!("{name}: matched ({} pixels moved)", c.differing)
            }
            Ok(other) => eprintln!("{name}: {other:?}"),
            Err(e) => findings.push(e),
        }
    };
    shoot(&mut gate, &mut set, "idle@1280");
    gate.activate(window, "Button", "Compact rows")
        .expect("Compact rows");
    shoot(&mut gate, &mut set, "compact@1280");
    gate.activate(window, "Button", "Add a row")
        .expect("Add a row");
    shoot(&mut gate, &mut set, "added@1280");
    if let Err(e) = set.finish() {
        findings.push(e);
    }
    assert!(
        findings.is_empty(),
        "visual findings:\n{}",
        findings.join("\n")
    );
}

/// The tree gate on the gallery: every control named, names stable across two frames, Tab walks the controls in
/// reading order and wraps, and pressing a control by role and name reaches the view.
#[test]
fn the_kit_gallery_tree_names_every_control_and_tab_follows_reading_order() {
    let mut gate = support::headless();
    let (handle, window) = open_gallery(&mut gate);
    let first = gate.tree(window).expect("a tree");
    assert!(first.nodes.len() >= 15, "{} nodes", first.nodes.len());
    assert_eq!(
        first.unnamed_controls(),
        Vec::<String>::new(),
        "controls without a name"
    );

    // Two frames, nothing changed in between: the same nodes under the same names.
    gate.app()
        .update_window(window, |_, window, _| window.refresh())
        .unwrap();
    gate.draw(window).unwrap();
    let second = gate.tree(window).unwrap();
    assert!(second.frame_number > first.frame_number, "a second frame");
    assert_eq!(name_changes(&first, &second), Vec::<String>::new());

    // Tab: every stop is a named node, the stops come in reading order, and the walk wraps to the first.
    let stops_n = second.tab_stop_count as usize;
    assert!(stops_n >= 3, "{stops_n} tab stops");
    eprintln!(
        "kit tree: {} nodes, {} controls, {stops_n} tab stops",
        second.nodes.len(),
        second.preorder().iter().filter(|n| n.interactive()).count()
    );
    let walk = gate.tab_walk(window, stops_n + 1).unwrap();
    let mut ids = Vec::new();
    for (i, stop) in walk.iter().enumerate() {
        assert!(stop.focused, "stop {i}: Tab left no focus");
        let node = stop
            .node
            .as_ref()
            .unwrap_or_else(|| panic!("stop {i}: the focus has no accessibility node"));
        assert!(node.named(), "stop {i}: {} without a name", node.role);
        ids.push(node.id.clone());
    }
    assert_eq!(ids[stops_n], ids[0], "Tab wraps to the first stop");
    let visited = &ids[..stops_n];
    let reading: Vec<String> = second
        .preorder()
        .into_iter()
        .filter(|n| visited.contains(&n.id))
        .map(|n| n.id.clone())
        .collect();
    assert_eq!(visited, reading.as_slice(), "Tab order is reading order");
    for control in second.preorder().into_iter().filter(|n| n.interactive()) {
        assert!(
            visited.contains(&control.id),
            "{} {:?} is not reachable by Tab",
            control.role,
            control.label
        );
    }

    // A press by role and name reaches the view; a missing or doubled name is refused.
    gate.activate(window, "Button", "Add a row").unwrap();
    let rows = gate
        .app()
        .read_window(&handle, |root, cx| {
            root.read(cx)
                .view()
                .clone()
                .downcast::<Gallery>()
                .ok()
                .map(|g| g.read(cx).rows())
        })
        .unwrap();
    assert_eq!(rows, Some(5));
    let list = gate.tree(window).unwrap();
    assert_eq!(
        list.one("List", "Recent turns")
            .unwrap()
            .description
            .as_deref(),
        Some("5 turns"),
        "the count is the description; the name stays"
    );
    assert!(gate.activate(window, "Button", "Launch").is_err());
}

// ------------------------------------------------------------------------------------------------ canaries

/// A label that counts, the defect we measured at 1,700 AXTitleChanged a second.
struct CountingLabel(usize);

impl Render for CountingLabel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0 += 1;
        div()
            .size_full()
            .child(labeled("ticks", Role::Status, format!("{} ticks", self.0)))
    }
}

/// A control raw GPUI lets through: a role and no name.
struct Unnamed;

impl Render for Unnamed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            div()
                .id("bare")
                .role(Role::Button)
                .focusable()
                .on_click(|_, _, _| {})
                .child("Go"),
        )
    }
}

/// The gate must fail on what it guards against: a counting name and a nameless control (a gate that silently
/// stops finding things is caught here, as Vigil's canary page catches its own).
#[test]
fn the_tree_gate_catches_its_canaries() {
    let mut gate = support::headless();
    let counting = gate
        .open("canary", 400.0, 200.0, |_, cx| cx.new(|_| CountingLabel(0)))
        .unwrap();
    let a = gate.tree(counting.into()).unwrap();
    gate.app()
        .update_window(counting.into(), |_, window, _| window.refresh())
        .unwrap();
    gate.draw(counting.into()).unwrap();
    let b = gate.tree(counting.into()).unwrap();
    assert_eq!(name_changes(&a, &b).len(), 1, "a counting name is caught");

    let unnamed = gate
        .open("canary", 400.0, 200.0, |_, cx| cx.new(|_| Unnamed))
        .unwrap();
    let t = gate.tree(unnamed.into()).unwrap();
    assert_eq!(t.unnamed_controls().len(), 1, "a nameless button is caught");
}

// ------------------------------------------------------------------------------------------------ defect (a)

/// A child view with labeled rows that counts its renders.
struct Rows {
    renders: Arc<AtomicUsize>,
}

impl Render for Rows {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.renders.fetch_add(1, Ordering::SeqCst);
        let mut list = labeled("cached-rows", Role::List, "Cached rows")
            .flex()
            .flex_col();
        for i in 0..3usize {
            list = list.child(labeled(
                ("cached-row", i),
                Role::ListItem,
                format!("Row {i}"),
            ));
        }
        list
    }
}

/// A parent that draws the child through `AnyView::cached` and a counter of its own.
struct Parent {
    child: Entity<Rows>,
    ticks: usize,
}

impl Render for Parent {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.ticks += 1;
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(labeled("parent", Role::Region, "Parent").description(format!("{}", self.ticks)))
            .child(AnyView::from(self.child.clone()).cached(StyleRefinement::default().size_full()))
    }
}

/// Defect (a), OneTerm's and the original's: a view drawn from the cache on the next frame keeps its accessibility
/// nodes. The parent re-renders (it was notified), the child does not (its render count stays where opening the window
/// left it), and the child's list and rows are still in the tree each later frame sent. On gpui-pre 0.3.9 this fails
/// (the nodes are gone); gpui-fast 0.1.9 replays them (src/fast/a11y.rs).
#[test]
fn a_cached_view_keeps_its_nodes_on_the_next_frame() {
    let mut gate = support::headless();
    let renders = Arc::new(AtomicUsize::new(0));
    let r = Arc::clone(&renders);
    let handle = gate
        .open("cached", 600.0, 400.0, move |_, cx| {
            let child = cx.new(|_| Rows { renders: r });
            cx.new(|_| Parent { child, ticks: 0 })
        })
        .unwrap();
    let window = handle.into();
    let first = gate.tree(window).unwrap();
    assert_eq!(
        first.find("ListItem", "Row 1").len(),
        1,
        "frame one has the rows"
    );
    // Opening draws the child (a window's first frames do not reuse a cache); from here it must come from the cache.
    let settled = renders.load(Ordering::SeqCst);
    assert!(settled >= 1, "the child drew");
    eprintln!("cached view: {settled} renders while the window opened, then none");
    let ticks = |t: &vulpine_gpui_gate::gate::Tree| -> usize {
        let parent = t.one("Region", "Parent").unwrap();
        parent.description.as_deref().unwrap().parse().unwrap()
    };
    let ticks0 = ticks(&first);

    for frame in 1..=3usize {
        gate.app()
            .update_window(window, |root, _, cx| {
                let parent = root.downcast::<Parent>().unwrap();
                parent.update(cx, |_, cx| cx.notify());
            })
            .unwrap();
        gate.draw(window).unwrap();
        let tree = gate.tree(window).unwrap();
        assert!(tree.frame_number > first.frame_number);
        assert_eq!(
            renders.load(Ordering::SeqCst),
            settled,
            "frame {frame}: the child came from the cache"
        );
        assert_eq!(
            ticks(&tree),
            ticks0 + frame,
            "frame {frame}: the parent re-rendered"
        );
        for name in ["Cached rows", "Row 0", "Row 1", "Row 2"] {
            let role = if name == "Cached rows" {
                "List"
            } else {
                "ListItem"
            };
            assert_eq!(
                tree.find(role, name).len(),
                1,
                "frame {frame}: the cached view's {role} {name:?} is missing"
            );
        }
        assert_eq!(name_changes(&first, &tree).len(), 0, "frame {frame}");
    }
}
