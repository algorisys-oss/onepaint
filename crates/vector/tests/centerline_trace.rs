//! happypaint `vector/centerline-trace.test.ts` (v0.252.13).
#![allow(clippy::unwrap_used)]
use onepaint_stroke::bezier::{PathAnchor, PathSpec};
use onepaint_vector::centerline_trace::{distance_to_paper, thin, trace_centerlines};
use onepaint_vector::image_trace::TraceOptions;

const W: usize = 200;
const H: usize = 160;

struct Cap {
    a: [f64; 2],
    b: [f64; 2],
    r: f64,
    r2: Option<f64>,
}

fn cap(a: [f64; 2], b: [f64; 2], r: f64) -> Cap {
    Cap { a, b, r, r2: None }
}

/// Ink of capsules (segment + radius, optionally tapering to `r2`).
fn ink(caps: &[Cap], rgb: [u8; 3]) -> (Vec<u8>, Vec<u8>) {
    let mut field = vec![0u8; W * H];
    let mut rgba = vec![255u8; W * H * 4];
    for y in 0..H {
        for x in 0..W {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let hit = caps.iter().any(|c| {
                let (dx, dy) = (c.b[0] - c.a[0], c.b[1] - c.a[1]);
                let dd = dx * dx + dy * dy;
                let t = (((px - c.a[0]) * dx + (py - c.a[1]) * dy) / if dd == 0.0 { 1.0 } else { dd }).clamp(0.0, 1.0);
                let r = c.r + (c.r2.unwrap_or(c.r) - c.r) * t;
                (px - (c.a[0] + t * dx)).hypot(py - (c.a[1] + t * dy)) <= r
            });
            if hit {
                field[y * W + x] = 255;
                rgba[(y * W + x) * 4..(y * W + x) * 4 + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
        }
    }
    (field, rgba)
}

fn trace_rgb(caps: &[Cap], rgb: [u8; 3]) -> Vec<PathSpec> {
    let (field, rgba) = ink(caps, rgb);
    let opts = TraceOptions { noise: 8.0, tolerance: 1.0, corner: 60.0, ..Default::default() };
    trace_centerlines(&field, W, H, 127.5, &rgba, &opts, 1.0)
}

fn trace(caps: &[Cap]) -> Vec<PathSpec> {
    trace_rgb(caps, [0, 0, 0])
}

fn ends(s: &PathSpec) -> [PathAnchor; 2] {
    let a = &s.subpaths[0].anchors;
    [a[0].clone(), a[a.len() - 1].clone()]
}

#[test]
fn distance_to_paper_is_0_on_paper_and_grows_inward() {
    let mut m = vec![0u8; 81];
    for y in 2..=6 {
        for x in 2..=6 {
            m[y * 9 + x] = 1;
        }
    }
    let d = distance_to_paper(&m, 9, 9);
    assert_eq!(d[0], 0.0);
    assert_eq!(d[2 * 9 + 2], 1.0);
    assert_eq!(d[4 * 9 + 4], 3.0);
}

#[test]
fn thinning_leaves_a_1px_line_with_two_neighbours_along_it() {
    let (field, _) = ink(&[cap([20.0, 50.0], [180.0, 90.0], 4.0)], [0, 0, 0]);
    let m: Vec<u8> = field.iter().map(|&v| u8::from(v != 0)).collect();
    let s = thin(&m, W, H);
    let (mut ends, mut junctions) = (0, 0);
    for y in 1..H - 1 {
        for x in 1..W - 1 {
            if s[y * W + x] == 0 {
                continue;
            }
            let mut n = 0;
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    if (dx != 0 || dy != 0) && s[((y as i32 + dy) as usize) * W + (x as i32 + dx) as usize] != 0 {
                        n += 1;
                    }
                }
            }
            if n == 1 {
                ends += 1;
            }
            if n >= 3 {
                junctions += 1;
            }
        }
    }
    assert_eq!((ends, junctions), (2, 0));
}

