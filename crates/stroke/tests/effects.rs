#![allow(clippy::unwrap_used)]
//! happypaint `effects.test.ts` (v0.251.0): roughen and drop shadow, plus
//! goldens taken from happypaint's own code (bun, 2026-12-19).

use onepaint_stroke::appearance::*;
use onepaint_stroke::bezier::*;
use onepaint_stroke::corners::{bake_corners, geometry_of};
use onepaint_stroke::effects::*;

fn square() -> PathSpec {
    PathSpec {
        subpaths: vec![Subpath {
            closed: true,
            anchors: vec![
                PathAnchor::corner(0.0, 0.0),
                PathAnchor::corner(100.0, 0.0),
                PathAnchor::corner(100.0, 100.0),
                PathAnchor::corner(0.0, 100.0),
            ],
        }],
        fill: Some(PathFill { color: [1.0, 0.0, 0.0], opacity: 1.0, ..Default::default() }),
        stroke: Some(PathStroke { kind: Some(StrokeKind::Plain), size: 2.0, color: [0.0; 3], opacity: 1.0, ..Default::default() }),
        id: Some("sq".into()),
        ..Default::default()
    }
}

fn rough(size: f64, seed: f64, smooth: bool, hidden: bool) -> ShapeEffect {
    ShapeEffect::Roughen { size, detail: 10.0, smooth, seed, hidden }
}

fn shadow(hidden: bool) -> ShapeEffect {
    ShapeEffect::Shadow { dx: 10.0, dy: 20.0, blur: 4.0, color: [0.0; 3], opacity: 0.5, hidden }
}

fn with(effects: Vec<ShapeEffect>) -> PathSpec {
    PathSpec { effects: Some(effects), ..square() }
}

#[test]
fn rng_matches_happypaints_mulberry32() {
    let mut r = rng(7);
    let got = [r(), r(), r()];
    assert_eq!(got, [0.011704753153026104, 0.06195825757458806, 0.97690763277933]);
    let (mut a, mut b) = (rng(9), rng(9));
    for _ in 0..100 {
        let v = a();
        assert_eq!(v, b());
        assert!((0.0..1.0).contains(&v));
    }
}

#[test]
fn roughen_after_a_live_corner_matches_happypaint() {
    let mut s = square();
    s.subpaths[0].anchors[2].radius = Some(20.0);
    s.effects = Some(vec![rough(5.0, 42.0, false, false)]);
    let g = geometry_of(&s);
    let a = &g[0].anchors;
    assert_eq!(a.len(), 39);
    let near = |p: &PathAnchor, q: [f64; 2]| assert!((p.x - q[0]).abs() < 1e-9 && (p.y - q[1]).abs() < 1e-9, "{p:?} vs {q:?}");
    near(&a[0], [2.9758566129021347, 3.4765113331377506]);
    near(&a[1], [11.798308846027496, -3.205234813503921]);
    near(&a[2], [16.185733974816088, -2.5523403636179864]);
    near(&a[38], [-2.432681913487613, 12.6142857437477]);
}

#[test]
fn resamples_to_detail_points_each_moved_by_at_most_size() {
    let g = geometry_of(&with(vec![rough(5.0, 42.0, false, false)])).into_owned();
    assert_eq!(g[0].anchors.len(), 40);
    assert!(g[0].closed);
    for a in &g[0].anchors {
        let (dx, dy) = (a.x.abs().min((a.x - 100.0).abs()), a.y.abs().min((a.y - 100.0).abs()));
        assert!(dx.min(dy) <= 5.0 + 1e-9);
        assert!((-5.0 - 1e-9..=105.0 + 1e-9).contains(&a.x));
    }
}

#[test]
fn the_same_seed_gives_the_same_edge() {
    let a = geometry_of(&with(vec![rough(5.0, 42.0, false, false)])).into_owned();
    let b = geometry_of(&with(vec![rough(5.0, 42.0, false, false)])).into_owned();
    let c = geometry_of(&with(vec![rough(5.0, 43.0, false, false)])).into_owned();
    assert_eq!(a, b);
    assert_ne!(a, c);
}

#[test]
fn smooth_curves_and_hidden_or_zero_does_nothing() {
    let g = geometry_of(&with(vec![rough(5.0, 42.0, true, false)])).into_owned();
    assert!(g[0].anchors.iter().all(|a| a.kind == AnchorKind::Smooth && a.out_x.is_some()));
    assert!(matches!(geometry_of(&with(vec![rough(5.0, 42.0, false, true)])), std::borrow::Cow::Borrowed(_)));
    assert!(matches!(geometry_of(&with(vec![rough(0.0, 42.0, false, false)])), std::borrow::Cow::Borrowed(_)));
}

