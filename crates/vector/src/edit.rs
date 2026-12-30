//! Structural edits on a layer's shape tree (happypaint
//! `engine/vector/vector-tree.ts`): what a click selects, grouping,
//! arranging, clipping masks, isolation scopes and Layers-panel drags.
//! Each edit returns the new tree, or `None` when it would change nothing.

use crate::tree::{Group, VectorNode, flatten_ids};
use onepaint_stroke::bezier::PathSpec;
use std::collections::{BTreeSet, HashMap, HashSet};

/// The direction of an arrange (Bring to Front, Bring Forward, …).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrange {
    Front,
    Forward,
    Backward,
    Back,
}

/// Where a Layers-panel drop puts a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Above,
    Below,
    Inside,
}

/// The tree to work on: the stored one, or the list as top-level shapes
/// (`treeOf`).
pub fn tree_of(tree: Option<&[VectorNode]>, paths: &[PathSpec]) -> Vec<VectorNode> {
    match tree {
        Some(t) if !t.is_empty() => t.to_vec(),
        _ => paths.iter().filter_map(|p| p.id.clone().map(|id| VectorNode::Shape { id })).collect(),
    }
}

/// The shape ids under each node of `items`, by node position.
fn unit_of(items: &[VectorNode]) -> HashMap<String, usize> {
    let mut out = HashMap::new();
    for (k, n) in items.iter().enumerate() {
        match n {
            VectorNode::Shape { id } => {
                out.insert(id.clone(), k);
            }
            VectorNode::Group { children, .. } => {
                for id in flatten_ids(children) {
                    out.insert(id, k);
                }
            }
        }
    }
    out
}

/// Indices (into `paths`) grown to whole top-level groups: a click on any
/// shape of a group selects the group (`expandToGroups`).
pub fn expand_to_groups(tree: Option<&[VectorNode]>, paths: &[PathSpec], indices: &[usize]) -> Vec<usize> {
    if !crate::tree::has_groups(tree) {
        return indices.to_vec();
    }
    let top = unit_of(tree.unwrap_or_default());
    let top_of = |i: usize| paths.get(i).and_then(|p| p.id.as_ref()).and_then(|id| top.get(id)).copied();
    let want: HashSet<usize> = indices.iter().filter_map(|&i| top_of(i)).collect();
    (0..paths.len())
        .filter(|&i| match top_of(i) {
            Some(t) => want.contains(&t),
            None => indices.contains(&i),
        })
        .collect()
}

/// Top-level positions holding the selected shapes, in order.
fn selected_tops(tree: &[VectorNode], ids: &HashSet<String>) -> Vec<usize> {
    let top = unit_of(tree);
    ids.iter().filter_map(|id| top.get(id).copied()).collect::<BTreeSet<_>>().into_iter().collect()
}

/// A group id not used in `tree`: `g1`, `g2`, … A shape a blend or a repeat
/// made is named after its group (`g1~r2~0`) and keeps that name when it is
/// expanded and ungrouped, so its group's id counts as used too.
pub fn fresh_group_id(tree: &[VectorNode]) -> String {
    let mut used: HashSet<String> = list_groups(Some(tree)).into_iter().map(|g| g.group.id).collect();
    used.extend(flatten_ids(tree).iter().filter_map(|id| Some(id.split_once('~')?.0.to_string())));
    (1..).map(|n| format!("g{n}")).find(|id| !used.contains(id)).unwrap_or_default()
}

/// Group the top-level items holding `ids` (whole groups stay whole) at the
/// place of the topmost one, in order (`groupItems`). `group.id` empty gets
/// a fresh id. Returns the tree and the group's id.
pub fn group_items(tree: &[VectorNode], ids: &HashSet<String>, mut group: Group) -> Option<(Vec<VectorNode>, String)> {
    let tops = selected_tops(tree, ids);
    let last = *tops.last()?;
    if group.id.is_empty() {
        group.id = fresh_group_id(tree);
    }
    let id = group.id.clone();
    let node = VectorNode::Group { group, children: tops.iter().map(|&t| tree[t].clone()).collect() };
    let mut out = Vec::with_capacity(tree.len());
    for (i, n) in tree.iter().enumerate() {
        if i == last {
            out.push(node.clone());
        } else if !tops.contains(&i) {
            out.push(n.clone());
        }
    }
    Some((out, id))
}

