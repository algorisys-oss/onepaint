#![allow(clippy::unwrap_used)]
//! happypaint `appearance.test.ts` (v0.250.0): several fills and strokes on
//! one shape.

use onepaint_stroke::appearance::*;
use onepaint_stroke::bezier::*;
use onepaint_vector::render::spec_bounds;
use onepaint_vector::select::spec_hit;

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
        stroke: Some(plain(2.0, [0.0, 0.0, 0.0])),
        id: Some("sq".into()),
        ..Default::default()
    }
}

fn plain(size: f64, color: [f32; 3]) -> PathStroke {
    PathStroke { kind: Some(StrokeKind::Plain), size, color, opacity: 1.0, ..Default::default() }
}

fn fill(color: [f32; 3], opacity: f32) -> AppearanceEntry {
    AppearanceEntry::Fill { fill: PathFill { color, opacity, ..Default::default() }, hidden: false }
}

fn stroke(size: f64, color: [f32; 3]) -> AppearanceEntry {
    AppearanceEntry::Stroke { stroke: plain(size, color), hidden: false }
}

fn stacked(list: Vec<AppearanceEntry>) -> PathSpec {
    PathSpec { appearance: Some(list), ..square() }
}

#[test]
fn a_shape_without_a_stack_is_its_own_single_part() {
    let s = square();
    let parts = paints_of(&s);
    assert!(matches!(parts, std::borrow::Cow::Borrowed(_)));
    assert_eq!(parts.len(), 1);
}

#[test]
fn without_a_base_entry_the_own_paint_goes_on_top() {
    let parts = paints_of(&stacked(vec![stroke(20.0, [0.0, 0.0, 1.0])])).into_owned();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].stroke.as_ref().unwrap().size, 20.0);
    assert!(parts[0].fill.is_none());
    assert_eq!(parts[1].fill.as_ref().unwrap().color, [1.0, 0.0, 0.0]);
    assert_eq!(parts[1].stroke.as_ref().unwrap().size, 2.0);
    assert!(parts.iter().all(|p| p.appearance.is_none()));
}

#[test]
fn base_places_the_own_paint_and_hidden_entries_are_left_out() {
    let hidden = AppearanceEntry::Stroke { stroke: plain(8.0, [0.0, 0.0, 1.0]), hidden: true };
    let parts = paints_of(&stacked(vec![AppearanceEntry::Base, fill([0.0, 1.0, 0.0], 0.5), hidden])).into_owned();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].stroke.as_ref().unwrap().size, 2.0);
    assert_eq!(parts[1].fill.as_ref().unwrap().color, [0.0, 1.0, 0.0]);
    assert!(parts[1].stroke.is_none());
}

#[test]
fn stack_of_lists_base_on_top_when_missing() {
    assert_eq!(stack_of(&square()), vec![AppearanceEntry::Base]);
    assert_eq!(stack_of(&stacked(vec![fill([0.0; 3], 1.0)])), vec![fill([0.0; 3], 1.0), AppearanceEntry::Base]);
}

#[test]
fn with_appearance_drops_a_base_only_list_and_plains_strokes() {
    assert!(with_appearance(&stacked(vec![fill([0.0; 3], 1.0)]), &[AppearanceEntry::Base]).appearance.is_none());
    let mut brushy = PathStroke { kind: None, brush_id: "ink".into(), size: 4.0, opacity: 1.0, ..Default::default() };
    brushy.extra.insert("swatch".into(), "sw".into());
    let out = with_appearance(&square(), &[AppearanceEntry::Stroke { stroke: brushy, hidden: false }]);
    let Some(AppearanceEntry::Stroke { stroke, .. }) = out.appearance.as_ref().and_then(|l| l.first()) else { panic!() };
    assert!(stroke.is_plain());
    assert!(!stroke.extra.contains_key("swatch"));
}

#[test]
fn bounds_reach_the_widest_stroke_in_the_stack() {
    let b = spec_bounds(&stacked(vec![stroke(40.0, [0.0, 0.0, 1.0])])).unwrap();
    assert!((b[0] + 21.0).abs() < 1e-6, "{b:?}");
    assert!((b[2] - 142.0).abs() < 1e-6, "{b:?}");
}

#[test]
fn hit_testing_counts_the_stacks_wide_stroke() {
    assert!(!spec_hit(&square(), [-15.0, 50.0], 0.0));
    assert!(spec_hit(&stacked(vec![stroke(40.0, [0.0, 0.0, 1.0])]), [-15.0, 50.0], 0.0));
}

#[test]
fn a_transform_scales_the_stacks_strokes() {
    let s = stacked(vec![stroke(10.0, [0.0, 0.0, 1.0])]);
    let t = affine(&s, &Affine { a: 2.0, b: 0.0, c: 0.0, d: 2.0, e: 5.0, f: 0.0 });
    let Some(AppearanceEntry::Stroke { stroke, .. }) = t.appearance.as_ref().and_then(|l| l.first()) else { panic!() };
    assert_eq!(stroke.size, 20.0);
    assert_eq!(t.stroke.unwrap().size, 4.0);
}

#[test]
fn svg_writes_one_element_per_paint_in_a_group() {
    let svg = onepaint_vector::svg_export::path_element(&stacked(vec![stroke(20.0, [0.0, 0.0, 1.0])]), None);
    assert!(svg.starts_with("<g>") && svg.ends_with("</g>"), "{svg}");
    assert_eq!(svg.matches("<path ").count(), 2);
    assert!(svg.find("#0000ff").unwrap() < svg.find("#ff0000").unwrap(), "{svg}");
    assert!(onepaint_vector::svg_export::path_element(&square(), None).starts_with("<path"));
}

#[test]
fn outline_stroke_outlines_every_stroke_in_order() {
    let specs = onepaint_vector::offset::outline_stroke_specs(&stacked(vec![stroke(20.0, [0.0, 0.0, 1.0])]));
    assert_eq!(specs.len(), 3);
    assert!(specs.iter().all(|s| s.stroke.is_none() && s.appearance.is_none()));
    let colours: Vec<[f32; 3]> = specs.iter().map(|s| s.fill.as_ref().unwrap().color).collect();
    assert_eq!(colours, vec![[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0]]);
}

#[test]
fn expand_appearance_keeps_the_id_on_the_own_paint() {
    let parts = expand_appearance(&stacked(vec![stroke(20.0, [0.0, 0.0, 1.0]), AppearanceEntry::Base, fill([0.0, 1.0, 0.0], 1.0)]));
    assert_eq!(parts.len(), 3);
    let ids: Vec<Option<&str>> = parts.iter().map(|p| p.id.as_deref()).collect();
    assert_eq!(ids, vec![None, Some("sq"), None]);
    assert!(parts.iter().all(|p| p.appearance.is_none()));
}

#[test]
fn the_stack_reads_and_writes_happypaints_json() {
    let json = serde_json::json!([{ "kind": "base" }, { "kind": "fill", "fill": { "color": [0, 1, 0], "opacity": 1 }, "hidden": true },
                                  { "kind": "mystery" }]);
    let spec: PathSpec = serde_json::from_value(serde_json::json!({ "subpaths": [], "appearance": json })).unwrap();
    assert_eq!(spec.appearance.as_ref().unwrap().len(), 2, "an entry that doesn't read is dropped");
    let back = serde_json::to_value(&spec).unwrap();
    assert_eq!(back["appearance"][1]["kind"], "fill");
    assert_eq!(back["appearance"][1]["hidden"], true);
}
