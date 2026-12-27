//! Shape tool geometry and quick-shape recognition (happypaint
//! `engine/stroke/shape-tool.ts`, `quick-shape.ts`).

use std::f64::consts::{PI, TAU};

pub type Pt = [f64; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ShapeKind {
    #[default]
    Line,
    Ellipse,
    Rect,
    Polygon,
    /// A polygon of 2n vertices alternating the outer and inner radius
    /// (v0.242.0), so polygon editing applies as is.
    Star,
    /// Freehand (v0.244.0): no drag geometry here; the canvas collects the
    /// pointer's path and fits it (`vector::pencil`).
    Pencil,
    /// The Blob Brush (happypaint v0.252.15): a freehand stroke painted as a
    /// filled shape at the brush size, merged with same-colour shapes.
    Blob,
    /// Joins two shapes and follows them (happypaint v0.254.0); its route
    /// is `vector::connectors`'.
    Connector,
    /// Vector layers only (happypaint v0.259.1): `vector::shape_extra` builds
    /// these three.
    Arc,
    Spiral,
    Grid,
}

impl ShapeKind {
    /// Drawn freehand (the Pencil and the Blob Brush): no drag geometry.
    pub fn is_freehand(self) -> bool {
        matches!(self, ShapeKind::Pencil | ShapeKind::Blob)
    }

    /// Arc, Spiral and Rectangular Grid: drawn on a vector layer only.
    pub fn is_extra(self) -> bool {
        matches!(self, ShapeKind::Arc | ShapeKind::Spiral | ShapeKind::Grid)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Line {
        a: Pt,
        b: Pt,
    },
    /// `rot`: radians about the centre (a QuickShape turned after its snap).
    Rect {
        cx: f64,
        cy: f64,
        hw: f64,
        hh: f64,
        rot: f64,
    },
    Ellipse {
        cx: f64,
        cy: f64,
        rx: f64,
        ry: f64,
        rot: f64,
    },
    Polygon {
        pts: Vec<Pt>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragOpts {
    /// Shift: square/circle, 45° lines, 15° polygon rotation.
    pub constrain: bool,
    /// Alt: grow from the press point.
    pub from_center: bool,
    /// Vertex count for `Polygon`, point count for `Star`.
    pub sides: u32,
    /// `Star` only: inner radius / outer radius.
    pub inner: f64,
}

impl Default for DragOpts {
    fn default() -> Self {
        Self { constrain: false, from_center: false, sides: 6, inner: DEFAULT_INNER }
    }
}

/// Star inner radius as a fraction of the outer one (v0.242.0).
pub const MIN_INNER: f64 = 0.1;
pub const MAX_INNER: f64 = 0.95;
pub const DEFAULT_INNER: f64 = 0.5;

/// A usable star inner ratio from any input; junk falls back to 0.5.
pub fn clamp_inner(n: f64) -> f64 {
    if !n.is_finite() { DEFAULT_INNER } else { n.clamp(MIN_INNER, MAX_INNER) }
}

const MIN_DRAG: f64 = 2.0;
/// Shift's rotation step: 15°.
pub const ANGLE_STEP: f64 = PI / 12.0;

pub fn clamp_sides(n: f64) -> u32 {
    if !n.is_finite() { 3 } else { n.round().clamp(3.0, 12.0) as u32 }
}

pub fn snap45(from: Pt, to: Pt) -> Pt {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let len = dx.hypot(dy);
    let a = (dy.atan2(dx) / (PI / 4.0)).round() * (PI / 4.0);
    [from[0] + len * a.cos(), from[1] + len * a.sin()]
}

/// The shape from a drag `a → b` (`dragShape`); `None` for a tap.
pub fn drag_shape(kind: ShapeKind, a: Pt, b: Pt, o: DragOpts) -> Option<Shape> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    if dx.hypot(dy) < MIN_DRAG {
        return None;
    }
    Some(match kind {
        ShapeKind::Pencil | ShapeKind::Blob | ShapeKind::Connector | ShapeKind::Arc | ShapeKind::Spiral | ShapeKind::Grid => return None,
        ShapeKind::Line => {
            let from = if o.from_center { [a[0] - dx, a[1] - dy] } else { a };
            Shape::Line { a: from, b: if o.constrain { snap45(from, b) } else { b } }
        }
        ShapeKind::Polygon | ShapeKind::Star => {
            let n = o.sides.clamp(3, 12);
            let r = dx.hypot(dy);
            let mut rot = dy.atan2(dx);
            if o.constrain {
                rot = (rot / ANGLE_STEP).round() * ANGLE_STEP;
            }
            if kind == ShapeKind::Star {
                let ri = r * clamp_inner(o.inner);
                return Some(Shape::Polygon {
                    pts: (0..2 * n)
                        .map(|i| {
                            let t = rot + i as f64 * PI / n as f64;
                            let rr = if i % 2 == 0 { r } else { ri };
                            [a[0] + rr * t.cos(), a[1] + rr * t.sin()]
                        })
                        .collect(),
                });
            }
            Shape::Polygon {
                pts: (0..n)
                    .map(|i| {
                        let t = rot + i as f64 * TAU / n as f64;
                        [a[0] + r * t.cos(), a[1] + r * t.sin()]
                    })
                    .collect(),
            }
        }
        ShapeKind::Rect | ShapeKind::Ellipse => {
            let sign = |v: f64| if v < 0.0 { -1.0 } else { 1.0 };
            let (cx, cy, hw, hh) = if o.constrain {
                let s = dx.abs().max(dy.abs());
                let h = if o.from_center { s } else { s / 2.0 };
                if o.from_center { (a[0], a[1], h, h) } else { (a[0] + sign(dx) * h, a[1] + sign(dy) * h, h, h) }
            } else if o.from_center {
                (a[0], a[1], dx.abs(), dy.abs())
            } else {
                (a[0] + dx / 2.0, a[1] + dy / 2.0, dx.abs() / 2.0, dy.abs() / 2.0)
            };
            let (hw, hh) = (hw.max(1.0), hh.max(1.0));
            if kind == ShapeKind::Rect {
                Shape::Rect { cx, cy, hw, hh, rot: 0.0 }
            } else {
                Shape::Ellipse { cx, cy, rx: hw, ry: hh, rot: 0.0 }
            }
        }
    })
}

fn sample_edges(corners: &[Pt], step: f64, closed: bool) -> Vec<Pt> {
    let mut out = Vec::new();
    let n = corners.len();
    let segs = if closed { n } else { n.saturating_sub(1) };
    for i in 0..segs {
        let (a, b) = (corners[i], corners[(i + 1) % n]);
        let k = ((b[0] - a[0]).hypot(b[1] - a[1]) / step).ceil().max(1.0) as usize;
        for j in 0..k {
            let f = j as f64 / k as f64;
            out.push([a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]);
        }
    }
    if let Some(&last) = if closed { corners.first() } else { corners.last() } {
        out.push(last);
    }
    out
}

/// Points along the outline, at most `step` apart; closed shapes repeat the start.
pub fn sample_path(s: &Shape, step: f64) -> Vec<Pt> {
    match s {
        Shape::Line { a, b } => sample_edges(&[*a, *b], step, false),
        Shape::Rect { cx, cy, hw, hh, rot } => {
            let c = [*cx, *cy];
            let corners = [[cx - hw, cy - hh], [cx + hw, cy - hh], [cx + hw, cy + hh], [cx - hw, cy + hh]].map(|p| rotate_pt(p, c, *rot));
            sample_edges(&corners, step, true)
        }
        Shape::Polygon { pts } => sample_edges(pts, step, true),
        Shape::Ellipse { cx, cy, rx, ry, rot } => {
            let (cos, sin) = (rot.cos(), rot.sin());
            let p = PI * (3.0 * (rx + ry) - ((3.0 * rx + ry) * (rx + 3.0 * ry)).sqrt());
            let n = ((p / step).ceil() as usize).max(16);
            (0..=n)
                .map(|i| {
                    let t = i as f64 / n as f64 * TAU;
                    let (x, y) = (rx * t.cos(), ry * t.sin());
                    [cx + cos * x - sin * y, cy + sin * x + cos * y]
                })
                .collect()
        }
    }
}

/// The closed outline as a polygon (for fills); lines have none.
pub fn outline(s: &Shape) -> Option<Vec<Pt>> {
    match s {
        Shape::Line { .. } => None,
        other => Some(sample_path(other, 2.0)),
    }
}

fn rotate_pt(p: Pt, c: Pt, ang: f64) -> Pt {
    if ang == 0.0 {
        return p;
    }
    let (cos, sin) = (ang.cos(), ang.sin());
    let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
    [c[0] + cos * dx - sin * dy, c[1] + sin * dx + cos * dy]
}

fn poly_center(pts: &[Pt]) -> Pt {
    let n = pts.len().max(1) as f64;
    let (x, y) = pts.iter().fold((0.0, 0.0), |(x, y), p| (x + p[0], y + p[1]));
    [x / n, y / n]
}

/// QuickShape with the pen still down after the snap (happypaint
/// `holdDragShape`, v0.211.5): reshape `base`, the shape as it snapped, for a
/// pen that was at `from` at the snap and is now at `to`.
///
/// A line's free end follows the pen. A closed shape scales and turns about
/// its centre so that the outline point the pen held stays under the pen.
/// Always computed from `base`, so it cannot drift. `constrain` (Shift) locks
/// a line to 45° and a turn to 15° steps.
pub fn hold_drag_shape(base: &Shape, from: Pt, to: Pt, constrain: bool) -> Shape {
    let c = match base {
        Shape::Line { a, .. } => return Shape::Line { a: *a, b: if constrain { snap45(*a, to) } else { to } },
        Shape::Polygon { pts } => poly_center(pts),
        Shape::Rect { cx, cy, .. } | Shape::Ellipse { cx, cy, .. } => [*cx, *cy],
    };
    let (r0, r1) = (dist(from, c), dist(to, c));
    // A pen that snapped on the centre has no lever arm.
    if r0 < 1.0 {
        return base.clone();
    }
    // Dragged onto the centre: keep a 1 px shape at the angle it had.
    let turn = if r1 < 1e-6 { 0.0 } else { (to[1] - c[1]).atan2(to[0] - c[0]) - (from[1] - c[1]).atan2(from[0] - c[0]) };
    let k = r1.max(1.0) / r0;
    let snap = |a: f64| if constrain { (a / ANGLE_STEP).round() * ANGLE_STEP } else { a };
    match base {
        Shape::Polygon { pts } => {
            // Like the rotate knob, the first vertex's bearing is the polygon's angle.
            let from = pts.first().map_or(0.0, |p| (p[1] - c[1]).atan2(p[0] - c[0]));
            let d = snap(from + turn) - from;
            let pts = pts
                .iter()
                .map(|v| {
                    let r = rotate_pt(*v, c, d);
                    [c[0] + (r[0] - c[0]) * k, c[1] + (r[1] - c[1]) * k]
                })
                .collect();
            Shape::Polygon { pts }
        }
        Shape::Ellipse { cx, cy, rx, ry, rot } => {
            Shape::Ellipse { cx: *cx, cy: *cy, rx: (rx * k).max(1.0), ry: (ry * k).max(1.0), rot: snap(rot + turn) }
        }
        Shape::Rect { cx, cy, hw, hh, rot } => {
            Shape::Rect { cx: *cx, cy: *cy, hw: (hw * k).max(1.0), hh: (hh * k).max(1.0), rot: snap(rot + turn) }
        }
        Shape::Line { .. } => base.clone(),
    }
}

fn dist(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn seg_dist(p: Pt, a: Pt, b: Pt) -> f64 {
    let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = vx * vx + vy * vy;
    if l2 == 0.0 {
        return dist(p, a);
    }
    let t = (((p[0] - a[0]) * vx + (p[1] - a[1]) * vy) / l2).clamp(0.0, 1.0);
    dist(p, [a[0] + vx * t, a[1] + vy * t])
}

fn rdp(pts: &[Pt], eps: f64) -> Vec<Pt> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let (a, b) = (pts[0], pts[pts.len() - 1]);
    let (mut idx, mut max) = (0, 0.0);
    for (i, p) in pts.iter().enumerate().take(pts.len() - 1).skip(1) {
        let d = seg_dist(*p, a, b);
        if d > max {
            (idx, max) = (i, d);
        }
    }
    if max > eps {
        let mut l = rdp(&pts[..=idx], eps);
        let r = rdp(&pts[idx..], eps);
        l.pop();
        l.extend(r);
        l
    } else {
        vec![a, b]
    }
}

/// Recognise a held stroke as a line, rect, polygon or ellipse (`recognizeShape`).
pub fn recognize(pts: &[Pt], shift: bool) -> Option<Shape> {
    if pts.len() < 8 {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in pts {
        (x0, y0, x1, y1) = (x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1]));
    }
    let diag = (x1 - x0).hypot(y1 - y0);
    if diag < 24.0 {
        return None;
    }
    let (start, end) = (pts[0], pts[pts.len() - 1]);
    let closed = dist(start, end) < 0.22 * diag;
    if !closed {
        let len = dist(start, end).max(1e-9);
        let max_perp = pts
            .iter()
            .map(|p| ((end[0] - start[0]) * (start[1] - p[1]) - (start[0] - p[0]) * (end[1] - start[1])).abs() / len)
            .fold(0.0, f64::max);
        if max_perp < 0.1 * len {
            return Some(Shape::Line { a: start, b: if shift { snap45(start, end) } else { end } });
        }
        return None;
    }
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (rx, ry) = (((x1 - x0) / 2.0).max(1.0), ((y1 - y0) / 2.0).max(1.0));
    let ellipse_err =
        pts.iter().map(|p| (((p[0] - cx) / rx).hypot((p[1] - cy) / ry) - 1.0).abs() * rx.min(ry)).sum::<f64>() / pts.len() as f64;
    let mut corners = rdp(pts, 0.04 * diag);
    if corners.len() > 1 && dist(corners[corners.len() - 1], corners[0]) < 0.06 * diag {
        corners.pop();
    }
    let n = corners.len();
    let poly_err = if n < 3 {
        f64::INFINITY
    } else {
        pts.iter().map(|p| (0..n).map(|i| seg_dist(*p, corners[i], corners[(i + 1) % n])).fold(f64::INFINITY, f64::min)).sum::<f64>()
            / pts.len() as f64
    };
    if poly_err < ellipse_err && (3..=8).contains(&n) {
        let bbox = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        if n == 4 && bbox.iter().all(|b| corners.iter().any(|c| dist(*b, *c) < 0.14 * diag)) {
            let (mut hw, mut hh) = ((x1 - x0) / 2.0, (y1 - y0) / 2.0);
            if shift {
                let m = hw.max(hh);
                (hw, hh) = (m, m);
            }
            return Some(Shape::Rect { cx, cy, hw, hh, rot: 0.0 });
        }
        return Some(Shape::Polygon { pts: corners });
    }
    if shift {
        let r = (rx + ry) / 2.0;
        return Some(Shape::Ellipse { cx, cy, rx: r, ry: r, rot: 0.0 });
    }
    Some(Shape::Ellipse { cx, cy, rx, ry, rot: 0.0 })
}

/// Bézier circle constant: a quarter arc's handle length per radius.
pub const KAPPA: f64 = 4.0 * (std::f64::consts::SQRT_2 - 1.0) / 3.0;

/// A Shape-tool shape as an editable path (happypaint `shapeToSubpath`): a
/// line is open; rects and polygons are closed corners; an ellipse is four
/// smooth anchors at 0°, 90°, 180°, 270° with κ-long tangent handles,
/// rotated about its centre.
pub fn shape_to_subpath(s: &Shape) -> crate::bezier::Subpath {
    use crate::bezier::{AnchorKind, PathAnchor, Subpath};
    let c = PathAnchor::corner;
    match s {
        Shape::Line { a, b } => Subpath { anchors: vec![c(a[0], a[1]), c(b[0], b[1])], closed: false },
        Shape::Polygon { pts } => Subpath { anchors: pts.iter().map(|p| c(p[0], p[1])).collect(), closed: true },
        Shape::Rect { cx, cy, hw, hh, rot } | Shape::Ellipse { cx, cy, rx: hw, ry: hh, rot } => {
            let (sin, cos) = rot.sin_cos();
            let vec = |dx: f64, dy: f64| [cos * dx - sin * dy, sin * dx + cos * dy];
            let at = |dx: f64, dy: f64| {
                let v = vec(dx, dy);
                [cx + v[0], cy + v[1]]
            };
            if matches!(s, Shape::Rect { .. }) {
                let anchors = [at(-hw, -hh), at(*hw, -hh), at(*hw, *hh), at(-hw, *hh)].map(|p| c(p[0], p[1])).to_vec();
                return Subpath { anchors, closed: true };
            }
            let (kx, ky) = (KAPPA * hw, KAPPA * hh);
            let anchors = [[*hw, 0.0, 0.0, ky], [0.0, *hh, -kx, 0.0], [-hw, 0.0, 0.0, -ky], [0.0, -hh, kx, 0.0]]
                .map(|[ax, ay, tx, ty]| {
                    let (p, o) = (at(ax, ay), vec(tx, ty));
                    PathAnchor {
                        x: p[0],
                        y: p[1],
                        out_x: Some(o[0]),
                        out_y: Some(o[1]),
                        in_x: Some(-o[0]),
                        in_y: Some(-o[1]),
                        kind: AnchorKind::Smooth,
                        radius: None,
                    }
                })
                .to_vec();
            Subpath { anchors, closed: true }
        }
    }
}

#[cfg(test)]
mod subpath_tests {
    //! Ported from `shape-paths.test.ts`.
    use super::*;
    use crate::bezier::{AnchorKind, cubic_at, segment_controls};

    #[test]
    fn a_circles_arcs_stay_on_the_circle() {
        let r = 100.0;
        let sub = shape_to_subpath(&Shape::Ellipse { cx: 300.0, cy: 200.0, rx: r, ry: r, rot: 0.0 });
        assert!(sub.closed);
        assert_eq!(sub.anchors.len(), 4);
        for i in 0..4 {
            let c = segment_controls(&sub.anchors[i], &sub.anchors[(i + 1) % 4]);
            for k in 0..=20 {
                let p = cubic_at(&c, f64::from(k) / 20.0);
                assert!(((p[0] - 300.0).hypot(p[1] - 200.0) - r).abs() < r * 0.0003);
            }
        }
    }

    #[test]
    fn ellipse_anchors_and_handles() {
        let sub = shape_to_subpath(&Shape::Ellipse { cx: 0.0, cy: 0.0, rx: 40.0, ry: 20.0, rot: 0.0 });
        assert_eq!(sub.anchors.iter().map(|a| [a.x, a.y]).collect::<Vec<_>>(), [[40.0, 0.0], [0.0, 20.0], [-40.0, 0.0], [0.0, -20.0]]);
        assert!((sub.anchors[0].out_y.unwrap() - KAPPA * 20.0).abs() < 1e-9);
        assert!((sub.anchors[0].in_y.unwrap() + KAPPA * 20.0).abs() < 1e-9);
        assert!((sub.anchors[1].out_x.unwrap() + KAPPA * 40.0).abs() < 1e-9);
        let rot = shape_to_subpath(&Shape::Ellipse { cx: 10.0, cy: 10.0, rx: 40.0, ry: 20.0, rot: std::f64::consts::FRAC_PI_2 });
        assert!((rot.anchors[0].x - 10.0).abs() < 1e-9 && (rot.anchors[0].y - 50.0).abs() < 1e-9);
        assert!((rot.anchors[0].out_x.unwrap() + KAPPA * 20.0).abs() < 1e-9 && rot.anchors[0].out_y.unwrap().abs() < 1e-9);
    }

    #[test]
    fn rects_polygons_and_lines() {
        let sub = shape_to_subpath(&Shape::Rect { cx: 0.0, cy: 0.0, hw: 30.0, hh: 10.0, rot: 0.0 });
        assert!(sub.closed);
        assert_eq!(
            sub.anchors.iter().map(|a| [a.x, a.y]).collect::<Vec<_>>(),
            [[-30.0, -10.0], [30.0, -10.0], [30.0, 10.0], [-30.0, 10.0]]
        );
        assert!(sub.anchors.iter().all(|a| a.kind == AnchorKind::Corner));
        let r = shape_to_subpath(&Shape::Rect { cx: 0.0, cy: 0.0, hw: 30.0, hh: 10.0, rot: std::f64::consts::PI });
        assert!((r.anchors[0].x - 30.0).abs() < 1e-9 && (r.anchors[0].y - 10.0).abs() < 1e-9);
        let tri = shape_to_subpath(&Shape::Polygon { pts: vec![[0.0, 0.0], [10.0, 0.0], [5.0, 8.0]] });
        assert!(tri.closed && tri.anchors.len() == 3);
        let line = shape_to_subpath(&Shape::Line { a: [1.0, 2.0], b: [3.0, 4.0] });
        assert!(!line.closed);
        assert_eq!(line.anchors.iter().map(|a| [a.x, a.y]).collect::<Vec<_>>(), [[1.0, 2.0], [3.0, 4.0]]);
    }
}
