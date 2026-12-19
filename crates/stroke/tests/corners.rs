#![allow(clippy::unwrap_used)]
//! happypaint `round-corners.test.ts` (v0.242.0) and `live-corners.test.ts`
//! (v0.247.0). The oracle is the circle: every point of a fillet lies on the
//! circle of radius r tangent to both sides.

use onepaint_stroke::bezier::*;
use onepaint_stroke::corners::*;
use onepaint_stroke::shape::{Shape, shape_to_subpath};
use std::f64::consts::{FRAC_1_SQRT_2, PI, SQRT_2};

fn corner(x: f64, y: f64) -> PathAnchor {
    PathAnchor::corner(x, y)
}

fn square_sub(s: f64) -> Subpath {
    Subpath { closed: true, anchors: vec![corner(0.0, 0.0), corner(s, 0.0), corner(s, s), corner(0.0, s)] }
}

/// Worst distance of a segment's points from the circle (cx, cy, r).
fn off_circle(a: &PathAnchor, b: &PathAnchor, cx: f64, cy: f64, r: f64) -> f64 {
    let c = segment_controls(a, b);
    (0..=20).map(|i| cubic_at(&c, i as f64 / 20.0)).map(|p| ((p[0] - cx).hypot(p[1] - cy) - r).abs()).fold(0.0, f64::max)
}

fn round(sp: &Subpath, r: f64) -> Subpath {
    round_subpath_corners(sp, Radius::All(r)).unwrap_or_else(|| sp.clone())
}

#[test]
fn a_square_with_r_10_gets_8_anchors_and_quarter_circle_fillets() {
    let s = round(&square_sub(100.0), 10.0);
    assert_eq!(s.anchors.len(), 8);
    let pts: Vec<[f64; 2]> = s.anchors.iter().map(|a| [(a.x * 1e6).round() / 1e6, (a.y * 1e6).round() / 1e6]).collect();
    for p in [[0.0, 10.0], [10.0, 0.0], [90.0, 0.0], [100.0, 10.0]] {
        assert!(pts.contains(&p), "{p:?} in {pts:?}");
    }
    let i = s.anchors.iter().position(|a| a.x.abs() < 1e-9 && (a.y - 10.0).abs() < 1e-9).unwrap();
    assert!(off_circle(&s.anchors[i], &s.anchors[(i + 1) % 8], 10.0, 10.0, 10.0) < 0.03);
}

#[test]
fn a_radius_past_half_the_side_clamps_to_a_circle_of_4_anchors() {
    let s = round(&square_sub(100.0), 1000.0);
    assert_eq!(s.anchors.len(), 4);
    for k in 0..4 {
        assert!(off_circle(&s.anchors[k], &s.anchors[(k + 1) % 4], 50.0, 50.0, 50.0) < 0.03);
    }
    assert!(s.anchors.iter().all(|a| a.kind == AnchorKind::Smooth));
}

#[test]
fn a_60_degree_corner_cuts_back_r_over_tan_30() {
    let h = 100.0 * 3f64.sqrt();
    let tri = Subpath { closed: true, anchors: vec![corner(0.0, 0.0), corner(200.0, 0.0), corner(100.0, h)] };
    let s = round(&tri, 10.0);
    assert_eq!(s.anchors.len(), 6);
    let d = 10.0 / (PI / 6.0).tan();
    let i = s.anchors.iter().position(|a| (a.x - d).abs() < 1e-6 && a.y.abs() < 1e-6).unwrap();
    assert!(off_circle(&s.anchors[(i + 5) % 6], &s.anchors[i], d, 10.0, 10.0) < 0.05);
}

#[test]
fn smooth_shapes_r_0_and_open_ends_are_left_alone() {
    let ell = shape_to_subpath(&Shape::Ellipse { cx: 0.0, cy: 0.0, rx: 50.0, ry: 30.0, rot: 0.0 });
    assert!(round_subpath_corners(&ell, Radius::All(10.0)).is_none());
    assert!(round_subpath_corners(&square_sub(100.0), Radius::All(0.0)).is_none());
    let open = Subpath { closed: false, anchors: vec![corner(0.0, 0.0), corner(100.0, 0.0), corner(100.0, 100.0)] };
    let s = round(&open, 10.0);
    assert!(!s.closed);
    assert_eq!(s.anchors.len(), 4);
    assert_eq!([s.anchors[0].x, s.anchors[0].y], [0.0, 0.0]);
    assert_eq!([s.anchors[3].x, s.anchors[3].y], [100.0, 100.0]);
    assert!(off_circle(&s.anchors[1], &s.anchors[2], 90.0, 10.0, 10.0) < 0.03);
}