/// Ungroup the top-level groups holding `ids` (`ungroupItems`); `only_clip`
/// releases just clipping masks (`releaseClipGroups`).
fn ungroup_where(tree: &[VectorNode], ids: &HashSet<String>, only_clip: bool) -> Option<Vec<VectorNode>> {
    let tops: HashSet<usize> = selected_tops(tree, ids).into_iter().collect();
    let hit = |n: &VectorNode| matches!(n, VectorNode::Group { group, .. } if !only_clip || group.clip);
    if !tops.iter().any(|&t| hit(&tree[t])) {
        return None;
    }
    let mut out = Vec::new();
    for (i, n) in tree.iter().enumerate() {
        match n {
            VectorNode::Group { children, .. } if tops.contains(&i) && hit(n) => out.extend(children.iter().cloned()),
            _ => out.push(n.clone()),
        }
    }
    Some(out)
}

pub fn ungroup_items(tree: &[VectorNode], ids: &HashSet<String>) -> Option<Vec<VectorNode>> {
    ungroup_where(tree, ids, false)
}

/// Restack the top-level items holding `ids`, whole groups as one
/// (`arrangeItems`).
pub fn arrange_items(tree: &[VectorNode], ids: &HashSet<String>, dir: Arrange) -> Option<Vec<VectorNode>> {
    let tops = selected_tops(tree, ids);
    if tops.is_empty() {
        return None;
    }
    let sel: HashSet<usize> = tops.iter().copied().collect();
    let mut order: Vec<usize> = (0..tree.len()).collect();
    match dir {
        Arrange::Front => order = order.iter().copied().filter(|i| !sel.contains(i)).chain(tops.iter().copied()).collect(),
        Arrange::Back => order = tops.iter().copied().chain(order.iter().copied().filter(|i| !sel.contains(i))).collect(),
        Arrange::Forward => {
            for k in (0..order.len().saturating_sub(1)).rev() {
                if sel.contains(&order[k]) && !sel.contains(&order[k + 1]) {
                    order.swap(k, k + 1);
                }
            }
        }
        Arrange::Backward => {
            for k in 1..order.len() {
                if sel.contains(&order[k]) && !sel.contains(&order[k - 1]) {
                    order.swap(k, k - 1);
                }
            }
        }
    }
    if order.iter().enumerate().all(|(i, v)| i == *v) {
        return None;
    }
    Some(order.into_iter().map(|i| tree[i].clone()).collect())
}

/// The tree with one group's info changed by `f` (rename, hide, lock).
pub fn patch_group(tree: &[VectorNode], group_id: &str, f: &dyn Fn(&mut Group)) -> Option<Vec<VectorNode>> {
    fn walk(ns: &mut [VectorNode], id: &str, f: &dyn Fn(&mut Group)) -> bool {
        let mut found = false;
        for n in ns {
            if let VectorNode::Group { group, children } = n {
                if group.id == id {
                    f(group);
                    found = true;
                }
                found |= walk(children, id, f);
            }
        }
        found
    }
    let mut out = tree.to_vec();
    walk(&mut out, group_id, f).then_some(out)
}

/// Shapes inside a locked group: the canvas does not select them.
pub fn locked_shape_ids(tree: Option<&[VectorNode]>) -> HashSet<String> {
    fn walk(ns: &[VectorNode], locked: bool, out: &mut HashSet<String>) {
        for n in ns {
            match n {
                VectorNode::Shape { id } if locked => {
                    out.insert(id.clone());
                }
                VectorNode::Shape { .. } => {}
                VectorNode::Group { group, children } => walk(children, locked || group.locked, out),
            }
        }
    }
    let mut out = HashSet::new();
    walk(tree.unwrap_or_default(), false, &mut out);
    out
}

/// A group in the tree, with its depth and the shapes under it.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupEntry {
    pub group: Group,
    pub depth: usize,
    pub ids: Vec<String>,
}

