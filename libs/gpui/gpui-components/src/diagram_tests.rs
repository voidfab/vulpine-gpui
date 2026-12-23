use crate::diagram::{DiagramLook, DiagramView};

#[test]
fn director_diagram_flowchart_golden_and_hit() {
    let view = DiagramView::from_mermaid(
        "flowchart TB\n  A[Hear] --> B[Reply]",
        &DiagramLook::default(),
    )
    .unwrap();
    let text = view.text_fallback().unwrap();
    // Compact cells share the shaft with the lower edge of Hear and the
    // arrowhead with the upper edge of Reply. The wider label shifts left.
    assert_eq!(
        text,
        " ╭──────╮\n │ Hear │\n ╰───┬──╯\n     │\n╭────▼──╮\n│ Reply │\n╰───────╯\n"
    );
    let (index, node) = view
        .scene()
        .items
        .iter()
        .enumerate()
        .find(|(_, it)| it.label.as_ref().is_some_and(|l| l.label.text() == "Hear"))
        .unwrap();
    let p = node.bounds.center();
    assert_eq!(
        view.item_at([p.x, p.y], 2.),
        Some(("flowchart.node", index))
    );
    assert_eq!(view.item_at([-10., -10.], 1.), None);
}

#[test]
fn director_diagram_agentflow_hits_survive_recolouring() {
    let view = DiagramView::from_mermaid(
        "agentflow-beta TB\n a[\"Ask\"]@{ shape: input }\n b[\"Search\"]@{ shape: tool }\n a --> b",
        &DiagramLook::default(),
    )
    .unwrap();
    let second = view.clone().with_look(DiagramLook {
        contrast: true,
        ..Default::default()
    });
    assert!(std::ptr::eq(view.scene(), second.scene()));
    let text = view.text_fallback().unwrap();
    assert!(text.contains("Ask") && text.contains("Search"), "{text}");
    assert!(view
        .scene()
        .items
        .iter()
        .any(|it| it.role.as_str() == "agentflow.tool"));
}

#[test]
fn director_diagram_architecture_and_relationships_keep_named_nodes() {
    for (source, names) in [
        (
            "architecture-beta\n service api[API]\n service db[Store]\n api:B --> T:db",
            ["API", "Store"],
        ),
        (
            "erDiagram\n TEAM ||--o{ MEMBER : includes",
            ["TEAM", "MEMBER"],
        ),
    ] {
        let view = DiagramView::from_mermaid(source, &DiagramLook::default()).unwrap();
        for name in names {
            assert!(
                view.nodes().any(|(_, n)| n == name),
                "{source}: {:?}",
                view.nodes().collect::<Vec<_>>()
            );
        }
        assert!(view.scene().items.iter().any(|i| i.edge().is_some()));
        assert!(!view.fits(10.));
    }
}

#[test]
fn director_diagram_refuses_empty_oversized_and_unrepresentable_data() {
    for src in [
        "",
        "garbage",
        "flowchart TB\n A[abc\u{202e}xyz]",
        &"a".repeat(4097),
    ] {
        assert!(DiagramView::from_mermaid(src, &DiagramLook::default()).is_err());
    }
    let scene = limu_scene::Scene {
        diagram: "pie".into(),
        ..Default::default()
    };
    assert!(crate::diagram::terminal(&scene).is_err());
}

/// A layout pass that has no width yet leaves the diagram as it stands, and asks for no draw.
#[test]
fn a_width_that_is_none_changes_nothing() {
    let look = DiagramLook::default();
    let mut view = DiagramView::from_mermaid("flowchart LR\n  A --> B", &look).unwrap();
    assert!(view.fit(200., look));
    for width in [0., -4., f32::NAN, f32::INFINITY] {
        assert!(!view.fit(width, look), "{width}");
        assert_eq!(view.presentation().0, 200.);
    }
}
