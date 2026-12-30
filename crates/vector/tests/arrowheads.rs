#![allow(clippy::unwrap_used)]
//! Ported from happypaint `arrowheads.test.ts` (v0.253.13, v0.255.0).

use onepaint_stroke::appearance::{any_heads, expand_appearance, paints_of};
use onepaint_stroke::arrowheads::*;
use onepaint_stroke::bezier::*;
use onepaint_vector::offset::outline_stroke_specs;
use onepaint_vector::render::{render_tiles, spec_bounds};
use onepaint_vector::svg_export::path_element;
use onepaint_vector::svg_import::import_svg;

fn stroke(size: f64) -> PathStroke {
    PathStroke { kind: Some(StrokeKind::Plain), size, color: [0.0, 0.0, 1.0], opacity: 1.0, ..Default::default() }
}

fn ended(size: f64, h: ArrowHead) -> PathStroke {
    PathStroke { end_head: Some(h), ..stroke(size) }
}

fn line_to(s: PathStroke, x: f64) -> PathSpec {
    let anchors = vec![PathAnchor::corner(0.0, 0.0), PathAnchor::corner(x, 0.0)];
    PathSpec { subpaths: vec![Subpath { closed: false, anchors }], stroke: Some(s), ..Default::default() }
}

fn line(s: PathStroke) -> PathSpec {
    line_to(s, 200.0)
}

fn tri() -> ArrowHead {
    ArrowHead::new(ArrowHeadKind::Triangle)
}

fn span(p: &PathSpec) -> (f64, f64) {
    let xs = p.subpaths[0].anchors.iter().map(|a| a.x);
    (xs.clone().fold(f64::INFINITY, f64::min), xs.fold(f64::NEG_INFINITY, f64::max))
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} vs {b}");
}

