//! The groups over a vector layer's shapes (happypaint
//! `engine/vector/vector-tree.ts`). A layer's `paths` stay a flat list in
//! the tree's depth-first order, bottom first; `vectorTree` groups them by
//! shape id. A layer without groups has no tree.

use crate::PathSpec;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub type Extra = serde_json::Map<String, serde_json::Value>;

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// A clipping mask: the topmost child shape clips the rest.
    #[serde(default, skip_serializing_if = "is_false")]
    pub clip: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

/// A shape (by its `PathSpec.id`) or a group, bottom first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum VectorNode {
    Shape { id: String },
    Group { group: Group, children: Vec<VectorNode> },
}

/// A layer's tree from its JSON (`None`, an empty list, or one this build
/// can't read: no groups).
pub fn parse_tree(v: Option<&serde_json::Value>) -> Option<Vec<VectorNode>> {
    let t: Vec<VectorNode> = serde_json::from_value(v?.clone()).ok()?;
    (!t.is_empty()).then_some(t)
}

/// Every shape id under `nodes`, bottom first.
pub fn flatten_ids(nodes: &[VectorNode]) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(ns: &[VectorNode], out: &mut Vec<String>) {
        for n in ns {
            match n {
                VectorNode::Shape { id } => out.push(id.clone()),
                VectorNode::Group { children, .. } => walk(children, out),
            }
        }
    }
    walk(nodes, &mut out);
    out
}

/// Give every shape a unique id, keeping the first of any duplicate
/// (`ensureShapeIds`). New ids are `v1`, `v2`, … skipping any in use, so
/// the result is deterministic. Returns whether anything changed.
pub fn ensure_shape_ids(paths: &mut [PathSpec]) -> bool {
    let mut seen: HashSet<String> = HashSet::new();
    let taken: HashSet<String> = paths.iter().filter_map(|p| p.id.clone()).collect();
    let mut next = 0usize;
    let mut changed = false;
    for p in paths.iter_mut() {
        match &p.id {
            Some(id) if !seen.contains(id) => {
                seen.insert(id.clone());
            }
            _ => {
                let id = loop {
                    next += 1;
                    let c = format!("v{next}");
                    if !taken.contains(&c) && !seen.contains(&c) {
                        break c;
                    }
                };
                seen.insert(id.clone());
                p.id = Some(id);
                changed = true;
            }
        }
    }
    changed
}

pub fn has_groups(tree: Option<&[VectorNode]>) -> bool {
    tree.is_some_and(|t| t.iter().any(|n| matches!(n, VectorNode::Group { .. })))
}

/// Put `node` beside the shape `at`, after it or before it; above the whole
/// repeat when `at` is one of its `copies`, or it would be one more source.
/// False when `at` is not in `nodes`.
fn insert_beside(nodes: &mut Vec<VectorNode>, at: &str, node: &VectorNode, after: bool, copies: &HashSet<String>) -> bool {
    for i in 0..nodes.len() {
        match &mut nodes[i] {
            VectorNode::Shape { id } if id == at => {
                nodes.insert(if after { i + 1 } else { i }, node.clone());
                return true;
            }
            VectorNode::Group { children, .. } => {
                if after && copies.contains(at) && children.iter().any(|c| matches!(c, VectorNode::Shape { id } if id == at)) {
                    nodes.insert(i + 1, node.clone());
                    return true;
                }
                if insert_beside(children, at, node, after, copies) {
                    return true;
                }
            }
            VectorNode::Shape { .. } => {}
        }
    }
    false
}

/// Bring `tree` and `paths` into step after any change (`reconcileTree`):
/// every shape gets an id; shapes no longer there leave the tree, and
/// groups left empty go; a shape listed twice keeps its first place; a new
/// shape joins beside its neighbour in the list (after the one below it,
/// else before the one above it, else on top); then the list is sorted
/// into tree order. A tree with no groups left is `None`.
pub fn reconcile_tree(tree: Option<&[VectorNode]>, paths: &mut Vec<PathSpec>) -> Option<Vec<VectorNode>> {
    ensure_shape_ids(paths);
    if !has_groups(tree) {
        return None;
    }
    let present: HashSet<String> = paths.iter().filter_map(|p| p.id.clone()).collect();
    let mut placed: HashSet<String> = HashSet::new();
    fn prune(ns: &[VectorNode], present: &HashSet<String>, placed: &mut HashSet<String>) -> Vec<VectorNode> {
        let mut out = Vec::new();
        for n in ns {
            match n {
                VectorNode::Shape { id } => {
                    if present.contains(id) && placed.insert(id.clone()) {
                        out.push(n.clone());
                    }
                }
                VectorNode::Group { group, children } => {
                    let c = prune(children, present, placed);
                    if !c.is_empty() {
                        out.push(VectorNode::Group { group: group.clone(), children: c });
                    }
                }
            }
        }
        out
    }
    let mut next = prune(tree.unwrap_or_default(), &present, &mut placed);
    let ids: Vec<String> = paths.iter().filter_map(|p| p.id.clone()).collect();
    let copies: HashSet<String> = paths.iter().filter(|p| crate::repeat::is_copy(p)).filter_map(|p| p.id.clone()).collect();
    for (i, id) in ids.iter().enumerate() {
        if placed.contains(id) {
            continue;
        }
        let node = VectorNode::Shape { id: id.clone() };
        let below = ids[..i].iter().rev().find(|b| placed.contains(*b));
        let above = ids[i + 1..].iter().find(|a| placed.contains(*a));
        let done = below.is_some_and(|b| insert_beside(&mut next, b, &node, true, &copies))
            || above.is_some_and(|a| insert_beside(&mut next, a, &node, false, &copies));
        if !done {
            next.push(node);
        }
        placed.insert(id.clone());
    }
    // The list in tree order.
    let order = flatten_ids(&next);
    let mut by_id: HashMap<String, PathSpec> = paths.drain(..).filter_map(|p| p.id.clone().map(|id| (id, p))).collect();
    paths.extend(order.iter().filter_map(|id| by_id.remove(id)));
    has_groups(Some(&next)).then_some(next)
}

