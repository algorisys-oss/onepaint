//! Scissors and Knife (happypaint v0.243.0 `cut.test.ts`), plus the
//! refit fix that keeps cut circles on their arcs (`pathfinder.test.ts`).

use onepaint_stroke::bezier::{
    AnchorKind, PathAnchor, PathFill, PathSpec, PathStroke, Pt, Subpath, SymbolLink, cubic_at, segment_controls,
};
use onepaint_vector::cut::{KNIFE_GAP, cut_spec_at, knife_spec, locate_on_spec, thin_polyline};
use onepaint_vector::pathfinder::{PathfinderOp, area, pathfinder, spec_area};
use std::f64::consts::PI;

fn c(x: f64, y: f64) -> PathAnchor {
    PathAnchor::corner(x, y)
}
fn stroke() -> Option<PathStroke> {
    Some(PathStroke { size: 2.0, opacity: 1.0, ..Default::default() })
}
fn square(s: f64) -> PathSpec {
    PathSpec {
        id: Some("sq".into()),
        stroke: stroke(),
        fill: Some(PathFill { color: [1.0, 0.0, 0.0], opacity: 1.0, ..Default::default() }),
        subpaths: vec![Subpath { anchors: vec![c(0.0, 0.0), c(s, 0.0), c(s, s), c(0.0, s)], closed: true }],
        ..Default::default()
    }
}
const K: f64 = 0.5522847498;
fn circle(r: f64) -> PathSpec {
    let sm = |x: f64, y: f64, ix: f64, iy: f64| PathAnchor {
        x,
        y,
        in_x: Some(ix),
        in_y: Some(iy),
        out_x: Some(-ix),
        out_y: Some(-iy),
        kind: AnchorKind::Smooth,
        radius: None,
    };
    PathSpec {
        id: Some("ci".into()),
        stroke: stroke(),
        subpaths: vec![Subpath {
            anchors: vec![sm(r, 0.0, 0.0, -r * K), sm(0.0, r, r * K, 0.0), sm(-r, 0.0, 0.0, r * K), sm(0.0, -r, -r * K, 0.0)],
            closed: true,
        }],
        ..Default::default()
    }
}
fn line() -> PathSpec {
    PathSpec {
        id: Some("ln".into()),
        stroke: stroke(),
        subpaths: vec![Subpath { anchors: vec![c(0.0, 0.0), c(50.0, 0.0), c(100.0, 0.0)], closed: false }],
        ..Default::default()
    }
}
fn outline(spec: &PathSpec, per: usize) -> Vec<Pt> {
    let mut out = Vec::new();
    for sp in &spec.subpaths {
        let n = sp.anchors.len();
        let segs = if sp.closed { n } else { n - 1 };
        for g in 0..segs {
            let cc = segment_controls(&sp.anchors[g], &sp.anchors[(g + 1) % n]);
            out.extend((0..=per).map(|k| cubic_at(&cc, k as f64 / per as f64)));
        }
    }
    out
}
fn farthest(a: &[Pt], b: &PathSpec) -> f64 {
    a.iter().map(|p| locate_on_spec(b, *p, 1e9).expect("an infinite tolerance always finds the outline").dist).fold(0.0, f64::max)
}
fn xy(a: &PathAnchor) -> [f64; 2] {
    [a.x, a.y]
}

#[test]
fn locate_finds_the_point_inside_a_curve() {
    let a = PI / 5.0;
    let loc = locate_on_spec(&circle(50.0), [50.0 * a.cos() * 1.02, 50.0 * a.sin() * 1.02], 5.0).unwrap();
    assert!((loc.x.hypot(loc.y) - 50.0).abs() < 0.5);
    assert!((loc.y.atan2(loc.x) - a).abs() < 0.005);
}

#[test]
fn locate_is_none_off_the_outline() {
    assert!(locate_on_spec(&square(100.0), [50.0, 50.0], 4.0).is_none());
}

#[test]
fn scissors_open_a_square_outline_unchanged() {
    let sq = square(100.0);
    let out = cut_spec_at(&sq, 0, 0, 0.5).unwrap();
    assert_eq!(out.len(), 1);
    let sp = &out[0].subpaths[0];
    assert!(!sp.closed);
    assert_eq!(sp.anchors.len(), 6);
    assert_eq!(xy(&sp.anchors[0]), [50.0, 0.0]);
    assert_eq!(xy(&sp.anchors[5]), [50.0, 0.0]);
    assert_eq!(out[0].id.as_deref(), Some("sq"));
    assert!(farthest(&outline(&sq, 16), &out[0]) < 1e-4);
}

