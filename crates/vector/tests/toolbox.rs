#![allow(clippy::unwrap_used)]
//! The vector toolbox of happypaint v0.259.1 and v0.260.0: its tests for
//! `shape-extra`, `transform-tools`, `lasso-select`, `path-brushes`,
//! `shape-fields`, `sideShearMap` and `groupAbove`.

use onepaint_stroke::bezier::*;
use onepaint_stroke::shape::ShapeKind;
use onepaint_vector::edit::group_above;
use onepaint_vector::lasso_select::objects_in_lasso;
use onepaint_vector::path_brushes::{OpenEnd, dist_to_polyline, erase_along, join_ends, open_end_near, smooth_along};
use onepaint_vector::select::{Handle, side_shear_map};
use onepaint_vector::shape_extra::{ExtraOpts, extra_shape_paths};
use onepaint_vector::shape_fields::{ShapeField, read_shape_field, shape_field_map};
use onepaint_vector::transform_tools::{reflect_tool_map, rotate_tool_map, scale_tool_map};
use onepaint_vector::tree::{Group, VectorNode};
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

const O: Pt = [0.0, 0.0];

#[track_caller]
fn near(a: Pt, b: Pt) {
    assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6, "{a:?} is not {b:?}");
}

#[track_caller]
fn close(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() < tol, "{a} is not {b}");
}

fn corners(pts: &[Pt], closed: bool) -> Subpath {
    Subpath { closed, anchors: pts.iter().map(|p| PathAnchor::corner(p[0], p[1])).collect() }
}

fn spec(sub: Subpath) -> PathSpec {
    PathSpec { subpaths: vec![sub], id: Some("p1".into()), ..Default::default() }
}

fn square(x: f64, y: f64, s: f64) -> PathSpec {
    spec(corners(&[[x, y], [x + s, y], [x + s, y + s], [x, y + s]], true))
}

fn ring(cx: f64, cy: f64, r: f64) -> Vec<Pt> {
    (0..24).map(|i| f64::from(i) / 24.0 * TAU).map(|a| [cx + r * a.cos(), cy + r * a.sin()]).collect()
}

fn at(a: &PathAnchor) -> Pt {
    [a.x, a.y]
}

// ── Arc, Spiral, Rectangular Grid ──

#[test]
fn an_arc_is_one_quarter_ellipse() {
    let k = 0.552_284_749_8;
    let sp = &extra_shape_paths(ShapeKind::Arc, O, [100.0, 50.0], &ExtraOpts::default()).unwrap()[0];
    assert!(!sp.closed);
    assert_eq!(sp.anchors.iter().map(at).collect::<Vec<_>>(), [[0.0, 0.0], [100.0, 50.0]]);
    near(sp.anchors[0].out_handle(), [k * 100.0, 0.0]);
    close(sp.anchors[1].in_handle()[1], -k * 50.0, 1e-6);
    assert_eq!(sp.anchors[1].in_handle()[0], 0.0);
    // Shift: a quarter circle in the drag's direction.
    let o = ExtraOpts { constrain: true, ..Default::default() };
    assert_eq!(at(&extra_shape_paths(ShapeKind::Arc, O, [-100.0, 30.0], &o).unwrap()[0].anchors[1]), [-100.0, 100.0]);
    // A tap or a flat drag makes nothing.
    assert!(extra_shape_paths(ShapeKind::Arc, O, [1.0, 0.0], &ExtraOpts::default()).is_none());
    assert!(extra_shape_paths(ShapeKind::Arc, O, [100.0, 0.0], &ExtraOpts::default()).is_none());
}