/// Which shapes clip which, and which a hidden group hides (`clipInfo`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClipInfo {
    /// Clip paths: not drawn themselves.
    pub clip_ids: HashSet<String>,
    /// The clip paths a shape is drawn inside, outermost first.
    pub chain_of: HashMap<String, Vec<String>>,
    /// Shapes in hidden groups.
    pub hidden_ids: HashSet<String>,
}

/// `None` when nothing clips and nothing is hidden by a group.
pub fn clip_info(tree: Option<&[VectorNode]>) -> Option<ClipInfo> {
    let tree = tree.filter(|t| !t.is_empty())?;
    let mut info = ClipInfo::default();
    let mut any = false;
    fn walk(ns: &[VectorNode], chain: &[String], info: &mut ClipInfo, any: &mut bool) {
        for n in ns {
            match n {
                VectorNode::Shape { id } => {
                    if !chain.is_empty() {
                        info.chain_of.insert(id.clone(), chain.to_vec());
                    }
                }
                VectorNode::Group { group, children } => {
                    if group.hidden {
                        *any = true;
                        info.hidden_ids.extend(flatten_ids(children));
                        continue;
                    }
                    match children.last() {
                        Some(VectorNode::Shape { id: top }) if group.clip => {
                            *any = true;
                            info.clip_ids.insert(top.clone());
                            // An inner clip path is clipped by the outer ones.
                            if !chain.is_empty() {
                                info.chain_of.insert(top.clone(), chain.to_vec());
                            }
                            let mut inner = chain.to_vec();
                            inner.push(top.clone());
                            walk(&children[..children.len() - 1], &inner, info, any);
                        }
                        _ => walk(children, chain, info, any),
                    }
                }
            }
        }
    }
    walk(tree, &[], &mut info, &mut any);
    any.then_some(info)
}

/// What a renderer needs per shape: skip it, or draw it inside clip paths.
pub struct ClipLookup<'a> {
    info: Option<ClipInfo>,
    by_id: HashMap<&'a str, &'a PathSpec>,
}

impl<'a> ClipLookup<'a> {
    pub fn new(tree: Option<&[VectorNode]>, specs: &'a [PathSpec]) -> Self {
        let by_id = specs.iter().filter_map(|s| s.id.as_deref().map(|id| (id, s))).collect();
        Self { info: clip_info(tree), by_id }
    }

    /// Not drawn: hidden, a clip path, or in a hidden group.
    pub fn skips(&self, s: &PathSpec) -> bool {
        s.hidden
            || match (&self.info, s.id.as_deref()) {
                (Some(i), Some(id)) => i.clip_ids.contains(id) || i.hidden_ids.contains(id),
                _ => false,
            }
    }

