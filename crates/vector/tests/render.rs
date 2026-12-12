#![allow(clippy::unwrap_used)]
//! Spec 66 V1: shapes draw as happypaint's Canvas 2D draws them
//! (`vector-paths.test.ts` plus pixel checks).

use onepaint_stroke::bezier::*;
use onepaint_vector::render::{draw, plain_stroke_pad, render_tiles, spec_bounds};
use onepaint_vector::tree::{Group, VectorNode};
use tiny_skia as sk;

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Subpath {
    let c = PathAnchor::corner;
    Subpath { anchors: vec![c(x0, y0), c(x1, y0), c(x1, y1), c(x0, y1)], closed: true }
}

fn filled(subpaths: Vec<Subpath>, c: [f32; 3]) -> PathSpec {
    PathSpec { subpaths, fill: Some(PathFill { color: c, opacity: 1.0, ..Default::default() }), ..Default::default() }
}

fn plain(size: f64) -> PathStroke {
    PathStroke { kind: Some(StrokeKind::Plain), size, color: [1.0, 0.0, 0.0], opacity: 1.0, ..Default::default() }
}

fn render(specs: &[PathSpec], tree: Option<&[VectorNode]>, w: u32, h: u32) -> sk::Pixmap {
    let mut pm = sk::Pixmap::new(w, h).unwrap();
    draw(&mut pm.as_mut(), specs, tree, [0.0, 0.0], 1.0, None);
    pm
}

fn at(pm: &sk::Pixmap, x: u32, y: u32) -> [u8; 4] {
    let p = pm.pixel(x, y).unwrap().demultiply();
    [p.red(), p.green(), p.blue(), p.alpha()]
}

#[test]
fn bounds_cover_the_miter_and_square_caps() {
    let mut s = PathSpec { subpaths: vec![rect(10.0, 10.0, 30.0, 20.0)], stroke: Some(plain(4.0)), ..Default::default() };
    assert_eq!(spec_bounds(&s), Some([7.0, 7.0, 26.0, 16.0]), "round: half the width + 1");
    let st = s.stroke.as_mut().unwrap();
    st.join = Some(LineJoin::Miter);
    assert_eq!(plain_stroke_pad(st), 8.0, "2 × the default miter limit 4");
    st.join = None;
    st.cap = Some(LineCap::Square);
    assert!((plain_stroke_pad(st) - 2.0 * std::f64::consts::SQRT_2).abs() < 1e-12);
    assert_eq!(spec_bounds(&PathSpec::default()), None);
}

#[test]
fn fill_rules_and_holes() {
    // A square with a square inside: even-odd (the default) makes a hole,
    // non-zero (both wound the same way) does not.
    let shape = filled(vec![rect(0.0, 0.0, 40.0, 40.0), rect(10.0, 10.0, 30.0, 30.0)], [0.0, 0.0, 1.0]);
    let pm = render(std::slice::from_ref(&shape), None, 40, 40);
    assert_eq!(at(&pm, 20, 20)[3], 0, "even-odd hole");
    assert_eq!(at(&pm, 5, 5), [0, 0, 255, 255]);
    let nz = PathSpec { fill_rule: Some(FillRule::Nonzero), ..shape };
    assert_eq!(at(&render(&[nz], None, 40, 40), 20, 20), [0, 0, 255, 255]);
}

#[test]
fn the_fill_sits_under_its_stroke_and_open_paths_do_not_fill() {
    let mut s = filled(vec![rect(10.0, 10.0, 30.0, 30.0)], [0.0, 0.0, 1.0]);
    s.stroke = Some(plain(4.0));
    let pm = render(&[s], None, 40, 40);
    assert_eq!(at(&pm, 10, 20), [255, 0, 0, 255], "stroke on top at the edge");
    assert_eq!(at(&pm, 20, 20), [0, 0, 255, 255]);
    let open = PathSpec { subpaths: vec![Subpath { closed: false, ..rect(10.0, 10.0, 30.0, 30.0) }], ..filled(vec![], [0.0; 3]) };
    assert!(render(&[open], None, 40, 40).pixels().iter().all(|p| p.alpha() == 0));
}

#[test]
fn caps_dashes_and_brush_strokes() {
    let line = |cap: LineCap, dash: Option<Vec<f64>>| PathSpec {
        subpaths: vec![Subpath { anchors: vec![PathAnchor::corner(10.0, 10.0), PathAnchor::corner(30.0, 10.0)], closed: false }],
        stroke: Some(PathStroke { cap: Some(cap), dash, ..plain(6.0) }),
        ..Default::default()
    };
    // Butt ends at the anchor; square reaches half the width past it.
    assert_eq!(at(&render(&[line(LineCap::Butt, None)], None, 40, 20), 8, 10)[3], 0);
    assert_eq!(at(&render(&[line(LineCap::Square, None)], None, 40, 20), 8, 10)[3], 255);
    // A dash [4, 4]: paint, then a gap. An odd list repeats; a bad one is solid.
    let d = render(&[line(LineCap::Butt, Some(vec![4.0, 4.0]))], None, 40, 20);
    assert_eq!((at(&d, 12, 10)[3], at(&d, 16, 10)[3]), (255, 0));
    let odd = render(&[line(LineCap::Butt, Some(vec![4.0]))], None, 40, 20);
    assert_eq!((at(&odd, 12, 10)[3], at(&odd, 16, 10)[3]), (255, 0));
    let bad = render(&[line(LineCap::Butt, Some(vec![4.0, -1.0]))], None, 40, 20);
    assert_eq!(at(&bad, 16, 10)[3], 255, "an invalid dash draws solid");
    // A brush stroke is the brush engine's to draw.
    let brush = PathSpec { stroke: Some(PathStroke { kind: None, ..plain(6.0) }), ..line(LineCap::Butt, None) };
    assert!(render(&[brush], None, 40, 20).pixels().iter().all(|p| p.alpha() == 0));
}

