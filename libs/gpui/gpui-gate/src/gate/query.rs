//! The tree read three more ways, for a gate that names what it holds and a review that reads what moved.
//!
//! - [`Tree::compact`]: the tree as indented lines in reading order, one node a line (`Role "name" = value
//!   (description)`), a golden a test holds and a person reads.
//! - [`Tree::diff`]: what moved since an earlier frame's tree, keyed by AccessKit id (stable across frames): a node
//!   gone, a node new, or a node whose role, name, description, value, actions or children changed.
//! - [`By`]: a query, its parts ANDed (a role, an exact name, a name containing, a value, a predicate), whose
//!   `Debug` names every part, so a miss says what was asked.
//!
//! After [gpui-agent](https://github.com/wsp-labs/gpui-agent)'s tree diff (Apache-2.0) and egui_kittest's `By` (MIT OR
//! Apache-2.0), patterns only.

use std::collections::BTreeSet;
use std::fmt;

use super::{GateResult, Tree, TreeNode};

impl Tree {
    /// The nodes in reading order with their depth under the root, each once.
    fn preorder_depth(&self) -> Vec<(usize, &TreeNode)> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        let mut stack: Vec<(usize, &str)> = self.root.iter().map(|r| (0, r.as_str())).collect();
        while let Some((depth, key)) = stack.pop() {
            if !seen.insert(key) {
                continue;
            }
            let Some(node) = self.nodes.get(key) else {
                continue;
            };
            out.push((depth, node));
            for child in node.children.iter().rev() {
                stack.push((depth + 1, child));
            }
        }
        out
    }

    /// The tree as indented lines in reading order: `Role "name" = value (description)`, two spaces a level; a part
    /// the node does not have is left out.
    pub fn compact(&self) -> String {
        let mut out = String::new();
        for (depth, n) in self.preorder_depth() {
            out.push_str(&"  ".repeat(depth));
            out.push_str(&describe(n));
            out.push('\n');
        }
        out
    }

    /// What moved from `prev` (an earlier frame's tree) to this one, by AccessKit id, in this tree's reading order
    /// (a node gone last, in `prev`'s).
    pub fn diff(&self, prev: &Tree) -> Vec<Change> {
        let before: std::collections::BTreeMap<&str, &TreeNode> = prev
            .preorder()
            .into_iter()
            .map(|n| (n.id.as_str(), n))
            .collect();
        let now = self.preorder();
        let ids = |tree: &Tree, n: &TreeNode| -> Vec<String> {
            n.children
                .iter()
                .filter_map(|k| tree.nodes.get(k).map(|c| c.id.clone()))
                .collect()
        };
        let mut out = Vec::new();
        let mut kept = BTreeSet::new();
        for n in &now {
            let Some(was) = before.get(n.id.as_str()) else {
                out.push(Change::New(describe(n), n.id.clone()));
                continue;
            };
            kept.insert(n.id.as_str());
            let mut fields = Vec::new();
            if was.role != n.role {
                fields.push(Field::Role(was.role.clone(), n.role.clone()));
            }
            if was.label != n.label {
                fields.push(Field::Name(was.label.clone(), n.label.clone()));
            }
            if was.description != n.description {
                fields.push(Field::Description(
                    was.description.clone(),
                    n.description.clone(),
                ));
            }
            if was.value != n.value {
                fields.push(Field::Value(was.value.clone(), n.value.clone()));
            }
            if was.actions != n.actions {
                fields.push(Field::Actions(was.actions.clone(), n.actions.clone()));
            }
            let (a, b) = (ids(prev, was), ids(self, n));
            if a != b {
                fields.push(Field::Children(a, b));
            }
            if !fields.is_empty() {
                out.push(Change::Changed(describe(n), n.id.clone(), fields));
            }
        }
        for was in prev.preorder() {
            if !kept.contains(was.id.as_str()) {
                out.push(Change::Gone(describe(was), was.id.clone()));
            }
        }
        out
    }

    /// Every node `by` matches, in reading order.
    pub fn query(&self, by: &By) -> Vec<&TreeNode> {
        self.preorder()
            .into_iter()
            .filter(|n| by.matches(n))
            .collect()
    }

    /// The one node `by` matches, or why not (the query's every part named).
    pub fn get(&self, by: &By) -> GateResult<&TreeNode> {
        match self.query(by).as_slice() {
            [one] => Ok(one),
            [] => Err(format!("no node matches {by:?}")),
            many => Err(format!("{} nodes match {by:?}", many.len())),
        }
    }
}

