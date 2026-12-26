//! Merge Down of one vector layer onto another, keeping the shapes
//! (happypaint `engine/vector/merge-vectors.ts`, v0.255.2): the lower
//! layer's shapes, then the upper layer's on top, groups and clipping masks
//! included. Ids that collide (a duplicate merged back into its original)
//! are renamed on the upper layer, and its references follow.

use crate::PathSpec;
use crate::tree::{VectorNode, ensure_shape_ids};
use std::collections::{HashMap, HashSet};

pub struct Merged {
    pub paths: Vec<PathSpec>,
    pub tree: Vec<VectorNode>,
    /// Upper-layer shape ids that were renamed (old → new).
    pub id_map: HashMap<String, String>,
}

/// The tree, or every shape at the top level when there are no groups.
fn tree_of(tree: Option<&[VectorNode]>, paths: &[PathSpec]) -> Vec<VectorNode> {
    match tree {
        Some(t) if !t.is_empty() => t.to_vec(),
        _ => paths.iter().filter_map(|p| p.id.clone()).map(|id| VectorNode::Shape { id }).collect(),
    }
}

fn collect(nodes: &[VectorNode], out: &mut HashSet<String>) {
    for n in nodes {
        match n {
            VectorNode::Shape { id } => {
                out.insert(id.clone());
            }
            VectorNode::Group { group, children } => {
                out.insert(group.id.clone());
                collect(children, out);
            }
        }
    }
}

/// An id not in `taken`, which then holds it.
fn unique(taken: &mut HashSet<String>, next: &mut usize) -> String {
    loop {
        *next += 1;
        let id = format!("m{next}");
        if taken.insert(id.clone()) {
            return id;
        }
    }
}

fn remap(nodes: &mut [VectorNode], ids: &HashMap<String, String>, taken: &mut HashSet<String>, next: &mut usize) {
    for n in nodes {
        match n {
            VectorNode::Shape { id } => {
                if let Some(new) = ids.get(id) {
                    id.clone_from(new);
                }
            }
            VectorNode::Group { group, children } => {
                if !taken.insert(group.id.clone()) {
                    group.id = unique(taken, next);
                }
                remap(children, ids, taken, next);
            }
        }
    }
}

/// `lower` and `upper` are each a layer's shapes and its group tree.
pub fn merge_vector_specs(lower: (&[PathSpec], Option<&[VectorNode]>), upper: (&[PathSpec], Option<&[VectorNode]>)) -> Merged {
    let (mut paths, mut up) = (lower.0.to_vec(), upper.0.to_vec());
    ensure_shape_ids(&mut paths);
    ensure_shape_ids(&mut up);
    let mut tree = tree_of(lower.1, &paths);
    let mut up_tree = tree_of(upper.1, &up);

    let mut below: HashSet<String> = paths.iter().filter_map(|p| p.id.clone()).collect();
    collect(&tree, &mut below);
    // Every id in use on either side, so a fresh one meets none of them.
    let mut all = below.clone();
    all.extend(up.iter().filter_map(|p| p.id.clone()));
    collect(&up_tree, &mut all);
    let mut next = 0;
    let mut id_map = HashMap::new();
    for id in up.iter().filter_map(|p| p.id.as_ref()).filter(|id| below.contains(*id)) {
        id_map.insert(id.clone(), unique(&mut all, &mut next));
    }
    // Groups: rename those whose id the lower layer (or an upper shape) has.
    let mut group_taken = below;
    group_taken.extend(up.iter().filter_map(|p| p.id.clone()));
    group_taken.extend(id_map.values().cloned());
    remap(&mut up_tree, &id_map, &mut group_taken, &mut next);

    let re = |v: &mut serde_json::Value| {
        if let Some(new) = v.as_str().and_then(|s| id_map.get(s)) {
            *v = serde_json::Value::String(new.clone());
        }
    };
    for p in &mut up {
        if let Some(new) = p.id.as_ref().and_then(|id| id_map.get(id)) {
            p.id = Some(new.clone());
        }
        // A connector's ends and a label's owner name shapes by id.
        if let Some(v) = p.extra.get_mut("labelFor") {
            re(v);
        }
        for end in ["from", "to"] {
            if let Some(v) = p.extra.get_mut("connector").and_then(|c| c.get_mut(end)).and_then(|e| e.get_mut("id")) {
                re(v);
            }
        }
    }
    paths.append(&mut up);
    tree.append(&mut up_tree);
    Merged { paths, tree, id_map }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::tree::{Group, flatten_ids, reconcile_tree};

    fn shape(id: &str) -> PathSpec {
        PathSpec { id: Some(id.into()), ..Default::default() }
    }
    fn s(id: &str) -> VectorNode {
        VectorNode::Shape { id: id.into() }
    }
    fn g(id: &str, children: Vec<VectorNode>) -> VectorNode {
        VectorNode::Group { group: Group { id: id.into(), name: id.into(), ..Default::default() }, children }
    }
    fn ids(p: &[PathSpec]) -> Vec<&str> {
        p.iter().filter_map(|p| p.id.as_deref()).collect()
    }

    #[test]
    fn the_upper_shapes_go_on_top_in_order_groups_kept() {
        let r = merge_vector_specs(
            (&[shape("a"), shape("b")], Some(&[s("a"), g("g1", vec![s("b")])])),
            (&[shape("c"), shape("d")], Some(&[g("g2", vec![s("c"), s("d")])])),
        );
        assert_eq!(ids(&r.paths), ["a", "b", "c", "d"]);
        assert_eq!(r.tree, vec![s("a"), g("g1", vec![s("b")]), g("g2", vec![s("c"), s("d")])]);
        assert!(r.id_map.is_empty());
        let mut paths = r.paths.clone();
        reconcile_tree(Some(&r.tree), &mut paths);
        assert_eq!(ids(&paths), ["a", "b", "c", "d"]);
    }

    #[test]
    fn layers_without_trees_merge_as_top_level_shapes() {
        let r = merge_vector_specs((&[shape("a")], None), (&[shape("b")], None));
        assert_eq!(r.tree, vec![s("a"), s("b")]);
    }

    #[test]
    fn colliding_ids_are_renamed_and_references_follow() {
        let mut conn = shape("k");
        conn.extra.insert("connector".into(), serde_json::json!({"route": "straight", "from": {"id": "a"}, "to": {"id": "b"}}));
        let mut label = shape("L");
        label.extra.insert("labelFor".into(), "k".into());
        let paths = [shape("a"), shape("b"), conn, label];
        let tree = [s("a"), g("g", vec![s("b")]), s("k"), s("L")];
        let r = merge_vector_specs((&paths, Some(&tree)), (&paths, Some(&tree)));
        let all = ids(&r.paths);
        assert_eq!(all.iter().collect::<HashSet<_>>().len(), 8, "{all:?}");
        let m = |id: &str| r.id_map[id].clone();
        assert_eq!(all[4..], [m("a"), m("b"), m("k"), m("L")]);
        assert_eq!(r.paths[6].extra["connector"]["from"]["id"], m("a"));
        assert_eq!(r.paths[6].extra["connector"]["to"]["id"], m("b"));
        assert_eq!(r.paths[7].extra["labelFor"], m("k"));
        assert_eq!(r.paths[2].extra["connector"]["from"]["id"], "a", "the lower layer keeps its own");
        let groups: Vec<_> =
            r.tree.iter().filter_map(|n| if let VectorNode::Group { group, .. } = n { Some(group.id.as_str()) } else { None }).collect();
        assert_eq!(groups[0], "g");
        assert_ne!(groups[1], "g");
        assert_eq!(flatten_ids(&r.tree), all);
    }
}
