//! Image Trace (happypaint v0.249.0 `image-trace.test.ts`).

use onepaint_stroke::bezier::{AnchorKind, PathSpec, flatten_subpath};
use onepaint_vector::image_trace::*;

/// w × h opaque white image; `paint(x, y)` returns a colour or None.
fn image(w: usize, h: usize, paint: impl Fn(usize, usize) -> Option<[u8; 4]>) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let c = paint(x, y).unwrap_or([255, 255, 255, 255]);
            out[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&c);
        }
    }
    out
}
fn rgb(r: u8, g: u8, b: u8) -> Option<[u8; 4]> {
    Some([r, g, b, 255])
}

/// Even-odd point-in-shape test on the flattened outline.
fn inside(spec: &PathSpec, x: f64, y: f64) -> bool {
    let mut hit = false;
    for sp in &spec.subpaths {
        let pts = flatten_subpath(sp, 0.25);
        let n = pts.len();
        for i in 0..n {
            let (a, b) = (pts[i], pts[(i + n - 1) % n]);
            if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
                hit = !hit;
            }
        }
    }
    hit
}

fn shape_area(spec: &PathSpec) -> f64 {
    spec.subpaths.iter().map(|sp| loop_area(&flatten_subpath(sp, 0.25)).abs()).sum()
}

fn opts() -> TraceOptions {
    TraceOptions::default()
}

#[test]
fn a_filled_square_gives_one_loop_through_edge_midpoints() {
    let (w, h) = (10, 10);
    let mut f = vec![0u8; w * h];
    for y in 2..6 {
        for x in 3..8 {
            f[y * w + x] = 255;
        }
    }
    let loops = contours(&f, w, h, 128.0);
    assert_eq!(loops.len(), 1);
    // 5 × 4 pixels, corners cut: 20 − 4·(½·½·½) = 19.5.
    assert!((loop_area(&loops[0]).abs() - 19.5).abs() < 0.05);
    let xs: Vec<f64> = loops[0].iter().map(|p| p[0]).collect();
    assert!((xs.iter().cloned().fold(f64::INFINITY, f64::min) - 3.0).abs() < 0.005);
    assert!((xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - 8.0).abs() < 0.005);
}

#[test]
fn a_ring_gives_an_outer_loop_and_a_hole() {
    let (w, h) = (20, 20);
    let mut f = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let r = (x as f64 + 0.5 - 10.0).hypot(y as f64 + 0.5 - 10.0);
            if r < 8.0 && r > 4.0 {
                f[y * w + x] = 255;
            }
        }
    }
    assert_eq!(contours(&f, w, h, 128.0).len(), 2);
}

#[test]
fn an_image_edge_closes_the_loop() {
    let f = vec![255u8; 16];
    let loops = contours(&f, 4, 4, 128.0);
    assert_eq!(loops.len(), 1);
    assert!((loop_area(&loops[0]).abs() - 15.5).abs() < 0.05);
}

#[test]
fn small_images_are_not_downsampled() {
    let d = image(4, 4, |_, _| rgb(10, 20, 30));
    assert_eq!(downsample_rgba(&d, 4, 4, 100).3, 1);
}

#[test]
fn downsampling_weights_colour_by_alpha() {
    // Red opaque + a transparent black pixel → red at half alpha.
    let d = [255u8, 0, 0, 255, 0, 0, 0, 0];
    let (out, _, _, f) = downsample_rgba(&d, 2, 1, 1);
    assert_eq!(f, 2);
    assert_eq!(&out[..], &[255, 0, 0, 128]);
}

#[test]
fn two_flat_colours_give_two_palette_entries() {
    let d = image(20, 20, |x, _| if x < 10 { rgb(200, 30, 30) } else { rgb(30, 30, 200) });
    let (palette, labels) = quantize(&d, 20, 20, 4);
    assert_eq!(palette.len(), 2);
    assert!(labels.iter().all(|&l| l != 255));
    assert_ne!(labels[0], labels[19]);
}

#[test]
fn transparent_pixels_are_not_traced() {
    let d = image(4, 4, |x, _| if x < 2 { Some([0, 0, 0, 0]) } else { rgb(0, 0, 0) });
    let (_, labels) = quantize(&d, 4, 4, 2);
    assert_eq!(labels[0], 255);
    assert_ne!(labels[3], 255);
}

#[test]
fn a_black_disc_becomes_one_black_round_shape() {
    let d = image(64, 64, |x, y| ((x as f64 + 0.5 - 32.0).hypot(y as f64 + 0.5 - 32.0) < 20.0).then_some([0, 0, 0, 255]));
    let r = trace_image(&d, 64, 64, &TraceOptions { mode: TraceMode::Bw, tolerance: 0.5, ..opts() }, TRACE_MAX_PIXELS);
    assert_eq!(r.specs.len(), 1);
    let s = &r.specs[0];
    assert_eq!(s.fill.as_ref().map(|f| f.color), Some([0.0, 0.0, 0.0]));
    assert!(s.stroke.is_none());
    assert!(inside(s, 32.0, 32.0) && !inside(s, 2.0, 2.0));
    // π·20² ≈ 1257, within a pixel's width of the rim.
    assert!((shape_area(s) - std::f64::consts::PI * 400.0).abs() < 60.0, "{}", shape_area(s));
    assert!(r.anchors < 20, "{} anchors", r.anchors);
}

