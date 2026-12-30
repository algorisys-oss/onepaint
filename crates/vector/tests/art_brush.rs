#![allow(clippy::unwrap_used)]
//! happypaint `art-brush.test.ts` (v0.265.0), and artwork against what
//! happypaint's own code makes (`onepaint-stroke`'s `golden/art_brush.json`).

use onepaint_stroke::appearance::{can_expand, expand_appearance, paints_of};
use onepaint_stroke::arrowheads::{HeadRole, PaintGroup, paint_groups};
use onepaint_stroke::art_brush::*;
use onepaint_stroke::art_presets::{art_preset, art_presets};
use onepaint_stroke::bezier::*;
use onepaint_vector::render::{render_tiles, spec_bounds};
use serde_json::{Value, json};
use std::sync::Arc;

fn line(pts: &[Pt], closed: bool) -> Subpath {
    Subpath { closed, anchors: pts.iter().map(|p| PathAnchor::corner(p[0], p[1])).collect() }
}

fn rect(x: f64, y: f64, w: f64, h: f64, color: [f32; 3]) -> PathSpec {
    let fill = Some(PathFill { color, opacity: 1.0, ..Default::default() });
    PathSpec { subpaths: vec![line(&[[x, y], [x + w, y], [x + w, y + h], [x, y + h]], true)], fill, ..Default::default() }
}

const BLACK: [f32; 3] = [0.0; 3];

/// A 20×10 bar in brush space (x 0..20, y −5..5).
fn bar(kind: ArtKind) -> StrokeArt {
    art_from_shapes(&[rect(0.0, -5.0, 20.0, 10.0, BLACK)], kind, "Bar", "b").unwrap()
}

fn stroke(art: StrokeArt, size: f64) -> PathStroke {
    PathStroke {
        kind: Some(StrokeKind::Plain),
        size,
        color: [1.0, 0.0, 0.0],
        opacity: 1.0,
        seed: Some(7),
        art: Some(Arc::new(art)),
        ..Default::default()
    }
}

fn shape(art: StrokeArt) -> PathSpec {
    PathSpec {
        id: Some("s".into()),
        subpaths: vec![line(&[[0.0, 0.0], [200.0, 0.0]], false)],
        stroke: Some(stroke(art, 10.0)),
        ..Default::default()
    }
}

fn along(pts: &[Pt], art: StrokeArt) -> Vec<PathSpec> {
    art_shapes(&[line(pts, false)], &stroke(art, 10.0))
}

fn pts(specs: &[PathSpec]) -> Vec<Pt> {
    specs.iter().flat_map(|s| &s.subpaths).flat_map(|s| flatten_subpath(s, 1.0)).collect()
}

/// `[x0, y0, x1, y1]` in hundredths.
fn ends(specs: &[PathSpec]) -> [i64; 4] {
    let p = pts(specs);
    let of = |i: usize, f: fn(f64, f64) -> f64, z: f64| (p.iter().map(|q| q[i]).fold(z, f) * 100.0).round() as i64;
    let (hi, lo) = (f64::INFINITY, f64::NEG_INFINITY);
    [of(0, f64::min, hi), of(1, f64::min, hi), of(0, f64::max, lo), of(1, f64::max, lo)]
}

#[test]
fn a_stored_brush_is_cleaned() {
    let one = json!([rect(0.0, 0.0, 1.0, 1.0, BLACK)]);
    assert_eq!(sanitize_art(&Value::Null), None);
    assert_eq!(sanitize_art(&json!({"kind": "weird", "shapes": one, "w": 1, "h": 1})), None);
    assert_eq!(sanitize_art(&json!({"kind": "art", "shapes": [], "w": 1, "h": 1})), None);
    assert_eq!(sanitize_art(&json!({"kind": "art", "shapes": one, "w": 0, "h": 1})), None);
    let a = sanitize_art(&json!({
        "id": "x", "name": "  Leaf ", "kind": "scatter", "shapes": one, "w": 1, "h": 1, "spacing": 99,
        "scatter": -3, "sizeJitter": 4, "turn": 900, "upright": "yes", "colorize": "tint",
    }))
    .unwrap();
    assert_eq!((a.name.as_str(), a.spacing, a.scatter, a.size_jitter, a.turn), ("Leaf", Some(10.0), None, Some(1.0), Some(180.0)));
    assert!(!a.upright && a.colorize == Some(Colorize::Tint));
    // Its shapes are plain: no brush of their own, no links, no ids.
    let mut inner = rect(0.0, 0.0, 1.0, 1.0, BLACK);
    inner.id = Some("no".into());
    inner.stroke = Some(PathStroke { kind: None, swatch: Some("s1".into()), ..stroke(bar(ArtKind::Art), 1.0) });
    let a = sanitize_art(&json!({"kind": "art", "shapes": [inner], "w": 1, "h": 1})).unwrap();
    let s = a.shapes[0].stroke.as_ref().unwrap();
    assert!(a.shapes[0].id.is_none() && s.is_plain() && s.art.is_none() && s.swatch.is_none());
    let other = StrokeArt { id: "c".into(), ..bar(ArtKind::Scatter) };
    let list = sanitize_art_list(Some(&json!([bar(ArtKind::Art), bar(ArtKind::Pattern), other, 5])));
    assert_eq!(list.iter().map(|b| (b.id.as_str(), b.kind)).collect::<Vec<_>>(), [("b", ArtKind::Art), ("c", ArtKind::Scatter)]);
}

