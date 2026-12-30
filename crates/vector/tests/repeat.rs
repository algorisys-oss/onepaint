#![allow(clippy::unwrap_used)]
//! happypaint `repeat.test.ts` (v0.264.0), and copies against what
//! happypaint's own code makes (`golden/repeat.json`).

use onepaint_stroke::bezier::*;
use onepaint_stroke::effects::{repeat_frame_of, with_repeat_frame};
use onepaint_vector::repeat::*;
use onepaint_vector::tree::{VectorNode, flatten_ids, reconcile_tree};
use serde_json::{Value, json};

type Layer = (Vec<VectorNode>, Vec<PathSpec>);

fn sq(id: &str, x: f64, y: f64) -> PathSpec {
    let anchors = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]].iter().map(|p| PathAnchor::corner(p[0] + x, p[1] + y)).collect();
    let fill = Some(PathFill { color: [1.0, 0.0, 0.0], opacity: 1.0, ..Default::default() });
    let s = PathSpec { id: Some(id.into()), subpaths: vec![Subpath { closed: true, anchors }], fill, ..Default::default() };
    with_repeat_frame(&s, &Affine::default())
}

fn centre(p: &PathSpec) -> [i64; 2] {
    let b = onepaint_vector::select::geometry_box([p]).unwrap();
    // Thousandths, as whole numbers.
    [b[0] + b[2] / 2.0, b[1] + b[3] / 2.0].map(|v| (v * 1000.0).round() as i64)
}

fn centres(p: &[PathSpec]) -> Vec<[i64; 2]> {
    p.iter().map(centre).collect()
}

fn at(p: &[[i64; 2]]) -> Vec<[i64; 2]> {
    p.iter().map(|p| p.map(|v| v * 1000)).collect()
}

fn shape(id: &str) -> VectorNode {
    VectorNode::Shape { id: id.into() }
}

fn group(gid: &str, o: Value, children: Vec<VectorNode>) -> VectorNode {
    VectorNode::Group { group: serde_json::from_value(json!({"id": gid, "name": "Repeat 1", "repeat": o})).unwrap(), children }
}

fn opts(o: Value) -> RepeatOptions {
    let VectorNode::Group { group, .. } = group("g", o, Vec::new()) else { unreachable!() };
    repeat_of(&group).unwrap()
}

fn settle(t: &[VectorNode], p: &[PathSpec]) -> Layer {
    match settle_repeats(Some(t), p) {
        Some((t, p)) => (t.unwrap_or_default(), p),
        None => (t.to_vec(), p.to_vec()),
    }
}

fn copies(sources: &[PathSpec], o: Value) -> Vec<Vec<PathSpec>> {
    repeat_copies(&sources.iter().collect::<Vec<_>>(), &opts(o))
}

fn firsts(c: &[Vec<PathSpec>]) -> Vec<[i64; 2]> {
    c.iter().map(|i| centre(&i[0])).collect()
}

fn op(l: &Layer, v: Value) -> Option<Layer> {
    let r = run(Some(&l.0), &l.1, &serde_json::from_value(v).unwrap())?;
    Some(settle(&r.tree, &r.paths))
}

fn same(a: &Value, b: &Value, at: &str) {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            assert!((x - y).abs() < 1e-5, "{at}: {x} is not {y}");
        }
        (Value::Array(x), Value::Array(y)) => {
            assert_eq!(x.len(), y.len(), "{at}");
            x.iter().zip(y).enumerate().for_each(|(i, (p, q))| same(p, q, &format!("{at}[{i}]")));
        }
        (Value::Object(x), Value::Object(y)) => {
            assert_eq!(x.keys().collect::<Vec<_>>(), y.keys().collect::<Vec<_>>(), "{at}");
            x.iter().for_each(|(k, v)| same(v, &y[k], &format!("{at}.{k}")));
        }
        _ => assert_eq!(a, b, "{at}"),
    }
}

#[test]
fn copies_and_cleaned_options_are_what_happypaint_makes() {
    let golden: Value = serde_json::from_str(include_str!("golden/repeat.json")).unwrap();
    let mut compared = 0;
    for (i, c) in golden["copies"].as_array().unwrap().iter().enumerate() {
        let sources: Vec<PathSpec> = serde_json::from_value(c["sources"].clone()).unwrap();
        let want: Vec<Vec<PathSpec>> = serde_json::from_value(c["copies"].clone()).unwrap();
        compared += want.iter().flatten().count();
        same(&json!(copies(&sources, c["options"].clone())), &json!(want), &format!("case {i}"));
    }
    assert_eq!(compared, 4 + 4 + 15 + 1 + 2 + 1);
    let cleaned = golden["cleaned"].as_array().unwrap();
    assert_eq!(cleaned.len(), 6);
    for c in cleaned {
        same(&json!(opts(c["from"].clone())), &c["to"], &c["from"].to_string());
    }
    assert!(repeat_of(&Default::default()).is_none());
}

