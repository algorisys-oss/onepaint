//! Global swatches (happypaint v0.245.0 `global-swatches.test.ts`).

use onepaint_stroke::bezier::{Gradient, PathAnchor, PathFill, PathSpec, PathStroke, StrokeKind, Subpath};
use onepaint_vector::swatches::*;
use serde_json::json;

const RED: Rgb = [1.0, 0.0, 0.0];
const BLUE: Rgb = [0.0, 0.0, 1.0];
const GREY: Rgb = [0.5, 0.5, 0.5];

fn stroke(color: Rgb, swatch: Option<&str>) -> PathStroke {
    PathStroke {
        kind: Some(StrokeKind::Plain),
        brush_id: "x".into(),
        size: 2.0,
        color,
        opacity: 1.0,
        swatch: swatch.map(Into::into),
        ..Default::default()
    }
}
fn fill(color: Rgb, swatch: Option<&str>) -> PathFill {
    PathFill { color, opacity: 1.0, swatch: swatch.map(Into::into), ..Default::default() }
}
fn shape(f: Option<(Rgb, Option<&str>)>, s: Option<(Rgb, Option<&str>)>) -> PathSpec {
    PathSpec {
        subpaths: vec![Subpath {
            anchors: vec![PathAnchor::corner(0.0, 0.0), PathAnchor::corner(10.0, 0.0), PathAnchor::corner(10.0, 10.0)],
            closed: true,
        }],
        fill: f.map(|(c, l)| fill(c, l)),
        stroke: s.map(|(c, l)| stroke(c, l)),
        ..Default::default()
    }
}
fn sw() -> GlobalSwatch {
    GlobalSwatch { id: "S".into(), name: "Brand red".into(), color: RED }
}

#[test]
fn sanitize_keeps_well_formed_entries() {
    let raw = json!([
        { "id": "a", "name": " Red ", "color": [1, 0, 0] },
        { "id": "a", "name": "dupe", "color": [0, 0, 0] },
        { "id": "", "name": "no id", "color": [0, 0, 0] },
        { "id": "b", "color": [2, -1, 0.5] },
        { "id": "c", "name": "bad", "color": [0, "x", 0] },
        null
    ]);
    assert_eq!(
        sanitize_swatches(Some(&raw)),
        vec![
            GlobalSwatch { id: "a".into(), name: "Red".into(), color: [1.0, 0.0, 0.0] },
            GlobalSwatch { id: "b".into(), name: "Swatch".into(), color: [1.0, 0.0, 0.5] },
        ]
    );
    assert!(sanitize_swatches(Some(&json!("nope"))).is_empty());
}

#[test]
fn apply_paints_and_links_the_fill() {
    let mut s = shape(Some((BLUE, None)), None);
    s.fill.as_mut().unwrap().opacity = 0.5;
    let a = apply_swatch(&s, SwatchPart::Fill, &sw()).unwrap();
    assert_eq!(a.fill, Some(PathFill { opacity: 0.5, ..fill(RED, Some("S")) }));
    let b = apply_swatch(&shape(None, Some((BLUE, None))), SwatchPart::Fill, &sw()).unwrap();
    assert_eq!(b.fill, Some(fill(RED, Some("S"))));
}

#[test]
fn apply_paints_the_stroke_and_no_stroke_stays_none() {
    let a = apply_swatch(&shape(Some((BLUE, None)), Some((BLUE, None))), SwatchPart::Stroke, &sw()).unwrap();
    assert_eq!(a.stroke, Some(stroke(RED, Some("S"))));
    assert_eq!(a.fill, Some(fill(BLUE, None)));
    assert!(apply_swatch(&shape(Some((BLUE, None)), None), SwatchPart::Stroke, &sw()).is_none());
}

#[test]
fn a_gradient_fill_becomes_solid_and_applying_twice_is_nothing() {
    let mut g = shape(Some((BLUE, None)), None);
    g.fill.as_mut().unwrap().gradient = Some(Gradient::default());
    assert_eq!(apply_swatch(&g, SwatchPart::Fill, &sw()).unwrap().fill, Some(fill(RED, Some("S"))));
    let a = apply_swatch(&shape(Some((BLUE, None)), None), SwatchPart::Fill, &sw()).unwrap();
    assert!(apply_swatch(&a, SwatchPart::Fill, &sw()).is_none());
}