/// A brush that doesn't read costs the shape its brush, nothing more.
#[test]
fn a_shape_with_a_broken_brush_still_opens() {
    let good = serde_json::to_value(shape(art_preset("builtin:leaves").unwrap())).unwrap();
    assert_eq!(serde_json::from_value::<PathSpec>(good.clone()).unwrap(), shape(art_preset("builtin:leaves").unwrap()));
    let mut bad = good;
    bad["stroke"]["art"]["w"] = json!("wide");
    let s: PathSpec = serde_json::from_value(bad).unwrap();
    assert!(s.stroke.as_ref().unwrap().art.is_none() && s.subpaths.len() == 1);
}

#[test]
fn shapes_move_to_brush_space() {
    let a = art_from_shapes(&[rect(100.0, 50.0, 40.0, 20.0, BLACK), rect(120.0, 60.0, 30.0, 20.0, [1.0; 3])], ArtKind::Art, "Two", "n");
    let a = a.unwrap();
    assert_eq!((a.w, a.h, ends(&a.shapes)), (50.0, 30.0, [0, -1500, 5000, 1500]));
    assert_eq!(a.shapes[1].fill.as_ref().unwrap().color, [1.0; 3]);
    let bare = PathSpec { subpaths: vec![line(&[[0.0, 0.0], [10.0, 0.0]], false)], ..Default::default() };
    let lined = PathSpec { stroke: Some(PathStroke { art: None, ..stroke(bar(ArtKind::Art), 4.0) }), ..bare.clone() };
    let a = art_from_shapes(&[lined], ArtKind::Pattern, "L", "n").unwrap();
    assert_eq!((a.w, a.h), (14.0, 4.0));
    assert_eq!(art_from_shapes(&[bare], ArtKind::Art, "x", "n"), None);
}

#[test]
fn art_is_stretched_once_and_bent() {
    let out = along(&[[0.0, 0.0], [200.0, 0.0]], bar(ArtKind::Art));
    assert_eq!((out.len(), ends(&out)), (1, [0, -500, 20000, 500]));
    let tri = PathSpec { subpaths: vec![line(&[[0.0, -5.0], [20.0, -5.0], [0.0, 5.0]], true)], ..rect(0.0, 0.0, 1.0, 1.0, BLACK) };
    let tri = art_from_shapes(&[tri], ArtKind::Art, "T", "t").unwrap();
    let at_end = |a: StrokeArt| -> Vec<i64> {
        pts(&along(&[[0.0, 0.0], [100.0, 0.0]], a)).iter().filter(|p| p[0] > 99.0).map(|p| p[1].round() as i64).collect()
    };
    assert_eq!((at_end(tri.clone()), at_end(StrokeArt { flip: true, ..tri })), (vec![-5], vec![5]));
}

#[test]
fn a_pattern_fits_whole_tiles_and_a_scatter_places_rigid_copies() {
    let out = along(&[[0.0, 0.0], [205.0, 0.0]], bar(ArtKind::Pattern));
    assert_eq!((out.len(), ends(&out[3..4])), (10, [6150, -500, 8200, 500]));
    let square = line(&[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]], true);
    assert_eq!(art_shapes(&[square], &stroke(bar(ArtKind::Pattern), 10.0)).len(), 20);
    let spaced = |v: f64| StrokeArt { spacing: Some(v), ..bar(ArtKind::Scatter) };
    let out = along(&[[0.0, 0.0], [100.0, 0.0]], spaced(2.5));
    assert_eq!((out.len(), ends(&out[1..2])), (3, [4000, -500, 6000, 500]));
    let down = [[0.0, 0.0], [0.0, 100.0]];
    assert_eq!(ends(&along(&down, StrokeArt { upright: true, ..spaced(5.0) })[..1]), [-1000, -500, 1000, 500]);
    assert_eq!(ends(&along(&down, spaced(5.0))[..1]), [-500, -1000, 500, 1000]);
    assert_eq!(along(&[[0.0, 0.0], [1e6, 0.0]], spaced(0.1)).len(), MAX_ART_COPIES);
}