/// Every group, depth-first (`listGroups`).
pub fn list_groups(tree: Option<&[VectorNode]>) -> Vec<GroupEntry> {
    fn walk(ns: &[VectorNode], depth: usize, out: &mut Vec<GroupEntry>) {
        for n in ns {
            if let VectorNode::Group { group, children } = n {
                out.push(GroupEntry { group: group.clone(), depth, ids: flatten_ids(children) });
                walk(children, depth + 1, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(tree.unwrap_or_default(), 0, &mut out);
    out
}

/// Make a clipping mask of the items holding `ids`: at least two items,
/// and the topmost one a shape (`makeClipGroup`).
pub fn make_clip_group(tree: &[VectorNode], ids: &HashSet<String>, name: &str) -> Option<(Vec<VectorNode>, String)> {
    let tops = selected_tops(tree, ids);
    if tops.len() < 2 || !matches!(tree[*tops.last()?], VectorNode::Shape { .. }) {
        return None;
    }
    group_items(tree, ids, Group { name: name.into(), clip: true, ..Default::default() })
}

/// Release the clipping masks holding `ids` (`releaseClipGroups`).
pub fn release_clip_groups(tree: &[VectorNode], ids: &HashSet<String>) -> Option<Vec<VectorNode>> {
    ungroup_where(tree, ids, true)
}

/// The items a scope holds: a group's children, or the top level; `None`
/// when the scope group is gone (`scopeItems`).
pub fn scope_items<'a>(tree: &'a [VectorNode], scope: Option<&str>) -> Option<&'a [VectorNode]> {
    let Some(scope) = scope.filter(|s| !s.is_empty()) else { return Some(tree) };
    fn find<'a>(ns: &'a [VectorNode], id: &str) -> Option<&'a [VectorNode]> {
        ns.iter().find_map(|n| match n {
            VectorNode::Group { group, children } if group.id == id => Some(children.as_slice()),
            VectorNode::Group { children, .. } => find(children, id),
            VectorNode::Shape { .. } => None,
        })
    }
    find(tree, scope)
}

/// The tree with the scope's items replaced by `f(items)` (`mapScope`).
pub fn map_scope(
    tree: &[VectorNode],
    scope: Option<&str>,
    f: impl FnOnce(&[VectorNode]) -> Option<Vec<VectorNode>>,
) -> Option<Vec<VectorNode>> {
    let Some(scope) = scope.filter(|s| !s.is_empty()) else { return f(tree) };
    fn walk(ns: &mut [VectorNode], id: &str, f: &mut Option<impl FnOnce(&[VectorNode]) -> Option<Vec<VectorNode>>>) -> Option<bool> {
        for n in ns {
            if let VectorNode::Group { group, children } = n {
                if group.id == id {
                    let next = f.take()?(children);
                    let changed = next.is_some();
                    if let Some(c) = next {
                        *children = c;
                    }
                    return Some(changed);
                }
                if let Some(r) = walk(children, id, f) {
                    return Some(r);
                }
            }
        }
        None
    }
    let mut out = tree.to_vec();
    let mut f = Some(f);
    walk(&mut out, scope, &mut f).filter(|c| *c).map(|_| out)
}

/// Indices grown to whole items of the scope; shapes outside it drop
/// (`expandToUnits`). No scope: whole top-level groups.
pub fn expand_to_units(tree: Option<&[VectorNode]>, paths: &[PathSpec], indices: &[usize], scope: Option<&str>) -> Vec<usize> {
    let items = match (tree, scope.filter(|s| !s.is_empty())) {
        (Some(t), Some(s)) => scope_items(t, Some(s)),
        _ => None,
    };
    let Some(items) = items else { return expand_to_groups(tree, paths, indices) };
    let unit = unit_of(items);
    let unit_at = |i: usize| paths.get(i).and_then(|p| p.id.as_ref()).and_then(|id| unit.get(id)).copied();
    let want: HashSet<usize> = indices.iter().filter_map(|&i| unit_at(i)).collect();
    (0..paths.len()).filter(|&i| unit_at(i).is_some_and(|u| want.contains(&u))).collect()
}

