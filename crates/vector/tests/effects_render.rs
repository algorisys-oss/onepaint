#![allow(clippy::unwrap_used)]
//! Drawing width profiles (v0.248.0) and drop shadows (v0.251.0), and the
//! shadow in SVG.

use onepaint_stroke::bezier::*;
use onepaint_stroke::effects::ShapeEffect;
use onepaint_vector::render::{draw, render_tiles, spec_bounds};
use tiny_skia as sk;

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Subpath {
    let c = PathAnchor::corner;
    Subpath { anchors: vec![c(x0, y0), c(x1, y0), c(x1, y1), c(x0, y1)], closed: true }
}

fn render(specs: &[PathSpec], w: u32, h: u32) -> sk::Pixmap {
    let mut pm = sk::Pixmap::new(w, h).unwrap();
    draw(&mut pm.as_mut(), specs, None, [0.0, 0.0], 1.0, None);
    pm
}

fn alpha(pm: &sk::Pixmap, x: u32, y: u32) -> u8 {
    pm.pixel(x, y).unwrap().alpha()
}

fn shadowed(blur: f64) -> PathSpec {
    PathSpec {
        subpaths: vec![rect(20.0, 20.0, 60.0, 60.0)],
        fill: Some(PathFill { color: [1.0, 0.0, 0.0], opacity: 1.0, ..Default::default() }),
        effects: Some(vec![ShapeEffect::Shadow { dx: 10.0, dy: 20.0, blur, color: [0.0, 0.0, 0.0], opacity: 0.5, hidden: false }]),
        ..Default::default()
    }
}

#[test]
fn a_width_profile_fills_its_taper() {
    let line = PathSpec {
        subpaths: vec![Subpath { closed: false, anchors: vec![PathAnchor::corner(10.0, 50.0), PathAnchor::corner(190.0, 50.0)] }],
        stroke: Some(PathStroke {
            kind: Some(StrokeKind::Plain),
            size: 20.0,
            color: [0.0, 0.0, 1.0],
            opacity: 1.0,
            cap: Some(LineCap::Butt),
            widths: Some(vec![WidthPoint { t: 0.0, w: 0.0 }, WidthPoint { t: 1.0, w: 3.0 }]),
            ..Default::default()
        }),
        ..Default::default()
    };
    let pm = render(std::slice::from_ref(&line), 200, 100);
    assert_eq!(alpha(&pm, 12, 58), 0, "thin at the start");
    assert_eq!(alpha(&pm, 185, 76), 255, "wide at the end (half-width 30)");
    assert_eq!(alpha(&pm, 100, 50), 255);
}

#[test]
fn a_shadow_sits_under_the_shape_at_its_offset() {
    let pm = render(&[shadowed(0.0)], 100, 100);
    // Inside the shape: its own red, opaque.
    let p = pm.pixel(40, 40).unwrap().demultiply();
    assert_eq!([p.red(), p.alpha()], [255, 255]);
    // In the shadow, past the shape: black at half opacity.
    let p = pm.pixel(65, 75).unwrap().demultiply();
    assert_eq!(p.red(), 0);
    assert!((i32::from(p.alpha()) - 128).abs() <= 1, "{}", p.alpha());
    assert_eq!(alpha(&pm, 15, 75), 0, "nothing left of the offset copy");
}

#[test]
fn a_blurred_shadow_fades_out_and_bounds_cover_it() {
    let pm = render(&[shadowed(8.0)], 100, 100);
    let core = alpha(&pm, 50, 70);
    let edge = alpha(&pm, 70, 75);
    let out = alpha(&pm, 79, 75);
    assert!(core > edge && edge > out, "{core} {edge} {out}");
    let b = spec_bounds(&shadowed(8.0)).unwrap();
    // Own: 19..61. Shadow: moved (10, 20), spread 1.5·8 + 1 = 13, so it
    // starts left of the shape (19 + 10 − 13 = 16).
    assert!((b[0] - 16.0).abs() < 1e-9 && (b[1] - 19.0).abs() < 1e-9, "{b:?}");
    assert!((b[0] + b[2] - (61.0 + 10.0 + 13.0)).abs() < 1e-9);
    assert!((b[1] + b[3] - (61.0 + 20.0 + 13.0)).abs() < 1e-9);
}

