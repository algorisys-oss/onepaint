//! The built-in art, scatter and pattern brushes (happypaint
//! `engine/vector/art-brush-presets.ts`, v0.265.0). A stroke keeps its own
//! copy, so changing one here never changes a saved drawing.

use crate::art_brush::{ArtKind, Colorize, StrokeArt};
use crate::bezier::{AnchorKind, FillRule, PathAnchor, PathFill, PathSpec, Pt, Subpath};

/// A quarter circle as a cubic.
const K: f64 = 0.5523;

fn corner(x: f64, y: f64) -> PathAnchor {
    PathAnchor::corner(x, y)
}

fn smooth(p: Pt, i: Pt, o: Pt) -> PathAnchor {
    PathAnchor {
        x: p[0],
        y: p[1],
        kind: AnchorKind::Smooth,
        in_x: Some(i[0]),
        in_y: Some(i[1]),
        out_x: Some(o[0]),
        out_y: Some(o[1]),
        radius: None,
    }
}

fn closed(anchors: Vec<PathAnchor>) -> Subpath {
    Subpath { closed: true, anchors }
}

fn poly(pts: &[Pt]) -> Subpath {
    closed(pts.iter().map(|p| corner(p[0], p[1])).collect())
}

fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64) -> Subpath {
    closed(vec![
        smooth([cx + rx, cy], [0.0, -ry * K], [0.0, ry * K]),
        smooth([cx, cy + ry], [rx * K, 0.0], [-rx * K, 0.0]),
        smooth([cx - rx, cy], [0.0, ry * K], [0.0, -ry * K]),
        smooth([cx, cy - ry], [-rx * K, 0.0], [rx * K, 0.0]),
    ])
}

/// A pointed leaf from x 0 to `len`, `h` across.
fn lens(len: f64, h: f64) -> Subpath {
    let (m, d) = (len / 2.0, len * 0.3);
    closed(vec![corner(0.0, 0.0), smooth([m, -h / 2.0], [-d, 0.0], [d, 0.0]), corner(len, 0.0), smooth([m, h / 2.0], [d, 0.0], [-d, 0.0])])
}

fn filled(subpaths: Vec<Subpath>, color: [f32; 3]) -> PathSpec {
    PathSpec { subpaths, fill: Some(PathFill { color, opacity: 1.0, ..Default::default() }), ..Default::default() }
}

fn brush(id: &str, name: &str, kind: ArtKind, w: f64, h: f64, shape: Vec<Subpath>) -> StrokeArt {
    StrokeArt {
        id: format!("builtin:{id}"),
        name: name.into(),
        kind,
        shapes: vec![filled(shape, [0.0; 3])],
        w,
        h,
        colorize: Some(Colorize::Tint),
        flip: false,
        spacing: None,
        scatter: None,
        size_jitter: None,
        turn: None,
        upright: false,
    }
}

/// Every built-in brush, in the list's order.
pub fn art_presets() -> Vec<StrokeArt> {
    use ArtKind::{Art, Pattern, Scatter};
    let comet =
        closed(vec![smooth([0.0, -5.0], [0.0, 2.8], [30.0, 0.0]), corner(100.0, 0.0), smooth([0.0, 5.0], [30.0, 0.0], [0.0, -2.8])]);
    let zigzag = poly(&[[0.0, 3.0], [5.0, -5.0], [10.0, 3.0], [10.0, 5.0], [5.0, -1.5], [0.0, 5.0]]);
    let mut chain = brush("chain", "Chain", Pattern, 20.0, 10.0, vec![ellipse(10.0, 0.0, 10.0, 5.0), ellipse(10.0, 0.0, 7.0, 2.6)]);
    chain.shapes[0].fill_rule = Some(FillRule::Evenodd);
    vec![
        brush("taper", "Taper", Art, 100.0, 10.0, vec![lens(100.0, 10.0)]),
        brush("comet", "Comet", Art, 100.0, 10.0, vec![comet]),
        StrokeArt { spacing: Some(1.6), ..brush("dots", "Dots", Scatter, 10.0, 10.0, vec![ellipse(5.0, 0.0, 5.0, 5.0)]) },
        StrokeArt {
            spacing: Some(1.2),
            turn: Some(35.0),
            size_jitter: Some(0.3),
            ..brush("leaves", "Leaves", Scatter, 20.0, 10.0, vec![lens(20.0, 10.0)])
        },
        StrokeArt {
            spacing: Some(1.5),
            scatter: Some(1.5),
            size_jitter: Some(0.5),
            turn: Some(180.0),
            colorize: None,
            shapes: vec![
                filled(vec![ellipse(3.0, -2.0, 3.0, 3.0)], [0.93, 0.3, 0.36]),
                filled(vec![poly(&[[5.0, 0.0], [10.0, 0.0], [10.0, 5.0], [5.0, 5.0]])], [0.2, 0.6, 0.95]),
                filled(vec![poly(&[[0.0, 2.0], [4.0, 5.0], [0.0, 5.0]])], [0.98, 0.78, 0.2]),
            ],
            ..brush("confetti", "Confetti", Scatter, 10.0, 10.0, Vec::new())
        },
        chain,
        brush("zigzag", "Zigzag", Pattern, 10.0, 10.0, vec![zigzag]),
        brush("stitch", "Stitch", Pattern, 16.0, 4.0, vec![poly(&[[2.0, -2.0], [12.0, -2.0], [12.0, 2.0], [2.0, 2.0]])]),
    ]
}

/// A built-in brush by id.
pub fn art_preset(id: &str) -> Option<StrokeArt> {
    id.starts_with("builtin:").then(|| art_presets().into_iter().find(|b| b.id == id)).flatten()
}
