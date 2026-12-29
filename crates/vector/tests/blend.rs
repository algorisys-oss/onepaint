#![allow(clippy::unwrap_used)]
//! happypaint `blend.test.ts` (v0.262.0, v0.263.1), and whole blends against
//! what happypaint's own code makes (`golden/blend.json`).

use onepaint_stroke::bezier::*;
use onepaint_vector::blend::*;
use onepaint_vector::merge::merge_vector_specs;
use onepaint_vector::tree::{VectorNode, flatten_ids};
use serde_json::{Value, json};

fn poly(pts: &[Pt], closed: bool) -> Subpath {
    Subpath { closed, anchors: pts.iter().map(|p| PathAnchor::corner(p[0], p[1])).collect() }
}

fn fill(color: [f32; 3]) -> Option<PathFill> {
    Some(PathFill { color, opacity: 1.0, ..Default::default() })
}

fn square(x: f64, y: f64, s: f64, id: &str) -> PathSpec {
    let subpaths = vec![poly(&[[x, y], [x + s, y], [x + s, y + s], [x, y + s]], true)];
    PathSpec { id: Some(id.into()), subpaths, fill: fill([1.0, 0.0, 0.0]), ..Default::default() }
}

fn blue(s: PathSpec) -> PathSpec {
    PathSpec { fill: fill([0.0, 0.0, 1.0]), ..s }
}

fn ends() -> Vec<PathSpec> {
    vec![square(0.0, 0.0, 100.0, "a"), square(400.0, 0.0, 100.0, "b")]
}

fn centre(s: &PathSpec) -> Pt {
    centre_of(&s.subpaths).unwrap()
}

fn shape(id: &str) -> VectorNode {
    VectorNode::Shape { id: id.into() }
}

fn blend(ids: &[&str], o: Value) -> Vec<VectorNode> {
    let mut b = json!({"spacing": "steps", "steps": 5, "distance": 20});
    b.as_object_mut().unwrap().extend(o.as_object().unwrap().clone());
    let group = serde_json::from_value(json!({"id": "B", "name": "Blend", "blend": b})).unwrap();
    vec![VectorNode::Group { group, children: ids.iter().map(|i| shape(i)).collect() }]
}

fn steps(n: usize) -> Value {
    json!({ "steps": n })
}

type Layer = (Vec<VectorNode>, Vec<PathSpec>);

fn settle_with(t: &[VectorNode], p: &[PathSpec], keep: bool) -> Layer {
    match settle_blends(Some(t), p, keep) {
        Some((t, p)) => (t.unwrap(), p),
        None => (t.to_vec(), p.to_vec()),
    }
}

fn settle(t: &[VectorNode], p: &[PathSpec]) -> Layer {
    settle_with(t, p, false)
}

fn ids(p: &[PathSpec]) -> Vec<&str> {
    p.iter().map(|s| s.id.as_deref().unwrap()).collect()
}

fn made(p: &[PathSpec]) -> Vec<&PathSpec> {
    p.iter().filter(|s| is_step(s)).collect()
}

fn opts(v: Value) -> BlendOptions {
    let VectorNode::Group { group, .. } = blend(&[], v).remove(0) else { unreachable!() };
    blend_of(&group).unwrap()
}

fn close(a: f64, b: f64, what: &str) {
    assert!((a - b).abs() < 1e-4, "{what}: {a} is not {b}");
}

/// Two JSON values equal, numbers within `close`.
fn same(a: &Value, b: &Value, at: &str) {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => close(x.as_f64().unwrap(), y.as_f64().unwrap(), at),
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
fn whole_blends_are_what_happypaint_makes() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("golden/blend.json")).unwrap();
    assert_eq!(cases.len(), 12);
    let mut compared = 0;
    for c in &cases {
        let name = c["name"].as_str().unwrap();
        let ends: Vec<PathSpec> = serde_json::from_value(c["ends"].clone()).unwrap();
        let spine: Option<PathSpec> = serde_json::from_value(c["spine"].clone()).unwrap();
        let got = blend_steps(&ends.iter().collect::<Vec<_>>(), &opts(c["options"].clone()), spine.as_ref(), &[]);
        let want: Vec<Vec<PathSpec>> = serde_json::from_value(c["steps"].clone()).unwrap();
        compared += want.iter().flatten().count();
        same(&serde_json::to_value(&got).unwrap(), &serde_json::to_value(&want).unwrap(), name);
    }
    assert_eq!(compared, 50);
}

