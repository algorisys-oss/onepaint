//! Simplify (happypaint v0.242.0 `simplify.test.ts`). The oracle is the
//! outline itself: each shape lies within the tolerance of the other.

use onepaint_stroke::bezier::{PathAnchor, PathFill, PathSpec, Pt, Subpath, SymbolLink, cubic_at, flatten_subpath};
use onepaint_stroke::shape::{Shape, shape_to_subpath};
use onepaint_vector::simplify::{anchor_count, fit_cubics, is_corner_anchor, simplify_spec, simplify_subpath};
use std::f64::consts::{PI, TAU};

fn corner(x: f64, y: f64) -> PathAnchor {
    PathAnchor::corner(x, y)
}

/// Worst distance from any point of `a` to the polyline `b`.
fn hausdorff(a: &[Pt], b: &[Pt]) -> f64 {
    a.iter()
        .map(|p| {
            b.windows(2)
                .map(|w| {
                    let (q, r) = (w[0], w[1]);
                    let (dx, dy) = (r[0] - q[0], r[1] - q[1]);
                    let l2 = dx * dx + dy * dy;
                    let t = if l2 > 0.0 { (((p[0] - q[0]) * dx + (p[1] - q[1]) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
                    (p[0] - (q[0] + t * dx)).hypot(p[1] - (q[1] + t * dy))
                })
                .fold(f64::INFINITY, f64::min)
        })
        .fold(0.0, f64::max)
}
fn outline(sp: &Subpath) -> Vec<Pt> {
    let mut pts = flatten_subpath(sp, 0.5);
    if sp.closed {
        pts.push(pts[0]);
    }
    pts
}
fn both(a: &Subpath, b: &Subpath) -> f64 {
    let (oa, ob) = (outline(a), outline(b));
    hausdorff(&oa, &ob).max(hausdorff(&ob, &oa))
}
fn dense_circle(n: usize, r: f64) -> Subpath {
    Subpath {
        anchors: (0..n)
            .map(|i| corner(200.0 + r * (i as f64 * TAU / n as f64).cos(), 200.0 + r * (i as f64 * TAU / n as f64).sin()))
            .collect(),
        closed: true,
    }
}

#[test]
fn points_on_one_cubic_come_back_as_one() {
    let c = [[0.0, 0.0], [80.0, 150.0], [220.0, 150.0], [300.0, 0.0]];
    let pts: Vec<Pt> = (0..=50).map(|i| cubic_at(&c, i as f64 / 50.0)).collect();
    let n = 80f64.hypot(150.0);
    let f = fit_cubics(&pts, 0.25, Some([80.0 / n, 150.0 / n]), Some([-80.0 / n, 150.0 / n]), None);
    assert_eq!(f.len(), 1);
    assert_eq!(f[0][0], pts[0]);
    assert_eq!(f[0][3], pts[50]);
}

#[test]
fn a_long_wiggle_splits_into_joined_cubics() {
    let pts: Vec<Pt> = (0..=2000).map(|i| [i as f64, 40.0 * (i as f64 / 30.0).sin()]).collect();
    let c = fit_cubics(&pts, 0.5, None, None, None);
    assert!(c.len() > 5);
    for k in 1..c.len() {
        assert_eq!(c[k][0], c[k - 1][3]);
    }
}

#[test]
fn rect_corners_are_corners_ellipse_anchors_are_not() {
    let rect = shape_to_subpath(&Shape::Rect { cx: 0.0, cy: 0.0, hw: 50.0, hh: 30.0, rot: 0.0 });
    assert!((0..4).all(|i| is_corner_anchor(&rect, i)));
    let ell = shape_to_subpath(&Shape::Ellipse { cx: 0.0, cy: 0.0, rx: 50.0, ry: 30.0, rot: 0.0 });
    assert!((0..4).all(|i| !is_corner_anchor(&ell, i)));
}

#[test]
fn open_ends_are_corners() {
    let sp = Subpath { anchors: vec![corner(0.0, 0.0), corner(10.0, 0.0), corner(20.0, 0.0)], closed: false };
    assert!(is_corner_anchor(&sp, 0) && is_corner_anchor(&sp, 2) && !is_corner_anchor(&sp, 1));
}

#[test]
fn a_360_point_circle_drops_to_a_handful() {
    let sp = dense_circle(360, 100.0);
    let s = simplify_subpath(&sp, 1.0).unwrap();
    assert!(s.anchors.len() <= 12, "{}", s.anchors.len());
    assert!(s.closed);
    assert!(both(&sp, &s) < 1.05);
}

#[test]
fn a_rect_with_collinear_points_keeps_its_4_corners() {
    let mut anchors = Vec::new();
    let mut edge = |x0: f64, y0: f64, x1: f64, y1: f64| {
        for i in 0..10 {
            anchors.push(corner(x0 + (x1 - x0) * i as f64 / 10.0, y0 + (y1 - y0) * i as f64 / 10.0));
        }
    };
    edge(0.0, 0.0, 200.0, 0.0);
    edge(200.0, 0.0, 200.0, 100.0);
    edge(200.0, 100.0, 0.0, 100.0);
    edge(0.0, 100.0, 0.0, 0.0);
    let s = simplify_subpath(&Subpath { anchors, closed: true }, 1.0).unwrap();
    let xy: Vec<[f64; 2]> = s.anchors.iter().map(|a| [a.x, a.y]).collect();
    assert_eq!(xy, vec![[0.0, 0.0], [200.0, 0.0], [200.0, 100.0], [0.0, 100.0]]);
    assert!(s.anchors.iter().all(|a| !a.has_in() && !a.has_out()));
}

#[test]
fn a_clean_shape_is_unchanged() {
    let ell = shape_to_subpath(&Shape::Ellipse { cx: 0.0, cy: 0.0, rx: 80.0, ry: 40.0, rot: 0.3 });
    assert!(simplify_subpath(&ell, 1.0).is_none());
    let rect = shape_to_subpath(&Shape::Rect { cx: 0.0, cy: 0.0, hw: 50.0, hh: 30.0, rot: 0.0 });
    assert!(simplify_subpath(&rect, 1.0).is_none());
    let two = Subpath { anchors: vec![corner(0.0, 0.0), corner(5.0, 5.0)], closed: false };
    assert!(simplify_subpath(&two, 1.0).is_none());
}

#[test]
fn an_open_wave_keeps_its_ends_and_shape() {
    let sp = Subpath { anchors: (0..=400).map(|i| corner(i as f64, 30.0 * (i as f64 / 25.0).sin())).collect(), closed: false };
    let s = simplify_subpath(&sp, 0.5).unwrap();
    assert!(!s.closed);
    assert!(s.anchors.len() < 40, "{}", s.anchors.len());
    assert_eq!([s.anchors[0].x, s.anchors[0].y], [0.0, 0.0]);
    let end = s.anchors[s.anchors.len() - 1];
    assert_eq!(end.x, 400.0);
    assert!((end.y - 30.0 * 16f64.sin()).abs() < 1e-9);
    assert!(both(&sp, &s) < 0.6);
}

#[test]
fn a_star_keeps_every_tip_and_valley() {
    let mut anchors = Vec::new();
    for i in 0..10 {
        let (r, t) = (if i % 2 == 1 { 40.0 } else { 100.0 }, i as f64 * PI / 5.0);
        let (r2, t2) = (if (i + 1) % 2 == 1 { 40.0 } else { 100.0 }, (i + 1) as f64 * PI / 5.0);
        let (a, b) = ([r * t.cos(), r * t.sin()], [r2 * t2.cos(), r2 * t2.sin()]);
        for k in 0..5 {
            anchors.push(corner(a[0] + (b[0] - a[0]) * k as f64 / 5.0, a[1] + (b[1] - a[1]) * k as f64 / 5.0));
        }
    }
    let s = simplify_subpath(&Subpath { anchors, closed: true }, 0.5).unwrap();
    assert_eq!(s.anchors.len(), 10);
}

#[test]
fn a_coarser_tolerance_gives_fewer_anchors() {
    let sp = Subpath {
        anchors: (0..1000)
            .map(|i| {
                let t = i as f64 * TAU / 1000.0;
                let r = 100.0 + 15.0 * (7.0 * t).sin();
                corner(r * t.cos(), r * t.sin())
            })
            .collect(),
        closed: true,
    };
    let fine = simplify_subpath(&sp, 0.25).unwrap();
    let coarse = simplify_subpath(&sp, 4.0).unwrap();
    assert!(coarse.anchors.len() < fine.anchors.len());
    assert!(both(&sp, &fine) < 0.3);
    assert!(both(&sp, &coarse) < 4.2);
}

#[test]
fn spec_keeps_style_and_every_subpath() {
    let spec = PathSpec {
        subpaths: vec![dense_circle(200, 100.0), dense_circle(120, 40.0)],
        fill: Some(PathFill { color: [1.0, 0.0, 0.0], opacity: 1.0, ..Default::default() }),
        ..Default::default()
    };
    let s = simplify_spec(&spec, 1.0).unwrap();
    assert_eq!(s.fill, spec.fill);
    assert_eq!(s.fill_rule, spec.fill_rule);
    assert_eq!(s.subpaths.len(), 2);
    assert!(anchor_count(&s) < 30);
    assert!(simplify_spec(&s, 1.0).is_none());
}

#[test]
fn twenty_thousand_anchors_simplify_quickly() {
    let anchors = (0..20000)
        .map(|i| {
            let t = i as f64 * TAU / 20000.0;
            let r = 1000.0 + 80.0 * (13.0 * t).sin() + 30.0 * (41.0 * t).cos();
            corner(r * t.cos(), r * t.sin())
        })
        .collect();
    let spec = PathSpec { subpaths: vec![Subpath { anchors, closed: true }], ..Default::default() };
    let mut best = f64::INFINITY;
    let mut s = None;
    for _ in 0..3 {
        let t0 = std::time::Instant::now();
        s = simplify_spec(&spec, 1.0);
        best = best.min(t0.elapsed().as_secs_f64() * 1000.0);
    }
    assert!(anchor_count(&s.unwrap()) < 2000);
    // happypaint's budget is 150 ms; a debug build gets ten times that.
    let budget = if cfg!(debug_assertions) { 1500.0 } else { 150.0 };
    assert!(best < budget, "{best} ms");
}

#[test]
fn a_changed_shape_leaves_its_symbol() {
    let link = SymbolLink { id: "sym".into(), name: String::new(), instance: "i1".into(), transform: Default::default() };
    let spec = PathSpec { subpaths: vec![dense_circle(200, 100.0)], symbol: Some(link), id: Some("keep-me".into()), ..Default::default() };
    let s = simplify_spec(&spec, 1.0).unwrap();
    assert!(s.symbol.is_none());
    assert_eq!(s.id.as_deref(), Some("keep-me"));
}