#[test]
fn layouts() {
    let a = [sq("a", 0.0, 0.0)];
    assert_eq!(firsts(&copies(&a, json!({"count": 4, "radius": 50}))), at(&[[55, 55], [5, 105], [-45, 55]]));
    assert_eq!(firsts(&copies(&a, json!({"kind": "grid", "cols": 2, "rows": 2, "gapX": 5, "gapY": 8}))), at(&[[20, 5], [5, 23], [20, 23]]));
    assert_eq!(firsts(&copies(&a, json!({"kind": "mirror", "offset": 10}))), at(&[[35, 5]]));
    assert_eq!(firsts(&copies(&a, json!({"kind": "mirror", "offset": 0, "angle": 90}))), at(&[[5, 5]]));
    // One box for all: 0..30 wide, so a step is 40.
    let c = copies(&[sq("a", 0.0, 0.0), sq("b", 20.0, 0.0)], json!({"kind": "grid", "cols": 2, "rows": 1, "gapX": 10}));
    assert_eq!(centres(&c[0]), at(&[[45, 5], [65, 5]]));
}

#[test]
fn a_copy_keeps_no_link_that_another_pass_follows() {
    let mut s = sq("a", 0.0, 0.0);
    s.extra.insert("blendStep".into(), json!({"blend": "x"}));
    s.label_for = Some("q".into());
    s.symbol = serde_json::from_value(json!({"id": "S", "name": "S", "instance": "i", "transform": Affine::default()})).unwrap();
    assert!(s.symbol.is_some());
    let c = &copies(&[s], json!({"kind": "mirror"}))[0][0];
    assert!(c.id.is_none() && c.label_for.is_none() && c.symbol.is_none() && c.effects.is_none() && c.extra.is_empty(), "{c:?}");
}

fn ring() -> Layer {
    settle(&[group("g", json!({"kind": "radial", "count": 4, "radius": 50}), vec![shape("a")])], &[sq("a", 0.0, 0.0)])
}

#[test]
fn settling_makes_marked_copies_once() {
    let (t, p) = ring();
    assert_eq!((p.len(), p[0].id.as_deref(), copy_of(&p[0])), (4, Some("a"), None));
    assert!(p[1..].iter().all(|s| copy_of(s) == Some("g")));
    assert_eq!(p[3].extra["repeatCopy"], json!({"repeat": "g"}));
    assert_eq!(flatten_ids(&t), ["a", "g~r1~0", "g~r2~0", "g~r3~0"]);
    assert!(settle_repeats(Some(&t), &p).is_none());
    let read: Vec<PathSpec> = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert!(settle_repeats(Some(&t), &read).is_none(), "nor after a save");
}

#[test]
fn a_repeat_moves_turns_and_stretches_as_one() {
    let (t, p) = ring();
    let (sin, cos) = 0.7f64.sin_cos();
    for m in [Affine { e: 30.0, f: -12.0, ..Default::default() }, Affine { a: 2.0 * cos, b: 2.0 * sin, c: -sin, d: cos, e: 13.0, f: 4.0 }] {
        let moved: Vec<PathSpec> = p.iter().map(|s| affine(s, &m)).collect();
        let (_, s) = settle(&t, &moved);
        assert_eq!(s.len(), 4);
        for (a, b) in s.iter().zip(&moved).flat_map(|(a, b)| a.subpaths[0].anchors.iter().zip(&b.subpaths[0].anchors)) {
            assert!((a.x - b.x).hypot(a.y - b.y) < 1e-6);
        }
    }
}