#[test]
fn a_spiral_winds_in_by_its_decay() {
    let o = ExtraOpts { spiral_segments: 4, spiral_decay: 0.5, ..Default::default() };
    let sp = &extra_shape_paths(ShapeKind::Spiral, O, [100.0, 0.0], &o).unwrap()[0];
    assert!(!sp.closed && sp.anchors.len() == 5);
    for (a, want) in sp.anchors.iter().zip([100.0, 50.0, 25.0, 12.5, 6.25]) {
        close(a.x.hypot(a.y), want, 1e-9);
    }
    // Clockwise on screen: the second anchor is straight below.
    near(at(&sp.anchors[1]), [0.0, 50.0]);
    assert!(!sp.anchors[0].has_in() && !sp.anchors[4].has_out());
    let o = ExtraOpts { constrain: true, ..Default::default() };
    close(extra_shape_paths(ShapeKind::Spiral, O, [100.0, 10.0], &o).unwrap()[0].anchors[0].y, 0.0, 1e-9);
    // Values out of range clamp.
    let o = ExtraOpts { spiral_segments: 999, spiral_decay: f64::NAN, ..Default::default() };
    assert_eq!(extra_shape_paths(ShapeKind::Spiral, O, [100.0, 10.0], &o).unwrap()[0].anchors.len(), 41);
}

#[test]
fn a_grid_is_a_frame_and_its_inner_lines() {
    let o = ExtraOpts { grid_cols: 4, grid_rows: 3, ..Default::default() };
    let g = extra_shape_paths(ShapeKind::Grid, O, [100.0, 60.0], &o).unwrap();
    assert_eq!(g.len(), 1 + 3 + 2);
    assert!(g[0].closed && g[1..].iter().all(|s| !s.closed && s.anchors.len() == 2));
    assert_eq!((g[1].anchors[0].x, g[4].anchors[0].y), (25.0, 20.0));
    // Alt draws it from the centre; 0 columns count as 1.
    let o = ExtraOpts { from_centre: true, grid_cols: 0, grid_rows: 1, ..Default::default() };
    let g = extra_shape_paths(ShapeKind::Grid, [50.0, 50.0], [100.0, 80.0], &o).unwrap();
    assert_eq!(g.len(), 1);
    assert_eq!(g[0].anchors.iter().map(at).collect::<Vec<_>>(), [[0.0, 20.0], [100.0, 20.0], [100.0, 80.0], [0.0, 80.0]]);
    assert!(extra_shape_paths(ShapeKind::Rect, O, [100.0, 60.0], &o).is_none());
}

// ── Rotate, Scale, Reflect ──

#[test]
fn rotate_turns_about_the_reference_point() {
    let o = [100.0, 100.0];
    let (m, a) = rotate_tool_map(o, [200.0, 100.0], [100.0, 200.0], false);
    close(a, FRAC_PI_2, 1e-9);
    near(m.apply([150.0, 100.0]), [100.0, 150.0]);
    near(m.apply(o), o);
    close(rotate_tool_map(O, [10.0, 0.0], [10.0, 1.0], true).1, 0.0, 1e-9);
    close(rotate_tool_map(O, [10.0, 0.0], [10.0, 3.0], true).1, PI / 12.0, 1e-9);
    // A press on the point itself does nothing.
    near(rotate_tool_map([5.0, 5.0], [5.0, 5.0], [50.0, 9.0], false).0.apply([7.0, 3.0]), [7.0, 3.0]);
}

#[test]
fn scale_grows_by_the_drag() {
    near(scale_tool_map(O, [10.0, 0.0], [0.0, 20.0], true).0.apply([3.0, 4.0]), [6.0, 8.0]);
    let f = |s, p| {
        let (_, x, y) = scale_tool_map(O, s, p, false);
        [x, y]
    };
    near(f([10.0, 10.0], [20.0, 5.0]), [2.0, 0.5]);
    // A press on an axis follows the other one; past the point it mirrors.
    near(f([10.0, 0.0], [30.0, 7.0]), [3.0, 3.0]);
    close(f([10.0, 10.0], [-10.0, 10.0])[0], -1.0, 1e-9);
}

#[test]
fn reflect_mirrors_across_the_line() {
    near(reflect_tool_map([100.0, 0.0], [100.0, 50.0], false).0.apply([130.0, 20.0]), [70.0, 20.0]);
    near(reflect_tool_map([0.0, 50.0], [80.0, 50.0], false).0.apply([10.0, 60.0]), [10.0, 40.0]);
    close(reflect_tool_map(O, [10.0, 9.0], true).1, FRAC_PI_4, 1e-9);
}