/// Group Select (happypaint v0.259.1): the smallest group that holds every
/// shape of `indices` and more besides, the next step out from the
/// selection. `None` when no group holds more.
pub fn group_above(tree: Option<&[VectorNode]>, paths: &[PathSpec], indices: &[usize]) -> Option<Vec<usize>> {
    let want: HashSet<&str> = indices.iter().filter_map(|&i| paths.get(i)?.id.as_deref()).collect();
    if want.is_empty() {
        return None;
    }
    fn walk(nodes: &[VectorNode], want: &HashSet<&str>, best: &mut Option<HashSet<String>>) {
        for n in nodes {
            let VectorNode::Group { children, .. } = n else { continue };
            let ids: HashSet<String> = flatten_ids(children).into_iter().collect();
            if ids.len() > want.len() && want.iter().all(|w| ids.contains(*w)) && best.as_ref().is_none_or(|b| ids.len() < b.len()) {
                *best = Some(ids);
            }
            walk(children, want, best);
        }
    }
    let mut best = None;
    walk(tree?, &want, &mut best);
    let found = best?;
    Some((0..paths.len()).filter(|&i| paths[i].id.as_ref().is_some_and(|id| found.contains(id))).collect())
}

/// The selected shapes split into the objects that transform as one
/// (Transform Each, `unitsOf`): a whole group of the scope, a symbol
/// copy's parts, or a single shape. Index lists in order; each object once.
pub fn units_of(tree: Option<&[VectorNode]>, paths: &[PathSpec], indices: &[usize], scope: Option<&str>) -> Vec<Vec<usize>> {
    let mut unit_of: HashMap<String, usize> = HashMap::new();
    if let Some(items) = tree.and_then(|t| scope_items(t, scope)) {
        for (k, n) in items.iter().enumerate() {
            if let VectorNode::Group { children, .. } = n {
                for id in flatten_ids(children) {
                    unit_of.insert(id, k);
                }
            }
        }
    }
    let mut sorted = indices.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut keys: Vec<String> = Vec::new();
    let mut out: Vec<Vec<usize>> = Vec::new();
    for i in sorted {
        let Some(p) = paths.get(i) else { continue };
        let key = match p.id.as_ref().and_then(|id| unit_of.get(id)) {
            Some(g) => format!("g{g}"),
            None => match &p.symbol {
                Some(s) => format!("s{}", s.instance),
                None => format!("i{i}"),
            },
        };
        match keys.iter().position(|k| *k == key) {
            Some(at) => out[at].push(i),
            None => {
                keys.push(key);
                out.push(vec![i]);
            }
        }
    }
    out
}

/// The group among the scope's items holding shape `id`: what a
/// double-click enters (`unitGroupOf`).
pub fn unit_group_of(tree: Option<&[VectorNode]>, id: &str, scope: Option<&str>) -> Option<Group> {
    scope_items(tree?, scope)?.iter().find_map(|n| match n {
        VectorNode::Group { group, children } if flatten_ids(children).iter().any(|c| c == id) => Some(group.clone()),
        _ => None,
    })
}

/// Is shape `id` inside group `scope`, at any depth?
pub fn in_scope(tree: Option<&[VectorNode]>, id: &str, scope: &str) -> bool {
    tree.and_then(|t| scope_items(t, Some(scope))).is_some_and(|items| flatten_ids(items).iter().any(|c| c == id))
}

fn key_of(n: &VectorNode) -> &str {
    match n {
        VectorNode::Shape { id } => id,
        VectorNode::Group { group, .. } => &group.id,
    }
}

/// Move node `key` above or below node `target` in the stacking order, or
/// inside it (a group: on top of its items) (`moveNode`). `None` when
/// either is missing, they are the same, or a group would enter itself.
pub fn move_node(tree: &[VectorNode], key: &str, target: &str, place: Place) -> Option<Vec<VectorNode>> {
    if key == target {
        return None;
    }
    fn take(ns: &mut Vec<VectorNode>, key: &str) -> Option<VectorNode> {
        if let Some(i) = ns.iter().position(|n| key_of(n) == key) {
            return Some(ns.remove(i));
        }
        ns.iter_mut().find_map(|n| match n {
            VectorNode::Group { children, .. } => take(children, key),
            VectorNode::Shape { .. } => None,
        })
    }
    fn put(ns: &mut Vec<VectorNode>, target: &str, m: &VectorNode, place: Place) -> bool {
        if let Some(i) = ns.iter().position(|n| key_of(n) == target) {
            match (place, &mut ns[i]) {
                (Place::Inside, VectorNode::Group { children, .. }) => children.push(m.clone()),
                (Place::Inside, VectorNode::Shape { .. }) => return false,
                // Bottom first: above is after.
                (Place::Above, _) => ns.insert(i + 1, m.clone()),
                (Place::Below, _) => ns.insert(i, m.clone()),
            }
            return true;
        }
        ns.iter_mut().any(|n| match n {
            VectorNode::Group { children, .. } => put(children, target, m, place),
            VectorNode::Shape { .. } => false,
        })
    }
    let mut out = tree.to_vec();
    let m = take(&mut out, key)?;
    if let VectorNode::Group { children, .. } = &m
        && (flatten_ids(children).iter().any(|i| i == target) || list_groups(Some(children)).iter().any(|g| g.group.id == target))
    {
        return None;
    }
    put(&mut out, target, &m, place).then_some(out)
}