#[test]
fn copies_follow_an_edit_and_the_options() {
    let l = ring();
    let mut p = l.1.clone();
    p[0].fill.as_mut().unwrap().color = [0.0, 1.0, 0.0];
    p[2].fill.as_mut().unwrap().color = [0.0, 0.0, 1.0];
    let (_, s) = settle(&l.0, &p);
    assert!(s.iter().all(|s| s.fill.as_ref().unwrap().color == [0.0, 1.0, 0.0]), "a copy's own edit doesn't last");
    let six = op(&l, json!({"kind": "options", "group": "g", "patch": {"count": 6}})).unwrap();
    assert_eq!(six.1.len(), 6);
    let grid = op(&six, json!({"kind": "options", "group": "g", "patch": {"kind": "grid", "cols": 2, "rows": 1}})).unwrap();
    assert_eq!(centres(&grid.1), at(&[[5, 5], [35, 5]]), "the default gap");
    assert!(op(&l, json!({"kind": "options", "group": "g", "patch": {"count": 4}})).is_none(), "nothing changed");
    // Its last source gone, so are the copies.
    let mut none = l.1[1..].to_vec();
    let t = reconcile_tree(Some(&l.0), &mut none);
    assert_eq!(settle_repeats(t.as_deref(), &none), Some((None, vec![])));
}

#[test]
fn ungrouped_copies_stay_as_plain_shapes() {
    let (_, p) = ring();
    let flat: Vec<VectorNode> = p.iter().map(|s| shape(s.id.as_deref().unwrap())).collect();
    for tree in [Some(&flat[..]), None] {
        let (_, s) = settle_repeats(tree, &p).unwrap();
        assert!(s.len() == 4 && !s.iter().any(is_copy));
    }
}

#[test]
fn a_repeat_inside_a_repeat_or_of_a_blend_copies_what_that_made() {
    let inner = group("in", json!({"kind": "grid", "cols": 2, "rows": 1, "gapX": 0}), vec![shape("a")]);
    let tree = [group("out", json!({"kind": "mirror", "offset": 0}), vec![inner])];
    let (t, p) = settle(&tree, &[sq("a", 0.0, 0.0)]);
    assert_eq!(centres(&p), at(&[[5, 5], [15, 5], [35, 5], [25, 5]]));
    assert!(settle_repeats(Some(&t), &p).is_none());
    // Every copy leads back to the one source, and the innermost is found.
    assert_eq!([0, 1, 2, 3].map(|i| source_of(Some(&t), &p, i)), [0; 4]);
    assert_eq!(selected_repeat(Some(&t), &p, &[1]).unwrap().group.id, "in");
    assert_eq!(selected_repeat(Some(&t), &p, &[3]).unwrap().group.id, "out");
    assert!(selected_repeat(Some(&t), &p, &[]).is_none());

    use onepaint_vector::blend;
    let ends = [sq("a", 0.0, 0.0), sq("b", 40.0, 0.0)];
    let b = blend::run(None, &ends, &serde_json::from_value(json!({"kind": "make", "indices": [0, 1], "options": {"steps": 1}})).unwrap());
    let b = b.unwrap();
    let (bt, bp) = blend::settle_blends(Some(&b.tree), &b.paths, false).unwrap();
    let l = op(&(bt.unwrap(), bp), json!({"kind": "make", "indices": [0], "options": {"kind": "grid", "cols": 1, "rows": 2, "gapY": 10}}))
        .unwrap();
    assert_eq!(centres(&l.1), at(&[[5, 5], [25, 5], [45, 5], [5, 25], [25, 25], [45, 25]]));
    assert_eq!(l.1.iter().filter(|s| blend::is_step(s)).count(), 1, "a copied step is no step");
    assert!(blend::settle_blends(Some(&l.0), &l.1, false).is_none());
}

#[test]
fn making_one_fits_the_shapes_and_takes_no_made_ones() {
    let l = (Vec::new(), vec![sq("a", 0.0, 0.0), sq("b", 90.0, 0.0), sq("c", 0.0, 50.0)]);
    let r = op(&l, json!({"kind": "make", "indices": [0, 1]})).unwrap();
    let f = selected_repeat(Some(&r.0), &r.1, &[0]).unwrap();
    assert_eq!((f.group.name.as_str(), f.options.count, f.options.radius, f.options.gap_x), ("Repeat 1", 8, 150.0, 25.0));
    assert_eq!((r.1.len(), f.ids.len()), (17, 16));
    let copy = r.1.iter().position(is_copy).unwrap();
    assert!(op(&r, json!({"kind": "make", "indices": [copy]})).is_none());
    assert!(op(&r, json!({"kind": "release", "group": "nope"})).is_none());
}

#[test]
fn release_and_expand() {
    let l = ring();
    let plain = |l: &Layer| !l.1.iter().any(|s| is_copy(s) || repeat_frame_of(s).is_some());
    let r = op(&l, json!({"kind": "release", "group": "g"})).unwrap();
    assert!(r.1.len() == 1 && plain(&r) && matches!(&r.0[..], [VectorNode::Group { group, .. }] if repeat_of(group).is_none()));
    let x = op(&l, json!({"kind": "expand", "group": "g"})).unwrap();
    assert!(x.1.len() == 4 && plain(&x) && settle_repeats(Some(&x.0), &x.1).is_none());
}