#[test]
fn linked_only_while_the_colour_matches() {
    let lib = [sw()];
    assert_eq!(linked_swatch(&shape(Some((RED, Some("S"))), None), SwatchPart::Fill, &lib).map(|s| s.id.as_str()), Some("S"));
    assert!(linked_swatch(&shape(Some((BLUE, Some("S"))), None), SwatchPart::Fill, &lib).is_none());
    assert!(linked_swatch(&shape(Some((RED, Some("gone"))), None), SwatchPart::Fill, &lib).is_none());
    assert!(linked_swatch(&shape(None, Some((RED, Some("S")))), SwatchPart::Stroke, &lib).is_some());
}

#[test]
fn recolor_follows_links_and_leaves_the_rest() {
    let specs = [
        shape(Some((RED, Some("S"))), Some((RED, Some("S")))),
        shape(Some((RED, None)), None),
        shape(Some((GREY, None)), Some((RED, Some("S")))),
    ];
    let out = recolor_linked(&specs, "S", RED, Some(BLUE)).unwrap();
    assert_eq!(out[0].fill, Some(fill(BLUE, Some("S"))));
    assert_eq!(out[0].stroke.as_ref().unwrap().color, BLUE);
    assert_eq!(out[1], specs[1]);
    assert_eq!(out[2].fill.as_ref().unwrap().color, GREY);
    assert_eq!(out[2].stroke, Some(stroke(BLUE, Some("S"))));
}

#[test]
fn a_drifted_part_loses_its_link() {
    let out = recolor_linked(&[shape(Some((GREY, Some("S"))), None)], "S", RED, Some(BLUE)).unwrap();
    assert_eq!(out[0].fill, Some(fill(GREY, None)));
}

#[test]
fn delete_unlinks_and_keeps_colours() {
    let out = recolor_linked(&[shape(Some((RED, Some("S"))), Some((RED, Some("S"))))], "S", RED, None).unwrap();
    assert_eq!(out[0].fill, Some(fill(RED, None)));
    assert_eq!(out[0].stroke, Some(stroke(RED, None)));
}

#[test]
fn nothing_linked_is_none() {
    assert!(recolor_linked(&[shape(Some((RED, None)), None), shape(Some((RED, Some("other"))), None)], "S", RED, Some(BLUE)).is_none());
}

#[test]
fn twenty_thousand_shapes_recolour_quickly() {
    let specs: Vec<PathSpec> = (0..20000).map(|i| shape(Some((RED, (i % 2 == 1).then_some("S"))), Some((RED, Some("S"))))).collect();
    let mut best = f64::INFINITY;
    for _ in 0..3 {
        let t0 = std::time::Instant::now();
        assert!(recolor_linked(&specs, "S", RED, Some(BLUE)).is_some());
        best = best.min(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let budget = if cfg!(debug_assertions) { 300.0 } else { 30.0 };
    assert!(best < budget, "{best} ms");
}

#[test]
fn unlink_drops_only_the_link() {
    assert_eq!(unlink_part(&shape(Some((RED, Some("S"))), None), SwatchPart::Fill).unwrap().fill, Some(fill(RED, None)));
    assert!(unlink_part(&shape(Some((RED, None)), None), SwatchPart::Fill).is_none());
}

#[test]
fn usage_counts_live_links() {
    let blue = GlobalSwatch { id: "B".into(), name: "Blue".into(), color: BLUE };
    let layer = vec![
        shape(Some((RED, Some("S"))), Some((BLUE, Some("B")))),
        shape(Some((RED, Some("S"))), None),
        shape(Some((GREY, Some("S"))), None),
    ];
    let n = swatch_usage([layer.as_slice(), &[]], &[sw(), blue]);
    assert_eq!(n.get("S"), Some(&2));
    assert_eq!(n.get("B"), Some(&1));
}

#[test]
fn next_name_skips_taken_names() {
    assert_eq!(next_swatch_name(&[]), "Swatch 1");
    assert_eq!(next_swatch_name(&[GlobalSwatch { name: "Swatch 2".into(), ..sw() }]), "Swatch 3");
    let two = [GlobalSwatch { name: "Swatch 2".into(), ..sw() }, GlobalSwatch { id: "T".into(), name: "Swatch 3".into(), ..sw() }];
    assert_eq!(next_swatch_name(&two), "Swatch 4");
}