#[test]
fn ignore_white_drops_the_paper_and_stacked_shapes_cover_their_area() {
    let d = image(60, 60, |x, y| {
        if (20..40).contains(&x) && (20..40).contains(&y) {
            return rgb(20, 40, 220);
        }
        if (10..50).contains(&x) && (10..50).contains(&y) {
            return rgb(220, 30, 30);
        }
        None
    });
    let r = trace_image(&d, 60, 60, &TraceOptions { colours: 3, ignore_white: true, ..opts() }, TRACE_MAX_PIXELS);
    assert_eq!(r.specs.len(), 2);
    let (bottom, top) = (&r.specs[0], &r.specs[1]);
    assert!(bottom.fill.as_ref().is_some_and(|f| f.color[0] > 0.8));
    assert!(inside(bottom, 30.0, 30.0) && inside(bottom, 15.0, 15.0) && !inside(bottom, 5.0, 5.0));
    assert!(top.fill.as_ref().is_some_and(|f| f.color[2] > 0.8));
    assert!(inside(top, 30.0, 30.0) && !inside(top, 15.0, 15.0));
    assert_eq!(top.subpaths[0].anchors.iter().filter(|a| a.kind == AnchorKind::Corner).count(), 4, "squares keep their corners");
}

#[test]
fn without_ignore_white_the_paper_is_the_bottom_shape() {
    let d = image(40, 40, |x, y| ((10..30).contains(&x) && (10..30).contains(&y)).then_some([0, 0, 0, 255]));
    let r = trace_image(&d, 40, 40, &TraceOptions { colours: 2, ignore_white: false, ..opts() }, TRACE_MAX_PIXELS);
    assert_eq!(r.specs.len(), 2);
    assert_eq!(r.specs[0].fill.as_ref().map(|f| f.color), Some([1.0, 1.0, 1.0]));
}

#[test]
fn noise_drops_small_specks() {
    let d = image(40, 40, |x, y| if (x == 3 && y == 3) || ((10..30).contains(&x) && (10..30).contains(&y)) { rgb(0, 0, 0) } else { None });
    let bw = |noise| trace_image(&d, 40, 40, &TraceOptions { mode: TraceMode::Bw, noise, ..opts() }, TRACE_MAX_PIXELS);
    assert_eq!(bw(0.0).specs[0].subpaths.len(), 2);
    assert_eq!(bw(4.0).specs[0].subpaths.len(), 1);
}

#[test]
fn a_downsampled_trace_comes_back_at_document_size() {
    let d = image(200, 200, |x, y| ((50..150).contains(&x) && (50..150).contains(&y)).then_some([0, 0, 0, 255]));
    let r = trace_image(&d, 200, 200, &TraceOptions { mode: TraceMode::Bw, ..opts() }, 50 * 50);
    let xs: Vec<f64> = r.specs[0].subpaths[0].anchors.iter().map(|a| a.x).collect();
    assert!(xs.iter().all(|&x| x > 46.0 && x < 154.0), "{xs:?}");
    assert!((shape_area(&r.specs[0]) - 10000.0).abs() < 400.0);
}

#[test]
fn an_empty_image_gives_nothing() {
    let d = vec![0u8; 30 * 30 * 4];
    assert!(trace_image(&d, 30, 30, &opts(), TRACE_MAX_PIXELS).specs.is_empty());
    assert!(trace_image(&d, 30, 30, &TraceOptions { mode: TraceMode::Bw, ..opts() }, TRACE_MAX_PIXELS).specs.is_empty());
}

#[test]
fn a_2048_square_six_colour_picture_traces_in_budget() {
    let (w, h) = (2048, 2048);
    let pal: [[u8; 3]; 6] = [[240, 240, 235], [200, 40, 40], [40, 120, 200], [30, 30, 30], [240, 200, 40], [60, 160, 80]];
    let d = image(w, h, |x, y| {
        let v = (x as f64 / 61.0).sin() * (y as f64 / 47.0).cos() + ((x + 2 * y) as f64 / 113.0).sin();
        let c = pal[((v + 2.0) * 1.5).floor().clamp(0.0, 5.0) as usize];
        Some([c[0], c[1], c[2], 255])
    });
    let t0 = std::time::Instant::now();
    let r = trace_image(&d, w, h, &TraceOptions { colours: 6, ..opts() }, TRACE_MAX_PIXELS);
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    eprintln!("image trace 2048²: {ms:.0} ms, {} shapes, {} anchors", r.specs.len(), r.anchors);
    assert!(r.specs.len() >= 4);
    // happypaint's budget is 4 s; a debug build gets ten times that.
    let budget = if cfg!(debug_assertions) { 40_000.0 } else { 4000.0 };
    assert!(ms < budget, "{ms} ms");
}