#[test]
fn options_are_cleaned() {
    let none = serde_json::from_value(json!({"id": "g", "name": "g"})).unwrap();
    assert!(blend_of(&none).is_none());
    let o = opts(json!({"spacing": "nope", "steps": 9999, "distance": -3}));
    assert_eq!((o.spacing, o.steps, o.distance), (Spacing::Steps, 256, 0.5));
}

#[test]
fn outlines_match_point_to_point_and_wind_the_same_way() {
    let sq = square(0.0, 0.0, 100.0, "a").subpaths.remove(0);
    let tri = poly(&[[0.0, 100.0], [50.0, 0.0], [100.0, 100.0]], true);
    let (a, b) = match_subpaths(&sq, &tri);
    assert_eq!((a.anchors.len(), b.anchors.len()), (4, 4));
    let mut back = sq.clone();
    back.anchors.reverse();
    let (_, b) = match_subpaths(&sq, &back);
    for (p, q) in sq.anchors.iter().zip(&b.anchors) {
        assert_eq!((p.x, p.y), (q.x, q.y));
    }
    // Lone points and empty outlines don't hang it.
    let dot = poly(&[[5.0, 5.0]], false);
    match_subpaths(&dot, &sq);
    match_subpaths(&dot, &poly(&[[0.0, 0.0], [9.0, 0.0]], false));
    match_subpaths(&poly(&[[5.0, 5.0]], true), &sq);
    match_subpaths(&poly(&[], true), &sq);
}

#[test]
fn halfway_is_in_between_and_carries_no_links() {
    let st = |size, c| Some(PathStroke { kind: Some(StrokeKind::Plain), size, color: [c; 3], opacity: 1.0, ..Default::default() });
    let a = PathSpec { stroke: st(2.0, 0.0), locked: true, label_for: Some("x".into()), ..square(0.0, 0.0, 100.0, "a") };
    let b = PathSpec { stroke: st(10.0, 1.0), ..blue(square(200.0, 0.0, 100.0, "b")) };
    let m = lerp_shape(&a, &b, 0.5);
    assert_eq!(centre(&m), [150.0, 50.0]);
    assert_eq!(m.fill.unwrap().color, [0.5, 0.0, 0.5]);
    assert_eq!(m.stroke.map(|s| (s.size, s.color)), Some((6.0, [0.5; 3])));
    let near_a = lerp_shape(&a, &b, 0.2);
    assert_eq!((near_a.id, near_a.locked, near_a.label_for), (None, false, None));
    // No fill blends as the other gone clear.
    let bare = PathSpec { fill: None, ..b };
    close(f64::from(lerp_shape(&a, &bare, 0.25).fill.unwrap().opacity), 0.75, "opacity");
}

#[test]
fn distance_and_smooth_colour_work_out_their_counts() {
    let (a, b) = (square(0.0, 0.0, 10.0, "a"), blue(square(100.0, 0.0, 10.0, "b")));
    let n = |o, len| step_count(&opts(o), &a, &b, len);
    assert_eq!(n(json!({"spacing": "distance", "distance": 20}), 100.0), 4);
    assert_eq!(n(json!({"spacing": "distance", "distance": 200}), 100.0), 1);
    assert_eq!(n(json!({"spacing": "smooth"}), 100.0), 50);
    assert_eq!(n(json!({"spacing": "smooth"}), 1000.0), 128);
}

#[test]
fn settling_puts_the_steps_between_the_ends_and_then_changes_nothing() {
    let t = blend(&["a", "b"], steps(2));
    let (t, p) = settle(&t, &ends());
    assert_eq!(ids(&p), ["a", "B~b0~0", "B~b0~1", "b"]);
    assert_eq!(flatten_ids(&t), ids(&p));
    assert_eq!(p[1].extra["blendStep"], json!({"blend": "B"}));
    assert!(settle_blends(Some(&t), &p, false).is_none());
    // A file read back settles to itself, so opening one never redraws it.
    let read: Vec<PathSpec> = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert!(settle_blends(Some(&t), &read, false).is_none());
}

#[test]
fn steps_follow_a_moved_end_and_a_moved_blend() {
    let (t, mut p) = settle(&blend(&["a", "b"], steps(1)), &ends());
    p[2] = square(400.0, 200.0, 100.0, "b");
    let (t, p) = settle(&t, &p);
    assert_eq!(centre(made(&p)[0]), [250.0, 150.0]);
    // Moved whole (v0.263.1), its steps are still steps.
    let m = Affine { e: 5.0, f: 7.0, ..Default::default() };
    let moved: Vec<PathSpec> = p.iter().map(|s| affine(s, &m)).collect();
    let (_, p) = settle(&t, &moved);
    assert_eq!((p.len(), centre(made(&p)[0])), (3, [255.0, 157.0]));
}