#[test]
fn scissors_at_an_anchor_add_no_point() {
    let out = cut_spec_at(&square(100.0), 0, 1, 0.0).unwrap();
    let sp = &out[0].subpaths[0];
    assert_eq!(sp.anchors.len(), 5);
    assert_eq!(xy(&sp.anchors[0]), [100.0, 0.0]);
    assert_eq!(xy(&sp.anchors[4]), [100.0, 0.0]);
}

#[test]
fn scissors_split_a_circle_exactly() {
    let ci = circle(50.0);
    let out = cut_spec_at(&ci, 0, 0, 0.3).unwrap();
    let sp = &out[0].subpaths[0];
    assert!(!sp.closed);
    assert!(sp.anchors[0].in_x.is_none());
    assert!(sp.anchors[sp.anchors.len() - 1].out_x.is_none());
    assert!(farthest(&outline(&ci, 64), &out[0]) < 1e-4);
    assert!(farthest(&outline(&out[0], 64), &ci) < 1e-4);
}

#[test]
fn scissors_split_an_open_path_into_two_objects() {
    let out = cut_spec_at(&line(), 0, 0, 0.5).unwrap();
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].subpaths[0].anchors.iter().map(|a| a.x).collect::<Vec<_>>(), [0.0, 25.0]);
    assert_eq!(out[1].subpaths[0].anchors.iter().map(|a| a.x).collect::<Vec<_>>(), [25.0, 50.0, 100.0]);
    assert_eq!(out[0].id.as_deref(), Some("ln"));
    assert!(out[1].id.is_none());
    assert_eq!(out[1].stroke, line().stroke);
}

#[test]
fn scissors_split_a_compound_subpath_in_place() {
    let mut comp = square(100.0);
    comp.subpaths.push(line().subpaths[0].clone());
    let out = cut_spec_at(&comp, 1, 1, 0.0).unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].subpaths.len(), 3);
}

#[test]
fn scissors_refuse_an_open_end() {
    assert!(cut_spec_at(&line(), 0, 0, 0.0).is_none());
    assert!(cut_spec_at(&line(), 0, 1, 1.0).is_none());
}

#[test]
fn scissors_leave_a_symbol_copy() {
    let link = SymbolLink { id: "s".into(), name: String::new(), instance: "i".into(), transform: Default::default() };
    let sq = PathSpec { symbol: Some(link), ..square(100.0) };
    assert!(cut_spec_at(&sq, 0, 0, 0.5).unwrap()[0].symbol.is_none());
}

#[test]
fn scissors_on_a_straight_side_cut_under_the_click() {
    let ln = line();
    let loc = locate_on_spec(&ln, [20.0, 1.0], 4.0).unwrap();
    let out = cut_spec_at(&ln, loc.sub, loc.seg, loc.t).unwrap();
    assert!((out[0].subpaths[0].anchors[1].x - 20.0).abs() < 1e-3);
    assert!((out[1].subpaths[0].anchors[0].x - 20.0).abs() < 1e-3);
}

#[test]
fn knife_cuts_a_square_in_two() {
    let sq = square(100.0);
    let out = knife_spec(&sq, &[[50.0, -20.0], [50.0, 120.0]]).unwrap();
    assert_eq!(out.len(), 2);
    let areas: Vec<f64> = out.iter().map(|s| area(&spec_area(s))).collect();
    for a in &areas {
        assert!((a - 5000.0).abs() < 5.0, "{a}");
    }
    assert!(areas[0] + areas[1] > 10000.0 - 100.0 * KNIFE_GAP - 0.1);
    for s in &out {
        assert_eq!(s.fill, sq.fill);
        assert_eq!(s.stroke, sq.stroke);
        assert!(s.id.is_none());
    }
}

#[test]
fn knife_bends_and_zigzags() {
    let sq = square(100.0);
    assert_eq!(knife_spec(&sq, &[[-10.0, 30.0], [50.0, 70.0], [110.0, 30.0]]).unwrap().len(), 2);
    assert_eq!(knife_spec(&sq, &[[20.0, -10.0], [40.0, 110.0], [60.0, -10.0], [80.0, 110.0]]).unwrap().len(), 4);
}

