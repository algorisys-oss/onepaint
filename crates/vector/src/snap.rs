//! Smart guides (happypaint `engine/vector/smart-snap.ts`): a dragged
//! shape, a resized side, a moved point or a new anchor lines up with the
//! other shapes (edges, centres, anchor points), the document and guide
//! lines, and the overlay shows what it lined up with.
//!
//! Pure maths. Build [`SnapTargets`] once when a drag starts (from what the
//! drag is not moving), then query per pointer move: sorted x and y lists
//! (binary search) and a hash grid of anchor points.

use onepaint_stroke::bezier::PathSpec;
use std::collections::HashMap;
use std::f64::consts::PI;

pub type Pt = [f64; 2];
/// `[x, y, width, height]`.
pub type Box4 = [f64; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
}

/// A value on one axis and its source's extent along the other (±∞: a
/// full-length guide).
#[derive(Clone, Copy, Debug)]
struct AxisTarget {
    v: f64,
    lo: f64,
    hi: f64,
}

/// What a drag can snap to.
#[derive(Clone, Debug, Default)]
pub struct SnapTargets {
    xs: Vec<AxisTarget>,
    ys: Vec<AxisTarget>,
    anchors: HashMap<(i64, i64), Vec<Pt>>,
    /// Grid step in doc px (0: no grid snapping).
    grid: f64,
    boxes: Vec<Box4>,
}

/// A guide to draw: `X` is the vertical line x = `at` from y = `from` to
/// `to`; `Y` the horizontal one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapLine {
    pub axis: Axis,
    pub at: f64,
    pub from: f64,
    pub to: f64,
}

/// An equal gap: along `axis` from `from` to `to`, at `at` on the other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapGap {
    pub axis: Axis,
    pub from: f64,
    pub to: f64,
    pub at: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SnapHint {
    pub lines: Vec<SnapLine>,
    /// Equal spacing: the gaps that came out equal.
    pub gaps: Vec<SnapGap>,
    /// Matched points (× marks).
    pub points: Vec<Pt>,
    /// An anchor snapped onto.
    pub ring: Option<Pt>,
    /// Rotation: the edge the turned shape came parallel to.
    pub segs: Vec<(Pt, Pt)>,
}

impl SnapHint {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.gaps.is_empty() && self.ring.is_none() && self.segs.is_empty()
    }
}

/// A guide line of the document: `X(v)` vertical, `Y(v)` horizontal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Guide {
    X(f64),
    Y(f64),
}

const CELL: f64 = 64.0;
const EPS: f64 = 1e-6;

fn cell(p: Pt) -> (i64, i64) {
    ((p[0] / CELL).floor() as i64, (p[1] / CELL).floor() as i64)
}

fn ok_box(b: &Box4) -> bool {
    b[2] >= 0.0 && b[3] >= 0.0 && b[0].is_finite() && b[1].is_finite()
}

/// The targets for a drag: boxes give left / centre / right and top /
/// middle / bottom; anchors give their x and y and point snapping; guides
/// are full-length; `grid` is the grid step when grid snapping is on.
pub fn build_snap_targets(boxes: &[Box4], anchors: &[Pt], guides: &[Guide], grid: f64) -> SnapTargets {
    let mut t = SnapTargets { grid: grid.max(0.0), ..Default::default() };
    for b in boxes.iter().filter(|b| ok_box(b)) {
        let (x1, y1) = (b[0] + b[2], b[1] + b[3]);
        for v in [b[0], b[0] + b[2] / 2.0, x1] {
            t.xs.push(AxisTarget { v, lo: b[1], hi: y1 });
        }
        for v in [b[1], b[1] + b[3] / 2.0, y1] {
            t.ys.push(AxisTarget { v, lo: b[0], hi: x1 });
        }
        t.boxes.push(*b);
    }
    for p in anchors.iter().filter(|p| p[0].is_finite() && p[1].is_finite()) {
        t.xs.push(AxisTarget { v: p[0], lo: p[1], hi: p[1] });
        t.ys.push(AxisTarget { v: p[1], lo: p[0], hi: p[0] });
        t.anchors.entry(cell(*p)).or_default().push(*p);
    }
    for g in guides {
        match *g {
            Guide::X(v) => t.xs.push(AxisTarget { v, lo: f64::NEG_INFINITY, hi: f64::INFINITY }),
            Guide::Y(v) => t.ys.push(AxisTarget { v, lo: f64::NEG_INFINITY, hi: f64::INFINITY }),
        }
    }
    t.xs.sort_by(|a, b| a.v.total_cmp(&b.v));
    t.ys.sort_by(|a, b| a.v.total_cmp(&b.v));
    t
}