#[test]
fn tints_run_from_the_stroke_colour_to_white() {
    let two = [rect(0.0, -5.0, 10.0, 10.0, BLACK), rect(10.0, -5.0, 10.0, 10.0, [1.0; 3])];
    let own = art_from_shapes(&two, ArtKind::Art, "C", "c").unwrap();
    let colours = |a| along(&[[0.0, 0.0], [100.0, 0.0]], a).iter().map(|p| p.fill.as_ref().unwrap().color).collect::<Vec<_>>();
    assert_eq!(colours(own.clone()), [BLACK, [1.0; 3]]);
    assert_eq!(colours(StrokeArt { colorize: Some(Colorize::Tint), ..own }), [[1.0, 0.0, 0.0], [1.0; 3]]);
}

#[test]
fn a_shape_draws_its_artwork_over_its_fill() {
    let is_art = |p: &PathSpec| matches!(p.head, HeadRole::Art { .. });
    let s = shape(bar(ArtKind::Pattern));
    assert!(paints_of(&s).len() == 10 && paints_of(&s).iter().all(|p| is_art(p) && p.stroke.is_none()));
    // A Brush (textured) stroke ignores it.
    let brushy = PathSpec { stroke: Some(PathStroke { kind: None, ..s.stroke.clone().unwrap() }), ..s.clone() };
    assert_eq!(paints_of(&brushy).len(), 1);
    let filled = PathSpec {
        subpaths: vec![line(&[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]], true)],
        stroke: Some(stroke(bar(ArtKind::Art), 10.0)),
        ..rect(0.0, 0.0, 1.0, 1.0, [0.0, 1.0, 0.0])
    };
    let p = paints_of(&filled).into_owned();
    assert!(p.len() == 2 && !is_art(&p[0]) && p[0].fill.as_ref().unwrap().color == [0.0, 1.0, 0.0] && is_art(&p[1]));
    // Bounds take in the scattered copies.
    let s = shape(StrokeArt { scatter: Some(4.0), spacing: Some(3.0), ..bar(ArtKind::Scatter) });
    let (b, drawn) = (spec_bounds(&s).unwrap(), ends(&paints_of(&s)));
    assert!(b[1] * 100.0 <= drawn[1] as f64 && (b[1] + b[3]) * 100.0 >= drawn[3] as f64);
    assert!(drawn[3] - drawn[1] > 2000, "they do scatter");
    let big = affine(&shape(bar(ArtKind::Art)), &Affine { a: 2.0, d: 2.0, ..Default::default() });
    assert_eq!(ends(&paints_of(&big)), [0, -1000, 40000, 1000]);
}

/// Two see-through strokes with brushes are two groups, not one.
#[test]
fn a_see_through_stroke_is_one_group() {
    let mut s = shape(bar(ArtKind::Pattern));
    s.stroke.as_mut().unwrap().opacity = 0.5;
    let extra = AppearanceEntry::Stroke { stroke: s.stroke.clone().unwrap(), hidden: false };
    let groups = |s: &PathSpec| {
        let parts = paints_of(s);
        let g = |g: &PaintGroup| if let PaintGroup::Group(g, o) = g { (g.len(), *o) } else { (0, 0.0) };
        paint_groups(&parts).iter().map(g).collect::<Vec<_>>()
    };
    assert_eq!(groups(&s), [(10, 0.5)]);
    assert_eq!(groups(&PathSpec { appearance: Some(vec![AppearanceEntry::Base, extra]), ..s }), [(10, 0.5); 2]);
}

/// Expand and Outline Stroke give real shapes that look the same; happypaint
/// loses the stroke's opacity, and outlines nothing when the artwork has
/// only fills.
#[test]
fn expand_and_outline_make_the_artwork_real() {
    let mut s = shape(bar(ArtKind::Pattern));
    s.stroke.as_mut().unwrap().opacity = 0.5;
    assert!(can_expand(&s));
    for out in [expand_appearance(&s), onepaint_vector::offset::outline_stroke_specs(&s)] {
        assert_eq!(out.len(), 10);
        assert!(out.iter().all(|p| p.fill.is_some() && p.stroke.is_none() && p.id.is_none() && p.opacity == Some(0.5)));
        assert!(out.iter().all(|p| p.head == HeadRole::None));
    }
}

