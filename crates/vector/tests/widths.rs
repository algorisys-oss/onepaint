#![allow(clippy::unwrap_used)]
//! happypaint `stroke-width.test.ts` (v0.248.0): variable-width plain strokes.

use onepaint_stroke::bezier::*;
use onepaint_vector::pathfinder::area;
use onepaint_vector::render::spec_bounds;
use onepaint_vector::select::spec_hit;
use onepaint_vector::widths::*;

fn wp(t: f64, w: f64) -> WidthPoint {
    WidthPoint { t, w }
}

fn line_with(widths: Option<Vec<WidthPoint>>, dash: Option<Vec<f64>>) -> PathSpec {
    PathSpec {
        subpaths: vec![Subpath { closed: false, anchors: vec![PathAnchor::corner(0.0, 0.0), PathAnchor::corner(200.0, 0.0)] }],
        stroke: Some(PathStroke {
            kind: Some(StrokeKind::Plain),
            size: 20.0,
            color: [0.0, 0.0, 1.0],
            opacity: 1.0,
            cap: Some(LineCap::Butt),
            widths,
            dash,
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn line(widths: &[(f64, f64)]) -> PathSpec {
    line_with(Some(widths.iter().map(|&(t, w)| wp(t, w)).collect()), None)
}

#[test]
fn eases_between_points_and_holds_past_the_ends() {
    let ws = [wp(0.2, 0.0), wp(0.8, 2.0)];
    assert_eq!(width_at(&ws, 0.0), 0.0);
    assert_eq!(width_at(&ws, 1.0), 2.0);
    assert!((width_at(&ws, 0.5) - 1.0).abs() < 1e-9);
    assert!(width_at(&ws, 0.35) < 0.5);
}

#[test]
fn clean_widths_sorts_clamps_dedupes_and_drops_an_even_profile() {
    let got = clean_widths(&[wp(0.9, 50.0), wp(-1.0, -2.0), wp(f64::NAN, 1.0), wp(0.9, 3.0)]);
    assert_eq!(got, Some(vec![wp(0.0, 0.0), wp(0.9, 20.0)]));
    assert_eq!(clean_widths(&[wp(0.0, 1.0), wp(1.0, 1.0)]), None);
}

#[test]
fn brush_strokes_ignore_widths() {
    let s = line(&[(0.0, 0.0)]);
    assert!(has_widths(s.stroke.as_ref()));
    let brush = PathStroke { kind: None, ..s.stroke.clone().unwrap() };
    assert!(!has_widths(Some(&brush)));
}

#[test]
fn an_even_profile_matches_the_plain_stroke_area() {
    let a = area(&width_outline(&line(&[(0.0, 1.0), (0.5, 1.0000001)])));
    assert!((a - 4000.0).abs() < 1.0, "{a}");
}

#[test]
fn a_taper_to_a_point_halves_the_area() {
    let a = area(&width_outline(&line(&[(0.0, 1.0), (1.0, 0.0)])));
    assert!((a - 2000.0).abs() < 20.0, "{a}");
}

#[test]
fn every_piece_is_wound_the_same_way() {
    let spec = PathSpec {
        subpaths: vec![Subpath {
            closed: false,
            anchors: vec![
                PathAnchor::corner(0.0, 0.0),
                PathAnchor { out_x: Some(50.0), out_y: Some(80.0), ..PathAnchor::corner(100.0, 0.0) },
                PathAnchor::corner(0.0, 80.0),
            ],
        }],
        stroke: Some(PathStroke {
            kind: Some(StrokeKind::Plain),
            size: 16.0,
            opacity: 1.0,
            join: Some(LineJoin::Miter),
            widths: WidthProfile::Bulge.widths(),
            ..Default::default()
        }),
        ..Default::default()
    };
    let rings = width_rings(&spec);
    assert!(rings.len() > 10);
    for r in rings {
        let n = r.len();
        let s2: f64 = (0..n).map(|i| (r[(i + n - 1) % n][0] - r[i][0]) * (r[(i + n - 1) % n][1] + r[i][1])).sum();
        assert!(s2 > 0.0);
    }
}

#[test]
fn width_rings_match_happypaint() {
    let spec = PathSpec {
        subpaths: vec![Subpath { closed: false, anchors: vec![PathAnchor::corner(0.0, 0.0), PathAnchor::corner(120.0, 40.0)] }],
        stroke: Some(PathStroke {
            kind: Some(StrokeKind::Plain),
            size: 10.0,
            opacity: 1.0,
            widths: Some(vec![wp(0.0, 0.0), wp(1.0, 2.0)]),
            ..Default::default()
        }),
        ..Default::default()
    };
    let rings = width_rings(&spec);
    assert_eq!(rings.len(), 380);
    let want = [
        [2.839656883162773, 0.9291860351561392],
        [3.788388869983924, 1.2320875981151438],
        [3.779527559055118, 1.2598425196850394],
        [3.7699636548562254, 1.2873632434982394],
        [2.8292371276239017, 0.9604453017727523],
        [2.8346456692913384, 0.9448818897637795],
    ];
    assert_eq!(rings[3].len(), want.len());
    for (g, w) in rings[3].iter().zip(want) {
        assert!((g[0] - w[0]).abs() < 1e-9 && (g[1] - w[1]).abs() < 1e-9, "{g:?} vs {w:?}");
    }
}

#[test]
fn dashes_are_followed() {
    let a = area(&width_outline(&line_with(Some(vec![wp(0.0, 1.0), wp(1.0, 1.0000001)]), Some(vec![20.0, 20.0]))));
    assert!((a - 2000.0).abs() < 10.0, "{a}");
}

#[test]
fn hit_testing_follows_the_width() {
    let s = line(&[(0.0, 0.0), (1.0, 4.0)]);
    assert!(!spec_hit(&s, [5.0, 8.0], 0.0));
    assert!(spec_hit(&s, [195.0, 30.0], 0.0));
}

#[test]
fn bounds_grow_to_the_widest_point() {
    let s = line(&[(0.0, 1.0), (1.0, 3.0)]);
    assert_eq!(max_width_mul(s.stroke.as_ref()), 3.0);
    assert!((bounds(std::slice::from_ref(&s)).unwrap()[3] - 60.0).abs() < 1e-6);
    assert!(spec_bounds(&s).unwrap()[3] >= 60.0);
}

#[test]
fn outline_stroke_and_svg_give_the_filled_outline() {
    let s = line(&[(0.0, 0.0), (1.0, 1.0)]);
    let o = onepaint_vector::offset::outline_stroke_specs(&s);
    assert_eq!(o.len(), 1);
    assert_eq!(o[0].fill.as_ref().unwrap().color, [0.0, 0.0, 1.0]);
    let svg = onepaint_vector::svg_export::path_element(&s, None);
    assert!(svg.contains(r##"fill="#0000ff""##), "{svg}");
    assert!(!svg.contains("stroke-width"));
    assert!(width_stroke_as_fill(&line_with(None, None)).is_none());
    let lens = width_stroke_as_fill(&line(&[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)])).unwrap();
    assert_eq!(lens.subpaths.len(), 1);
    assert!(lens.subpaths[0].anchors.len() > 10);
    let a = area(&width_outline(&line(&[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)])));
    assert!((a - 2000.0).abs() < 25.0, "{a}");
}

#[test]
fn locate_and_point_along_agree() {
    let s = line_with(None, None);
    let spot = locate_on_stroke(&s, [50.0, 7.0]).unwrap();
    assert!((spot.t - 0.25).abs() < 1e-9 && (spot.dist - 7.0).abs() < 1e-9);
    assert!((point_along(&s, 0, 0.25).unwrap().0[0] - 50.0).abs() < 1e-9);
}

#[test]
fn set_and_remove_points_and_an_even_result_drops_the_profile() {
    let base = line_with(None, None).stroke.unwrap();
    let st = set_width_point(&base, 0.5, 2.0, 1e-6);
    assert_eq!(st.widths, Some(vec![wp(0.0, 1.0), wp(0.5, 2.0), wp(1.0, 1.0)]));
    let st = set_width_point(&st, 0.5, 3.0, 1e-6);
    assert_eq!(st.widths.as_ref().unwrap()[1], wp(0.5, 3.0));
    let st = remove_width_point(&st, 1);
    assert!(st.widths.is_none());
}

#[test]
fn widths_read_and_write_happypaints_json() {
    let s: PathStroke =
        serde_json::from_value(serde_json::json!({ "kind": "plain", "size": 3, "color": [0, 0, 0], "opacity": 1, "widths": [{ "t": 0, "w": 1 }, { "t": 0.5, "w": 2.5 }, "junk"] }))
            .unwrap();
    assert_eq!(s.widths, Some(vec![wp(0.0, 1.0), wp(0.5, 2.5)]));
    assert_eq!(serde_json::to_value(&s).unwrap()["widths"], serde_json::json!([{ "t": 0.0, "w": 1.0 }, { "t": 0.5, "w": 2.5 }]));
}