impl SnapTargets {
    fn list(&self, axis: Axis) -> &[AxisTarget] {
        match axis {
            Axis::X => &self.xs,
            Axis::Y => &self.ys,
        }
    }
}

fn lower_bound(list: &[AxisTarget], v: f64) -> usize {
    list.partition_point(|t| t.v < v)
}

fn nearest(list: &[AxisTarget], grid: f64, v: f64, tol: f64) -> Option<f64> {
    let mut best = None;
    let mut best_d = tol;
    let i = lower_bound(list, v);
    for j in [i.wrapping_sub(1), i] {
        if let Some(t) = list.get(j) {
            let d = (t.v - v).abs();
            if d <= best_d {
                best_d = d;
                best = Some(t.v);
            }
        }
    }
    if grid > 0.0 {
        let g = (v / grid).round() * grid;
        // A shape beats the grid at the same distance: it is what the eye sees.
        if (g - v).abs() < best_d || (best.is_none() && (g - v).abs() <= tol) {
            best = Some(g);
        }
    }
    best
}

fn extent_at(list: &[AxisTarget], v: f64) -> Option<(f64, f64)> {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for t in list[lower_bound(list, v - EPS)..].iter().take_while(|t| t.v <= v + EPS) {
        lo = lo.min(t.lo);
        hi = hi.max(t.hi);
    }
    (lo <= hi).then_some((lo, hi))
}

fn line_at(t: &SnapTargets, axis: Axis, v: f64, lo: f64, hi: f64) -> Option<SnapLine> {
    let (elo, ehi) = extent_at(t.list(axis), v)?;
    Some(SnapLine { axis, at: v, from: elo.min(lo), to: ehi.max(hi) })
}

/// Snap one value on one axis (a resized side, a point's x or y).
pub fn snap_value(t: &SnapTargets, axis: Axis, v: f64, tol: f64) -> Option<f64> {
    nearest(t.list(axis), t.grid, v, tol)
}

/// Equal spacing on one axis: among the boxes in the moving box's row, the
/// place that makes both neighbour gaps equal, or that repeats a gap
/// already in the row; the nearest within `tol` and the gaps to draw.
pub fn snap_spacing(t: &SnapTargets, bx: Box4, tol: f64, axis: Axis) -> Option<(f64, Vec<SnapGap>)> {
    let (a0, a1) = match axis {
        Axis::X => (0, 2),
        Axis::Y => (1, 3),
    };
    let (o0, o1) = (1 - a0, 3 - (a1 - 2));
    let lo = |b: &Box4| b[a0];
    let size = |b: &Box4| b[a1];
    let hi = |b: &Box4| b[a0] + b[a1];
    let olo = |b: &Box4| b[o0];
    let ohi = |b: &Box4| b[o0] + b[o1];
    let row: Vec<Box4> = t
        .boxes
        .iter()
        .copied()
        .filter(|b| olo(b) < ohi(&bx) && ohi(b) > olo(&bx) && !(lo(b) <= lo(&bx) && hi(b) >= hi(&bx)) && size(b) > 0.0)
        .collect();
    if row.is_empty() {
        return None;
    }
    let mid = lo(&bx) + size(&bx) / 2.0;
    let before = row.iter().filter(|b| hi(b) <= mid).max_by(|a, b| hi(a).total_cmp(&hi(b))).copied();
    let after = row.iter().filter(|b| lo(b) >= mid).min_by(|a, b| lo(a).total_cmp(&lo(b))).copied();
    let mut sorted = row.clone();
    sorted.sort_by(|a, b| lo(a).total_cmp(&lo(b)));
    let existing: Vec<(f64, Box4, Box4)> = sorted.windows(2).map(|w| (lo(&w[1]) - hi(&w[0]), w[0], w[1])).filter(|e| e.0 > 0.5).collect();
    let at = (olo(&bx) + ohi(&bx)) / 2.0;
    let bar = |from: f64, to: f64, a: &Box4, b: Option<&Box4>| SnapGap {
        axis,
        from,
        to,
        at: b.map_or(at, |b| (olo(a).max(olo(b)) + ohi(a).min(ohi(b))) / 2.0),
    };
    let mut cands: Vec<(f64, Vec<SnapGap>)> = Vec::new();
    if let (Some(b), Some(a)) = (before, after) {
        let g = (lo(&a) - hi(&b) - size(&bx)) / 2.0;
        if g > 0.5 {
            let p = hi(&b) + g;
            cands.push((p - lo(&bx), vec![bar(hi(&b), p, &b, None), bar(p + size(&bx), lo(&a), &a, None)]));
        }
    }
    for (g, ea, eb) in &existing {
        if let Some(b) = before
            && Some(*eb) != after
        {
            let p = hi(&b) + g;
            cands.push((p - lo(&bx), vec![bar(hi(&b), p, &b, None), bar(hi(ea), lo(eb), ea, Some(eb))]));
        }
        if let Some(a) = after
            && Some(*ea) != before
        {
            let p = lo(&a) - g - size(&bx);
            cands.push((p - lo(&bx), vec![bar(p + size(&bx), lo(&a), &a, None), bar(hi(ea), lo(eb), ea, Some(eb))]));
        }
    }
    let mut best: Option<(f64, Vec<SnapGap>)> = None;
    for c in cands {
        if c.0.abs() <= tol && best.as_ref().is_none_or(|b| c.0.abs() < b.0.abs()) {
            best = Some(c);
        }
    }
    best
}

