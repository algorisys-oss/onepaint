#![allow(clippy::unwrap_used)]
//! happypaint `envelope.test.ts` (v0.261.0): Distort.

use onepaint_stroke::bezier::*;
use onepaint_stroke::corners::{bake_corners, geometry_of};
use onepaint_stroke::effects::*;
use onepaint_stroke::envelope::*;

fn rect(x: f64, y: f64, w: f64, h: f64) -> PathSpec {
    let c = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    PathSpec {
        subpaths: vec![Subpath { closed: true, anchors: c.iter().map(|p| PathAnchor::corner(p[0], p[1])).collect() }],
        fill: Some(PathFill { color: [1.0, 0.0, 0.0], opacity: 1.0, ..Default::default() }),
        ..Default::default()
    }
}

/// Points along every segment of the outline.
fn sample(subs: &[Subpath], per: usize) -> Vec<Pt> {
    let mut out = Vec::new();
    for s in subs {
        let n = s.anchors.len();
        for i in 0..n - usize::from(!s.closed) {
            let c = segment_controls(&s.anchors[i], &s.anchors[(i + 1) % n]);
            out.extend((0..per).map(|k| cubic_at(&c, k as f64 / per as f64)));
        }
    }
    out
}

/// The largest distance from a point of `a` to the outline `b`.
fn max_dev(a: &[Pt], b: &[Subpath]) -> f64 {
    let b = sample(b, 64);
    let to_seg = |p: Pt, q: Pt, r: Pt| {
        let (dx, dy) = (r[0] - q[0], r[1] - q[1]);
        let l = dx * dx + dy * dy;
        let t = if l > 0.0 { (((p[0] - q[0]) * dx + (p[1] - q[1]) * dy) / l).clamp(0.0, 1.0) } else { 0.0 };
        (p[0] - q[0] - dx * t).hypot(p[1] - q[1] - dy * t)
    };
    a.iter().map(|&p| (0..b.len()).map(|i| to_seg(p, b[i], b[(i + 1) % b.len()])).fold(f64::INFINITY, f64::min)).fold(0.0, f64::max)
}

fn flat(mode: EnvelopeMode, rows: usize, cols: usize) -> Envelope {
    Envelope::flat(box_frame([100.0, 100.0, 200.0, 100.0]), mode, rows, cols)
}

fn whole() -> PathSpec {
    rect(100.0, 100.0, 200.0, 100.0)
}

