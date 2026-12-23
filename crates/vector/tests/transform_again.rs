#![allow(clippy::unwrap_used)]
//! happypaint v0.252.11 `transform-again.test.ts` and `select-same.test.ts`.
use onepaint_stroke::bezier::{Affine, PathAnchor, PathFill, PathSpec, PathStroke, StrokeKind, Subpath, SymbolLink};
use onepaint_vector::select::{Handle, rotate_about, scale_map};
use onepaint_vector::select_same::{SameKind, same_key, select_same};
use onepaint_vector::transform_again::{again_map, is_identity_map};

fn close(p: [f64; 2], x: f64, y: f64) {
    assert!((p[0] - x).abs() < 1e-6 && (p[1] - y).abs() < 1e-6, "{p:?} vs ({x}, {y})");
}

fn mv(e: f64, f: f64) -> Affine {
    Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e, f }
}

#[test]
fn a_move_repeats_as_the_same_distance() {
    let m = again_map(&mv(40.0, -5.0), [0.0, 0.0, 10.0, 10.0], [500.0, 300.0, 10.0, 10.0]);
    close(m.apply([500.0, 300.0]), 540.0, 295.0);
}

#[test]
fn a_turn_about_the_centre_turns_about_the_new_centre() {
    let (was, now) = ([0.0, 0.0, 100.0, 50.0], [200.0, 200.0, 60.0, 60.0]);
    let m = again_map(&rotate_about(was, std::f64::consts::PI / 6.0), was, now);
    close(m.apply([230.0, 230.0]), 230.0, 230.0);
    assert!((m.b.atan2(m.a) - std::f64::consts::PI / 6.0).abs() < 1e-9);
}

#[test]
fn a_corner_scale_pins_the_same_corner_of_the_new_box() {
    let was = [10.0, 10.0, 100.0, 100.0];
    let s = scale_map(was, Handle::Se, [210.0, 210.0], false, false);
    let m = again_map(&s, was, [10.0, 10.0, 200.0, 200.0]);
    close(m.apply([10.0, 10.0]), 10.0, 10.0);
    close(m.apply([210.0, 210.0]), 410.0, 410.0);
}

#[test]
fn an_edge_scale_keeps_the_far_edge_and_leaves_the_other_axis() {
    let was = [0.0, 0.0, 100.0, 40.0];
    let s = scale_map(was, Handle::E, [150.0, 20.0], false, false);
    let m = again_map(&s, was, [0.0, 0.0, 150.0, 40.0]);
    close(m.apply([0.0, 7.0]), 0.0, 7.0);
    close(m.apply([150.0, 40.0]), 225.0, 40.0);
}

#[test]
fn identity_is_recognised() {
    assert!(is_identity_map(&mv(0.0, 0.0)));
    assert!(!is_identity_map(&mv(0.5, 0.0)));
}

#[test]
fn a_reflection_that_slides_keeps_its_slide_about_the_new_centre() {
    let m = Affine { a: -1.0, b: 0.0, c: 0.0, d: 1.0, e: 10.0, f: 3.0 };
    let m = again_map(&m, [0.0, 0.0, 10.0, 10.0], [100.0, 100.0, 20.0, 20.0]);
    close(m.apply([110.0, 110.0]), 110.0, 113.0);
}

fn shape(fill: Option<PathFill>, stroke: Option<PathStroke>) -> PathSpec {
    let anchors = [[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]].iter().map(|p| PathAnchor::corner(p[0], p[1])).collect();
    PathSpec { subpaths: vec![Subpath { anchors, closed: true }], fill, stroke, ..Default::default() }
}

fn fill(color: [f32; 3], opacity: f32) -> Option<PathFill> {
    Some(PathFill { color, opacity, ..Default::default() })
}

fn stroke(size: f64, color: [f32; 3]) -> Option<PathStroke> {
    Some(PathStroke { kind: Some(StrokeKind::Plain), brush_id: "pen".into(), size, color, opacity: 1.0, ..Default::default() })
}

fn paths() -> Vec<PathSpec> {
    let black = [0.0; 3];
    vec![
        shape(fill([1.0, 0.0, 0.0], 1.0), stroke(2.0, black)),
        // The same red at 8 bits, another opacity.
        shape(fill([1.0, 0.0001, 0.0], 0.4), stroke(5.0, black)),
        shape(fill([0.0, 0.0, 1.0], 1.0), stroke(2.0, black)),
        shape(None, stroke(2.0, [1.0, 0.0, 0.0])),
        PathSpec { hidden: true, ..shape(fill([1.0, 0.0, 0.0], 1.0), stroke(2.0, black)) },
    ]
}

#[test]
fn select_same_compares_each_attribute() {
    let p = paths();
    let none = |_| false;
    assert_eq!(select_same(&p, &[0], SameKind::Fill, |i| p[i].hidden), [0, 1], "8-bit colour, any opacity; hidden left out");
    assert_eq!(select_same(&p, &[3], SameKind::Fill, none), [3], "None matches None");
    assert_eq!(select_same(&p, &[0], SameKind::StrokeWeight, none), [0, 2, 3, 4]);
    assert_eq!(select_same(&p, &[3], SameKind::Stroke, none), [3]);
    assert_eq!(select_same(&p, &[0], SameKind::Stroke, none), [0, 1, 2, 4]);
    assert_eq!(select_same(&p, &[0], SameKind::FillStroke, none), [0, 1, 4]);
    assert_eq!(select_same(&p, &[0, 2], SameKind::Fill, none), [0, 1, 2, 4], "any of the picked values");
}

#[test]
fn appearance_ignores_geometry_and_key_order_but_not_opacity() {
    let a = shape(fill([1.0, 0.0, 0.0], 1.0), stroke(2.0, [0.0; 3]));
    let b = PathSpec { subpaths: vec![], ..a.clone() };
    assert_eq!(same_key(&a, SameKind::Appearance), same_key(&b, SameKind::Appearance));
    let c = shape(fill([1.0, 0.0, 0.0], 0.5), stroke(2.0, [0.0; 3]));
    assert_ne!(same_key(&a, SameKind::Appearance), same_key(&c, SameKind::Appearance));
}

#[test]
fn symbol_matches_copies_of_the_same_symbol() {
    let link = |id: &str, inst: &str| SymbolLink { id: id.into(), name: id.into(), instance: inst.into(), transform: mv(0.0, 0.0) };
    let ps = vec![
        PathSpec { symbol: Some(link("s1", "a")), ..shape(None, None) },
        PathSpec { symbol: Some(link("s1", "b")), ..shape(None, None) },
        PathSpec { symbol: Some(link("s2", "c")), ..shape(None, None) },
        shape(None, None),
    ];
    assert_eq!(select_same(&ps, &[0], SameKind::Symbol, |_| false), [0, 1]);
    assert!(select_same(&ps, &[3], SameKind::Symbol, |_| false).is_empty());
}