#[test]
fn a_corner_between_curved_sides_keeps_them_on_their_curves() {
    let a0 = PathAnchor { out_x: Some(40.0), out_y: Some(-40.0), in_x: Some(40.0), in_y: Some(40.0), ..corner(0.0, 0.0) };
    let a1 = PathAnchor { in_x: Some(-40.0), in_y: Some(-40.0), out_x: Some(-40.0), out_y: Some(40.0), ..corner(200.0, 0.0) };
    let leaf = Subpath { closed: true, anchors: vec![a0, a1] };
    let s = round(&leaf, 5.0);
    assert_eq!(s.anchors.len(), 4);
    let orig = [segment_controls(&a0, &a1), segment_controls(&a1, &a0)];
    for a in &s.anchors {
        let best = orig
            .iter()
            .flat_map(|c| (0..=2000).map(move |i| cubic_at(c, i as f64 / 2000.0)))
            .map(|p| (p[0] - a.x).hypot(p[1] - a.y))
            .fold(f64::INFINITY, f64::min);
        assert!(best < 0.2, "{best}");
    }
}

#[test]
fn a_star_rounds_every_tip_and_valley() {
    let anchors = (0..10)
        .map(|i| {
            let r = if i % 2 == 1 { 40.0 } else { 100.0 };
            let t = i as f64 * PI / 5.0;
            corner(r * t.cos(), r * t.sin())
        })
        .collect();
    assert_eq!(round(&Subpath { closed: true, anchors }, 4.0).anchors.len(), 20);
}

fn square(r: Option<f64>) -> PathSpec {
    let mut sub = square_sub(100.0);
    sub.anchors[0].radius = r;
    PathSpec {
        subpaths: vec![sub],
        fill: Some(PathFill { color: [1.0, 0.0, 0.0], opacity: 1.0, ..Default::default() }),
        ..Default::default()
    }
}

#[test]
fn round_spec_keeps_style_and_leaves_its_symbol() {
    let spec = PathSpec { id: Some("keep-me".into()), ..square(None) };
    let r = round_spec_corners(&spec, 8.0).unwrap();
    assert_eq!(r.fill, spec.fill);
    assert_eq!(r.id.as_deref(), Some("keep-me"));
    let ell = PathSpec {
        subpaths: vec![shape_to_subpath(&Shape::Ellipse { cx: 0.0, cy: 0.0, rx: 5.0, ry: 5.0, rot: 0.0 })],
        ..Default::default()
    };
    assert!(round_spec_corners(&ell, 8.0).is_none());
}

#[test]
fn round_spec_rounds_a_20000_corner_staircase() {
    let mut anchors = Vec::new();
    for i in 0..10000 {
        let v = i as f64 * 10.0;
        anchors.push(corner(v, v));
        anchors.push(corner(v + 10.0, v));
    }
    anchors.push(corner(100000.0, 0.0));
    let spec = PathSpec { subpaths: vec![Subpath { closed: true, anchors }], ..Default::default() };
    let t0 = std::time::Instant::now();
    let out = round_spec_corners(&spec, 2.0).unwrap();
    assert!(out.subpaths[0].anchors.len() >= 40000);
    // happypaint's budget is 100 ms; debug builds get room.
    assert!(t0.elapsed().as_millis() < 2000);
}

#[test]
fn geometry_without_a_radius_is_the_same_slice() {
    let s = square(None);
    assert!(matches!(geometry_of(&s), std::borrow::Cow::Borrowed(_)));
    assert!(!has_live_corners(&s));
}