#[test]
fn bake_makes_the_edge_real_and_removes_the_roughen_only() {
    let s = with(vec![rough(5.0, 42.0, false, false), shadow(false)]);
    let baked = bake_corners(&s).into_owned();
    assert!(roughen_of(&baked).is_none());
    assert!(shadow_of(&baked).is_some());
    assert_eq!(baked.subpaths, geometry_of(&s).into_owned());
    assert!(matches!(geometry_of(&baked), std::borrow::Cow::Borrowed(_)));
}

#[test]
fn effects_scale_and_turn_with_the_shape() {
    let s = affine(&with(vec![rough(4.0, 1.0, false, false)]), &Affine { a: 2.0, b: 0.0, c: 0.0, d: 2.0, e: 0.0, f: 0.0 });
    assert_eq!(roughen_of(&s).unwrap().size, 8.0);
    let s = affine(&with(vec![shadow(false)]), &Affine { a: 0.0, b: 1.0, c: -1.0, d: 0.0, e: 0.0, f: 0.0 });
    let sh = shadow_of(&s).unwrap();
    assert!((sh.dx + 20.0).abs() < 1e-9 && (sh.dy - 10.0).abs() < 1e-9 && (sh.blur - 4.0).abs() < 1e-9);
}

#[test]
fn the_shadow_copy_is_moved_and_in_the_shadow_colour() {
    let c = shadow_copy(&with(vec![shadow(false)])).unwrap();
    assert_eq!([c.subpaths[0].anchors[0].x, c.subpaths[0].anchors[0].y], [10.0, 20.0]);
    assert_eq!(c.fill.as_ref().unwrap().color, [0.0; 3]);
    assert_eq!(c.fill.as_ref().unwrap().opacity, 0.5);
    assert_eq!(c.stroke.as_ref().unwrap().color, [0.0; 3]);
    assert!(c.effects.is_none());
    assert!(shadow_copy(&square()).is_none());
    assert!(shadow_copy(&with(vec![shadow(true)])).is_none());
}

#[test]
fn without_shadow_keeps_other_effects() {
    assert_eq!(
        without_shadow(&with(vec![shadow(false), rough(5.0, 42.0, false, false)])).effects,
        Some(vec![rough(5.0, 42.0, false, false)])
    );
    assert!(without_shadow(&with(vec![shadow(false)])).effects.is_none());
}

#[test]
fn parts_carry_no_shadow_and_expand_handles_effects() {
    let st = AppearanceEntry::Stroke {
        stroke: PathStroke { kind: Some(StrokeKind::Plain), size: 8.0, color: [0.0, 0.0, 1.0], opacity: 1.0, ..Default::default() },
        hidden: false,
    };
    let s = PathSpec { appearance: Some(vec![st]), ..with(vec![shadow(false)]) };
    assert!(paints_of(&s).iter().all(|p| p.effects.is_none()));
    assert!(expand_drops_shadow(&s));
    let out = expand_appearance(&s);
    assert_eq!(out.len(), 2);
    assert!(out.iter().all(|p| p.effects.is_none()));
    // A roughen alone expands to the real rough points; a lone shadow stays.
    let s = with(vec![rough(5.0, 42.0, false, false), shadow(false)]);
    assert!(can_expand(&s) && !expand_drops_shadow(&s));
    let out = expand_appearance(&s);
    assert_eq!(out.len(), 1);
    assert!(roughen_of(&out[0]).is_none() && shadow_of(&out[0]).is_some());
    assert_eq!(out[0].subpaths[0].anchors.len(), 40);
    assert!(!can_expand(&square()) && !can_expand(&with(vec![shadow(false)])));
}

#[test]
fn effects_read_and_write_happypaints_json() {
    let spec: PathSpec = serde_json::from_value(serde_json::json!({ "subpaths": [], "effects": [
        { "kind": "roughen", "size": 5, "detail": 10, "seed": 42 },
        { "kind": "sparkle", "glint": 3 },
        "junk",
        { "kind": "shadow", "dx": 7, "dy": 7, "blur": 5, "color": [0, 0, 0], "opacity": 0.75, "hidden": true }
    ] }))
    .unwrap();
    assert_eq!(spec.effects.as_ref().unwrap().len(), 3, "only what is no effect at all is dropped");
    let back = serde_json::to_value(&spec).unwrap();
    assert_eq!(back["effects"][0], serde_json::json!({ "kind": "roughen", "size": 5.0, "detail": 10.0, "seed": 42.0 }));
    assert_eq!(back["effects"][1], serde_json::json!({ "kind": "sparkle", "glint": 3 }), "a newer app's effect is kept");
    assert_eq!(back["effects"][2]["hidden"], true);
}