#[test]
fn no_heads_means_the_shape_as_before() {
    let s = line(stroke(4.0));
    assert!(!any_heads(&s) && matches!(paints_of(&s), std::borrow::Cow::Borrowed(_)));
    // Plain strokes with a width only.
    assert!(!has_heads(Some(&PathStroke { kind: None, ..ended(4.0, tri()) })));
    assert!(!has_heads(Some(&ended(0.0, tri()))));
    let read: PathStroke =
        serde_json::from_str(r#"{"kind":"plain","size":4,"color":[0,0,0],"opacity":1,"endHead":{"kind":"nope"}}"#).unwrap();
    assert!(!has_heads(Some(&read)));
    let json = serde_json::to_value(ended(4.0, tri())).unwrap();
    assert_eq!(json["endHead"], serde_json::json!({"kind": "triangle"}));
}

#[test]
fn the_line_stops_inside_the_head_and_the_tip_is_its_end() {
    let p = paints_of(&line(ended(4.0, tri()))).into_owned();
    assert_eq!(p.len(), 2);
    assert!(p[0].stroke.as_ref().unwrap().end_head.is_none() && p[1].head == HeadRole::OfLine);
    assert_eq!(p[1].fill.as_ref().unwrap().color, [0.0, 0.0, 1.0]);
    let (a, b) = span(&p[1]);
    near(b, 200.0);
    near(a, 184.0);
    assert_eq!(span(&p[0]).0, 0.0);
    near(span(&p[0]).1, 186.0);
    // A start head points out of the start; scale 2 doubles it.
    let s = PathStroke { start_head: Some(ArrowHead { scale: Some(2.0), ..tri() }), ..stroke(4.0) };
    let p = paints_of(&line(s)).into_owned();
    near(span(&p[1]).0, 0.0);
    near(span(&p[1]).1, 32.0);
    near(span(&p[0]).0, 30.0);
}

#[test]
fn offset_and_flip() {
    let out = line(ended(4.0, ArrowHead { offset: Some(30.0), ..tri() }));
    let p = paints_of(&out).into_owned();
    near(span(&p[1]).0, 214.0);
    near(span(&p[1]).1, 230.0);
    near(span(&p[0]).1, 200.0);
    let b = spec_bounds(&out).unwrap();
    assert!(b[0] + b[2] >= 230.0);
    let p = paints_of(&line(ended(4.0, ArrowHead { offset: Some(-10.0), ..tri() }))).into_owned();
    near(span(&p[1]).1, 190.0);
    near(span(&p[0]).1, 176.0);
    // Flipped: its point is at the back, its base at the end.
    let p = paints_of(&line(ended(4.0, ArrowHead { flip: Some(true), ..tri() }))).into_owned();
    let on_axis: Vec<f64> = p[1].subpaths[0].anchors.iter().filter(|a| a.y.abs() < 1e-9).map(|a| a.x).collect();
    assert_eq!(on_axis.len(), 1);
    near(on_axis[0], 184.0);
    near(span(&p[0]).1, 198.0);
    let dot = ArrowHead::new(ArrowHeadKind::Dot);
    assert_eq!(
        paints_of(&line(ended(4.0, ArrowHead { flip: Some(true), ..dot })))[1].subpaths,
        paints_of(&line(ended(4.0, dot)))[1].subpaths
    );
}

#[test]
fn every_kind_is_closed_and_behind_its_tip() {
    for kind in ArrowHeadKind::ALL {
        let (subs, trim) = head_shape(kind, 4.0, 4.0);
        assert!(!subs.is_empty() && (0.0..=16.0).contains(&trim), "{kind:?} {trim}");
        for s in &subs {
            assert!(s.closed && flatten_subpath(s, 1.0).iter().all(|p| p[0] <= 1e-9), "{kind:?}");
        }
    }
}

#[test]
fn cuts_keep_the_curve_and_the_middle_anchors() {
    let a = PathAnchor { out_x: Some(100.0), out_y: Some(0.0), ..PathAnchor::corner(0.0, 0.0) };
    let b = PathAnchor { in_x: Some(0.0), in_y: Some(-100.0), ..PathAnchor::corner(200.0, 100.0) };
    let whole = segment_controls(&a, &b);
    let cut = trim_subpath(&Subpath { closed: false, anchors: vec![a, b] }, 30.0, 50.0).unwrap();
    assert_eq!(cut.anchors.len(), 2);
    let part = segment_controls(&cut.anchors[0], &cut.anchors[1]);
    for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
        let q = cubic_at(&part, t);
        let off = (0..=2000)
            .map(|k| cubic_at(&whole, f64::from(k) / 2000.0))
            .map(|c| (c[0] - q[0]).hypot(c[1] - q[1]))
            .fold(f64::INFINITY, f64::min);
        assert!(off < 0.2, "{t}: {off}");
    }
    assert!(cut.anchors[0].x.hypot(cut.anchors[0].y) > 28.0);
    let corner = |x, y| PathAnchor::corner(x, y);
    let l = Subpath { closed: false, anchors: vec![corner(0.0, 0.0), corner(100.0, 0.0), corner(100.0, 100.0)] };
    let pts = |s: Subpath| s.anchors.iter().map(|a| [a.x, a.y]).collect::<Vec<_>>();
    assert_eq!(pts(trim_subpath(&l, 10.0, 120.0).unwrap()), [[10.0, 0.0], [80.0, 0.0]]);
    assert_eq!(pts(trim_subpath(&l, 10.0, 10.0).unwrap()), [[10.0, 0.0], [100.0, 0.0], [100.0, 90.0]]);
    assert!(trim_subpath(&l, 100.0, 100.0).is_none());
}

#[test]
fn short_lines_closed_shapes_and_stacks() {
    let p = paints_of(&line_to(PathStroke { start_head: Some(tri()), ..ended(4.0, tri()) }, 20.0)).into_owned();
    assert_eq!((p.len(), p[0].head, p[0].subpaths.len()), (1, HeadRole::Alone, 2));
    let mut sq = line(ended(2.0, ArrowHead::new(ArrowHeadKind::Dot)));
    sq.subpaths[0].closed = true;
    sq.subpaths[0].anchors.push(PathAnchor::corner(50.0, 50.0));
    sq.fill = Some(PathFill { color: [1.0, 0.0, 0.0], opacity: 1.0, ..Default::default() });
    let p = paints_of(&sq).into_owned();
    assert!(p.len() == 2 && p[0].fill == sq.fill && p[1].subpaths == sq.subpaths);
    let entry = AppearanceEntry::Stroke { stroke: ended(8.0, ArrowHead::new(ArrowHeadKind::Bar)), hidden: false };
    let p = paints_of(&PathSpec { appearance: Some(vec![entry, AppearanceEntry::Base]), ..line(stroke(2.0)) }).into_owned();
    assert_eq!((p.len(), p.iter().filter(|p| p.head != HeadRole::None).count()), (3, 1));
}