fn edges(b: &Box4, axis: Axis) -> [f64; 3] {
    match axis {
        Axis::X => [b[0], b[0] + b[2] / 2.0, b[0] + b[2]],
        Axis::Y => [b[1], b[1] + b[3] / 2.0, b[1] + b[3]],
    }
}

fn snapped_exact(t: &SnapTargets, axis: Axis, r: &Box4) -> bool {
    edges(r, axis).iter().any(|&v| extent_at(t.list(axis), v).is_some())
}

/// The result of [`snap_move`]: the shift to add and what to draw.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapped {
    pub dx: f64,
    pub dy: f64,
    pub hint: SnapHint,
}

/// Snap a moved box: each axis on its own, left / centre / right (top /
/// middle / bottom) to the nearest target, or equal spacing when nearer.
pub fn snap_move(t: &SnapTargets, bx: Box4, tol: f64) -> Snapped {
    let pick = |axis: Axis| {
        let mut best = 0.0;
        let mut best_d = f64::INFINITY;
        for v in edges(&bx, axis) {
            if let Some(s) = snap_value(t, axis, v, tol)
                && (s - v).abs() < best_d
            {
                best_d = (s - v).abs();
                best = s - v;
            }
        }
        best
    };
    let (mut dx, mut dy) = (pick(Axis::X), pick(Axis::Y));
    let edge_x = dx != 0.0 || snapped_exact(t, Axis::X, &bx);
    let edge_y = dy != 0.0 || snapped_exact(t, Axis::Y, &bx);
    let mut gaps = Vec::new();
    let sx = snap_spacing(t, bx, tol, Axis::X).filter(|s| !edge_x || s.0.abs() < dx.abs());
    if let Some(s) = &sx {
        dx = s.0;
    }
    let sy = snap_spacing(t, [bx[0] + dx, bx[1], bx[2], bx[3]], tol, Axis::Y).filter(|s| !edge_y || s.0.abs() < dy.abs());
    if let Some(s) = &sy {
        dy = s.0;
    }
    let r = [bx[0] + dx, bx[1] + dy, bx[2], bx[3]];
    let on_x = sx.is_none() && (dx != 0.0 || snapped_exact(t, Axis::X, &r));
    let on_y = sy.is_none() && (dy != 0.0 || snapped_exact(t, Axis::Y, &r));
    let mut hint = box_hint(t, &r, on_x, on_y);
    gaps.extend(sx.into_iter().flat_map(|s| s.1));
    gaps.extend(sy.into_iter().flat_map(|s| s.1));
    hint.gaps = gaps;
    Snapped { dx, dy, hint }
}

fn box_hint(t: &SnapTargets, r: &Box4, on_x: bool, on_y: bool) -> SnapHint {
    let mut lines = Vec::new();
    if on_x {
        lines.extend(edges(r, Axis::X).iter().filter_map(|&v| line_at(t, Axis::X, v, r[1], r[1] + r[3])));
    }
    if on_y {
        lines.extend(edges(r, Axis::Y).iter().filter_map(|&v| line_at(t, Axis::Y, v, r[0], r[0] + r[2])));
    }
    let mut points = Vec::new();
    for l in &lines {
        for e in [l.from, l.to].into_iter().filter(|e| e.is_finite()) {
            points.push(if l.axis == Axis::X { [l.at, e] } else { [e, l.at] });
        }
    }
    SnapHint { lines, points, ..Default::default() }
}