#[test]
fn gradients_run_under_their_transform() {
    let stops = vec![
        GradientStop { offset: 0.0, color: [0.0, 0.0, 0.0], opacity: 1.0, ..Default::default() },
        GradientStop { offset: 1.0, color: [1.0, 1.0, 1.0], opacity: 1.0, ..Default::default() },
    ];
    // Linear from x = 0 to x = 100.
    let g = Gradient {
        kind: GradientKind::Linear,
        transform: Affine { a: 100.0, b: 0.0, c: 0.0, d: 100.0, e: 0.0, f: 0.0 },
        stops: stops.clone(),
        ..Default::default()
    };
    let mut s = filled(vec![rect(0.0, 0.0, 100.0, 10.0)], [1.0, 0.0, 0.0]);
    s.fill.as_mut().unwrap().gradient = Some(g.clone());
    let pm = render(&[s.clone()], None, 100, 10);
    let (l, m, r) = (at(&pm, 1, 5)[0], at(&pm, 50, 5)[0], at(&pm, 98, 5)[0]);
    assert!(l < 10 && (120..=135).contains(&m) && r > 245, "{l} {m} {r}");
    // Repeat: a 50 px period starts again at x = 50.
    let half = Gradient { transform: Affine { a: 50.0, d: 50.0, ..g.transform }, spread: Some(Spread::Repeat), ..g.clone() };
    s.fill.as_mut().unwrap().gradient = Some(half);
    let pm = render(&[s.clone()], None, 100, 10);
    assert!(at(&pm, 48, 5)[0] > 230 && at(&pm, 52, 5)[0] < 20);
    // Radial about (50, 5), radius 40: dark in the middle, light at the rim.
    let rad = Gradient {
        kind: GradientKind::Radial,
        transform: Affine { a: 40.0, b: 0.0, c: 0.0, d: 40.0, e: 50.0, f: 5.0 },
        stops,
        ..Default::default()
    };
    s.fill.as_mut().unwrap().gradient = Some(rad);
    let pm = render(&[s.clone()], None, 100, 10);
    assert!(at(&pm, 50, 5)[0] < 10 && at(&pm, 89, 5)[0] > 240 && at(&pm, 95, 5)[0] > 250);
    // Squashed flat: the first stop's colour.
    s.fill.as_mut().unwrap().gradient = Some(Gradient { transform: Affine { a: 0.0, b: 0.0, c: 0.0, d: 0.0, e: 0.0, f: 0.0 }, ..g });
    assert_eq!(at(&render(&[s], None, 100, 10), 50, 5), [0, 0, 0, 255]);
}

#[test]
fn clip_groups_hidden_shapes_and_groups() {
    let mut big = filled(vec![rect(0.0, 0.0, 40.0, 40.0)], [0.0, 0.0, 1.0]);
    big.id = Some("big".into());
    let mut clip = filled(vec![rect(10.0, 10.0, 20.0, 20.0)], [1.0, 0.0, 0.0]);
    clip.id = Some("clip".into());
    let tree = vec![VectorNode::Group {
        group: Group { id: "g".into(), clip: true, ..Default::default() },
        children: vec![VectorNode::Shape { id: "big".into() }, VectorNode::Shape { id: "clip".into() }],
    }];
    let specs = [big.clone(), clip.clone()];
    let pm = render(&specs, Some(&tree), 40, 40);
    assert_eq!(at(&pm, 15, 15), [0, 0, 255, 255], "inside the clip: the clipped shape, not the clip's own paint");
    assert_eq!(at(&pm, 30, 30)[3], 0, "outside: nothing");
    // Without the group both draw, the top one over.
    assert_eq!(at(&render(&specs, None, 40, 40), 15, 15), [255, 0, 0, 255]);
    // Hidden shapes and hidden groups don't draw.
    let hidden = PathSpec { hidden: true, ..big.clone() };
    assert!(render(&[hidden], None, 40, 40).pixels().iter().all(|p| p.alpha() == 0));
    let tree = vec![VectorNode::Group {
        group: Group { id: "g".into(), hidden: true, ..Default::default() },
        children: vec![VectorNode::Shape { id: "big".into() }],
    }];
    assert!(render(&[big], Some(&tree), 40, 40).pixels().iter().all(|p| p.alpha() == 0));
}

#[test]
fn tiles_match_one_big_render_and_skip_empty_ones() {
    let mut s = filled(
        vec![Subpath {
            anchors: vec![
                PathAnchor { x: 20.0, y: 300.0, out_x: Some(200.0), out_y: Some(-280.0), kind: AnchorKind::Smooth, ..Default::default() },
                PathAnchor::corner(500.0, 280.0),
                PathAnchor::corner(260.0, 500.0),
            ],
            closed: true,
        }],
        [0.2, 0.6, 0.3],
    );
    s.stroke = Some(PathStroke { join: Some(LineJoin::Miter), ..plain(9.0) });
    let whole = render(std::slice::from_ref(&s), None, 768, 768);
    let tiles = render_tiles(std::slice::from_ref(&s), None, [0, 0, 768, 768], 256, None);
    assert!(!tiles.is_empty() && tiles.len() < 9, "{} tiles", tiles.len());
    for ((tx, ty), px) in &tiles {
        for y in 0..256u32 {
            for x in 0..256u32 {
                let i = ((y * 256 + x) * 4) as usize;
                let want = at(&whole, *tx as u32 * 256 + x, *ty as u32 * 256 + y);
                let got = [px[i], px[i + 1], px[i + 2], px[i + 3]];
                assert_eq!(want, got, "({tx},{ty}) {x},{y}");
            }
        }
    }
}
