//! Type on a path (happypaint `engine/text/text-on-path.ts`, spec 66 V7):
//! a text object's `onPath` holds a copy of a path in the text's local
//! frame (relative to its x, y, rotation undone, in em units), the start
//! and end brackets as fractions of the arc length, a flip, how the glyphs
//! sit on the path, and optionally the vector shape it follows.

use onepaint_stroke::bezier::{PathAnchor, Subpath, cubic_at, segment_controls, segment_is_curved};
use serde::{Deserialize, Serialize};

pub type Pt = [f64; 2];

/// Where the glyphs sit relative to the path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VAlign {
    #[default]
    Baseline,
    Ascender,
    Descender,
    Center,
}

/// The vector shape a path text follows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathSource {
    pub layer: String,
    pub shape: String,
}

/// happypaint `TextPath`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextPath {
    pub path: Subpath,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valign: Option<VAlign>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<PathSource>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// A polyline with its cumulative arc length.
#[derive(Clone, Debug, PartialEq)]
pub struct Polyline {
    pub pts: Vec<Pt>,
    pub cum: Vec<f64>,
    pub closed: bool,
}

impl Polyline {
    pub fn length(&self) -> f64 {
        self.cum.last().copied().unwrap_or(0.0)
    }
}

fn dist(a: Pt, b: Pt) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// The path (in em) flattened at `size` px per em, reversed when flipped
/// (`pathPolyline`).
pub fn path_polyline(tp: &TextPath, size: f64) -> Polyline {
    let sub = &tp.path;
    let scaled = |a: &PathAnchor| PathAnchor {
        x: a.x * size,
        y: a.y * size,
        in_x: a.in_x.map(|v| v * size),
        in_y: a.in_y.map(|v| v * size),
        out_x: a.out_x.map(|v| v * size),
        out_y: a.out_y.map(|v| v * size),
        kind: a.kind,
        radius: a.radius.map(|r| r * size),
    };
    let an: Vec<PathAnchor> = sub.anchors.iter().map(scaled).collect();
    let mut pts: Vec<Pt> = Vec::new();
    if let Some(f) = an.first() {
        pts.push([f.x, f.y]);
    }
    let seg = |a: &PathAnchor, b: &PathAnchor, pts: &mut Vec<Pt>| {
        if segment_is_curved(a, b) {
            let c = segment_controls(a, b);
            let len = dist(c[0], c[1]) + dist(c[1], c[2]) + dist(c[2], c[3]);
            let n = ((len / 1.5).ceil() as usize).clamp(4, 256);
            for k in 1..=n {
                pts.push(cubic_at(&c, k as f64 / n as f64));
            }
        } else {
            pts.push([b.x, b.y]);
        }
    };
    for w in an.windows(2) {
        seg(&w[0], &w[1], &mut pts);
    }
    if sub.closed
        && an.len() > 1
        && let (Some(l), Some(f)) = (an.last(), an.first())
    {
        seg(l, f, &mut pts);
    }
    pts.retain(|p| p[0].is_finite() && p[1].is_finite());
    if tp.flip {
        pts.reverse();
    }
    let mut cum = Vec::with_capacity(pts.len());
    let mut acc = 0.0;
    for (i, p) in pts.iter().enumerate() {
        if i > 0 {
            acc += dist(pts[i - 1], *p);
        }
        cum.push(acc);
    }
    Polyline { pts, cum, closed: sub.closed }
}

/// The point `s` along the polyline: wraps on a closed path, clamps on an
/// open one.
pub fn point_at_length(pl: &Polyline, s: f64) -> Pt {
    let n = pl.pts.len();
    if n == 0 {
        return [0.0, 0.0];
    }
    if n == 1 {
        return pl.pts[0];
    }
    let total = pl.length();
    let s = if pl.closed && total > 0.0 { s.rem_euclid(total) } else { s.clamp(0.0, total) };
    let i = pl.cum.partition_point(|c| *c < s).clamp(1, n - 1);
    let (a, b) = (pl.cum[i - 1], pl.cum[i]);
    let t = if b > a { (s - a) / (b - a) } else { 0.0 };
    let (p, q) = (pl.pts[i - 1], pl.pts[i]);
    [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]
}

/// A glyph's centre on the path and its turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub index: usize,
    pub x: f64,
    pub y: f64,
    pub angle: f64,
}

/// Where the text's span ends (`spanEnd`): `end` × length, or the path
/// end; on a closed path an end at or before the start wraps the seam.
pub fn span_end(tp: &TextPath, total: f64, s0: f64) -> f64 {
    let end = tp.end.map_or(1.0, |e| e.clamp(0.0, 1.0)) * total;
    if tp.path.closed {
        if tp.end.is_none() {
            s0 + total
        } else if end <= s0 {
            end + total
        } else {
            end
        }
    } else {
        end
    }
}