// ── Free Transform ──

#[test]
fn a_side_handle_shears_and_stretches() {
    let b = [100.0, 100.0, 200.0, 100.0];
    let m = side_shear_map(b, Handle::E, [300.0, 190.0], false, false);
    near(m.apply([100.0, 100.0]), [100.0, 100.0]);
    near(m.apply([100.0, 200.0]), [100.0, 200.0]);
    near(m.apply([300.0, 100.0]), [300.0, 140.0]);
    near(side_shear_map(b, Handle::E, [400.0, 160.0], false, false).apply([300.0, 100.0]), [400.0, 110.0]);
    // Shift keeps the larger of the two.
    close(side_shear_map(b, Handle::E, [310.0, 250.0], false, true).apply([300.0, 100.0])[0], 300.0, 1e-9);
    close(side_shear_map(b, Handle::E, [500.0, 160.0], false, true).apply([300.0, 100.0])[1], 100.0, 1e-9);
    let m = side_shear_map(b, Handle::N, [250.0, 100.0], false, false);
    near(m.apply([100.0, 200.0]), [100.0, 200.0]);
    close(m.apply([100.0, 100.0])[0], 150.0, 1e-9);
    // Alt: about the centre line.
    let m = side_shear_map(b, Handle::W, [100.0, 130.0], true, false);
    close(m.apply([100.0, 150.0])[1], 130.0, 1e-9);
    close(m.apply([300.0, 150.0])[1], 170.0, 1e-9);
}

// ── Lasso and Group Select ──

#[test]
fn the_lasso_takes_what_it_touches_or_lies_in() {
    let specs = [square(0.0, 0.0, 10.0), square(100.0, 0.0, 10.0), square(0.0, 100.0, 300.0)];
    assert_eq!(objects_in_lasso(&specs, &ring(5.0, 5.0, 20.0)), [0]);
    assert_eq!(objects_in_lasso(&specs, &ring(100.0, 0.0, 6.0)), [1]);
    assert_eq!(objects_in_lasso(&specs, &ring(150.0, 250.0, 20.0)), [2]);
    assert!(objects_in_lasso(&specs, &[O, [5.0, 5.0]]).is_empty());
}

#[test]
fn group_select_steps_out_group_by_group() {
    let paths: Vec<PathSpec> = ["a", "b", "c", "d"].iter().map(|i| PathSpec { id: Some((*i).into()), ..Default::default() }).collect();
    let s = |id: &str| VectorNode::Shape { id: id.into() };
    let g = |id: &str, children| VectorNode::Group { group: Group { id: id.into(), name: id.into(), ..Default::default() }, children };
    let tree = [g("outer", vec![g("inner", vec![s("a"), s("b")]), s("c")]), s("d")];
    assert_eq!(group_above(Some(&tree), &paths, &[0]), Some(vec![0, 1]));
    assert_eq!(group_above(Some(&tree), &paths, &[0, 1]), Some(vec![0, 1, 2]));
    assert_eq!(group_above(Some(&tree), &paths, &[0, 1, 2]), None);
    assert_eq!(group_above(Some(&tree), &paths, &[3]), None);
    assert_eq!(group_above(None, &paths, &[0]), None);
}

// ── Path Eraser ──

#[test]
fn distance_to_a_line_and_a_dot() {
    close(dist_to_polyline([5.0, 3.0], &[O, [10.0, 0.0]]), 3.0, 1e-9);
    close(dist_to_polyline([3.0, 4.0], &[O]), 5.0, 1e-9);
}

#[test]
fn erasing_across_a_line_splits_it() {
    let s = spec(corners(&[O, [100.0, 0.0]], false));
    let r = erase_along(&s, &[[50.0, -20.0], [50.0, 20.0]], 5.0).unwrap();
    let [a, b] = r.as_slice() else { panic!("{r:?}") };
    assert_eq!((a.id.as_deref(), b.id.as_deref()), (Some("p1"), None));
    close(a.subpaths[0].anchors[1].x, 45.0, 0.05);
    close(b.subpaths[0].anchors[0].x, 55.0, 0.05);
    // A straight line stays straight.
    assert!(a.subpaths[0].anchors.iter().all(|p| !p.has_in() && !p.has_out()));
    // A miss changes nothing; a drag over all of it leaves nothing.
    assert!(erase_along(&s, &[[50.0, 50.0], [60.0, 50.0]], 5.0).is_none());
    assert!(erase_along(&s, &[[-10.0, 0.0], [110.0, 0.0]], 5.0).unwrap().is_empty());
}

