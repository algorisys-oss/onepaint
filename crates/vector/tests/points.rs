//! Several points at once (happypaint v0.243.0 `node-edit.test.ts`).

use onepaint_stroke::bezier::{PathAnchor, PathSpec, Subpath};
use onepaint_vector::points::*;
use onepaint_vector::select::insert_node;

fn pt(x: f64, y: f64) -> PathAnchor {
    PathAnchor::corner(x, y)
}
fn square() -> PathSpec {
    let mut a = vec![pt(0.0, 0.0), pt(100.0, 0.0), pt(100.0, 100.0), pt(0.0, 100.0)];
    (a[1].out_x, a[1].out_y) = (Some(20.0), Some(0.0));
    PathSpec { subpaths: vec![Subpath { anchors: a, closed: true }], ..Default::default() }
}
fn open(xs: &[[f64; 2]]) -> Subpath {
    Subpath { anchors: xs.iter().map(|p| pt(p[0], p[1])).collect(), closed: false }
}
fn two_lines() -> PathSpec {
    PathSpec { subpaths: vec![open(&[[0.0, 0.0], [50.0, 0.0]]), open(&[[60.0, 10.0], [100.0, 10.0]])], ..square() }
}
fn r(sub: usize, anchor: usize) -> AnchorRef {
    AnchorRef { sub, anchor }
}
fn xy(s: &Subpath) -> Vec<[f64; 2]> {
    s.anchors.iter().map(|a| [a.x, a.y]).collect()
}

#[test]
fn anchors_in_a_box_whichever_corners() {
    assert_eq!(anchors_in_rect(&square(), [120.0, -10.0], [50.0, 110.0]), vec![r(0, 1), r(0, 2)]);
}

#[test]
fn next_selection_replaces_or_toggles() {
    let (a, b) = (r(0, 0), r(0, 1));
    assert_eq!(next_anchor_selection(&[a], &[b], false), vec![b]);
    assert_eq!(next_anchor_selection(&[a], &[b], true), vec![a, b]);
    assert_eq!(next_anchor_selection(&[a, b], &[a], true), vec![b]);
}

#[test]
fn move_only_the_picked() {
    let base = square();
    let m = move_anchors(&base, &[r(0, 1), r(0, 2)], 5.0, -5.0);
    assert_eq!(xy(&m.subpaths[0]), vec![[0.0, 0.0], [105.0, -5.0], [105.0, 95.0], [0.0, 100.0]]);
    assert_eq!(m.subpaths[0].anchors[1].out_x, Some(20.0));
    assert_eq!(base.subpaths[0].anchors[1].x, 100.0);
}

#[test]
fn delete_keeps_the_outline_going() {
    let d = delete_anchors(&square(), &[r(0, 1)]).unwrap();
    assert_eq!(xy(&d.subpaths[0]), vec![[0.0, 0.0], [100.0, 100.0], [0.0, 100.0]]);
    assert_eq!(delete_anchors(&two_lines(), &[r(1, 0)]).unwrap().subpaths.len(), 1);
    assert!(delete_anchors(&two_lines(), &[r(0, 0), r(0, 1), r(1, 0), r(1, 1)]).is_none());
}

#[test]
fn average_lines_up_or_stacks() {
    let refs = [r(0, 0), r(0, 2)];
    let at = |s: &PathSpec| [0, 2].map(|i| [s.subpaths[0].anchors[i].x, s.subpaths[0].anchors[i].y]);
    assert_eq!(at(&average_anchors(&square(), &refs, AverageAxis::Horizontal)), [[0.0, 50.0], [100.0, 50.0]]);
    assert_eq!(at(&average_anchors(&square(), &refs, AverageAxis::Vertical)), [[50.0, 0.0], [50.0, 100.0]]);
    assert_eq!(at(&average_anchors(&square(), &refs, AverageAxis::Both)), [[50.0, 50.0], [50.0, 50.0]]);
    assert_eq!(average_anchors(&square(), &refs[..1], AverageAxis::Both), square());
}

#[test]
fn join_two_subpaths_end_to_end() {
    let j = join_anchors(&two_lines(), r(1, 0), r(0, 1)).unwrap();
    assert_eq!(j.subpaths.len(), 1);
    assert_eq!(xy(&j.subpaths[0]), vec![[100.0, 10.0], [60.0, 10.0], [50.0, 0.0], [0.0, 0.0]]);
}

#[test]
fn join_merges_touching_ends_and_closes_one_path() {
    let touching = PathSpec { subpaths: vec![open(&[[0.0, 0.0], [50.0, 0.0]]), open(&[[50.2, 0.0], [100.0, 30.0]])], ..square() };
    assert_eq!(join_anchors(&touching, r(0, 1), r(1, 0)).unwrap().subpaths[0].anchors.len(), 3);
    let one = PathSpec { subpaths: vec![open(&[[0.0, 0.0], [50.0, 0.0], [50.0, 50.0]])], ..square() };
    assert!(join_anchors(&one, r(0, 0), r(0, 2)).unwrap().subpaths[0].closed);
}

#[test]
fn join_refuses_a_middle_point_or_a_closed_path() {
    assert!(join_anchors(&square(), r(0, 0), r(0, 1)).is_err());
    let three = PathSpec { subpaths: vec![open(&[[0.0, 0.0], [50.0, 0.0], [80.0, 0.0]]), open(&[[0.0, 9.0], [9.0, 9.0]])], ..square() };
    assert!(join_anchors(&three, r(0, 1), r(1, 0)).is_err());
}

#[test]
fn insert_on_a_straight_side_lands_under_the_click() {
    let out = insert_node(&square(), [70.0, 100.5], 4.0).unwrap();
    let added = out.subpaths[0].anchors.iter().find(|a| a.y == 100.0 && a.x > 1.0 && a.x < 99.0).unwrap();
    assert!((added.x - 70.0).abs() < 1e-3, "{}", added.x);
}