    /// The clip paths `s` is drawn inside, outermost first.
    pub fn clips_of(&self, s: &PathSpec) -> Vec<&'a PathSpec> {
        let (Some(i), Some(id)) = (&self.info, s.id.as_deref()) else { return Vec::new() };
        i.chain_of.get(id).map(|c| c.iter().filter_map(|c| self.by_id.get(c.as_str()).copied()).collect()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(id: &str) -> VectorNode {
        VectorNode::Shape { id: id.into() }
    }

    fn group(id: &str, clip: bool, hidden: bool, children: Vec<VectorNode>) -> VectorNode {
        VectorNode::Group { group: Group { id: id.into(), name: id.into(), clip, hidden, ..Default::default() }, children }
    }

    #[test]
    fn the_tree_reads_happypaints_json() {
        let json = serde_json::json!([
            {"kind": "shape", "id": "a"},
            {"kind": "group", "group": {"id": "g1", "name": "Group 1", "clip": true}, "children": [
                {"kind": "shape", "id": "b"}, {"kind": "shape", "id": "c"}]}
        ]);
        let t = parse_tree(Some(&json)).unwrap();
        assert_eq!(t[1], group("g1", true, false, vec![shape("b"), shape("c")]).clone_with_name("Group 1"));
        assert_eq!(serde_json::to_value(&t).unwrap(), json);
        assert_eq!(flatten_ids(&t), ["a", "b", "c"]);
        assert!(parse_tree(Some(&serde_json::json!([]))).is_none());
    }

    #[test]
    fn the_top_shape_of_a_clip_group_clips_the_rest() {
        let t = vec![
            shape("a"),
            group("g", true, false, vec![shape("b"), group("h", true, false, vec![shape("c"), shape("d")]), shape("clip")]),
        ];
        let i = clip_info(Some(&t)).unwrap();
        assert!(i.clip_ids.contains("clip") && i.clip_ids.contains("d"));
        assert_eq!(i.chain_of["b"], ["clip"]);
        assert_eq!(i.chain_of["c"], ["clip", "d"]);
        assert_eq!(i.chain_of["d"], ["clip"], "an inner clip path is clipped by the outer one");
        assert!(!i.chain_of.contains_key("a"));
        // Hidden groups hide their shapes; plain groups do nothing.
        let t = vec![group("g", false, true, vec![shape("x")]), group("p", false, false, vec![shape("y")])];
        assert!(clip_info(Some(&t)).unwrap().hidden_ids.contains("x"));
        assert!(clip_info(Some(&[group("p", false, false, vec![shape("y")])])).is_none());
    }

    fn shape_spec(id: Option<&str>) -> PathSpec {
        PathSpec { id: id.map(str::to_string), ..Default::default() }
    }

    fn ids(ps: &[PathSpec]) -> Vec<&str> {
        ps.iter().map(|p| p.id.as_deref().unwrap_or("")).collect()
    }

    fn g(id: &str, children: Vec<VectorNode>) -> VectorNode {
        VectorNode::Group { group: Group { id: id.into(), name: id.into(), ..Default::default() }, children }
    }

    // vector-tree.test.ts: ensureShapeIds, reconcileTree
    #[test]
    fn ids_are_given_and_duplicates_renamed() {
        let mut p = vec![shape_spec(Some("a")), shape_spec(None), shape_spec(Some("a")), shape_spec(Some("v1"))];
        assert!(ensure_shape_ids(&mut p));
        assert_eq!(ids(&p), ["a", "v2", "v3", "v1"]);
        assert!(!ensure_shape_ids(&mut p), "nothing to change");
    }

    #[test]
    fn reconcile_keeps_the_tree_and_the_list_in_step() {
        // No groups: no tree, ids given.
        let mut p = vec![shape_spec(Some("a")), shape_spec(None)];
        assert!(reconcile_tree(None, &mut p).is_none());
        assert!(p.iter().all(|s| s.id.is_some()));
        // The list is re-sorted into tree order.
        let mut p = vec![shape_spec(Some("a")), shape_spec(Some("b")), shape_spec(Some("c"))];
        reconcile_tree(Some(&[shape("c"), g("g", vec![shape("a"), shape("b")])]), &mut p);
        assert_eq!(ids(&p), ["c", "a", "b"]);
        // Removed shapes leave, empty groups go.
        let mut p = vec![shape_spec(Some("b"))];
        let t = reconcile_tree(Some(&[g("g1", vec![shape("a")]), g("g2", vec![shape("b"), shape("c")])]), &mut p);
        assert_eq!(t, Some(vec![g("g2", vec![shape("b")])]));
        // A new shape joins beside the one below it, inside its group…
        let mut p = ["x", "a", "new", "b"].map(|i| shape_spec(Some(i))).to_vec();
        let t = reconcile_tree(Some(&[shape("x"), g("g", vec![shape("a"), shape("b")])]), &mut p);
        assert_eq!(t, Some(vec![shape("x"), g("g", vec![shape("a"), shape("new"), shape("b")])]));
        assert_eq!(ids(&p), ["x", "a", "new", "b"]);
        // …or, at the bottom, before the one above it.
        let mut p = ["n", "a"].map(|i| shape_spec(Some(i))).to_vec();
        assert_eq!(reconcile_tree(Some(&[g("g", vec![shape("a")])]), &mut p), Some(vec![g("g", vec![shape("n"), shape("a")])]));
        // A shape listed twice keeps its first place.
        let mut p = vec![shape_spec(Some("a"))];
        assert_eq!(reconcile_tree(Some(&[g("g", vec![shape("a"), shape("a")])]), &mut p), Some(vec![g("g", vec![shape("a")])]));
    }

    impl VectorNode {
        fn clone_with_name(&self, name: &str) -> VectorNode {
            match self {
                VectorNode::Group { group, children } => {
                    VectorNode::Group { group: Group { name: name.into(), ..group.clone() }, children: children.clone() }
                }
                s => s.clone(),
            }
        }
    }
}