/// happypaint v0.261 to v0.268: effects and fills this build can't draw.
fn newer() -> serde_json::Value {
    let id = serde_json::json!({ "a": 1.0, "b": 0.0, "c": 0.0, "d": 1.0, "e": 0.0, "f": 0.0 });
    let pattern = serde_json::json!({ "id": "p", "name": "Dots", "shapes": [], "w": 10.0, "h": 10.0, "transform": id });
    let field = serde_json::json!({ "kind": "free", "points": [{ "x": 1.0, "y": 2.0, "color": [1.0, 0.0, 0.0] }], "transform": id });
    serde_json::json!({
        "subpaths": [],
        "fill": { "color": [1.0, 0.0, 0.0], "opacity": 1.0, "pattern": pattern, "field": field },
        "appearance": [{ "kind": "fill", "fill": { "color": [1.0, 0.0, 0.0], "opacity": 1.0, "pattern": pattern, "field": field } }],
        "effects": [
            { "kind": "envelope", "mode": "free", "frame": { "a": 100.0, "b": 0.0, "c": 0.0, "d": 100.0, "e": 0.0, "f": 0.0 }, "rows": 1, "cols": 1,
              "pts": [{ "x": 0.0, "y": 0.0 }, { "x": 120.0, "y": 10.0 }, { "x": 0.0, "y": 100.0 }, { "x": 100.0, "y": 100.0 }], "group": "g" },
            { "kind": "puppet", "frame": id, "pins": [{ "x": 1.0, "y": 2.0, "tx": 3.0, "ty": 4.0 }], "stretch": true },
            { "kind": "repeat", "frame": id }
        ]
    })
}

#[test]
fn distort_puppet_and_repeat_survive_a_save() {
    let spec: PathSpec = serde_json::from_value(newer()).unwrap();
    assert_eq!(serde_json::to_value(&spec).unwrap(), newer());
    // Making the outline real takes the Distort and the Puppet Warp with the
    // roughen; the one that can't be drawn stays.
    assert_eq!(roughen_of(&spec), None);
    assert_eq!(shadow_of(&spec), None);
    let mut s = PathSpec { subpaths: square().subpaths, ..spec };
    s.effects.as_mut().unwrap().push(rough(5.0, 1.0, false, false));
    let baked = serde_json::to_value(bake_corners(&s).into_owned()).unwrap();
    let kept = newer()["effects"].as_array().unwrap()[2..].to_vec();
    assert_eq!(baked["effects"], serde_json::Value::Array(kept));
}

#[test]
fn what_cannot_be_drawn_still_moves_with_its_shape() {
    let spec: PathSpec = serde_json::from_value(newer()).unwrap();
    // A quarter turn, twice the size, then a move.
    let m = Affine { a: 0.0, b: 2.0, c: -2.0, d: 0.0, e: 30.0, f: 40.0 };
    let v = serde_json::to_value(affine(&spec, &m)).unwrap();
    let map = serde_json::to_value(m).unwrap();
    assert_eq!(v["fill"]["pattern"]["transform"], map);
    assert_eq!(v["appearance"][0]["fill"]["pattern"]["transform"], map);
    assert_eq!(v["fill"]["field"]["transform"], map);
    assert_eq!(v["fill"]["field"]["points"], newer()["fill"]["field"]["points"], "its points stay in field space");
    let env = &v["effects"][0];
    assert_eq!(env["frame"], serde_json::json!({ "a": 0.0, "b": 200.0, "c": -200.0, "d": 0.0, "e": 30.0, "f": 40.0 }));
    assert_eq!(env["pts"][1], serde_json::json!({ "x": 10.0, "y": 280.0 }));
    assert_eq!(env["group"], "g");
    let puppet = &v["effects"][1];
    assert_eq!(puppet["frame"], map);
    assert_eq!(puppet["pins"], newer()["effects"][1]["pins"], "pins are in the effect's own space");
    assert_eq!(v["effects"][2]["frame"], map);
}
