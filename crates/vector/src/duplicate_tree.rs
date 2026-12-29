//! The groups for a copy of some of a layer's shapes (happypaint
//! `engine/vector/duplicate-tree.ts`, v0.264.0). A group whose every shape is
//! copied comes along as a new group (new id, the same name and options), and
//! a shape copied without the rest of its group goes in at the top. Shapes
//! made by a blend or a repeat are marked for the new group, or become plain
//! ones outside it; a repeat's source copied alone loses its repeat frame.

use crate::PathSpec;
use crate::tree::{Group, VectorNode};
use onepaint_stroke::effects::ShapeEffect;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub struct Duplicated {
    pub specs: Vec<PathSpec>,
    /// The copies' own tree, to go on top of the layer's.
    pub tree: Vec<VectorNode>,
}

/// The marks happypaint puts on made shapes, and the field naming the group.
pub(crate) const MARKS: [(&str, &str); 3] = [("blendStep", "blend"), ("repeatCopy", "repeat"), ("livePaintFace", "group")];

struct Copier<'a> {
    by_old: HashMap<&'a str, &'a PathSpec>,
    ids: HashMap<&'a str, String>,
    groups: HashMap<&'a str, String>,
    out: Vec<PathSpec>,
}

impl<'a> Copier<'a> {
    fn all_in(&self, n: &VectorNode) -> bool {
        match n {
            VectorNode::Shape { id } => self.by_old.contains_key(id.as_str()),
            VectorNode::Group { children, .. } => children.iter().all(|c| self.all_in(c)),
        }
    }

    /// New ids for the groups copied whole, before any shape is placed: a
    /// made shape's mark names its new group.
    fn collect(&mut self, nodes: &'a [VectorNode], fresh: &mut dyn FnMut() -> String) {
        for n in nodes {
            if let VectorNode::Group { group, children } = n {
                if !children.is_empty() && self.all_in(n) {
                    self.groups.insert(&group.id, fresh());
                }
                self.collect(children, fresh);
            }
        }
    }

    fn place(&mut self, src: &PathSpec, id: String) -> VectorNode {
        let mut spec = PathSpec { id: Some(id.clone()), ..src.clone() };
        for (mark, field) in MARKS {
            let Some(old) = spec.extra.remove(mark) else { continue };
            if let Some(new) = old.get(field).and_then(Value::as_str).and_then(|g| self.groups.get(g)) {
                spec.extra.insert(mark.into(), serde_json::json!({ field: new }));
            }
        }
        self.out.push(spec);
        VectorNode::Shape { id }
    }

    fn build(&mut self, nodes: &'a [VectorNode], fresh: &mut dyn FnMut() -> String) -> Vec<VectorNode> {
        let mut out = Vec::new();
        for n in nodes {
            match n {
                VectorNode::Shape { id } => {
                    // A shape listed twice keeps its first place.
                    if let Some(&src) = self.by_old.get(id.as_str())
                        && !self.ids.contains_key(id.as_str())
                    {
                        let new = fresh();
                        self.ids.insert(id, new.clone());
                        out.push(self.place(src, new));
                    }
                }
                VectorNode::Group { group, children } => {
                    let kids = self.build(children, fresh);
                    match self.groups.get(group.id.as_str()) {
                        Some(id) if !kids.is_empty() => {
                            out.push(VectorNode::Group { group: copy_group(group, id, &self.ids), children: kids });
                        }
                        _ => out.extend(kids),
                    }
                }
            }
        }
        out
    }
}

/// A group's info under a new id; a blend's spine names the copied spine.
fn copy_group(g: &Group, id: &str, ids: &HashMap<&str, String>) -> Group {
    let mut out = Group { id: id.into(), ..g.clone() };
    if let Some(blend) = out.extra.get_mut("blend").and_then(Value::as_object_mut)
        && let Some(spine) = blend.remove("spine")
        && let Some(new) = spine.as_str().and_then(|s| ids.get(s))
    {
        blend.insert("spine".into(), Value::String(new.clone()));
    }
    out
}

fn is_repeat_frame(e: &ShapeEffect) -> bool {
    matches!(e, ShapeEffect::Other(x) if x.get("kind").and_then(Value::as_str) == Some("repeat"))
}

/// `copies` are copies of shapes on the layer whose tree is `tree`, still
/// carrying the originals' ids. They come back with fresh ids, in the order
/// of the tree to add with them. Ones the tree doesn't hold go in at the top.
pub fn duplicate_tree(tree: Option<&[VectorNode]>, copies: &[PathSpec], fresh: &mut dyn FnMut() -> String) -> Duplicated {
    let tree = tree.unwrap_or_default();
    let mut c = Copier { by_old: HashMap::new(), ids: HashMap::new(), groups: HashMap::new(), out: Vec::new() };
    let mut loose = vec![false; copies.len()];
    for (spec, loose) in copies.iter().zip(&mut loose) {
        match spec.id.as_deref() {
            Some(id) if !c.by_old.contains_key(id) => {
                c.by_old.insert(id, spec);
            }
            _ => *loose = true,
        }
    }
    c.collect(tree, fresh);
    let mut nodes = c.build(tree, fresh);
    for (spec, loose) in copies.iter().zip(loose) {
        if loose || !spec.id.as_deref().is_some_and(|id| c.ids.contains_key(id)) {
            let id = fresh();
            nodes.push(c.place(spec, id));
        }
    }
    let mut in_repeat = HashSet::new();
    shapes_in_repeats(&nodes, false, &mut in_repeat);
    let mut specs = c.out;
    for s in &mut specs {
        if s.id.as_deref().is_some_and(|id| in_repeat.contains(id)) {
            continue;
        }
        if let Some(effects) = &mut s.effects {
            effects.retain(|e| !is_repeat_frame(e));
            if effects.is_empty() {
                s.effects = None;
            }
        }
    }
    Duplicated { specs, tree: nodes }
}