#[cfg(test)]
mod tests {
    //! Ported from `vector-tree.test.ts`.
    use super::*;

    fn s(id: &str) -> VectorNode {
        VectorNode::Shape { id: id.into() }
    }
    fn g(id: &str, children: Vec<VectorNode>) -> VectorNode {
        VectorNode::Group { group: Group { id: id.into(), name: id.into(), ..Default::default() }, children }
    }
    fn c(id: &str, children: Vec<VectorNode>) -> VectorNode {
        VectorNode::Group { group: Group { id: id.into(), name: id.into(), clip: true, ..Default::default() }, children }
    }
    fn set(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }
    fn shapes(ids: &[&str]) -> Vec<PathSpec> {
        ids.iter().map(|i| PathSpec { id: Some(i.to_string()), ..Default::default() }).collect()
    }
    fn base() -> Vec<VectorNode> {
        vec![s("a"), s("b"), g("g", vec![s("c"), s("d")]), s("e")]
    }

    #[test]
    fn grouping_takes_whole_items_to_the_topmost_ones_place() {
        let named = Group { id: "n".into(), name: "n".into(), ..Default::default() };
        let (t, id) = group_items(&base(), &set(&["a", "d"]), named).unwrap();
        assert_eq!(id, "n");
        assert_eq!(t, vec![s("b"), g("n", vec![s("a"), g("g", vec![s("c"), s("d")])]), s("e")]);
        assert_eq!(flatten_ids(&t), ["b", "a", "c", "d", "e"]);
        let (_, fresh) = group_items(&base(), &set(&["a"]), Group::default()).unwrap();
        assert_eq!(fresh, "g1", "g is taken");
    }

    #[test]
    fn ungroup_puts_the_children_in_the_groups_place() {
        assert_eq!(ungroup_items(&base(), &set(&["c"])), Some(vec![s("a"), s("b"), s("c"), s("d"), s("e")]));
        assert_eq!(ungroup_items(&base(), &set(&["a"])), None);
    }

    #[test]
    fn arrange_moves_whole_top_level_items() {
        let ids = |t: Option<Vec<VectorNode>>| flatten_ids(&t.unwrap());
        assert_eq!(ids(arrange_items(&base(), &set(&["c"]), Arrange::Front)), ["a", "b", "e", "c", "d"]);
        assert_eq!(ids(arrange_items(&base(), &set(&["c"]), Arrange::Back)), ["c", "d", "a", "b", "e"]);
        assert_eq!(ids(arrange_items(&base(), &set(&["a"]), Arrange::Forward)), ["b", "a", "c", "d", "e"]);
        assert_eq!(ids(arrange_items(&base(), &set(&["e"]), Arrange::Backward)), ["a", "b", "e", "c", "d"]);
        assert_eq!(arrange_items(&base(), &set(&["e"]), Arrange::Front), None);
    }

    #[test]
    fn a_click_on_one_shape_of_a_group_selects_the_group() {
        let paths = shapes(&["a", "c", "d", "e"]);
        let tree = vec![s("a"), g("g", vec![s("c"), s("d")]), s("e")];
        assert_eq!(expand_to_groups(Some(&tree), &paths, &[1]), [1, 2]);
        assert_eq!(expand_to_groups(Some(&tree), &paths, &[0, 3]), [0, 3]);
        assert_eq!(expand_to_groups(None, &paths, &[2]), [2]);
        assert_eq!(tree_of(None, &shapes(&["a", "b"])), vec![s("a"), s("b")]);
    }