fn dist(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

#[test]
fn a_flat_lattice_changes_nothing() {
    for mode in [EnvelopeMode::Free, EnvelopeMode::Perspective, EnvelopeMode::Mesh] {
        let spec = with_envelope(&whole(), &flat(mode, 3, 2));
        let dev = max_dev(&sample(&geometry_of(&spec), 16), &whole().subpaths);
        assert!(dev < 0.3, "{mode:?}: {dev}");
    }
}

#[test]
fn free_distort_moves_a_corner_exactly_where_its_point_went() {
    let mut env = flat(EnvelopeMode::Free, 1, 1);
    env.pts[1] = [350.0, 60.0]; // top right
    let spec = with_envelope(&whole(), &env);
    let g = geometry_of(&spec);
    let corner = |p: Pt| g[0].anchors.iter().any(|a| a.kind == AnchorKind::Corner && dist([a.x, a.y], p) < 1e-9);
    assert!(corner([350.0, 60.0]) && corner([100.0, 200.0]));
    // The paint bounds cover it.
    let b = bounds(std::slice::from_ref(&spec)).unwrap();
    assert!(b[0] + b[2] >= 350.0 && b[1] <= 60.0, "{b:?}");
}

#[test]
fn perspective_keeps_straight_sides_straight_and_as_single_segments() {
    let mut env = flat(EnvelopeMode::Perspective, 1, 1);
    (env.pts[0], env.pts[1]) = ([150.0, 100.0], [250.0, 100.0]); // a trapezoid
    let spec = with_envelope(&whole(), &env);
    let g = geometry_of(&spec);
    assert_eq!(g[0].anchors.len(), 4);
    assert!(g[0].anchors.iter().all(|a| !a.has_in() && !a.has_out()));
    // The box's centre goes where the diagonals cross: a third of the way
    // down (sides 100 and 200), not half way as a bilinear map would put it.
    let w = Warp::new(&env);
    assert!(dist(w.at([0.5, 0.5]), [200.0, 100.0 + 100.0 / 3.0]) < 1e-9);
    let (a, b, d) = (w.at([0.0, 0.0]), w.at([0.3, 0.3]), w.at([1.0, 1.0]));
    assert!(((b[0] - a[0]) * (d[1] - a[1]) - (b[1] - a[1]) * (d[0] - a[0])).abs() < 1e-6);
}

#[test]
fn a_mesh_passes_through_every_lattice_point_and_bends_smoothly() {
    let mut env = flat(EnvelopeMode::Mesh, 2, 2);
    env.pts[4] = [230.0, 130.0]; // the middle point
    let w = Warp::new(&env);
    for i in 0..=2 {
        for j in 0..=2 {
            assert!(dist(w.at([j as f64 / 2.0, i as f64 / 2.0]), env.pts[i * 3 + j]) < 1e-9);
        }
    }
    // The outline follows the exact warp within the fit tolerance.
    let inner = rect(120.0, 120.0, 160.0, 60.0);
    let exact: Vec<Pt> = sample(&inner.subpaths, 32).into_iter().map(|p| w.map(p)).collect();
    let dev = max_dev(&exact, &geometry_of(&with_envelope(&inner, &env)));
    assert!(dev < 0.35, "{dev}");
}

#[test]
fn moving_or_turning_the_shape_takes_its_distortion_along() {
    let mut env = flat(EnvelopeMode::Mesh, 2, 3);
    env.pts[5] = [260.0, 170.0];
    let spec = with_envelope(&whole(), &env);
    let (s, c) = 0.7f64.sin_cos();
    let m = Affine { a: c * 1.5, b: s * 1.5, c: -s * 1.5, d: c * 1.5, e: 40.0, f: -25.0 };
    let expected: Vec<Pt> = sample(&geometry_of(&spec), 32).into_iter().map(|p| m.apply(p)).collect();
    let dev = max_dev(&expected, &geometry_of(&affine(&spec, &m)));
    assert!(dev < 0.6, "{dev}");
}

#[test]
fn another_lattice_keeps_the_look() {
    let mut env = flat(EnvelopeMode::Free, 1, 1);
    env.pts[3] = [330.0, 240.0];
    env.group = Some("g".into());
    let mesh = env.relattice(EnvelopeMode::Mesh, 2, 2);
    assert_eq!((mesh.pts.len(), mesh.group.as_deref()), (9, Some("g")));
    for uv in [[0.25, 0.25], [0.5, 0.8], [0.9, 0.1]] {
        assert!(dist(Warp::new(&env).at(uv), Warp::new(&mesh).at(uv)) < 1e-6);
    }
}

#[test]
fn expand_makes_the_distorted_outline_the_points() {
    let mut env = flat(EnvelopeMode::Free, 1, 1);
    env.pts[2] = [60.0, 230.0];
    let spec = with_envelope(&whole(), &env);
    let baked = bake_corners(&spec);
    assert_eq!(baked.effects, None);
    assert_eq!(baked.subpaths, geometry_of(&spec).into_owned());
    assert!(baked.subpaths != spec.subpaths);
    // Expand Appearance does the same.
    assert!(onepaint_stroke::appearance::can_expand(&spec));
    assert_eq!(onepaint_stroke::appearance::expand_appearance(&spec)[0].subpaths, baked.subpaths);
}

#[test]
fn an_envelope_that_cannot_be_used_is_ignored_but_kept() {
    let env = flat(EnvelopeMode::Mesh, 2, 2);
    assert!(env.valid());
    let mut bad = env.clone();
    bad.pts.remove(0);
    assert!(!bad.valid());
    assert!(!Envelope { rows: 99, ..env.clone() }.valid());
    assert!(!Envelope { rows: usize::MAX, ..env.clone() }.valid());
    assert!(!Envelope { frame: Affine { a: 0.0, b: 0.0, c: 0.0, d: 0.0, e: 0.0, f: 0.0 }, ..env.clone() }.valid());
    for e in [bad, Envelope { hidden: true, ..env }] {
        let spec = with_envelope(&whole(), &e);
        assert!(envelope_of(&spec).is_none());
        assert_eq!(geometry_of(&spec).into_owned(), whole().subpaths);
        assert_eq!(spec.effects.as_ref().map(Vec::len), Some(1));
    }
    // Neither a bare nor a malformed one stops a file from opening.
    for v in [serde_json::json!({ "kind": "envelope" }), serde_json::json!({ "kind": "envelope", "mode": "new", "rows": -1 })] {
        let e: ShapeEffect = serde_json::from_value(v.clone()).unwrap();
        assert!(matches!(e, ShapeEffect::Other(_)));
        assert_eq!(serde_json::to_value(e).unwrap(), v);
    }
}

#[test]
fn without_envelope_keeps_the_other_effects() {
    let shadow = ShapeEffect::Shadow { dx: 1.0, dy: 1.0, blur: 0.0, color: [0.0; 3], opacity: 1.0, hidden: false };
    let base = PathSpec { effects: Some(vec![shadow]), ..whole() };
    assert_eq!(without_envelope(&with_envelope(&base, &flat(EnvelopeMode::Free, 1, 1))), base);
    assert_eq!(without_envelope(&whole()), whole());
}

/// Every number as a float: JavaScript writes 200.0 as 200.
fn floats(v: serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match v {
        Value::Number(n) => serde_json::json!(n.as_f64().unwrap()),
        Value::Array(a) => a.into_iter().map(floats).collect(),
        Value::Object(o) => o.into_iter().map(|(k, v)| (k, floats(v))).collect(),
        v => v,
    }
}

/// Goldens from happypaint's own code (bun, 2026-12-29).
#[test]
fn it_bends_as_happypaint_does() {
    let v: serde_json::Value = serde_json::from_str(include_str!("golden/envelope.json")).unwrap();
    let cases = v.as_array().unwrap();
    assert_eq!(cases.len(), 4);
    for c in cases {
        let spec: PathSpec = serde_json::from_value(c["spec"].clone()).unwrap();
        // It saves as it was read, a Perspective Grid mark included.
        assert_eq!(floats(serde_json::to_value(&spec).unwrap()["effects"].take()), floats(c["spec"]["effects"].clone()));
        let same = |spec: &PathSpec, want: &serde_json::Value| {
            let want: Vec<Subpath> = serde_json::from_value(want.clone()).unwrap();
            let got = geometry_of(spec);
            assert_eq!(got.len(), want.len());
            for (g, w) in got.iter().zip(&want) {
                assert_eq!(g.anchors.len(), w.anchors.len());
                for (a, b) in g.anchors.iter().zip(&w.anchors) {
                    assert_eq!(a.kind, b.kind);
                    assert!(dist([a.x, a.y], [b.x, b.y]) < 1e-6, "{a:?} {b:?}");
                    assert!(dist(a.in_handle(), b.in_handle()) < 1e-6, "{a:?} {b:?}");
                    assert!(dist(a.out_handle(), b.out_handle()) < 1e-6, "{a:?} {b:?}");
                }
            }
        };
        same(&spec, &c["geometry"]);
        let m: Affine = serde_json::from_value(c["map"].clone()).unwrap();
        let moved = affine(&spec, &m);
        same(&moved, &c["moved"]);
        let plane = |s: &PathSpec| serde_json::to_value(s).unwrap()["effects"][0]["plane"].clone();
        let nums = |v: &serde_json::Value| -> Vec<f64> {
            let b = &v["basis"];
            let list = |k: &str| v[k].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect::<Vec<_>>();
            [list("h"), list("n"), ["a", "b", "c", "d", "e", "f"].iter().map(|k| b[k].as_f64().unwrap()).collect()].concat()
        };
        let want = &c["movedEffects"][0]["plane"];
        assert_eq!(want.is_null(), plane(&moved).is_null());
        if !want.is_null() {
            assert_eq!(plane(&moved)["axis"], want["axis"]);
            for (a, b) in nums(&plane(&moved)).iter().zip(nums(want)) {
                assert!((a - b).abs() < 1e-9, "{a} {b}");
            }
        }
    }
}