fn shapes_in_repeats<'a>(nodes: &'a [VectorNode], inside: bool, out: &mut HashSet<&'a str>) {
    for n in nodes {
        match n {
            VectorNode::Shape { id } => {
                if inside {
                    out.insert(id);
                }
            }
            VectorNode::Group { group, children } => shapes_in_repeats(children, inside || group.extra.contains_key("repeat"), out),
        }
    }
}

// duplicate-tree.test.ts
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sh(id: &str, extra: Value) -> PathSpec {
        let mut v = json!({"id": id, "subpaths": []});
        v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        serde_json::from_value(v).unwrap()
    }

    fn plain(id: &str) -> PathSpec {
        sh(id, json!({}))
    }

    fn s(id: &str) -> VectorNode {
        VectorNode::Shape { id: id.into() }
    }

    fn g(info: Value, children: Vec<VectorNode>) -> VectorNode {
        VectorNode::Group { group: serde_json::from_value(info).unwrap(), children }
    }

    fn dup(tree: Option<&[VectorNode]>, copies: &[PathSpec]) -> Duplicated {
        let mut n = 0;
        duplicate_tree(tree, copies, &mut || {
            n += 1;
            format!("n{n}")
        })
    }

    fn ids(d: &Duplicated) -> Vec<&str> {
        d.specs.iter().map(|s| s.id.as_deref().unwrap()).collect()
    }

    fn group(n: &VectorNode) -> (&Group, &[VectorNode]) {
        match n {
            VectorNode::Group { group, children } => (group, children),
            VectorNode::Shape { .. } => panic!("no group"),
        }
    }

    fn frame() -> Value {
        json!({"effects": [{"kind": "repeat", "frame": {"a": 1, "b": 0, "c": 0, "d": 1, "e": 0, "f": 0}}]})
    }

    #[test]
    fn a_group_copied_whole_is_a_new_group_with_the_same_options() {
        let tree = [g(
            json!({"id": "g", "name": "Blend 1", "blend": {"spacing": "steps", "steps": 3, "spine": "c"}}),
            vec![s("a"), s("b"), s("c")],
        )];
        let d = dup(Some(&tree), &["a", "b", "c"].map(plain));
        assert_eq!(d.tree.len(), 1);
        let (info, children) = group(&d.tree[0]);
        assert_ne!(info.id, "g");
        assert_eq!(info.name, "Blend 1");
        assert_eq!(crate::tree::flatten_ids(children), ids(&d));
        assert_eq!(info.extra["blend"], json!({"spacing": "steps", "steps": 3, "spine": ids(&d)[2]}));
        assert!(ids(&d).iter().all(|i| !["a", "b", "c"].contains(i)));
    }

    #[test]
    fn made_shapes_in_a_copied_group_are_marked_for_the_new_one() {
        let tree = [g(json!({"id": "r", "name": "Repeat 1", "repeat": {"kind": "radial"}}), vec![s("a"), s("r~r1~0"), s("r~r2~0")])];
        let made = |id| sh(id, json!({"repeatCopy": {"repeat": "r"}}));
        let d = dup(Some(&tree), &[sh("a", frame()), made("r~r1~0"), made("r~r2~0")]);
        assert_eq!(d.specs[1].extra["repeatCopy"], json!({"repeat": group(&d.tree[0]).0.id}));
        assert_eq!(d.specs[0].effects.as_ref().map(Vec::len), Some(1), "the source is still in a repeat");
    }

    #[test]
    fn a_shape_copied_without_the_rest_of_its_group_goes_to_the_top_plain() {
        let tree = [g(json!({"id": "r", "name": "R", "repeat": {"kind": "mirror"}}), vec![s("a"), s("r~r1~0")])];
        let d = dup(Some(&tree), &[sh("r~r1~0", json!({"repeatCopy": {"repeat": "r"}}))]);
        assert_eq!(d.tree, [s(ids(&d)[0])]);
        assert!(!d.specs[0].extra.contains_key("repeatCopy"));
        let d = dup(Some(&tree), &[sh("a", frame())]);
        assert_eq!(d.specs[0].effects, None);
    }

    #[test]
    fn an_inner_group_copied_whole_leaves_an_outer_one_copied_in_part() {
        let inner = g(json!({"id": "i", "name": "I", "clip": true}), vec![s("a"), s("b")]);
        let d = dup(Some(&[g(json!({"id": "o", "name": "O"}), vec![s("x"), inner])]), &["a", "b"].map(plain));
        assert_eq!(d.tree.len(), 1);
        let (info, _) = group(&d.tree[0]);
        assert!(info.name == "I" && info.clip);
    }

    #[test]
    fn copies_from_elsewhere_get_fresh_ids_at_the_top_and_no_marks() {
        let d = dup(None, &[sh("q", json!({"blendStep": {"blend": "zz"}})), plain("q")]);
        assert_eq!(ids(&d), ["n1", "n2"]);
        assert!(!d.specs[0].extra.contains_key("blendStep"));
        assert_eq!(d.tree, [s("n1"), s("n2")]);
    }
}