#[test]
fn svg_outline_and_expand_keep_the_heads() {
    let svg = path_element(&line(ended(4.0, tri())), None);
    assert!(svg.starts_with("<g>") && svg.contains("stroke=\"#0000ff\"") && svg.contains("fill=\"#0000ff\""), "{svg}");
    assert!(svg.contains("fill-rule=\"nonzero\"") && !svg.contains("200 0\""), "{svg}");
    let spec = PathSpec { id: Some("l".into()), ..line(ended(4.0, ArrowHead::new(ArrowHeadKind::Arrow))) };
    let out = outline_stroke_specs(&spec);
    assert!(out.len() == 2 && out.iter().all(|s| s.fill.is_some() && s.stroke.is_none() && s.id.is_none()));
    let ex = expand_appearance(&spec);
    assert!(ex.len() == 2 && ex.iter().all(|s| s.id.is_none() && s.head == HeadRole::None));
    let big = spec_bounds(&line(ended(4.0, ArrowHead { scale: Some(3.0), ..tri() }))).unwrap();
    assert!(big[1] <= -18.0 && big[1] + big[3] >= 18.0);
}

#[test]
fn a_translucent_line_and_its_head_show_no_overlap() {
    let mut spec = line(PathStroke { opacity: 0.5, ..ended(10.0, ArrowHead::new(ArrowHeadKind::Dot)) });
    let parts = paints_of(&spec).into_owned();
    let groups = paint_groups(&parts);
    let [PaintGroup::Group(pair, o)] = &groups[..] else { panic!("{groups:?}") };
    assert_eq!((*o, pair[0].stroke.as_ref().unwrap().opacity, pair[1].fill.as_ref().unwrap().opacity), (0.5, 1.0, 1.0));
    let svg = path_element(&spec, None);
    assert!(svg.contains("<g opacity=\"0.5\">") && !svg.contains("stroke-opacity"), "{svg}");
    // The same in pixels: nothing is darker than half.
    spec.subpaths[0].anchors.iter_mut().for_each(|a| (a.x, a.y) = (a.x + 20.0, 50.0));
    let tiles = render_tiles(std::slice::from_ref(&spec), None, [0, 0, 256, 256], 256, None);
    let max = tiles.iter().flat_map(|t| t.1.chunks(4)).map(|p| p[3]).max();
    assert!((126..=129).contains(&max.unwrap()), "{max:?}");
}

#[test]
fn svg_markers_become_heads() {
    let heads = |marker: &str, attrs: &str| {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><defs><marker id="m" {marker}</marker></defs><g marker-end="url(#m)"><path d="M0 0L50 0" stroke="black" stroke-width="2" {attrs}/></g></svg>"#
        );
        let mut n = 0;
        let mut fresh = || {
            n += 1;
            n.to_string()
        };
        let s = import_svg(&svg, &mut fresh).unwrap().specs[0].stroke.clone().unwrap();
        (s.start_head, s.end_head)
    };
    let tri_m = r#"markerWidth="4" orient="auto"><path d="M0 0L10 5L0 10z"/>"#;
    assert_eq!(heads(tri_m, ""), (None, Some(tri())), "inherited");
    assert_eq!(heads(tri_m, "marker-end=\"none\"").1, None);
    assert_eq!(heads(tri_m, "marker-start=\"url(#m)\"").0, Some(ArrowHead { flip: Some(true), ..tri() }));
    let kind = |m: &str| heads(m, "").1.unwrap().kind;
    assert_eq!(kind(r#"><circle r="2"/>"#), ArrowHeadKind::Dot);
    assert_eq!(kind(r#"><circle r="2" fill="none"/>"#), ArrowHeadKind::Circle);
    assert_eq!(kind(r#"><path d="M0 0L10 5L0 10" fill="none"/>"#), ArrowHeadKind::Arrow);
    assert_eq!(kind(r#"><polygon points="0,5 5,0 10,5 5,10"/>"#), ArrowHeadKind::Diamond);
    assert_eq!(kind(r#"><polygon points="0,0 10,5 0,10 3,5"/>"#), ArrowHeadKind::Triangle);
    assert_eq!(kind(r#"><rect width="1" height="8"/>"#), ArrowHeadKind::Bar);
    assert_eq!(heads(r#"markerWidth="8"><circle r="2"/>"#, "").1.unwrap().scale, Some(2.0));
}

/// Scaling a shape scales how far its heads sit off, with the line.
#[test]
fn scaling_scales_the_offset() {
    let head = ArrowHead { kind: ArrowHeadKind::Triangle, offset: Some(10.0), ..Default::default() };
    let stroke = PathStroke { kind: Some(StrokeKind::Plain), size: 4.0, end_head: Some(head), ..Default::default() };
    let spec = PathSpec { stroke: Some(stroke), ..Default::default() };
    let st = affine(&spec, &Affine { a: 3.0, d: 3.0, ..Default::default() }).stroke.unwrap();
    assert_eq!((st.size, st.end_head.unwrap().offset), (12.0, Some(30.0)));
}
