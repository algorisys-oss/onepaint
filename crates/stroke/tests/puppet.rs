#![allow(clippy::unwrap_used)]
//! happypaint `puppet.test.ts` (v0.263.0): Puppet Warp.
use onepaint_stroke::bezier::{Affine, AnchorKind, PathAnchor, PathFill, PathSpec, Pt, Subpath, affine, cubic_at, segment_controls};
use onepaint_stroke::corners::{bake_corners, geometry_of};
use onepaint_stroke::effects::{with_puppet, without_puppet};
use onepaint_stroke::puppet::*;

fn rect(x: f64, y: f64, w: f64, h: f64) -> PathSpec {
    let anchors = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]].map(|[x, y]| PathAnchor::corner(x, y)).to_vec();
    PathSpec { subpaths: vec![Subpath { closed: true, anchors }], fill: Some(PathFill::default()), ..Default::default() }
}

fn sample(subs: &[Subpath], per: usize) -> Vec<Pt> {
    let mut out = vec![];
    for s in subs {
        let n = s.anchors.len();
        for i in 0..n - usize::from(!s.closed) {
            let c = segment_controls(&s.anchors[i], &s.anchors[(i + 1) % n]);
            out.extend((0..per).map(|k| cubic_at(&c, k as f64 / per as f64)));
        }
    }
    out
}

