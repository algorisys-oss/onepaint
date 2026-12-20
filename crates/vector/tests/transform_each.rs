#![allow(clippy::unwrap_used)]
//! Transform Each (happypaint v0.252.0): `transform-each.test.ts` and the
//! `unitsOf` cases of `vector-tree.test.ts`.

use onepaint_stroke::bezier::{PathAnchor, PathFill, PathSpec, PathStroke, StrokeKind, Subpath, SymbolLink, bounds};
use onepaint_vector::edit::units_of;
use onepaint_vector::transform_each::{TransformEachOptions, each_matrix, transform_each};
use onepaint_vector::tree::{Group, VectorNode};

fn boxed(x: f64, y: f64, w: f64, h: f64) -> PathSpec {
    let c = PathAnchor::corner;
    PathSpec {
        subpaths: vec![Subpath { anchors: vec![c(x, y), c(x + w, y), c(x + w, y + h), c(x, y + h)], closed: true }],
        fill: Some(PathFill { color: [1.0, 0.0, 0.0], opacity: 1.0, ..Default::default() }),
        ..Default::default()
    }
}

fn opts(f: impl FnOnce(&mut TransformEachOptions)) -> TransformEachOptions {
    let mut o = TransformEachOptions::default();
    f(&mut o);
    o
}

fn bx(s: &PathSpec) -> [f64; 4] {
    bounds(std::slice::from_ref(s)).unwrap()
}

fn close(a: [f64; 4], b: [f64; 4]) {
    assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9), "{a:?} vs {b:?}");
}

fn one() -> impl FnMut() -> f64 {
    || 1.0
}

#[test]
fn each_shape_scales_about_its_own_centre_not_the_selections() {
    let specs = [boxed(0.0, 0.0, 100.0, 100.0), boxed(300.0, 0.0, 100.0, 100.0)];
    let out = transform_each(&specs, &[vec![0], vec![1]], &opts(|o| (o.scale_x, o.scale_y) = (50.0, 50.0)), &mut one());
    close(bx(&out[&0]), [25.0, 25.0, 50.0, 50.0]);
    close(bx(&out[&1]), [325.0, 25.0, 50.0, 50.0]);
}

#[test]
fn a_group_moves_as_one_scaled_about_the_groups_centre() {
    let specs = [boxed(0.0, 0.0, 100.0, 100.0), boxed(200.0, 0.0, 100.0, 100.0)];
    let out = transform_each(&specs, &[vec![0, 1]], &opts(|o| (o.scale_x, o.scale_y) = (50.0, 50.0)), &mut one());
    // Group box 0..300 × 0..100, centre (150, 50).
    close(bx(&out[&0]), [75.0, 25.0, 50.0, 50.0]);
    close(bx(&out[&1]), [175.0, 25.0, 50.0, 50.0]);
}

#[test]
fn the_reference_point_stays_put() {
    let o = opts(|o| (o.scale_x, o.scale_y, o.fx, o.fy) = (200.0, 200.0, 0.0, 0.0));
    let out = transform_each(&[boxed(10.0, 20.0, 100.0, 50.0)], &[vec![0]], &o, &mut one());
    close(bx(&out[&0]), [10.0, 20.0, 200.0, 100.0]);
}

#[test]
fn move_rotate_clockwise_and_reflect() {
    let b = [boxed(0.0, 0.0, 100.0, 50.0)];
    let moved = transform_each(&b, &[vec![0]], &opts(|o| (o.move_x, o.move_y) = (30.0, -10.0)), &mut one());
    close(bx(&moved[&0]), [30.0, -10.0, 100.0, 50.0]);
    let turned = bx(&transform_each(&b, &[vec![0]], &opts(|o| o.angle = 90.0), &mut one())[&0]);
    assert!((turned[2] - 50.0).abs() < 1e-9 && (turned[3] - 100.0).abs() < 1e-9, "{turned:?}");
    assert!((turned[0] + turned[2] / 2.0 - 50.0).abs() < 1e-9);
    // Clockwise on screen: (1, 0) goes to (0, 1), the x axis turns down.
    let m = each_matrix(&opts(|o| o.angle = 90.0), 0.0, 0.0, 1.0);
    let p = m.apply([1.0, 0.0]);
    assert!(p[0].abs() < 1e-9 && (p[1] - 1.0).abs() < 1e-9, "{p:?}");
    let flipped = transform_each(&b, &[vec![0]], &opts(|o| o.reflect_x = true), &mut one());
    let a = &flipped[&0].subpaths[0].anchors;
    assert!((a[0].x - 100.0).abs() < 1e-9 && a[1].x.abs() < 1e-9);
}

#[test]
fn random_gives_each_object_its_own_amount() {
    let specs = [boxed(0.0, 0.0, 100.0, 100.0), boxed(300.0, 0.0, 100.0, 100.0)];
    let mut amounts = [0.0, 0.5].into_iter();
    let o = opts(|o| (o.move_x, o.random) = (40.0, true));
    let out = transform_each(&specs, &[vec![0], vec![1]], &o, &mut || amounts.next().unwrap());
    assert_eq!(bx(&out[&0])[0], 0.0);
    assert_eq!(bx(&out[&1])[0], 320.0);
}

#[test]
fn strokes_scale_with_the_shape_and_identity() {
    let s = PathSpec {
        stroke: Some(PathStroke { kind: Some(StrokeKind::Plain), size: 4.0, opacity: 1.0, ..Default::default() }),
        ..boxed(0.0, 0.0, 100.0, 100.0)
    };
    let out = transform_each(&[s], &[vec![0]], &opts(|o| (o.scale_x, o.scale_y) = (200.0, 200.0)), &mut one());
    assert!((out[&0].stroke.as_ref().unwrap().size - 8.0).abs() < 1e-9);
    assert!(TransformEachOptions::default().is_identity());
    assert!(!opts(|o| o.reflect_y = true).is_identity());
}

fn shape(id: &str) -> PathSpec {
    PathSpec { id: Some(id.into()), ..boxed(0.0, 0.0, 10.0, 10.0) }
}

fn tree() -> Vec<VectorNode> {
    let s = |id: &str| VectorNode::Shape { id: id.into() };
    vec![
        s("a"),
        VectorNode::Group { group: Group { id: "g".into(), name: "G".into(), ..Default::default() }, children: vec![s("b"), s("c")] },
        s("d"),
    ]
}

#[test]
fn units_a_group_is_one_object_loose_shapes_one_each() {
    let paths: Vec<PathSpec> = ["a", "b", "c", "d"].map(shape).to_vec();
    assert_eq!(units_of(Some(&tree()), &paths, &[0, 1, 2, 3], None), vec![vec![0], vec![1, 2], vec![3]]);
}

#[test]
fn units_without_a_tree_symbol_copy_parts_go_together() {
    let link = || Some(SymbolLink { id: "s".into(), name: String::new(), instance: "i1".into(), transform: Default::default() });
    let sym = vec![shape("x"), PathSpec { symbol: link(), ..shape("y") }, PathSpec { symbol: link(), ..shape("z") }];
    assert_eq!(units_of(None, &sym, &[2, 0, 1], None), vec![vec![0], vec![1, 2]]);
}

#[test]
fn units_inside_an_isolated_group_its_members_are_separate() {
    let paths: Vec<PathSpec> = ["a", "b", "c", "d"].map(shape).to_vec();
    assert_eq!(units_of(Some(&tree()), &paths, &[1, 2], Some("g")), vec![vec![1], vec![2]]);
}