/// A snapped point: where it went, what to draw, and whether it moved onto
/// anything.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PointSnap {
    pub p: Pt,
    pub hint: SnapHint,
    pub snapped: bool,
}

/// Snap a point (a moved anchor, a Pen anchor, a Shape corner, a handle):
/// an anchor within `tol` wins outright; otherwise each allowed axis aligns
/// on its own.
pub fn snap_point(t: &SnapTargets, p: Pt, tol: f64, sides: (bool, bool)) -> PointSnap {
    if sides.0
        && sides.1
        && let Some(a) = nearest_anchor(t, p, tol)
    {
        return PointSnap { p: a, hint: SnapHint { ring: Some(a), ..Default::default() }, snapped: true };
    }
    let sx = if sides.0 { snap_value(t, Axis::X, p[0], tol) } else { None };
    let sy = if sides.1 { snap_value(t, Axis::Y, p[1], tol) } else { None };
    let out = [sx.unwrap_or(p[0]), sy.unwrap_or(p[1])];
    let mut lines = Vec::new();
    if let Some(v) = sx {
        lines.extend(line_at(t, Axis::X, v, out[1], out[1]));
    }
    if let Some(v) = sy {
        lines.extend(line_at(t, Axis::Y, v, out[0], out[0]));
    }
    let points = if lines.is_empty() { Vec::new() } else { vec![out] };
    PointSnap { p: out, hint: SnapHint { lines, points, ..Default::default() }, snapped: sx.is_some() || sy.is_some() }
}

/// The nearest anchor within `tol`.
pub fn nearest_anchor(t: &SnapTargets, p: Pt, tol: f64) -> Option<Pt> {
    let r = ((tol / CELL).ceil() as i64).max(1);
    let (cx, cy) = cell(p);
    let mut best = None;
    let mut best_d = tol;
    for i in cx - r..=cx + r {
        for j in cy - r..=cy + r {
            for a in t.anchors.get(&(i, j)).into_iter().flatten() {
                let d = (a[0] - p[0]).hypot(a[1] - p[1]);
                if d <= best_d {
                    best_d = d;
                    best = Some(*a);
                }
            }
        }
    }
    best
}

// ── Rotation ──

/// A straight edge: its direction (radians, mod π) and its ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub angle: f64,
    pub a: Pt,
    pub b: Pt,
}

fn fold(a: f64) -> f64 {
    a.rem_euclid(PI)
}

/// The straight edges of shapes (no handles, or handles on the segment),
/// longest first, at most `max`, those under `min_len` skipped.
pub fn straight_edges<'a>(specs: impl IntoIterator<Item = &'a PathSpec>, min_len: f64, max: usize) -> Vec<Edge> {
    let on_line = |a: Pt, b: Pt, h: Option<Pt>| {
        h.is_none_or(|h| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l = dx.hypot(dy);
            let l = if l == 0.0 { 1.0 } else { l };
            ((h[0] - a[0]) * dy - (h[1] - a[1]) * dx).abs() / l < 0.01
        })
    };
    let mut out = Vec::new();
    for spec in specs {
        for sp in &spec.subpaths {
            let n = sp.anchors.len();
            let segs = if sp.closed { n } else { n.saturating_sub(1) };
            for i in 0..segs {
                let (p, q) = (&sp.anchors[i], &sp.anchors[(i + 1) % n]);
                let (a, b) = ([p.x, p.y], [q.x, q.y]);
                let len = (b[0] - a[0]).hypot(b[1] - a[1]);
                let out_h = p.out_x.zip(p.out_y).map(|(x, y)| [x, y]);
                let in_h = q.in_x.zip(q.in_y).map(|(x, y)| [x, y]);
                if len < min_len || !on_line(a, b, out_h) || !on_line(a, b, in_h) {
                    continue;
                }
                out.push(Edge { angle: fold((b[1] - a[1]).atan2(b[0] - a[0])), a, b });
            }
        }
    }
    let len = |e: &Edge| (e.b[0] - e.a[0]).hypot(e.b[1] - e.a[1]);
    out.sort_by(|e, f| len(f).total_cmp(&len(e)));
    out.truncate(max);
    out
}