#[test]
fn knife_keeps_a_circle_curved() {
    let out = knife_spec(&circle(50.0), &[[0.0, -80.0], [0.0, 80.0]]).unwrap();
    assert_eq!(out.len(), 2);
    let mut worst: f64 = 0.0;
    for s in &out {
        assert!(s.subpaths[0].anchors.len() < 12);
        for p in outline(s, 8) {
            worst = worst.max((p[0].hypot(p[1]) - 50.0).abs().min(p[0].abs()));
        }
    }
    assert!(worst < 0.3, "{worst}");
}

#[test]
fn knife_leaves_a_shape_it_does_not_cross() {
    let sq = square(100.0);
    assert!(knife_spec(&sq, &[[50.0, -20.0], [50.0, 60.0]]).is_none());
    assert!(knife_spec(&sq, &[[200.0, -20.0], [200.0, 120.0]]).is_none());
    assert!(knife_spec(&sq, &[[20.0, 20.0], [80.0, 80.0]]).is_none());
    assert!(knife_spec(&line(), &[[50.0, -20.0], [50.0, 20.0]]).is_none());
}

#[test]
fn knife_across_a_ring_gives_two_c_shapes() {
    let mut ring = square(100.0);
    ring.subpaths.push(Subpath { anchors: vec![c(30.0, 30.0), c(70.0, 30.0), c(70.0, 70.0), c(30.0, 70.0)], closed: true });
    let out = knife_spec(&ring, &[[50.0, -10.0], [50.0, 110.0]]).unwrap();
    assert_eq!(out.len(), 2);
    for s in &out {
        let a = area(&spec_area(s));
        assert!((a - (10000.0 - 1600.0) / 2.0).abs() < 5.0, "{a}");
    }
}

#[test]
fn knife_is_fast() {
    let n = 2000;
    let anchors = (0..n)
        .map(|i| {
            let a = i as f64 / n as f64 * PI * 2.0;
            let r = 300.0 + 20.0 * (a * 40.0).sin();
            c(r * a.cos(), r * a.sin())
        })
        .collect();
    let big = PathSpec {
        fill: Some(PathFill { color: [0.0, 0.0, 1.0], opacity: 1.0, ..Default::default() }),
        subpaths: vec![Subpath { anchors, closed: true }],
        ..Default::default()
    };
    let drag: Vec<Pt> = (0..=400).map(|i| [-400.0 + i as f64 * 2.0, 30.0 * (i as f64 / 20.0).sin() + (i % 2) as f64 * 0.05]).collect();
    let mut best = f64::INFINITY;
    let mut out = None;
    for _ in 0..3 {
        let t0 = std::time::Instant::now();
        out = knife_spec(&big, &thin_polyline(&drag, 0.25));
        best = best.min(t0.elapsed().as_secs_f64() * 1000.0);
    }
    assert!(out.unwrap().len() >= 2);
    let budget = if cfg!(debug_assertions) { 600.0 } else { 60.0 };
    assert!(best < budget, "{best} ms");
}

#[test]
fn thin_polyline_keeps_bends() {
    let mut pts: Vec<Pt> = (0..50).map(|i| [i as f64, 0.0]).collect();
    pts.push([49.0, 30.0]);
    assert_eq!(thin_polyline(&pts, 0.25), vec![[0.0, 0.0], [49.0, 0.0], [49.0, 30.0]]);
}

#[test]
fn intersect_keeps_a_cut_circle_on_its_arc() {
    let half = PathSpec {
        fill: Some(PathFill { color: [1.0, 0.0, 0.0], opacity: 1.0, ..Default::default() }),
        subpaths: vec![Subpath { anchors: vec![c(0.0, -80.0), c(100.0, -80.0), c(100.0, 80.0), c(0.0, 80.0)], closed: true }],
        ..Default::default()
    };
    let out = &pathfinder(&[circle(50.0), half], PathfinderOp::Intersect).specs[0];
    let a = &out.subpaths[0].anchors;
    let mut worst: f64 = 0.0;
    for i in 0..a.len() {
        let cc = segment_controls(&a[i], &a[(i + 1) % a.len()]);
        for s in 0..=16 {
            let p = cubic_at(&cc, s as f64 / 16.0);
            worst = worst.max((p[0].hypot(p[1]) - 50.0).abs().min(p[0].abs()));
        }
    }
    assert!(worst < 0.3, "{worst}");
    assert!(a.len() <= 5, "{}", a.len());
}