/// A node as one line: `Role "name" = value (description)`.
pub fn describe(n: &TreeNode) -> String {
    let mut s = n.role.clone();
    if let Some(label) = &n.label {
        s.push_str(&format!(" {label:?}"));
    }
    if let Some(value) = &n.value {
        s.push_str(&format!(" = {value:?}"));
    }
    if let Some(description) = &n.description {
        s.push_str(&format!(" ({description})"));
    }
    s
}

/// One node's move between two frames (see [`Tree::diff`]): the node as it reads now (or last read), its id.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    New(String, String),
    Gone(String, String),
    Changed(String, String, Vec<Field>),
}

/// A part of a node that changed: (before, after).
#[derive(Clone, Debug, PartialEq)]
pub enum Field {
    Role(String, String),
    Name(Option<String>, Option<String>),
    Description(Option<String>, Option<String>),
    Value(Option<String>, Option<String>),
    Actions(Vec<String>, Vec<String>),
    /// The children by AccessKit id.
    Children(Vec<String>, Vec<String>),
}

impl fmt::Display for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Change::New(node, id) => write!(f, "new: {node} ({id})"),
            Change::Gone(node, id) => write!(f, "gone: {node} ({id})"),
            Change::Changed(node, id, fields) => {
                write!(f, "changed: {node} ({id}):")?;
                for field in fields {
                    match field {
                        Field::Role(a, b) => write!(f, " role {a} -> {b};")?,
                        Field::Name(a, b) => write!(f, " name {a:?} -> {b:?};")?,
                        Field::Description(a, b) => write!(f, " description {a:?} -> {b:?};")?,
                        Field::Value(a, b) => write!(f, " value {a:?} -> {b:?};")?,
                        Field::Actions(a, b) => write!(f, " actions {a:?} -> {b:?};")?,
                        Field::Children(a, b) => {
                            write!(f, " children {} -> {};", a.len(), b.len())?
                        }
                    }
                }
                Ok(())
            }
        }
    }
}

/// A named part of a [`By`]: the node passes or not.
type Test = Box<dyn Fn(&TreeNode) -> bool>;

/// A query of the tree, its parts ANDed. `By::role("Button").label("Apply")`.
#[derive(Default)]
pub struct By {
    role: Option<String>,
    label: Option<String>,
    label_contains: Option<String>,
    value: Option<String>,
    predicate: Option<(String, Test)>,
}

impl By {
    /// Any node.
    pub fn new() -> By {
        By::default()
    }

    /// Nodes with this role.
    pub fn role(role: impl Into<String>) -> By {
        By::new().with_role(role)
    }

    /// And this role.
    pub fn with_role(mut self, role: impl Into<String>) -> By {
        self.role = Some(role.into());
        self
    }

    /// And exactly this name.
    pub fn label(mut self, label: impl Into<String>) -> By {
        self.label = Some(label.into());
        self
    }

    /// And a name containing this.
    pub fn label_contains(mut self, part: impl Into<String>) -> By {
        self.label_contains = Some(part.into());
        self
    }

    /// And exactly this value.
    pub fn value(mut self, value: impl Into<String>) -> By {
        self.value = Some(value.into());
        self
    }

    /// And `test`, named `what` for a miss's message.
    pub fn predicate(
        mut self,
        what: impl Into<String>,
        test: impl Fn(&TreeNode) -> bool + 'static,
    ) -> By {
        self.predicate = Some((what.into(), Box::new(test)));
        self
    }

    /// Whether `n` meets every part.
    pub fn matches(&self, n: &TreeNode) -> bool {
        self.role.as_ref().is_none_or(|r| *r == n.role)
            && self
                .label
                .as_ref()
                .is_none_or(|l| n.label.as_ref() == Some(l))
            && self
                .label_contains
                .as_ref()
                .is_none_or(|p| n.label.as_deref().is_some_and(|l| l.contains(p.as_str())))
            && self
                .value
                .as_ref()
                .is_none_or(|v| n.value.as_ref() == Some(v))
            && self.predicate.as_ref().is_none_or(|(_, test)| test(n))
    }
}

impl fmt::Debug for By {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts = Vec::new();
        if let Some(r) = &self.role {
            parts.push(format!("role {r}"));
        }
        if let Some(l) = &self.label {
            parts.push(format!("name {l:?}"));
        }
        if let Some(p) = &self.label_contains {
            parts.push(format!("name containing {p:?}"));
        }
        if let Some(v) = &self.value {
            parts.push(format!("value {v:?}"));
        }
        if let Some((what, _)) = &self.predicate {
            parts.push(what.clone());
        }
        if parts.is_empty() {
            write!(f, "By(any node)")
        } else {
            write!(f, "By({})", parts.join(", "))
        }
    }
}

#[cfg(test)]
#[path = "query_tests.rs"]
mod tests;