#[test]
fn erasing_a_side_opens_a_closed_shape() {
    let r = erase_along(&square(0.0, 0.0, 100.0), &[[50.0, -10.0], [50.0, 10.0]], 4.0).unwrap();
    assert_eq!(r.len(), 1);
    let sp = &r[0].subpaths[0];
    assert!(!sp.closed && sp.anchors.len() == 6);
    close(sp.anchors[0].x, 54.0, 0.05);
    close(sp.anchors[5].x, 46.0, 0.05);
}

#[test]
fn erasing_a_curve_keeps_both_sides_curved() {
    let mut sp = corners(&[O, [100.0, 0.0]], false);
    (sp.anchors[0].out_x, sp.anchors[0].out_y) = (Some(0.0), Some(-55.0));
    (sp.anchors[1].in_x, sp.anchors[1].in_y) = (Some(0.0), Some(-55.0));
    let r = erase_along(&spec(sp), &[[50.0, -60.0], [50.0, 0.0]], 4.0).unwrap();
    assert_eq!(r.len(), 2);
    assert!(r[0].subpaths[0].anchors[0].out_handle()[1] < 0.0);
    assert!(r[1].subpaths[0].anchors.last().unwrap().in_handle()[1] < 0.0);
}

// ── Smooth ──

fn zigzag() -> PathSpec {
    spec(corners(&(0..21).map(|i| [f64::from(i) * 10.0, if i % 2 == 1 { 4.0 } else { -4.0 }]).collect::<Vec<_>>(), false))
}

#[test]
fn smoothing_flattens_a_zigzag_with_fewer_points() {
    let r = smooth_along(&zigzag(), &[[-10.0, 0.0], [210.0, 0.0]], 20.0, 1.0, 10.0).unwrap();
    let a = &r.subpaths[0].anchors;
    assert!(a.len() < 21);
    assert_eq!((at(&a[0]), at(&a[a.len() - 1])), ([0.0, -4.0], [200.0, -4.0]));
    assert!(a[1..a.len() - 1].iter().all(|p| p.y.abs() < 4.0));
}

#[test]
fn only_the_part_under_the_drag_smooths() {
    let z = zigzag();
    let r = smooth_along(&z, &[[140.0, 0.0], [210.0, 0.0]], 12.0, 1.0, 10.0).unwrap();
    let a = &r.subpaths[0].anchors;
    assert!(a.iter().zip(&z.subpaths[0].anchors).take(10).all(|(p, q)| at(p) == at(q)));
    assert!(a.len() < 21);
    assert!(smooth_along(&z, &[[0.0, 300.0]], 10.0, 1.0, 3.0).is_none());
}

fn star() -> PathSpec {
    let pts: Vec<Pt> = (0..24)
        .map(|i| (f64::from(i) / 24.0 * TAU, if i % 2 == 1 { 46.0 } else { 54.0 }))
        .map(|(a, r)| [100.0 + r * a.cos(), 100.0 + r * a.sin()])
        .collect();
    spec(corners(&pts, true))
}

#[test]
fn a_whole_closed_outline_stays_closed() {
    let round = [O, [200.0, 0.0], [200.0, 200.0], [0.0, 200.0], O];
    let r = smooth_along(&star(), &round, 200.0, 1.0, 12.0).unwrap();
    assert!(r.subpaths[0].closed && r.subpaths[0].anchors.len() < 24);
}