#[test]
fn tiles_draw_a_shadow_that_crosses_their_edge() {
    let tiles = render_tiles(&[shadowed(6.0)], None, [0, 0, 128, 128], 64, None);
    let one = |k: (i32, i32)| tiles.iter().find(|(key, _)| *key == k).map(|(_, px)| px.clone()).unwrap();
    // The shadow spills over x = 64 into tile (1, 1): its left edge is not cut.
    let t = one((1, 1));
    let a = |x: usize, y: usize| t[(y * 64 + x) * 4 + 3];
    assert!(a(0, 10) > 40, "{}", a(0, 10));
    let mut pm = sk::Pixmap::new(128, 128).unwrap();
    draw(&mut pm.as_mut(), &[shadowed(6.0)], None, [0.0, 0.0], 1.0, None);
    let whole = pm.pixel(64, 74).unwrap().demultiply().alpha();
    assert!((i32::from(whole) - i32::from(a(0, 10))).abs() <= 2, "{whole} vs {}", a(0, 10));
}

#[test]
fn svg_wraps_a_shadowed_shape_in_a_filter() {
    let mut defs = onepaint_vector::svg_export::Defs::default();
    let s = PathSpec {
        effects: Some(vec![ShapeEffect::Shadow { dx: 10.0, dy: 20.0, blur: 4.0, color: [0.0; 3], opacity: 0.5, hidden: false }]),
        ..shadowed(0.0)
    };
    let el = onepaint_vector::svg_export::path_element(&s, Some(&mut defs));
    assert!(el.starts_with(r#"<g filter="url(#shadow1)"><path "#), "{el}");
    assert!(
        defs.body.contains(r##"<feDropShadow dx="10" dy="20" stdDeviation="2" flood-color="#000000" flood-opacity="0.5"/>"##),
        "{}",
        defs.body
    );
    assert!(onepaint_vector::svg_export::path_element(&s, None).starts_with("<path "));
}

#[test]
fn tiles_bake_corners_and_roughen_the_same_as_a_direct_draw() {
    let mut s = shadowed(0.0);
    s.effects = Some(vec![ShapeEffect::Roughen { size: 3.0, detail: 20.0, smooth: true, seed: 5.0, hidden: false }]);
    s.subpaths[0].anchors[1].radius = Some(12.0);
    let tiles = render_tiles(std::slice::from_ref(&s), None, [0, 0, 64, 64], 64, None);
    let mut pm = sk::Pixmap::new(64, 64).unwrap();
    draw(&mut pm.as_mut(), std::slice::from_ref(&s), None, [0.0, 0.0], 1.0, None);
    let t = &tiles[0].1;
    for y in 0..64u32 {
        for x in 0..64u32 {
            let a = pm.pixel(x, y).unwrap().alpha();
            assert!((i32::from(a) - i32::from(t[((y * 64 + x) * 4 + 3) as usize])).abs() <= 1, "({x}, {y})");
        }
    }
}

/// Distort (happypaint v0.261.0): drawn, hit, boxed, exported and cut up as bent.
#[test]
fn a_distorted_shape_is_drawn_and_exported_as_bent() {
    use onepaint_stroke::effects::with_envelope;
    use onepaint_stroke::envelope::{Envelope, EnvelopeMode, box_frame};
    let plain = PathSpec { effects: None, ..shadowed(0.0) };
    let mut env = Envelope::flat(box_frame([20.0, 20.0, 40.0, 40.0]), EnvelopeMode::Perspective, 1, 1);
    env.pts[3] = [110.0, 110.0]; // the bottom right corner, into other tiles
    let bent = with_envelope(&plain, &env);
    assert_eq!(alpha(&render(std::slice::from_ref(&plain), 128, 128), 90, 90), 0);
    let whole = render(std::slice::from_ref(&bent), 128, 128);
    assert_eq!(alpha(&whole, 90, 90), 255);
    // Tile by tile it is the plain shape with those corners, to the pixel. (A
    // whole draw differs from tiles by one coverage step on a few pixels of a
    // slanted edge, for any shape: the rasterizer clips it at tile edges.)
    let mut quad = plain.clone();
    (quad.subpaths[0].anchors[2].x, quad.subpaths[0].anchors[2].y) = (110.0, 110.0);
    let tiles = |s: &PathSpec| render_tiles(std::slice::from_ref(s), None, [0, 0, 128, 128], 64, None);
    assert_eq!(tiles(&bent).len(), 4);
    assert!(tiles(&bent) == tiles(&quad));
    let b = spec_bounds(&bent).unwrap();
    assert!(b[0] + b[2] >= 110.0 && b[1] + b[3] >= 110.0, "{b:?}");
    assert_eq!(onepaint_vector::select::geometry_box([&bent]), Some([20.0, 20.0, 90.0, 90.0]));
    assert_eq!(onepaint_vector::select::hit_test(std::slice::from_ref(&bent), [90.0, 90.0], 1.0), Some(0));
    let svg = onepaint_vector::svg_export::path_element(&bent, None);
    assert!(svg.contains("110"), "{svg}");
    // A Pathfinder result is the bent outline, not bent again.
    let styled = onepaint_vector::pathfinder::styled(&bent, bent.subpaths.clone());
    assert_eq!(styled.effects, None);
}

// ── A shape's own opacity and blend mode (happypaint v0.260.0) ──

fn red(x: f64, extra: PathSpec) -> PathSpec {
    PathSpec {
        subpaths: vec![rect(x, 20.0, x + 40.0, 60.0)],
        fill: Some(PathFill { color: [1.0, 0.0, 0.0], opacity: 1.0, ..Default::default() }),
        stroke: Some(PathStroke { kind: Some(StrokeKind::Plain), size: 10.0, color: [1.0, 0.0, 0.0], opacity: 1.0, ..Default::default() }),
        ..extra
    }
}

#[test]
fn a_translucent_shape_fades_as_one_image() {
    let s = red(20.0, PathSpec { opacity: Some(0.5), ..Default::default() });
    assert!(s.isolates() && !s.without_look().isolates());
    let pm = render(&[s], 100, 100);
    // The stroke over the fill is no darker than the fill or the stroke alone.
    for (x, y) in [(40, 40), (22, 40), (17, 40)] {
        assert!((126..=129).contains(&alpha(&pm, x, y)), "{x},{y}: {}", alpha(&pm, x, y));
    }
    assert!(render(&[red(20.0, PathSpec { opacity: Some(0.0), ..Default::default() })], 100, 100).pixels().iter().all(|p| p.alpha() == 0));
}

#[test]
fn a_shape_blends_with_the_shapes_below_it() {
    let below = PathSpec {
        fill: Some(PathFill { color: [0.0, 1.0, 0.0], opacity: 1.0, ..Default::default() }),
        stroke: None,
        ..red(0.0, Default::default())
    };
    let px = |blend| {
        let pm = render(&[below.clone(), red(20.0, PathSpec { blend, ..Default::default() })], 100, 100);
        let p = pm.pixel(30, 40).unwrap();
        let q = pm.pixel(50, 40).unwrap();
        ([p.red(), p.green(), p.blue()], [q.red(), q.green(), q.blue()])
    };
    assert_eq!(px(None).0, [255, 0, 0]);
    // Red × green is black, red + green screened is yellow; alone it is red.
    assert_eq!(px(Some(ShapeBlend::Multiply)), ([0, 0, 0], [255, 0, 0]));
    assert_eq!(px(Some(ShapeBlend::Screen)), ([255, 255, 0], [255, 0, 0]));
}

#[test]
fn a_look_draws_the_same_tile_by_tile() {
    let s = PathSpec { opacity: Some(0.6), blend: Some(ShapeBlend::Multiply), ..shadowed(12.0) };
    let far = PathSpec { subpaths: vec![rect(200.0, 200.0, 300.0, 300.0)], ..s };
    let whole = render(std::slice::from_ref(&far), 512, 512);
    for ((tx, ty), rgba) in render_tiles(&[far], None, [0, 0, 512, 512], 256, None) {
        for (i, c) in rgba.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (tx * 256 + i as i32 % 256, ty * 256 + i as i32 / 256);
            assert!(alpha(&whole, x as u32, y as u32).abs_diff(c[3]) <= 1, "{x},{y}");
        }
    }
}

#[test]
fn svg_wraps_a_look_in_a_group() {
    let s = red(20.0, PathSpec { opacity: Some(0.5), blend: Some(ShapeBlend::Multiply), ..Default::default() });
    let svg = onepaint_vector::svg_export::path_element(&s, None);
    assert!(svg.starts_with(r#"<g opacity="0.5" style="mix-blend-mode:multiply"><path"#), "{svg}");
    assert!(onepaint_vector::svg_export::path_element(&s.without_look(), None).starts_with("<path"));
}

#[test]
fn a_look_saves_under_happypaints_names() {
    let s: PathSpec = serde_json::from_str(r#"{"subpaths":[],"opacity":0.25,"blend":"color-dodge"}"#).unwrap();
    assert_eq!((s.opacity, s.blend), (Some(0.25), Some(ShapeBlend::ColorDodge)));
    let v = serde_json::to_value(&s).unwrap();
    assert_eq!((&v["opacity"], &v["blend"]), (&serde_json::json!(0.25), &serde_json::json!("color-dodge")));
    for b in ShapeBlend::ALL {
        assert_eq!(serde_json::to_value(b).unwrap(), b.name());
    }
    // A blend it doesn't know draws as normal.
    let odd: PathSpec = serde_json::from_str(r#"{"subpaths":[],"blend":"glow"}"#).unwrap();
    assert!(!odd.isolates());
}
