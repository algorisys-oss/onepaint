//! happypaint `vector/blob-brush.test.ts` (v0.252.15, v0.253.0).
#![allow(clippy::unwrap_used)]
use onepaint_stroke::bezier::{PathSpec, PathStroke, PressurePoint, Pt, StrokeKind, flatten_subpath};
use onepaint_stroke::width_profile::{clean_pressure, pressure_at};
use onepaint_vector::blob_brush::*;
use onepaint_vector::pathfinder::{area, spec_area};
use onepaint_vector::pencil::fit_freehand;
use onepaint_vector::tree::{Group, VectorNode};
use onepaint_vector::widths::point_along;

fn line(x0: f64, y0: f64, x1: f64, y1: f64, n: usize) -> Vec<Pt> {
    (0..n).map(|i| [x0 + (x1 - x0) * i as f64 / (n - 1) as f64, y0 + (y1 - y0) * i as f64 / (n - 1) as f64]).collect()
}
fn line40(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Pt> {
    line(x0, y0, x1, y1, 40)
}
const RED: [f32; 3] = [0.9, 0.1, 0.1];
const BLUE: [f32; 3] = [0.1, 0.2, 0.9];

fn blob_of(pts: &[Pt], color: [f32; 3], size: f64) -> PathSpec {
    let sp = fit_freehand(pts, 1.0, 0.0).unwrap();
    blob_shape(&sp, &BlobPaint { size, color, opacity: 1.0 }, None).unwrap()
}
fn blob(pts: &[Pt]) -> PathSpec {
    blob_of(pts, RED, 20.0)
}
fn with_id(s: PathSpec, id: &str) -> PathSpec {
    PathSpec { id: Some(id.into()), ..s }
}
/// Measured on the drawn outline (a round cap's tip is between anchors).
fn box_of(s: &PathSpec) -> [f64; 4] {
    let pts: Vec<Pt> = s.subpaths.iter().flat_map(|p| flatten_subpath(p, 0.5)).collect();
    let f =
        |k: usize, max: bool| pts.iter().map(|p| p[k]).fold(if max { f64::MIN } else { f64::MAX }, if max { f64::max } else { f64::min });
    [f(0, false), f(1, false), f(0, true), f(1, true)]
}
fn ramp(n: usize) -> Vec<f64> {
    (0..n).map(|i| 0.1 + 0.8 * i as f64 / (n - 1) as f64).collect()
}

// ── pressure → width ──

#[test]
fn half_pressure_is_the_stroke_weight_clamped_to_0_1_2() {
    assert_eq!(pressure_mul(0.5), 1.0);
    assert_eq!(pressure_mul(0.0), 0.1);
    assert_eq!(pressure_mul(1.0), 2.0);
}

#[test]
fn flat_pressure_gives_no_profile() {
    let pts = line40(0.0, 0.0, 200.0, 0.0);
    let sp = fit_freehand(&pts, 1.0, 0.0).unwrap();
    assert!(pressure_widths(&pts, &vec![0.5; pts.len()], &sp).is_none());
    let jitter: Vec<f64> = (0..pts.len()).map(|i| 0.5 + (i % 2) as f64 * 0.02).collect();
    assert!(pressure_widths(&pts, &jitter, &sp).is_none());
}

#[test]
fn a_pen_pressing_harder_widens_the_line_along_the_fitted_path() {
    let pts = line(0.0, 0.0, 300.0, 0.0, 60);
    let sp = fit_freehand(&pts, 1.0, 0.0).unwrap();
    let ws = pressure_widths(&pts, &ramp(60), &sp).unwrap();
    assert!(ws.len() >= 3);
    assert_eq!(ws[0].t, 0.0);
    assert_eq!(ws[ws.len() - 1].t, 1.0);
    assert!(ws[0].w < 0.5 && ws[ws.len() - 1].w > 1.5);
    for i in 1..ws.len() {
        assert!(ws[i].w >= ws[i - 1].w - 1e-9);
    }
}

#[test]
fn a_closed_path_rotated_to_start_at_a_corner_still_lines_up() {
    // A square drawn from the middle of its top side: the fit starts at a corner.
    let mut pts = line(50.0, 0.0, 100.0, 0.0, 20);
    pts.extend(line(100.0, 0.0, 100.0, 100.0, 40).into_iter().skip(1));
    pts.extend(line(100.0, 100.0, 0.0, 100.0, 40).into_iter().skip(1));
    pts.extend(line(0.0, 100.0, 0.0, 0.0, 40).into_iter().skip(1));
    pts.extend(line(0.0, 0.0, 50.0, 0.0, 20).into_iter().skip(1));
    let press: Vec<f64> = pts.iter().map(|p| if p[1] > 99.0 { 0.9 } else { 0.3 }).collect();
    let sp = fit_freehand(&pts, 1.0, 5.0).unwrap();
    assert!(sp.closed);
    let ws = pressure_widths(&pts, &press, &sp).unwrap();
    let spec = PathSpec { subpaths: vec![sp], ..Default::default() };
    let wide: Vec<_> = ws.iter().filter(|w| w.w > 1.5).collect();
    assert!(!wide.is_empty());
    for w in wide {
        assert!(point_along(&spec, 0, w.t).unwrap().0[1] > 90.0, "t {}", w.t);
    }
}

// ── blob shape ──

#[test]
fn a_stroke_becomes_a_filled_outline_as_wide_as_the_brush() {
    let s = blob(&line40(0.0, 0.0, 200.0, 0.0));
    assert!(s.stroke.is_none());
    assert_eq!(s.fill.as_ref().unwrap().color, RED);
    let b = box_of(&s);
    assert!(b[3] - b[1] > 18.0 && b[3] - b[1] < 22.0, "{b:?}");
    assert!(b[0] < -8.0, "round caps");
    // Area of a 200 × 20 capsule.
    assert!((area(&spec_area(&s)) - (200.0 * 20.0 + std::f64::consts::PI * 100.0)).abs() < 80.0);
}

#[test]
fn pressure_makes_a_tapering_blob() {
    let pts = line(0.0, 0.0, 300.0, 0.0, 60);
    let sp = fit_freehand(&pts, 1.0, 0.0).unwrap();
    let ws = pressure_widths(&pts, &ramp(60), &sp);
    let s = blob_shape(&sp, &BlobPaint { size: 20.0, color: RED, opacity: 1.0 }, ws).unwrap();
    let ys = |x: f64| s.subpaths[0].anchors.iter().filter(|a| (a.x - x).abs() < 30.0).map(|a| a.y.abs()).fold(0.0, f64::max);
    assert!(ys(280.0) > ys(20.0) * 2.0, "{} {}", ys(280.0), ys(20.0));
}

// ── blob merge ──

#[test]
fn a_blob_over_a_blob_of_the_same_colour_merges_into_one_shape() {
    let a = with_id(blob(&line40(0.0, 0.0, 200.0, 0.0)), "a");
    let b = blob(&line40(100.0, -50.0, 100.0, 50.0));
    let r = blob_merge(std::slice::from_ref(&a), None, &b).unwrap();
    assert_eq!(r.indices, [0]);
    assert_eq!(r.spec.id.as_deref(), Some("a"));
    assert_eq!(r.spec.subpaths.len(), 1);
    let sum = area(&spec_area(&a)) + area(&spec_area(&b));
    let got = area(&spec_area(&r.spec));
    assert!(got < sum - 300.0, "the overlap counted once");
    assert!(got > area(&spec_area(&a)));
}

#[test]
fn another_colour_a_stroke_or_no_overlap_means_no_merge() {
    let b = blob(&line40(100.0, -50.0, 100.0, 50.0));
    assert!(blob_merge(&[blob_of(&line40(0.0, 0.0, 200.0, 0.0), BLUE, 20.0)], None, &b).is_none());
    let stroked = PathSpec {
        stroke: Some(PathStroke {
            kind: Some(StrokeKind::Plain),
            brush_id: "plain".into(),
            size: 2.0,
            color: RED,
            opacity: 1.0,
            ..Default::default()
        }),
        ..blob(&line40(0.0, 0.0, 200.0, 0.0))
    };
    assert!(blob_merge(&[stroked], None, &b).is_none());
    assert!(blob_merge(&[blob(&line40(0.0, 300.0, 200.0, 300.0))], None, &b).is_none());
}

#[test]
fn a_different_shape_on_top_of_the_stroke_stops_the_merge_below_it() {
    let under = blob(&line40(0.0, 0.0, 200.0, 0.0));
    let cover = blob_of(&line40(80.0, -30.0, 120.0, 30.0), BLUE, 40.0);
    assert!(blob_merge(&[under, cover], None, &blob(&line40(100.0, -50.0, 100.0, 50.0))).is_none());
}

#[test]
fn a_shape_is_not_lifted_over_another_it_overlaps() {
    // red1 (0) under blue (1) where they cross at x≈300; the new blob meets red1 only at x≈50.
    let red1 = blob(&line40(0.0, 0.0, 400.0, 0.0));
    let blue = blob_of(&line40(300.0, -60.0, 300.0, 60.0), BLUE, 20.0);
    assert!(blob_merge(&[red1, blue], None, &blob(&line40(50.0, -50.0, 50.0, 50.0))).is_none());
}

#[test]
fn merges_with_several_through_gaps_of_unrelated_shapes() {
    let r1 = blob(&line40(0.0, 0.0, 100.0, 0.0));
    let far = blob_of(&line40(0.0, 500.0, 100.0, 500.0), BLUE, 20.0);
    let r2 = blob(&line40(0.0, 60.0, 100.0, 60.0));
    let r = blob_merge(&[r1, far, r2], None, &blob(&line40(50.0, -30.0, 50.0, 90.0))).unwrap();
    assert_eq!(r.indices, [0, 2]);
    assert_eq!(r.spec.subpaths.len(), 1);
}

#[test]
fn shapes_in_a_group_are_left_alone() {
    let a = with_id(blob(&line40(0.0, 0.0, 200.0, 0.0)), "a");
    let tree = vec![VectorNode::Group {
        group: Group { id: "g".into(), name: "G".into(), ..Default::default() },
        children: vec![VectorNode::Shape { id: "a".into() }],
    }];
    assert!(blob_merge(&[a], Some(&tree), &blob(&line40(100.0, -50.0, 100.0, 50.0))).is_none());
}

#[test]
fn blob_like_means_a_flat_fill_of_the_same_colour_within_a_byte() {
    let s = blob(&line40(0.0, 0.0, 100.0, 0.0));
    assert!(blob_like(&s, [0.9 + 0.001, 0.1, 0.1], 1.0));
    assert!(!blob_like(&s, RED, 0.5));
    assert!(!blob_like(&PathSpec { hidden: true, ..s.clone() }, RED, 1.0));
    let fx = onepaint_stroke::effects::ShapeEffect::Roughen { size: 2.0, detail: 10.0, smooth: false, seed: 1.0, hidden: false };
    assert!(!blob_like(&PathSpec { effects: Some(vec![fx]), ..s }, RED, 1.0));
}

// ── brush pressure (v0.253.0) ──

#[test]
fn a_profile_from_a_pen_and_none_from_a_mouse() {
    let pts = line(0.0, 0.0, 300.0, 0.0, 60);
    let sp = fit_freehand(&pts, 1.0, 0.0).unwrap();
    assert!(pressure_profile(&pts, &[0.5; 60], &sp).is_none());
    let prof = pressure_profile(&pts, &ramp(60), &sp).unwrap();
    assert_eq!((prof[0].t, prof[prof.len() - 1].t), (0.0, 1.0));
    assert!(prof[0].p < 0.25 && prof[prof.len() - 1].p > 0.75);
}

#[test]
fn pressure_at_is_linear_between_points_and_held_past_the_ends() {
    let ps = [PressurePoint { t: 0.2, p: 0.2 }, PressurePoint { t: 0.6, p: 1.0 }];
    assert_eq!(pressure_at(&ps, 0.0), 0.2);
    assert!((pressure_at(&ps, 0.4) - 0.6).abs() < 1e-9);
    assert_eq!(pressure_at(&ps, 1.0), 1.0);
    assert_eq!(pressure_at(&[], 0.5), 1.0);
}

#[test]
fn clean_pressure_drops_junk_clamps_and_sorts() {
    assert!(clean_pressure(&[]).is_none());
    assert!(clean_pressure(&[PressurePoint { t: f64::NAN, p: 1.0 }]).is_none());
    let got = clean_pressure(&[PressurePoint { t: 0.9, p: 3.0 }, PressurePoint { t: -1.0, p: 0.4 }]).unwrap();
    assert_eq!(got, [PressurePoint { t: 0.0, p: 0.4 }, PressurePoint { t: 0.9, p: 1.0 }]);
    let many: Vec<PressurePoint> = (0..100).map(|i| PressurePoint { t: i as f64 / 99.0, p: 0.5 }).collect();
    assert_eq!(clean_pressure(&many).unwrap().len(), 64);
}

#[test]
fn brush_pressure_keeps_a_floor_so_the_lightest_touch_still_marks() {
    let got = brush_pressure(&[PressurePoint { t: 0.0, p: 0.0 }, PressurePoint { t: 1.0, p: 0.8 }]);
    assert_eq!(got, [PressurePoint { t: 0.0, p: 0.05 }, PressurePoint { t: 1.0, p: 0.8 }]);
}