/// The text's horizontal alignment along the path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathAlign {
    Left,
    Center,
    Right,
}

/// Place glyphs of `widths` along the path (`placeGlyphs`): each centre at
/// its running advance from the aligned start, turned along the chord
/// across its width; glyphs outside the span are dropped.
pub fn place_glyphs(pl: &Polyline, tp: &TextPath, widths: &[f64], align: PathAlign) -> Vec<Placed> {
    let total = pl.length();
    if pl.pts.len() < 2 || total <= 0.0 {
        return Vec::new();
    }
    let s0 = tp.start.unwrap_or(0.0).clamp(0.0, 1.0) * total;
    let end = span_end(tp, total, s0);
    let sum: f64 = widths.iter().sum();
    let span = end - s0;
    let begin = match align {
        PathAlign::Left => s0,
        PathAlign::Center => s0 + (span - sum) / 2.0,
        PathAlign::Right => end - sum,
    };
    let mut out = Vec::new();
    let mut acc = 0.0;
    for (i, w) in widths.iter().enumerate() {
        let s = begin + acc + w / 2.0;
        acc += w;
        if s < s0 - 1e-6 || s > end + 1e-6 {
            continue;
        }
        if !pl.closed && (s < -1e-6 || s > total + 1e-6) {
            continue;
        }
        let p = point_at_length(pl, s);
        let h = (w / 2.0).max(0.5);
        let (a, b) = (point_at_length(pl, s - h), point_at_length(pl, s + h));
        let angle = if dist(a, b) > 1e-9 {
            (b[1] - a[1]).atan2(b[0] - a[0])
        } else {
            let (a, b) = (point_at_length(pl, s - 1.0), point_at_length(pl, s + 1.0));
            (b[1] - a[1]).atan2(b[0] - a[0])
        };
        out.push(Placed { index: i, x: p[0], y: p[1], angle });
    }
    out
}

/// Move glyphs off the path along its normal for `valign`
/// (`alignToPath`); `asc`/`desc` are the font's, in px.
pub fn align_to_path(placed: &mut [Placed], valign: VAlign, asc: f64, desc: f64) {
    let dy = match valign {
        VAlign::Baseline => return,
        VAlign::Ascender => asc,
        VAlign::Descender => -desc,
        VAlign::Center => (asc - desc) / 2.0,
    };
    for p in placed {
        p.x -= p.angle.sin() * dy;
        p.y += p.angle.cos() * dy;
    }
}

/// The local bounds of placed glyphs of `size` px: a box from 0.95·size
/// above the path to 0.3·size below each, turned (`placedBounds`).
pub fn placed_bounds(placed: &[Placed], widths: &[f64], size: f64) -> Option<(Pt, Pt)> {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in placed {
        let w = widths.get(p.index).copied().unwrap_or(0.0) / 2.0;
        let (c, s) = (p.angle.cos(), p.angle.sin());
        for (dx, dy) in [(-w, -0.95 * size), (w, -0.95 * size), (w, 0.3 * size), (-w, 0.3 * size)] {
            let q = [p.x + dx * c - dy * s, p.y + dx * s + dy * c];
            lo = [lo[0].min(q[0]), lo[1].min(q[1])];
            hi = [hi[0].max(q[0]), hi[1].max(q[1])];
        }
    }
    (lo[0] <= hi[0]).then_some((lo, hi))
}