#[test]
fn smoothing_through_the_first_anchor_leaves_the_far_side_alone() {
    let s = star();
    // The first anchor is at the right: smooth round it only.
    let r = smooth_along(&s, &[[150.0, 70.0], [152.0, 100.0], [150.0, 130.0]], 8.0, 1.0, 8.0).unwrap();
    let a = &r.subpaths[0].anchors;
    assert!(r.subpaths[0].closed && a.len() < 24);
    let far: Vec<Pt> = s.subpaths[0].anchors.iter().map(at).filter(|p| p[0] < 100.0).collect();
    assert!(far.iter().all(|p| a.iter().any(|q| at(q) == *p)), "the left half moved");
    assert!(a.iter().all(|p| (p.x - 100.0).hypot(p.y - 100.0) < 55.0), "a stray point: {a:?}");
}

// ── Join ──

#[test]
fn the_nearest_open_end_skips_the_one_taken() {
    let (a, b) = (spec(corners(&[O, [50.0, 0.0]], false)), spec(corners(&[[100.0, 0.0], [150.0, 0.0]], false)));
    let pool = || [(0, &a), (1, &b)];
    assert_eq!(open_end_near(pool(), [52.0, 1.0], 6.0, None), Some(OpenEnd { index: 0, at_start: false }));
    assert_eq!(open_end_near(pool(), [52.0, 1.0], 1.0, None), None);
    let first = open_end_near(pool(), [98.0, 0.0], 6.0, None);
    assert_eq!(first, Some(OpenEnd { index: 1, at_start: true }));
    assert_eq!(open_end_near([(1, &b)], [98.0, 0.0], 6.0, first), None);
}

#[test]
fn two_shapes_join_at_the_chosen_ends() {
    let named = |id: &str, pts: &[Pt]| PathSpec { id: Some(id.into()), ..spec(corners(pts, false)) };
    let (a, b) = (named("a", &[O, [50.0, 0.0]]), named("b", &[[100.0, 0.0], [150.0, 0.0]]));
    let xs = |s: &PathSpec| s.subpaths[0].anchors.iter().map(|p| p.x).collect::<Vec<_>>();
    let r = join_ends(&a, false, &b, true, &b).unwrap();
    assert_eq!((r.id.as_deref(), xs(&r)), (Some("b"), vec![0.0, 50.0, 100.0, 150.0]));
    assert_eq!(xs(&join_ends(&a, true, &b, false, &b).unwrap()), [50.0, 0.0, 150.0, 100.0]);
    let c = named("c", &[[50.0, 0.0], [80.0, 30.0]]);
    assert_eq!(join_ends(&a, false, &c, true, &c).unwrap().subpaths[0].anchors.len(), 3);
}

// ── Typed fields ──

#[test]
fn typed_fields_map_the_selection() {
    let b = [100.0, 50.0, 200.0, 100.0];
    use ShapeField::*;
    let read = |r| [X, Y, W, H, Angle].map(|k| read_shape_field(b, r, k));
    assert_eq!(read(O), [100.0, 50.0, 200.0, 100.0, 0.0]);
    assert_eq!(read([0.5, 1.0]), [200.0, 150.0, 200.0, 100.0, 0.0]);
    let m = shape_field_map(b, [1.0, 0.0], X, 400.0, false).unwrap();
    near(m.apply([300.0, 50.0]), [400.0, 50.0]);
    near(m.apply([100.0, 80.0]), [200.0, 80.0]);
    // W scales about the reference point, which stays.
    let m = shape_field_map(b, [1.0, 0.5], W, 100.0, false).unwrap();
    near(m.apply([300.0, 100.0]), [300.0, 100.0]);
    near(m.apply([100.0, 50.0]), [200.0, 50.0]);
    near(shape_field_map(b, O, W, 400.0, true).unwrap().apply([300.0, 150.0]), [500.0, 250.0]);
    // The angle turns clockwise on screen.
    let m = shape_field_map(b, O, Angle, 90.0, false).unwrap();
    near(m.apply([300.0, 50.0]), [100.0, 250.0]);
    for (k, v) in [(X, 100.0), (W, 200.0), (Angle, 0.0), (X, f64::NAN)] {
        assert!(shape_field_map(b, O, k, v, false).is_none(), "{k:?} {v}");
    }
    assert!(shape_field_map([0.0, 0.0, 0.0, 50.0], O, W, 30.0, false).is_none());
}