#[test]
fn a_radius_rounds_that_corner_only_onto_the_true_circle() {
    let s = square(Some(20.0));
    let g = &geometry_of(&s)[0];
    assert_eq!(g.anchors.len(), 5);
    let pts: Vec<_> = flatten_subpath(g, 1.0).into_iter().filter(|p| p[0] < 20.0 && p[1] < 20.0).collect();
    assert!(pts.len() > 3);
    for p in pts {
        assert!(((p[0] - 20.0).hypot(p[1] - 20.0) - 20.0).abs() < 0.1, "{p:?}");
    }
    assert!(g.anchors.iter().any(|a| a.x == 100.0 && a.y == 100.0));
    assert_eq!(s.subpaths[0].anchors[0], PathAnchor { radius: Some(20.0), ..corner(0.0, 0.0) }, "the stored point stays sharp");
}

#[test]
fn a_radius_larger_than_the_sides_clamps_to_round() {
    let s = set_corner_radius(&square(None), &all_corners(&square(None)), 500.0).unwrap();
    for p in flatten_subpath(&geometry_of(&s)[0], 1.0) {
        assert!(((p[0] - 50.0).hypot(p[1] - 50.0) - 50.0).abs() < 0.6, "{p:?}");
    }
}

#[test]
fn bounds_and_transforms_scale_the_radius() {
    let big = affine(&square(Some(20.0)), &Affine { a: 2.0, b: 0.0, c: 0.0, d: 2.0, e: 0.0, f: 0.0 });
    assert!((big.subpaths[0].anchors[0].radius.unwrap() - 40.0).abs() < 1e-9);
    let b = bounds(&[square(Some(20.0))]).unwrap();
    assert!(b.iter().zip([0.0, 0.0, 100.0, 100.0]).all(|(a, w)| (a - w).abs() < 1e-9), "{b:?}");
}

#[test]
fn bake_corners_makes_the_rounding_real() {
    let s = square(Some(20.0));
    let b = bake_corners(&s);
    assert!(!has_live_corners(&b));
    assert_eq!(b.subpaths[0].anchors.len(), 5);
}

#[test]
fn a_square_corner_points_inward_along_the_diagonal() {
    let c = corner_info(&square(None).subpaths[0], 0).unwrap();
    assert!((c.alpha - PI / 2.0).abs() < 1e-9);
    assert!((c.inward[0] - FRAC_1_SQRT_2).abs() < 1e-9 && (c.inward[1] - FRAC_1_SQRT_2).abs() < 1e-9);
}

#[test]
fn centre_distance_and_radius_invert_each_other() {
    let a = PI / 2.0;
    assert!((centre_distance(20.0, a) - 20.0 * SQRT_2).abs() < 1e-9);
    assert!((radius_at_distance(centre_distance(37.0, a), a) - 37.0).abs() < 1e-9);
}

#[test]
fn no_widget_on_an_open_end_a_smooth_point_or_a_straight_run() {
    let open = Subpath { closed: false, anchors: vec![corner(0.0, 0.0), corner(10.0, 0.0), corner(20.0, 0.0), corner(20.0, 10.0)] };
    assert!(corner_info(&open, 0).is_none());
    assert!(corner_info(&open, 1).is_none());
    assert!(corner_info(&open, 2).is_some());
    let smooth =
        PathAnchor { kind: AnchorKind::Smooth, in_x: Some(-5.0), in_y: Some(0.0), out_x: Some(5.0), out_y: Some(0.0), ..corner(0.0, 0.0) };
    let s = Subpath { closed: true, anchors: vec![smooth, corner(10.0, 10.0), corner(0.0, 10.0)] };
    assert!(corner_info(&s, 0).is_none());
}

#[test]
fn set_corner_radius_sets_removes_and_reports_no_change() {
    let one = set_corner_radius(&square(None), &[CornerRef { sub: 0, anchor: 2 }], 15.0).unwrap();
    assert_eq!(one.subpaths[0].anchors[2].radius, Some(15.0));
    assert_eq!(one.subpaths[0].anchors[0].radius, None);
    assert!(set_corner_radius(&one, &[CornerRef { sub: 0, anchor: 2 }], 15.0).is_none());
    let off = set_corner_radius(&one, &[CornerRef { sub: 0, anchor: 2 }], 0.0).unwrap();
    assert_eq!(off.subpaths[0].anchors[2], corner(100.0, 100.0));
    assert_eq!(all_corners(&square(None)).len(), 4);
}
