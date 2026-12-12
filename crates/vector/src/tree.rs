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