#[test]
fn a_drag_keeps_the_number_of_steps_until_it_ends() {
    let (t, mut p) = settle(&blend(&["a", "b"], json!({"spacing": "distance", "distance": 100})), &ends());
    assert_eq!(made(&p).len(), 3);
    p[4] = square(800.0, 0.0, 100.0, "b");
    assert_eq!(made(&settle_with(&t, &p, true).1).len(), 3);
    assert_eq!(made(&settle(&t, &p).1).len(), 7);
}

#[test]
fn a_chain_a_deleted_end_and_a_lost_group() {
    let three = [ends(), vec![square(800.0, 0.0, 100.0, "c")]].concat();
    let (t, p) = settle(&blend(&["a", "b", "c"], steps(1)), &three);
    assert_eq!(ids(&p), ["a", "B~b0~0", "b", "B~b1~0", "c"]);
    // One end left: no blend and no steps.
    let left: Vec<PathSpec> = p.iter().filter(|s| !["b", "c"].contains(&s.id.as_deref().unwrap())).cloned().collect();
    let (t2, p2) = settle(&t, &left);
    assert_eq!(ids(&p2), ["a"]);
    let VectorNode::Group { group, .. } = &t2[0] else { panic!() };
    assert!(blend_of(group).is_none());
    // Ungrouped: every step is a shape of its own.
    let (_, loose) = settle_blends(None, &p, false).unwrap();
    assert_eq!((loose.len(), made(&loose).len()), (5, 0));
}

#[test]
fn a_step_or_the_spine_dragged_out_of_the_group() {
    let (t, p) = settle(&blend(&["a", "b"], steps(2)), &ends());
    let out = onepaint_vector::edit::move_node(&t, "B~b0~0", "B", onepaint_vector::edit::Place::Above).unwrap();
    let (t2, p2) = settle(&out, &p);
    assert_eq!((t2, p2), (t, p));

    let spine = PathSpec { id: Some("s".into()), subpaths: vec![poly(&[[50.0, 50.0], [450.0, 300.0]], false)], ..Default::default() };
    let mut t = blend(&["a", "b"], json!({"steps": 1, "spine": "s"}));
    t.push(shape("s"));
    let (t, p) = settle(&t, &[ends(), vec![spine]].concat());
    assert_eq!(flatten_ids(&t), ["a", "B~b0~0", "b", "s"]);
    assert_eq!(centre(&p[1]), [250.0, 50.0], "straight again");
}

fn op(v: Value) -> BlendOp {
    serde_json::from_value(v).unwrap()
}

/// Run `v` and settle; the settled layer.
fn act(t: Option<&[VectorNode]>, p: &[PathSpec], v: Value) -> Option<(Layer, String)> {
    let r = run(t, p, &op(v))?;
    Some((settle(&r.tree, &r.paths), r.group))
}

#[test]
fn the_commands_make_change_and_end_a_blend() {
    let ((t, p), g) = act(None, &ends(), json!({"kind": "make", "indices": [0, 1]})).unwrap();
    assert_eq!((p.len(), made(&p).len()), (7, 5));
    let go = |t: &[VectorNode], p: &[PathSpec], mut v: Value| {
        v["group"] = g.as_str().into();
        act(Some(t), p, v).map(|r| r.0)
    };
    let opt = |patch: Value| json!({"kind": "options", "patch": patch});
    assert!(go(&t, &p, opt(steps(5))).is_none(), "no change");
    let (t2, p2) = go(&t, &p, opt(json!({"steps": 2, "orient": "path"}))).unwrap();
    assert_eq!(made(&p2).len(), 2);
    let turned = |t: &[VectorNode]| selected_blend(Some(t), &p2, &[0]).unwrap().options.along_path;
    assert!(turned(&t2));
    assert!(!turned(&go(&t2, &p2, opt(json!({"orient": null}))).unwrap().0));

    // Release and Expand.
    let (_, rel) = go(&t, &p, json!({"kind": "release"})).unwrap();
    assert_eq!(ids(&rel), ["a", "b"]);
    let (t3, exp) = go(&t, &p, json!({"kind": "expand"})).unwrap();
    assert_eq!((exp.len(), made(&exp).len()), (7, 0));
    assert!(settle_blends(Some(&t3), &exp, false).is_none());

    // Reverse swaps the ends' order, not their places.
    let (t4, r) = go(&t, &p, json!({"kind": "reverse"})).unwrap();
    assert_eq!((r[0].id.as_deref(), r[6].id.as_deref()), (Some("b"), Some("a")));
    assert_eq!(go(&t4, &r, json!({"kind": "reverse"})).unwrap(), (t, p));
}

