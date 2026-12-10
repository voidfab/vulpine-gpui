use super::*;

/// A card as the kit draws one: a group named by its title, a heading, a value, a button and a status line.
fn card(value: &str, extra: bool) -> Tree {
    let mut nodes = serde_json::json!({
        "a": {"accesskit_id": "1", "aria": {"role": "Window", "label": "Admin"}, "children": ["b"]},
        "b": {"accesskit_id": "10", "aria": {"role": "Group", "label": "Speed and load"}, "children": ["c", "d", "e"]},
        "c": {"accesskit_id": "11", "aria": {"role": "Heading", "label": "Speed and load"}},
        "d": {"accesskit_id": "12", "aria": {"role": "Meter", "label": "Turn p50", "value": value,
              "description": "budget 900 ms"}},
        "e": {"accesskit_id": "13", "aria": {"role": "Button", "label": "Rearrange", "on_action": ["Click", "Focus"]}},
    });
    if extra {
        nodes["b"]["children"] = serde_json::json!(["c", "d", "e", "f"]);
        nodes["f"] = serde_json::json!({"accesskit_id": "14", "aria": {"role": "Status", "label": "Slow turns"}});
    }
    Tree::parse(
        &serde_json::json!({"root": "a", "nodes": nodes, "frame": {"frame_number": 3}}).to_string(),
    )
    .expect("the dump")
}

#[test]
fn the_compact_tree_reads_in_order_one_node_a_line() {
    assert_eq!(
        card("420 ms", false).compact(),
        concat!(
            "Window \"Admin\"\n",
            "  Group \"Speed and load\"\n",
            "    Heading \"Speed and load\"\n",
            "    Meter \"Turn p50\" = \"420 ms\" (budget 900 ms)\n",
            "    Button \"Rearrange\"\n",
        )
    );
}

#[test]
fn the_diff_names_a_new_node_a_changed_value_and_the_parent_whose_children_moved() {
    let changes = card("480 ms", true).diff(&card("420 ms", false));
    let lines: Vec<String> = changes.iter().map(ToString::to_string).collect();
    assert_eq!(
        lines,
        [
            "changed: Group \"Speed and load\" (10): children 3 -> 4;",
            "changed: Meter \"Turn p50\" = \"480 ms\" (budget 900 ms) (12): value Some(\"420 ms\") -> Some(\"480 ms\");",
            "new: Status \"Slow turns\" (14)",
        ]
    );
    // The way back: the node is gone and the value moves back; the same frame twice moves nothing.
    let back: Vec<String> = card("420 ms", false)
        .diff(&card("480 ms", true))
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        back.last().map(String::as_str),
        Some("gone: Status \"Slow turns\" (14)")
    );
    assert!(card("420 ms", false)
        .diff(&card("420 ms", false))
        .is_empty());
}

#[test]
fn by_ands_its_parts_and_a_miss_names_them() {
    let tree = card("420 ms", false);
    assert_eq!(
        tree.get(&By::role("Button").label("Rearrange"))
            .map(|n| n.id.as_str()),
        Ok("13")
    );
    assert_eq!(tree.query(&By::new().label_contains("Speed")).len(), 2);
    assert_eq!(
        tree.query(&By::role("Heading").label_contains("Speed"))
            .len(),
        1
    );
    assert_eq!(
        tree.get(&By::role("Meter").value("420 ms"))
            .map(|n| n.id.as_str()),
        Ok("12")
    );
    assert_eq!(
        tree.get(&By::role("Button").predicate("pressable", |n| n.interactive()))
            .map(|n| n.id.as_str()),
        Ok("13")
    );
    let miss = tree.get(&By::role("Button").label("Apply")).unwrap_err();
    assert_eq!(miss, "no node matches By(role Button, name \"Apply\")");
    let many = tree.get(&By::new().label_contains("Speed")).unwrap_err();
    assert_eq!(many, "2 nodes match By(name containing \"Speed\")");
}