/// The arc length nearest `p` (local px) on the polyline.
pub fn nearest_length(pl: &Polyline, p: Pt) -> f64 {
    let (mut best, mut at) = (f64::INFINITY, 0.0);
    for i in 1..pl.pts.len() {
        let (a, b) = (pl.pts[i - 1], pl.pts[i]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = dx * dx + dy * dy;
        let t = if l2 > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
        let q = [a[0] + dx * t, a[1] + dy * t];
        let d = dist(p, q);
        if d < best {
            best = d;
            at = pl.cum[i - 1] + (pl.cum[i] - pl.cum[i - 1]) * t;
        }
    }
    at
}

/// A document-space subpath into a text's local frame: relative to
/// `origin`, `rotation` undone, in em of `size` (`toTextPath`).
pub fn to_text_path(sub: &Subpath, origin: Pt, rotation: f64, size: f64) -> Subpath {
    let (c, s) = (rotation.cos(), rotation.sin());
    let k = 1.0 / size.max(1e-9);
    let lin = |x: f64, y: f64| [(x * c + y * s) * k, (-x * s + y * c) * k];
    Subpath {
        closed: sub.closed,
        anchors: sub
            .anchors
            .iter()
            .map(|a| {
                let p = lin(a.x - origin[0], a.y - origin[1]);
                let mut o = PathAnchor { x: p[0], y: p[1], kind: a.kind, ..Default::default() };
                if a.has_in() {
                    let h = lin(a.in_handle()[0], a.in_handle()[1]);
                    (o.in_x, o.in_y) = (Some(h[0]), Some(h[1]));
                }
                if a.has_out() {
                    let h = lin(a.out_handle()[0], a.out_handle()[1]);
                    (o.out_x, o.out_y) = (Some(h[0]), Some(h[1]));
                }
                o
            })
            .collect(),
    }
}

/// The local path back in document space (the inverse of `to_text_path`).
pub fn from_text_path(sub: &Subpath, origin: Pt, rotation: f64, size: f64) -> Subpath {
    let (c, s) = (rotation.cos(), rotation.sin());
    let lin = |x: f64, y: f64| [(x * c - y * s) * size, (x * s + y * c) * size];
    Subpath {
        closed: sub.closed,
        anchors: sub
            .anchors
            .iter()
            .map(|a| {
                let p = lin(a.x, a.y);
                let mut o = PathAnchor { x: p[0] + origin[0], y: p[1] + origin[1], kind: a.kind, ..Default::default() };
                if a.has_in() {
                    let h = lin(a.in_handle()[0], a.in_handle()[1]);
                    (o.in_x, o.in_y) = (Some(h[0]), Some(h[1]));
                }
                if a.has_out() {
                    let h = lin(a.out_handle()[0], a.out_handle()[1]);
                    (o.out_x, o.out_y) = (Some(h[0]), Some(h[1]));
                }
                o
            })
            .collect(),
    }
}

/// The first subpath of a shape a text can follow (two anchors or more).
pub fn first_usable(subpaths: &[Subpath]) -> Option<&Subpath> {
    subpaths.iter().find(|s| s.anchors.len() >= 2)
}

/// Two subpaths equal within 1e-9 (`sameSubpath`).
pub fn same_subpath(a: &Subpath, b: &Subpath) -> bool {
    let eq = |x: Option<f64>, y: Option<f64>| match (x, y) {
        (Some(x), Some(y)) => (x - y).abs() <= 1e-9,
        (None, None) => true,
        _ => false,
    };
    a.closed == b.closed
        && a.anchors.len() == b.anchors.len()
        && a.anchors.iter().zip(&b.anchors).all(|(p, q)| {
            (p.x - q.x).abs() <= 1e-9
                && (p.y - q.y).abs() <= 1e-9
                && eq(p.in_x, q.in_x)
                && eq(p.in_y, q.in_y)
                && eq(p.out_x, q.out_x)
                && eq(p.out_y, q.out_y)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(len: f64) -> TextPath {
        // In em at size 1: a straight line from 0 to len.
        TextPath {
            path: Subpath { anchors: vec![PathAnchor::corner(0.0, 0.0), PathAnchor::corner(len, 0.0)], closed: false },
            start: None,
            end: None,
            flip: false,
            valign: None,
            source: None,
            extra: Default::default(),
        }
    }

    fn circle(r: f64) -> TextPath {
        let k = 0.5523 * r;
        let a = |x: f64, y: f64, ix: f64, iy: f64, ox: f64, oy: f64| PathAnchor {
            x,
            y,
            in_x: Some(ix),
            in_y: Some(iy),
            out_x: Some(ox),
            out_y: Some(oy),
            ..Default::default()
        };
        TextPath {
            path: Subpath {
                anchors: vec![
                    a(r, 0.0, 0.0, -k, 0.0, k),
                    a(0.0, r, k, 0.0, -k, 0.0),
                    a(-r, 0.0, 0.0, k, 0.0, -k),
                    a(0.0, -r, -k, 0.0, k, 0.0),
                ],
                closed: true,
            },
            ..line(1.0)
        }
    }

    fn xs(p: &[Placed]) -> Vec<f64> {
        p.iter().map(|g| (g.x * 1e6).round() / 1e6).collect()
    }

    #[test]
    fn the_polyline_scales_measures_flips_and_wraps() {
        let tp = line(1.0);
        let pl = path_polyline(&tp, 200.0);
        assert_eq!(pl.length(), 200.0);
        assert_eq!(point_at_length(&pl, 50.0), [50.0, 0.0]);
        let c = path_polyline(&circle(50.0), 1.0);
        assert!((c.length() - std::f64::consts::TAU * 50.0).abs() < 0.5, "{}", c.length());
        let f = path_polyline(&TextPath { flip: true, ..line(100.0) }, 1.0);
        assert_eq!(f.pts[0], [100.0, 0.0]);
        assert_eq!(point_at_length(&path_polyline(&line(100.0), 1.0), 500.0), [100.0, 0.0]);
    }

    #[test]
    fn glyphs_line_up_by_alignment_start_and_end() {
        let tp = line(100.0);
        let pl = path_polyline(&tp, 1.0);
        let p = place_glyphs(&pl, &tp, &[10.0, 10.0, 10.0], PathAlign::Left);
        assert_eq!(xs(&p), [5.0, 15.0, 25.0]);
        assert!(p.iter().all(|g| g.angle == 0.0));
        let half = TextPath { start: Some(0.5), ..tp.clone() };
        assert_eq!(xs(&place_glyphs(&pl, &half, &[10.0], PathAlign::Left)), [55.0]);
        assert_eq!(xs(&place_glyphs(&pl, &tp, &[10.0, 10.0], PathAlign::Center)), [45.0, 55.0]);
        assert_eq!(xs(&place_glyphs(&pl, &tp, &[10.0, 10.0], PathAlign::Right)), [85.0, 95.0]);
        let many = place_glyphs(&pl, &tp, &[10.0; 15], PathAlign::Left);
        assert_eq!((many.len(), many.last().unwrap().index), (10, 9));
        let quarter = TextPath { end: Some(0.25), ..tp.clone() };
        assert_eq!(span_end(&quarter, 100.0, 0.0), 25.0);
        let mid = TextPath { start: Some(0.2), end: Some(0.6), ..tp.clone() };
        assert_eq!(xs(&place_glyphs(&pl, &mid, &[10.0, 10.0], PathAlign::Center)), [35.0, 45.0]);
        let back = TextPath { start: Some(0.6), end: Some(0.2), ..tp.clone() };
        assert!(place_glyphs(&pl, &back, &[10.0], PathAlign::Left).is_empty());
    }

    #[test]
    fn on_a_circle_glyphs_turn_and_a_closed_path_wraps_the_seam() {
        let tp = circle(100.0);
        let pl = path_polyline(&tp, 1.0);
        let p = place_glyphs(&pl, &tp, &[1.0], PathAlign::Left);
        assert!((p[0].x - 100.0).abs() < 0.1 && (p[0].angle - std::f64::consts::FRAC_PI_2).abs() < 0.02, "{p:?}");
        let wrap = TextPath { start: Some(0.9), end: Some(0.1), ..tp.clone() };
        let q = place_glyphs(&pl, &wrap, &[20.0; 4], PathAlign::Left);
        assert_eq!(q.len(), 4);
    }

    #[test]
    fn valign_moves_along_the_normal_and_bounds_hug_the_glyphs() {
        let base = Placed { index: 0, x: 0.0, y: 0.0, angle: 0.0 };
        let mut a = [base];
        align_to_path(&mut a, VAlign::Ascender, 8.0, 2.0);
        assert_eq!(a[0].y, 8.0);
        let mut d = [base];
        align_to_path(&mut d, VAlign::Descender, 8.0, 2.0);
        assert_eq!(d[0].y, -2.0);
        let mut c = [base];
        align_to_path(&mut c, VAlign::Center, 8.0, 2.0);
        assert_eq!(c[0].y, 3.0);
        let mut t = [Placed { angle: std::f64::consts::FRAC_PI_2, ..base }];
        align_to_path(&mut t, VAlign::Ascender, 8.0, 2.0);
        assert!((t[0].x + 8.0).abs() < 1e-9);
        let (lo, hi) = placed_bounds(&[base], &[10.0], 10.0).unwrap();
        assert_eq!((lo[1], hi[1]), (-9.5, 3.0));
    }

    #[test]
    fn the_local_frame_inverts_exactly() {
        let sub = Subpath {
            anchors: vec![
                PathAnchor { x: 30.0, y: 40.0, out_x: Some(10.0), out_y: Some(5.0), ..Default::default() },
                PathAnchor::corner(90.0, 70.0),
            ],
            closed: false,
        };
        let local = to_text_path(&sub, [20.0, 10.0], 0.4, 32.0);
        let back = from_text_path(&local, [20.0, 10.0], 0.4, 32.0);
        assert!(
            same_subpath(&back, &sub)
                || back.anchors.iter().zip(&sub.anchors).all(|(a, b)| (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9)
        );
        let tp = TextPath { path: local, ..line(1.0) };
        let v: serde_json::Value = serde_json::to_value(&tp).unwrap();
        assert!(v.get("start").is_none() && v.get("flip").is_none());
        let with = TextPath { source: Some(PathSource { layer: "L".into(), shape: "s".into() }), flip: true, ..tp };
        let v = serde_json::to_value(&with).unwrap();
        assert_eq!(v["source"]["shape"], "s");
        assert_eq!(serde_json::from_value::<TextPath>(v).unwrap(), with);
        assert_eq!(nearest_length(&path_polyline(&line(100.0), 1.0), [40.0, 7.0]), 40.0);
    }
}