#[test]
fn a_straight_line_becomes_one_open_stroke_along_its_middle_its_width() {
    let out = trace(&[cap([20.0, 60.0], [180.0, 60.0], 2.5)]);
    assert_eq!(out.len(), 1);
    let s = &out[0];
    assert!(s.fill.is_none());
    assert!(!s.subpaths[0].closed);
    let size = s.stroke.as_ref().unwrap().size;
    assert!((4.0..=6.0).contains(&size), "{size}");
    for a in &s.subpaths[0].anchors {
        assert!((a.y - 60.0).abs() < 1.2, "{}", a.y);
    }
    let [p, q] = ends(s);
    assert!(p.x.min(q.x) < 26.0 && p.x.max(q.x) > 174.0);
    assert!(s.subpaths[0].anchors.len() <= 4);
}

#[test]
fn a_diagonal_line_is_one_stroke_too() {
    assert_eq!(trace(&[cap([20.0, 20.0], [170.0, 140.0], 1.5)]).len(), 1);
}

#[test]
fn a_t_gives_the_bar_as_one_stroke_and_the_stem_ending_on_it() {
    let out = trace(&[cap([20.0, 30.0], [180.0, 30.0], 2.5), cap([100.0, 30.0], [100.0, 140.0], 2.5)]);
    assert_eq!(out.len(), 2);
    let bar = out.iter().position(|s| ends(s).iter().all(|p| (p.y - 30.0).abs() < 3.0)).unwrap();
    let stem = &out[1 - bar];
    let [p, q] = ends(&out[bar]);
    assert!((p.x - q.x).abs() > 150.0);
    assert!(ends(stem).iter().any(|e| (e.x - 100.0).hypot(e.y - 30.0) < 4.0));
}

#[test]
fn a_plus_gives_two_crossing_strokes() {
    assert_eq!(trace(&[cap([20.0, 80.0], [180.0, 80.0], 2.5), cap([100.0, 10.0], [100.0, 150.0], 2.5)]).len(), 2);
}

#[test]
fn a_y_keeps_three_branches() {
    let c = [100.0, 80.0];
    let arm = |deg: f64| [100.0 + 60.0 * deg.to_radians().cos(), 80.0 + 60.0 * deg.to_radians().sin()];
    assert_eq!(trace(&[cap(c, arm(-90.0), 2.5), cap(c, arm(30.0), 2.5), cap(c, arm(150.0), 2.5)]).len(), 3);
}

#[test]
fn a_ring_gives_one_closed_stroke() {
    const N: usize = 72;
    let at = |k: usize| {
        let a = k as f64 / N as f64 * std::f64::consts::TAU;
        [100.0 + 50.0 * a.cos(), 80.0 + 50.0 * a.sin()]
    };
    let caps: Vec<Cap> = (0..N).map(|k| cap(at(k), at(k + 1), 2.5)).collect();
    let out = trace(&caps);
    assert_eq!(out.len(), 1);
    assert!(out[0].subpaths[0].closed);
    for a in &out[0].subpaths[0].anchors {
        assert!(((a.x - 100.0).hypot(a.y - 80.0) - 50.0).abs() < 1.5);
    }
}

#[test]
fn a_tapering_line_gets_a_width_profile_thick_end_first() {
    let out = trace(&[Cap { a: [20.0, 80.0], b: [180.0, 80.0], r: 6.0, r2: Some(1.5) }]);
    assert_eq!(out.len(), 1);
    let w = out[0].stroke.as_ref().unwrap().widths.clone().unwrap();
    let start_x = out[0].subpaths[0].anchors[0].x;
    let (first, last) = if start_x < 100.0 { (w[0].w, w[w.len() - 1].w) } else { (w[w.len() - 1].w, w[0].w) };
    assert!(first > last * 2.0, "{first} {last}");
}

#[test]
fn a_speck_is_dropped_and_the_ink_colour_kept() {
    assert_eq!(trace(&[cap([50.0, 50.0], [51.0, 50.0], 1.0)]).len(), 0);
    let out = trace_rgb(&[cap([20.0, 60.0], [180.0, 60.0], 2.5)], [20, 40, 200]);
    let c = out[0].stroke.as_ref().unwrap().color;
    assert!(c[2] > 0.7 && c[0] < 0.15);
}