fn dist(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn pin(x: f64, y: f64, tx: f64, ty: f64) -> Pin {
    Pin { x, y, tx, ty }
}

fn still(x: f64, y: f64) -> Pin {
    pin(x, y, x, y)
}

fn warp(pins: Vec<Pin>) -> Puppet {
    Puppet { pins, ..Default::default() }
}

#[track_caller]
fn near(a: Pt, b: Pt, tol: f64) {
    assert!(dist(a, b) <= tol, "{a:?} {b:?}");
}

#[test]
fn no_pins_or_still_pins_change_nothing() {
    let v = [37.0, -12.0];
    assert_eq!(map_point(&[], v, false), v);
    let pins = [still(0.0, 0.0), still(100.0, 0.0), still(50.0, 80.0)];
    near(map_point(&pins, v, false), v, 1e-9);
    near(map_point(&pins, v, true), v, 1e-9);
}

#[test]
fn every_pin_lands_where_it_was_put_and_the_map_is_continuous_there() {
    let pins = [pin(0.0, 0.0, 10.0, 5.0), pin(100.0, 0.0, 120.0, 40.0), pin(50.0, 80.0, 30.0, 90.0)];
    for p in &pins {
        assert_eq!(map_point(&pins, [p.x, p.y], false), [p.tx, p.ty]);
    }
    near(map_point(&pins, [100.001, 0.0], false), [120.0, 40.0], 0.05);
}

#[test]
fn one_pin_moves_two_turn_and_stretch_scales() {
    near(map_point(&[pin(10.0, 10.0, 40.0, -20.0)], [200.0, 300.0], false), [230.0, 270.0], 1e-9);
    // Both pins turned 90° about (50, 0).
    near(map_point(&[pin(0.0, 0.0, 50.0, -50.0), pin(100.0, 0.0, 50.0, 50.0)], [50.0, 30.0], false), [20.0, 0.0], 1e-9);
    // Pulled apart to twice the gap.
    let pins = [pin(0.0, 0.0, -50.0, 0.0), pin(100.0, 0.0, 150.0, 0.0)];
    near(map_point(&pins, [50.0, -20.0], false), [50.0, -20.0], 1e-9);
    near(map_point(&pins, [50.0, -20.0], true), [50.0, -40.0], 1e-9);
    // A pin left alone holds its side.
    let pins = [still(0.0, 0.0), pin(200.0, 0.0, 200.0, 80.0)];
    near(map_point(&pins, [5.0, 0.0], false), [5.0, 0.0], 3.0);
    assert!(map_point(&pins, [195.0, 0.0], false)[1] > 70.0);
}

#[test]
fn the_outline_follows_the_map() {
    let w = warp(vec![still(100.0, 100.0), pin(300.0, 100.0, 300.0, 40.0), still(300.0, 200.0), still(100.0, 200.0)]);
    let g = geometry_of(&with_puppet(&rect(100.0, 100.0, 200.0, 100.0), &w)).into_owned();
    assert!(g[0].anchors.iter().any(|a| dist([a.x, a.y], [300.0, 40.0]) < 1e-6));
    let (map, drawn) = (w.mapper(), sample(&g, 64));
    for p in sample(&rect(100.0, 100.0, 200.0, 100.0).subpaths, 32) {
        let d = drawn.iter().map(|q| dist(*q, map(p))).fold(f64::INFINITY, f64::min);
        assert!(d < 1.0, "{d}");
    }
    // A corner pulled outside the box is inside the bounds.
    let w = warp(vec![still(400.0, 400.0), pin(600.0, 400.0, 680.0, 330.0), still(400.0, 600.0), still(600.0, 600.0)]);
    let [_, y, ..] = onepaint_stroke::bezier::bounds(&[with_puppet(&rect(400.0, 400.0, 200.0, 200.0), &w)]).unwrap();
    assert!(y <= 330.0);
}

#[test]
fn no_pins_a_hidden_warp_or_an_unusable_one_draw_the_shape_as_it_is() {
    let r = rect(0.0, 0.0, 10.0, 10.0);
    assert_eq!(geometry_of(&with_puppet(&r, &Puppet::default())).into_owned(), r.subpaths);
    let moved = warp(vec![pin(0.0, 0.0, 50.0, 50.0)]);
    let hidden = with_puppet(&r, &Puppet { hidden: true, ..moved.clone() });
    assert!(puppet_of(&hidden).is_none() && stored_puppet(&hidden).is_some());
    let none = Affine { a: 0.0, b: 0.0, c: 0.0, d: 0.0, e: 0.0, f: 0.0 };
    for bad in
        [Puppet { frame: none, ..moved.clone() }, warp(vec![pin(0.0, 0.0, f64::NAN, 1.0)]), warp(vec![still(1.0, 1.0); MAX_PINS + 1])]
    {
        assert!(!bad.valid());
        assert_eq!(geometry_of(&with_puppet(&r, &bad)).into_owned(), r.subpaths);
    }
    assert!(warp(vec![still(1.0, 1.0); MAX_PINS]).with_pin([0.0, 0.0]).is_none());
    // One that doesn't read is kept as the file has it.
    let v = serde_json::json!({ "subpaths": [], "effects": [{ "kind": "puppet", "pins": "x" }] });
    let spec: PathSpec = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(serde_json::to_value(&spec).unwrap()["effects"], v["effects"]);
}

/// Also where happypaint's search runs away: bent by 60° or more, or
/// stretched to more than twice the size.
#[test]
fn a_new_pin_does_not_move_the_shape_however_far_it_is_bent() {
    let turned = |deg: f64| {
        let (s, c) = f64::to_radians(deg).sin_cos();
        warp([[0.0, 0.0], [200.0, 0.0]].map(|[x, y]| pin(x, y, c * x - s * y, s * x + c * y)).to_vec())
    };
    let apart = Puppet { stretch: true, ..warp(vec![pin(0.0, 0.0, -300.0, 0.0), pin(200.0, 0.0, 500.0, 0.0)]) };
    let arm = warp(vec![still(0.0, 0.0), still(100.0, 0.0), pin(200.0, 0.0, 110.0, 100.0)]);
    let warps = [0.0, 30.0, 60.0, 90.0, 120.0, 180.0].map(turned).into_iter().chain([apart, arm]);
    for (k, w) in warps.enumerate() {
        let rest = [100.0, 50.0];
        let at = w.mapper()(rest);
        let more = w.with_pin(at).unwrap();
        let p = more.pins.last().unwrap();
        near(w.mapper()([p.x, p.y]), at, 1e-4);
        if k != 7 {
            near([p.x, p.y], rest, 1e-3);
        }
        near(more.mapper()([p.x, p.y]), at, 1e-9);
    }
}

#[test]
fn pins_move_go_and_reset() {
    let w = warp(vec![still(0.0, 0.0), still(100.0, 0.0)]).with_pin_at(1, [100.0, 50.0]);
    assert_eq!(w.pins[1], pin(100.0, 0.0, 100.0, 50.0));
    assert_eq!(w.reset().pins[1], still(100.0, 0.0));
    assert_eq!(w.without_pin(0).pins, [pin(100.0, 0.0, 100.0, 50.0)]);
}

#[test]
fn expand_makes_it_real_and_removes_it() {
    let r = rect(100.0, 100.0, 200.0, 100.0);
    let spec = with_puppet(&r, &warp(vec![still(100.0, 100.0), pin(300.0, 200.0, 360.0, 260.0)]));
    let flat = bake_corners(&spec).into_owned();
    assert_eq!((flat.effects, flat.subpaths), (None, geometry_of(&spec).into_owned()));
    assert_eq!(without_puppet(&spec), r);
}

/// Goldens from happypaint's own code (bun, 2026-12-30).
#[test]
fn it_bends_as_happypaint_does() {
    let v: serde_json::Value = serde_json::from_str(include_str!("golden/puppet.json")).unwrap();
    let cases = v.as_array().unwrap();
    assert_eq!(cases.len(), 5);
    let same = |spec: &PathSpec, want: &serde_json::Value| {
        let want: Vec<Subpath> = serde_json::from_value(want.clone()).unwrap();
        let got = geometry_of(spec);
        assert_eq!(got.len(), want.len());
        for (g, w) in got.iter().zip(&want) {
            assert_eq!(g.anchors.len(), w.anchors.len());
            for (a, b) in g.anchors.iter().zip(&w.anchors) {
                assert_eq!(a.kind == AnchorKind::Corner, b.kind == AnchorKind::Corner);
                near([a.x, a.y], [b.x, b.y], 1e-6);
                near(a.in_handle(), b.in_handle(), 1e-6);
                near(a.out_handle(), b.out_handle(), 1e-6);
            }
        }
    };
    for c in cases {
        let spec: PathSpec = serde_json::from_value(c["spec"].clone()).unwrap();
        let back: PathSpec = serde_json::from_value(serde_json::to_value(&spec).unwrap()).unwrap();
        assert_eq!(back, spec);
        same(&spec, &c["geometry"]);
        let m: Affine = serde_json::from_value(c["map"].clone()).unwrap();
        same(&affine(&spec, &m), &c["moved"]);
        let w = puppet_of(&spec).unwrap();
        let (got, want) = (w.lines([100.0, 100.0, 200.0, 90.0]), c["grid"].as_array().unwrap());
        assert_eq!(got.len(), want.len());
        for (a, b) in got.iter().zip(want) {
            assert_eq!(a.len(), b.as_array().unwrap().len());
            for (p, q) in a.iter().zip(b.as_array().unwrap()) {
                near(*p, [q["x"].as_f64().unwrap(), q["y"].as_f64().unwrap()], 1e-6);
            }
        }
        let at: Pt = serde_json::from_value(c["pinAt"].clone()).unwrap();
        let (p, q) = (*w.with_pin(at).unwrap().pins.last().unwrap(), serde_json::from_value::<Pin>(c["added"].clone()).unwrap());
        near([p.x, p.y], [q.x, q.y], 1e-3);
        near([p.tx, p.ty], [q.tx, q.ty], 1e-9);
    }
}