/// A line hits as wide as the stroke, a width profile's too.
#[test]
fn a_brushed_line_is_hit_along_the_line() {
    let hit = |s: &PathSpec, y: f64| onepaint_vector::select::spec_hit(s, [100.0, y], 0.0);
    let mut s = shape(StrokeArt { spacing: Some(8.0), ..bar(ArtKind::Scatter) });
    assert!(hit(&s, 4.0) && !hit(&s, 8.0));
    s.stroke.as_mut().unwrap().widths = Some(vec![WidthPoint { t: 0.0, w: 2.0 }]);
    assert!(hit(&s, 8.0) && !hit(&s, 12.0));
}

/// Tiles are drawn one by one: a render of them all equals one big image.
#[test]
fn tiles_agree_with_a_whole_render() {
    let mut s = shape(art_preset("builtin:confetti").unwrap());
    s.subpaths = vec![line(&[[20.0, 60.0], [480.0, 200.0]], false)];
    for opacity in [1.0, 0.4] {
        s.stroke.as_mut().unwrap().opacity = opacity;
        let of = |tile: i32| render_tiles(std::slice::from_ref(&s), None, [0, 0, 512, 256], tile, None);
        let (small, big) = (of(64), of(512));
        assert!(small.len() > 5 && big.len() == 1);
        let mut same = 0;
        for ((tx, ty), px) in &small {
            for y in 0..64usize {
                let at = ((*ty as usize * 64 + y) * 512 + *tx as usize * 64) * 4;
                assert_eq!(px[y * 256..(y + 1) * 256], big[0].1[at..at + 256], "tile {tx},{ty} row {y}");
                same += 1;
            }
        }
        assert_eq!(same, small.len() * 64);
    }
}

#[test]
fn the_artwork_is_happypaints() {
    let gold: Value = serde_json::from_str(include_str!("../../stroke/tests/golden/art_brush.json")).unwrap();
    let presets: Vec<StrokeArt> = serde_json::from_value(gold["presets"].clone()).unwrap();
    assert_eq!(presets, art_presets());
    let near = |a: f64, b: f64, tol: f64| (a - b).abs() <= tol;
    let mut checked = 0;
    for c in gold["cases"].as_array().unwrap() {
        let name = format!("{} on {}", c["brush"], c["path"]);
        let subs: Vec<Subpath> = serde_json::from_value(c["subpaths"].clone()).unwrap();
        let s: PathStroke = serde_json::from_value(c["stroke"].clone()).unwrap();
        let out = art_shapes(&subs, &s);
        assert_eq!(out.len() as u64, c["n"].as_u64().unwrap(), "{name}");
        let kept = out.iter().enumerate().filter(|(i, _)| *i < 3 || *i == out.len() - 1).map(|(_, p)| p);
        let want = c["parts"].as_array().unwrap();
        for (i, (p, w)) in kept.zip(want).enumerate() {
            for (sub, ws) in p.subpaths.iter().zip(w["p"].as_array().unwrap()) {
                assert_eq!(sub.anchors.len(), ws.as_array().unwrap().len(), "{name} part {i}");
                for (a, wa) in sub.anchors.iter().zip(ws.as_array().unwrap()) {
                    let got = [a.x, a.y, a.in_handle()[0], a.in_handle()[1], a.out_handle()[0], a.out_handle()[1]];
                    for (g, w) in got.iter().zip(wa.as_array().unwrap()) {
                        assert!(near(*g, w.as_f64().unwrap(), 1e-4), "{name} part {i}: {got:?} is not {wa}");
                        checked += 1;
                    }
                }
            }
            let c = p.fill.as_ref().map(|f| f.color).or(p.stroke.as_ref().map(|s| s.color)).unwrap();
            assert!(c.iter().zip(w["c"].as_array().unwrap()).all(|(g, w)| near(f64::from(*g), w.as_f64().unwrap(), 1e-5)), "{name}");
            if let Some(size) = w["w"].as_f64() {
                assert!(near(p.stroke.as_ref().unwrap().size, size, 1e-4), "{name}");
            }
            if let Some(g) = w["g"].as_object() {
                let t = p.fill.as_ref().unwrap().gradient.as_ref().unwrap().transform;
                let got = [("a", t.a), ("b", t.b), ("c", t.c), ("d", t.d), ("e", t.e), ("f", t.f)];
                assert!(got.iter().all(|(k, v)| near(*v, g[*k].as_f64().unwrap(), 1e-4)), "{name}: {got:?}");
            }
        }
    }
    assert_eq!(checked, 4350);
}
