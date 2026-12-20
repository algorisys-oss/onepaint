//! The Pencil's fit (happypaint v0.244.0 `pencil.test.ts`).

use onepaint_stroke::bezier::{AnchorKind, PathSpec, Pt, Subpath, cubic_at, segment_controls};
use onepaint_vector::cut::locate_on_spec;
use onepaint_vector::pencil::fit_freehand;
use std::f64::consts::PI;

/// The test's deterministic wobble, in JavaScript's arithmetic:
/// `s = (s * 1103515245 + 12345) & 0x7fffffff` on doubles.
fn jitter(seed: i64) -> impl FnMut(f64) -> f64 {
    let mut s = seed as f64;
    move |amp| {
        let x = (s * 1_103_515_245.0 + 12345.0).trunc().rem_euclid(4_294_967_296.0) as u64 as u32 as i32;
        s = f64::from(x & 0x7fff_ffff);
        (s / f64::from(0x7fff_ffff) * 2.0 - 1.0) * amp
    }
}
fn as_spec(sp: &Subpath) -> PathSpec {
    PathSpec { subpaths: vec![sp.clone()], ..Default::default() }
}
fn worst_off(pts: &[Pt], sp: &Subpath) -> f64 {
    let spec = as_spec(sp);
    pts.iter().map(|p| locate_on_spec(&spec, *p, 1e9).expect("an infinite tolerance finds the outline").dist).fold(0.0, f64::max)
}
fn strays(sp: &Subpath, dist: impl Fn(Pt) -> f64) -> f64 {
    let a = &sp.anchors;
    let segs = if sp.closed { a.len() } else { a.len() - 1 };
    let mut worst: f64 = 0.0;
    for i in 0..segs {
        let c = segment_controls(&a[i], &a[(i + 1) % a.len()]);
        for k in 0..=16 {
            worst = worst.max(dist(cubic_at(&c, k as f64 / 16.0)));
        }
    }
    worst
}

#[test]
fn a_hand_drawn_circle_closes_smooth_on_the_circle() {
    let mut j = jitter(7);
    let pts: Vec<Pt> = (0..=400)
        .map(|i| {
            let a = i as f64 / 400.0 * PI * 2.0;
            [300.0 + 100.0 * a.cos() + j(0.6), 300.0 + 100.0 * a.sin() + j(0.6)]
        })
        .collect();
    let sp = fit_freehand(&pts, 2.0, 10.0).unwrap();
    assert!(sp.closed);
    assert!(sp.anchors.len() <= 8, "{}", sp.anchors.len());
    assert!(sp.anchors.iter().all(|a| a.kind == AnchorKind::Smooth));
    let off = strays(&sp, |p| ((p[0] - 300.0).hypot(p[1] - 300.0) - 100.0).abs());
    assert!(off < 2.5, "{off}");
}

#[test]
fn a_sharp_turn_stays_a_corner() {
    let mut pts: Vec<Pt> = (0..=100).map(|i| [i as f64, i as f64 * 2.0]).collect();
    pts.extend((1..=100).map(|i| [100.0 + i as f64, 200.0 - i as f64 * 2.0]));
    let sp = fit_freehand(&pts, 1.0, 0.0).unwrap();
    assert!(!sp.closed);
    let tip = sp.anchors.iter().find(|a| (a.x - 100.0).hypot(a.y - 200.0) < 3.0).unwrap();
    assert_eq!(tip.kind, AnchorKind::Corner);
    assert!(sp.anchors.len() <= 4);
    assert!(worst_off(&pts, &sp) < 1.5);
}

#[test]
fn a_wobbly_straight_line_is_two_anchors() {
    let mut j = jitter(3);
    let pts: Vec<Pt> = (0..300).map(|i| [i as f64, 50.0 + j(0.4)]).collect();
    let sp = fit_freehand(&pts, 1.5, 0.0).unwrap();
    assert_eq!(sp.anchors.len(), 2);
    assert_eq!(sp.anchors[0].x, 0.0);
    assert_eq!(sp.anchors[1].x, 299.0);
}

#[test]
fn an_open_curve_follows_the_drawing() {
    let pts: Vec<Pt> = (0..600).map(|i| [i as f64, 100.0 + 60.0 * (i as f64 / 60.0).sin()]).collect();
    let sp = fit_freehand(&pts, 1.0, 10.0).unwrap();
    assert!(!sp.closed);
    assert!(sp.anchors.len() < 14, "{}", sp.anchors.len());
    assert!(worst_off(&pts, &sp) < 1.2);
}

#[test]
fn a_tap_is_nothing() {
    assert!(fit_freehand(&[[1.0, 1.0]], 1.0, 0.0).is_none());
    assert!(fit_freehand(&[[1.0, 1.0], [1.5, 1.2]], 1.0, 0.0).is_none());
}

#[test]
fn a_looser_tolerance_gives_fewer_anchors() {
    let mut j = jitter(11);
    let pts: Vec<Pt> = (0..800).map(|i| [i as f64, 100.0 + 40.0 * (i as f64 / 25.0).sin() + j(1.0)]).collect();
    let tight = fit_freehand(&pts, 0.75, 0.0).unwrap();
    let loose = fit_freehand(&pts, 4.0, 0.0).unwrap();
    assert!(loose.anchors.len() < tight.anchors.len());
}

#[test]
fn a_hand_drawn_square_closes_with_four_corners() {
    let mut j = jitter(5);
    let mut pts: Vec<Pt> = Vec::new();
    for (ax, ay, bx, by) in [(0.0, 0.0, 200.0, 0.0), (200.0, 0.0, 200.0, 200.0), (200.0, 200.0, 0.0, 200.0), (0.0, 200.0, 0.0, 0.0)] {
        for i in 0..100 {
            let f = i as f64 / 100.0;
            let x = ax + (bx - ax) * f + j(0.3);
            pts.push([x, ay + (by - ay) * f + j(0.3)]);
        }
    }
    pts.push([1.0, 1.0]);
    let sp = fit_freehand(&pts, 1.5, 8.0).unwrap();
    assert!(sp.closed);
    assert_eq!(sp.anchors.iter().filter(|a| a.kind == AnchorKind::Corner).count(), 4);
    assert!(sp.anchors.len() <= 8);
}

#[test]
fn twenty_thousand_points_fit_fast_and_sparse() {
    let mut j = jitter(9);
    let pts: Vec<Pt> = (0..20000).map(|i| [i as f64 * 0.2, 200.0 + 80.0 * (i as f64 / 400.0).sin() + j(0.5)]).collect();
    let mut best = f64::INFINITY;
    let mut sp = None;
    for _ in 0..3 {
        let t0 = std::time::Instant::now();
        sp = fit_freehand(&pts, 1.5, 0.0);
        best = best.min(t0.elapsed().as_secs_f64() * 1000.0);
    }
    assert!(sp.unwrap().anchors.len() <= 30);
    let budget = if cfg!(debug_assertions) { 600.0 } else { 60.0 };
    assert!(best < budget, "{best} ms");
}