/// Snap a rotation so one of the turning shape's edges (as before the turn)
/// comes parallel to a target edge: the nearest such rotation within `tol`
/// radians of `angle`, and the target.
pub fn snap_rotation(own: &[Edge], targets: &[Edge], angle: f64, tol: f64) -> Option<(f64, Edge)> {
    let mut dirs: Vec<f64> = Vec::new();
    for e in own.iter().take(64) {
        if !dirs.iter().any(|d| (d * 1e4).round() == (e.angle * 1e4).round()) {
            dirs.push(e.angle);
        }
    }
    let mut best = None;
    let mut best_d = tol;
    for t in targets {
        for o in &dirs {
            let base = t.angle - o;
            let k = ((angle - base) / PI).round();
            let cand = base + k * PI;
            let d = (cand - angle).abs();
            if d < best_d {
                best_d = d;
                best = Some((cand, *t));
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    //! Ported from `smart-snap.test.ts`.
    use super::*;
    use onepaint_stroke::bezier::{PathAnchor, Subpath};

    const OTHER: Box4 = [200.0, 100.0, 100.0, 50.0];

    #[test]
    fn an_edge_snaps_per_axis_with_lines() {
        let t = build_snap_targets(&[OTHER], &[], &[], 0.0);
        let r = snap_move(&t, [303.0, 98.0, 40.0, 40.0], 6.0);
        assert_eq!((r.dx, r.dy), (-3.0, 2.0));
        let xl = r.hint.lines.iter().find(|l| l.axis == Axis::X && l.at == 300.0).copied();
        assert_eq!(xl, Some(SnapLine { axis: Axis::X, at: 300.0, from: 100.0, to: 150.0 }));
        assert!(r.hint.lines.iter().any(|l| l.axis == Axis::Y && l.at == 100.0));
    }

    #[test]
    fn centres_far_and_nearest() {
        let t = build_snap_targets(&[OTHER], &[], &[], 0.0);
        let r = snap_move(&t, [227.0, 400.0, 40.0, 40.0], 6.0);
        assert_eq!((r.dx, r.dy), (3.0, 0.0));
        let r = snap_move(&t, [310.0, 300.0, 40.0, 40.0], 6.0);
        assert_eq!((r.dx, r.dy, r.hint.lines.len()), (0.0, 0.0, 0));
        assert_eq!(snap_move(&t, [296.0, 300.0, 40.0, 40.0], 6.0).dx, 4.0);
    }

    #[test]
    fn points_snap_to_anchors_then_per_axis() {
        let t = build_snap_targets(&[OTHER], &[[500.0, 500.0]], &[], 0.0);
        let r = snap_point(&t, [503.0, 498.0], 6.0, (true, true));
        assert_eq!((r.p, r.hint.ring), ([500.0, 500.0], Some([500.0, 500.0])));
        let r = snap_point(&t, [502.0, 300.0], 6.0, (true, true));
        assert_eq!(r.p, [500.0, 300.0]);
        assert_eq!(r.hint.lines[0], SnapLine { axis: Axis::X, at: 500.0, from: 300.0, to: 500.0 });
        assert_eq!(snap_point(&t, [302.0, 102.0], 6.0, (true, false)).p, [300.0, 102.0]);
        let r = snap_point(&t, [700.0, 700.0], 6.0, (true, true));
        assert!(!r.snapped && r.p == [700.0, 700.0]);
    }

    #[test]
    fn guides_are_full_length_and_the_grid_draws_nothing() {
        let t = build_snap_targets(&[], &[], &[Guide::X(400.0)], 0.0);
        let r = snap_move(&t, [397.0, 0.0, 40.0, 10.0], 6.0);
        assert_eq!(r.dx, 3.0);
        assert_eq!(r.hint.lines[0].from, f64::NEG_INFINITY);
        let g = build_snap_targets(&[], &[], &[], 50.0);
        assert_eq!(snap_value(&g, Axis::X, 103.0, 6.0), Some(100.0));
        assert!(snap_move(&g, [103.0, 0.0, 10.0, 10.0], 6.0).hint.lines.is_empty());
        let both = build_snap_targets(&[[106.0, 0.0, 1.0, 1.0]], &[], &[], 100.0);
        assert_eq!(snap_value(&both, Axis::X, 103.0, 6.0), Some(106.0));
        assert_eq!(snap_value(&both, Axis::X, 102.0, 6.0), Some(100.0));
    }

    #[test]
    fn two_thousand_shapes_query_fast() {
        let boxes: Vec<Box4> = (0..2000).map(|i| [(i % 50) as f64 * 37.0, (i / 50) as f64 * 41.0, 20.0, 25.0]).collect();
        let anchors: Vec<Pt> = boxes.iter().flat_map(|b| [[b[0], b[1]], [b[0] + b[2], b[1] + b[3]]]).collect();
        let t = build_snap_targets(&boxes, &anchors, &[], 0.0);
        for i in 0..1000 {
            let f = i as f64;
            snap_move(&t, [f * 1.7, f * 1.3, 30.0, 30.0], 6.0);
            snap_point(&t, [f * 2.1, f * 0.9], 6.0, (true, true));
        }
        assert_eq!(nearest_anchor(&t, [1.0, 1.0], 6.0), Some([0.0, 0.0]));
    }

    #[test]
    fn equal_spacing() {
        let l = [0.0, 0.0, 100.0, 50.0];
        let r = [300.0, 0.0, 100.0, 50.0];
        let t = build_snap_targets(&[l, r], &[], &[], 0.0);
        let s = snap_move(&t, [172.0, 10.0, 50.0, 30.0], 6.0);
        assert!((s.dx - 3.0).abs() < 1e-9);
        assert_eq!(s.hint.gaps.len(), 2);
        assert_eq!((s.hint.gaps[0].from, s.hint.gaps[0].to), (100.0, 175.0));
        assert_eq!((s.hint.gaps[1].from, s.hint.gaps[1].to), (225.0, 300.0));
        // Repeating a gap already in the row.
        let t = build_snap_targets(&[[0.0, 0.0, 100.0, 50.0], [140.0, 0.0, 100.0, 50.0]], &[], &[], 0.0);
        let s = snap_move(&t, [283.0, 0.0, 60.0, 50.0], 6.0);
        assert!((s.dx + 3.0).abs() < 1e-9);
        assert!(s.hint.gaps.iter().any(|g| g.from == 100.0 && g.to == 140.0));
        // Out of the row, or too far.
        let t = build_snap_targets(&[l, [300.0, 500.0, 100.0, 50.0]], &[], &[], 0.0);
        assert!(snap_move(&t, [172.0, 10.0, 50.0, 30.0], 6.0).hint.gaps.is_empty());
        let t = build_snap_targets(&[l, r], &[], &[], 0.0);
        assert_eq!(snap_move(&t, [150.0, 10.0, 50.0, 30.0], 6.0).dx, 0.0);
    }

    fn poly(pts: &[Pt], closed: bool) -> PathSpec {
        PathSpec {
            subpaths: vec![Subpath { anchors: pts.iter().map(|p| PathAnchor::corner(p[0], p[1])).collect(), closed }],
            ..Default::default()
        }
    }

    #[test]
    fn rotation_snaps_parallel_to_edges() {
        let rect = poly(&[[0.0, 0.0], [40.0, 0.0], [40.0, 20.0], [0.0, 20.0]], true);
        let e = straight_edges([&rect], 4.0, 4000);
        assert_eq!(e.len(), 4);
        let mut dirs: Vec<i64> = e.iter().map(|x| x.angle.to_degrees().round() as i64).collect();
        dirs.sort_unstable();
        dirs.dedup();
        assert_eq!(dirs.len(), 2);
        let mut curve = poly(&[[0.0, 0.0], [40.0, 0.0]], false);
        let a = &mut curve.subpaths[0].anchors;
        (a[0].out_x, a[0].out_y, a[1].in_x, a[1].in_y) = (Some(10.0), Some(20.0), Some(30.0), Some(20.0));
        assert!(straight_edges([&curve], 4.0, 4000).is_empty());
        let mut flat = curve.clone();
        let a = &mut flat.subpaths[0].anchors;
        (a[0].out_y, a[1].in_y) = (Some(0.0), Some(0.0));
        assert_eq!(straight_edges([&flat], 4.0, 4000).len(), 1);

        let target = straight_edges([&poly(&[[0.0, 0.0], [100.0, 100.0 * 30f64.to_radians().tan()]], false)], 4.0, 4000);
        let r = snap_rotation(&e, &target, 28.5f64.to_radians(), 3f64.to_radians()).map(|r| r.0.to_degrees());
        assert!(r.is_some_and(|d| (d - 30.0).abs() < 1e-6));
        let r = snap_rotation(&e, &target, (-61f64).to_radians(), 3f64.to_radians()).map(|r| r.0.to_degrees());
        assert!(r.is_some_and(|d| (d + 60.0).abs() < 1e-6));
        assert!(snap_rotation(&e, &target, 10f64.to_radians(), 3f64.to_radians()).is_none());
    }
}