    #[test]
    fn clip_masks_need_two_items_and_a_shape_on_top() {
        let base = vec![s("a"), g("g", vec![s("b")]), s("c")];
        let (made, _) = make_clip_group(&base, &set(&["a", "b", "c"]), "Clip").unwrap();
        assert_eq!(made.len(), 1);
        assert!(matches!(&made[0], VectorNode::Group { group, .. } if group.clip));
        assert!(make_clip_group(&base, &set(&["a"]), "Clip").is_none());
        assert!(make_clip_group(&[s("a"), g("g", vec![s("b")])], &set(&["a", "b"]), "Clip").is_none());
        assert_eq!(flatten_ids(&release_clip_groups(&made, &set(&["a"])).unwrap()), ["a", "b", "c"]);
        assert!(release_clip_groups(&base, &set(&["a"])).is_none());
        // Releasing a nested clip leaves ordinary groups alone.
        let nested = vec![g("g", vec![s("x")]), c("k", vec![s("a"), s("b")])];
        assert_eq!(release_clip_groups(&nested, &set(&["a"])), Some(vec![g("g", vec![s("x")]), s("a"), s("b")]));
        assert!(release_clip_groups(&nested, &set(&["x"])).is_none());
    }

    #[test]
    fn isolation_scopes() {
        let tree = vec![s("x"), g("g", vec![s("a"), g("h", vec![s("b"), s("c")]), s("d")])];
        let paths = shapes(&["x", "a", "b", "c", "d"]);
        let t = Some(tree.as_slice());
        assert_eq!(expand_to_units(t, &paths, &[2], Some("g")), [2, 3]);
        assert_eq!(expand_to_units(t, &paths, &[1], Some("g")), [1]);
        assert_eq!(expand_to_units(t, &paths, &[0, 1], Some("g")), [1]);
        assert_eq!(expand_to_units(t, &paths, &[1], None), [1, 2, 3, 4]);
        assert_eq!(unit_group_of(t, "b", None).map(|g| g.id), Some("g".into()));
        assert_eq!(unit_group_of(t, "b", Some("g")).map(|g| g.id), Some("h".into()));
        assert_eq!(unit_group_of(t, "a", Some("g")), None);
        assert!(in_scope(t, "c", "g"));
        assert!(!in_scope(t, "x", "g"));
        let named = Group { id: "n".into(), name: "n".into(), ..Default::default() };
        let r = map_scope(&tree, Some("g"), |items| group_items(items, &set(&["a", "d"]), named).map(|r| r.0)).unwrap();
        assert_eq!(r, vec![s("x"), g("g", vec![g("h", vec![s("b"), s("c")]), g("n", vec![s("a"), s("d")])])]);
        assert!(map_scope(&tree, Some("gone"), |_| Some(vec![])).is_none());
    }

    #[test]
    fn panel_drags_move_nodes() {
        let tree = vec![s("a"), g("g", vec![s("b"), s("c")]), s("d")];
        let ids = |t: Option<Vec<VectorNode>>| flatten_ids(&t.unwrap());
        assert_eq!(ids(move_node(&tree, "a", "d", Place::Above)), ["b", "c", "d", "a"]);
        assert_eq!(ids(move_node(&tree, "d", "a", Place::Below)), ["d", "a", "b", "c"]);
        assert_eq!(move_node(&tree, "a", "c", Place::Above), Some(vec![g("g", vec![s("b"), s("c"), s("a")]), s("d")]));
        assert_eq!(move_node(&tree, "d", "g", Place::Inside), Some(vec![s("a"), g("g", vec![s("b"), s("c"), s("d")])]));
        assert_eq!(move_node(&tree, "g", "b", Place::Above), None);
        assert_eq!(move_node(&tree, "a", "a", Place::Above), None);
        assert_eq!(move_node(&tree, "a", "d", Place::Inside), None);
    }

    #[test]
    fn locked_groups_and_patches() {
        let tree = vec![s("a"), g("g", vec![s("b")])];
        assert!(locked_shape_ids(Some(&tree)).is_empty());
        let locked = patch_group(&tree, "g", &|g| g.locked = true).unwrap();
        assert_eq!(locked_shape_ids(Some(&locked)), set(&["b"]));
        assert!(patch_group(&tree, "nope", &|g| g.locked = true).is_none());
        assert_eq!(list_groups(Some(&tree)).len(), 1);
    }
}