/// Expanded and ungrouped, the shapes keep the ids they were made with. A new
/// repeat or blend must not make its own over them.
#[test]
fn a_new_repeat_or_blend_leaves_expanded_shapes_alone() {
    use onepaint_vector::blend;
    let make = |indices: Value| json!({"kind": "make", "indices": indices});
    let l = op(&(Vec::new(), vec![sq("a", 0.0, 0.0)]), make(json!([0]))).unwrap();
    let gid = selected_repeat(Some(&l.0), &l.1, &[0]).unwrap().group.id;
    let (_, p) = op(&l, json!({"kind": "expand", "group": gid})).unwrap();
    let flat = p.clone();
    let again = op(&(Vec::new(), flat), make(json!([0]))).unwrap();
    let distinct = |p: &[PathSpec]| p.iter().map(|s| s.id.clone().unwrap()).collect::<std::collections::HashSet<_>>().len();
    assert_eq!((again.1.len(), distinct(&again.1)), (15, 15), "seven more copies, the old ones still there");

    let b = |l: &Layer| {
        let b = blend::run(Some(&l.0), &l.1, &serde_json::from_value(make(json!([0, 1]))).unwrap()).unwrap();
        let (t, p) = blend::settle_blends(Some(&b.tree), &b.paths, false).unwrap();
        (t.unwrap(), p)
    };
    let (_, p) = b(&(Vec::new(), vec![sq("a", 0.0, 0.0), sq("b", 90.0, 0.0)]));
    let (_, p) = blend::settle_blends(None, &p, false).unwrap();
    assert_eq!(p.len(), 7);
    let p = b(&(Vec::new(), p)).1;
    assert_eq!((p.len(), distinct(&p)), (12, 12));
}

/// A shape drawn on top of a repeat is not one more source.
#[test]
fn a_new_shape_goes_above_a_repeat_not_into_it() {
    let (t, mut p) = ring();
    p.push(PathSpec { id: Some("new".into()), ..sq("new", 200.0, 0.0) });
    let t = reconcile_tree(Some(&t), &mut p).unwrap();
    assert_eq!(t.last(), Some(&shape("new")));
    assert!(settle_repeats(Some(&t), &p).is_none());
    // A piece cut from a source stays a source.
    p.insert(1, sq("piece", 0.0, 20.0));
    let t = reconcile_tree(Some(&t), &mut p).unwrap();
    assert_eq!(settle(&t, &p).1.iter().filter(|s| is_copy(s)).count(), 6);
}

/// Pathfinder and the like on a whole repeat or blend: what they make stays,
/// once, as plain shapes.
#[test]
fn shapes_made_from_copies_or_steps_stay() {
    use onepaint_vector::blend;
    use onepaint_vector::pathfinder::{PathfinderOp, pathfinder};
    let make = |l: &Layer, picked: usize, op: PathfinderOp| {
        let all: Vec<usize> = (0..picked).collect();
        let made = pathfinder(&l.1[..picked], op).specs;
        let (mut p, at) = replace_shapes(&l.1, &all, &made, true);
        assert_eq!(at.len(), made.len());
        let mut t = reconcile_tree(Some(&l.0), &mut p);
        if let Some(next) = blend::settle_blends(t.as_deref(), &p, false) {
            (t, p) = next;
        }
        if let Some((_, next)) = settle_repeats(t.as_deref(), &p) {
            p = next;
        }
        (made.len(), p.len())
    };
    let (t, p) = ring();
    for op in [PathfinderOp::Union, PathfinderOp::Divide] {
        let (made, left) = make(&(t.clone(), p.clone()), 4, op);
        assert_eq!(made, left, "{op:?}");
    }
    // Ends 20 px apart, so the 10 px steps overlap.
    let b = blend::run(
        None,
        &[sq("v1", 0.0, 0.0), sq("v2", 20.0, 0.0)],
        &serde_json::from_value(json!({"kind": "make", "indices": [0, 1]})).unwrap(),
    );
    let b = b.unwrap();
    let (t, p) = blend::settle_blends(Some(&b.tree), &b.paths, false).unwrap();
    let (made, left) = make(&(t.unwrap(), p), 7, PathfinderOp::Divide);
    assert!(made > 7);
    assert_eq!(made, left);
}