#[test]
fn a_spine_is_followed_replaced_and_taken_off() {
    let line = |id: &str, y: f64| PathSpec {
        id: Some(id.into()),
        subpaths: vec![poly(&[[50.0, 50.0], [250.0, y], [450.0, 50.0]], false)],
        stroke: Some(PathStroke { size: 2.0, ..Default::default() }),
        ..Default::default()
    };
    let ((t, mut p), g) = act(None, &ends(), json!({"kind": "make", "indices": [0, 1], "options": {"steps": 1}})).unwrap();
    let mut t = t;
    for (id, y) in [("s1", 250.0), ("s2", -150.0)] {
        p.push(line(id, y));
        t.push(shape(id));
    }
    let spine = |t: &[VectorNode], p: &[PathSpec], i: usize| act(Some(t), p, json!({"kind": "spine", "group": g, "index": i}));
    assert!(spine(&t, &p, 1).is_none(), "a step is no spine");
    let ((t, p), _) = spine(&t, &p, 3).unwrap();
    assert_eq!(p.iter().filter(|s| s.stroke.is_some()).map(|s| s.id.as_deref().unwrap()).collect::<Vec<_>>(), ["s2"]);
    close(centre(made(&p)[0])[1], 250.0, "on the spine");
    assert!(spine(&t, &p, 3).is_none(), "already the spine");
    // Another one takes its place; the old one doesn't stay as an end.
    let ((t, p), _) = spine(&t, &p, 4).unwrap();
    assert_eq!((ids(&p), made(&p).len()), (vec!["a", "g1~b0~0", "b", "s2"], 1));
    close(centre(made(&p)[0])[1], -150.0, "on the new one");
    let ((_, p), _) = act(Some(&t), &p, json!({"kind": "straight", "group": g})).unwrap();
    assert_eq!(ids(&p), ["a", "g1~b0~0", "b"]);
    assert_eq!(centre(made(&p)[0]), [250.0, 50.0]);
}

#[test]
fn ends_are_loose_shapes() {
    let make = |t: Option<&[VectorNode]>, p: &[PathSpec], i: &[usize]| act(t, p, json!({"kind": "make", "indices": i}));
    let ((t, p), _) = make(None, &ends(), &[0, 1]).unwrap();
    assert!(make(None, &ends(), &[0]).is_none());
    assert!(make(Some(&t), &p, &[0, 1]).is_none(), "an end and a step");
    assert!(make(Some(&t), &p, &[0, 6]).is_none(), "one group");
    let mut t = t;
    t.push(shape("c"));
    let p = [p, vec![square(0.0, 400.0, 50.0, "c")]].concat();
    assert!(make(Some(&t), &p, &[0, 7]).is_none(), "a group and a shape");
    // Inside the blend's own group, two of its ends make a blend of their own id.
    t.push(shape("d"));
    let p = [p, vec![square(200.0, 400.0, 50.0, "d")]].concat();
    let ((_, p), g) = make(Some(&t), &p, &[7, 8]).unwrap();
    assert_eq!((g.as_str(), made(&p).len()), ("g2", 10));
}

#[test]
fn a_blend_merged_with_its_copy_is_two_blends() {
    let mut t = blend(&["a", "b", "s"], json!({"steps": 2, "spine": "s"}));
    let spine = PathSpec { id: Some("s".into()), subpaths: vec![poly(&[[50.0, 50.0], [450.0, 90.0]], false)], ..Default::default() };
    let (next, p) = settle(&t, &[ends(), vec![spine]].concat());
    t = next;
    let m = merge_vector_specs((&p, Some(&t)), (&p, Some(&t)));
    let (t2, p2) = settle(&m.tree, &m.paths);
    assert_eq!((p2.len(), made(&p2).len()), (10, 4));
    let find = |i| selected_blend(Some(&t2), &p2, &[i]).unwrap();
    let (lower, upper) = (find(0), find(9));
    assert_ne!(lower.group.id, upper.group.id);
    assert_eq!((lower.ends.len(), upper.ends.len()), (2, 2));
    assert!(upper.spine.is_some() && upper.options.spine != lower.options.spine);
}
