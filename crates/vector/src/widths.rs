//! Variable-width plain strokes (happypaint `engine/vector/stroke-width.ts`,
//! v0.248.0; Illustrator's Width tool and width profiles).
//!
//! A plain stroke may carry `widths`: points along each subpath (`t`, 0..1 of
//! its length) with a width multiplier (`w`, × `size`). Between two points
//! the width eases (smoothstep); before the first and after the last it
//! holds. A stroke without `widths` draws exactly as before.
//!
//! A stroke with widths is drawn as a fill: per flattened segment the hull of
//! two discs, plus a wedge or join piece at each bend and the caps, all
//! wound the same way, so a nonzero fill of the pieces is their union
//! without computing it. Export and Outline Stroke unite them properly
//! ([`width_outline`]).

use onepaint_stroke::bezier::{AnchorKind, FillRule, LineCap, LineJoin, PathAnchor, PathFill, PathSpec, PathStroke, Subpath, WidthPoint};
use onepaint_stroke::corners::geometry_of;
pub use onepaint_stroke::width_profile::{MAX_WIDTH_MUL, MAX_WIDTH_POINTS, clean_widths, has_widths, max_width_mul, width_at};

use crate::Pt;
use crate::pathfinder::{MultiPoly, Ring, subpath_points, union};

/// Ready-made profiles (Illustrator's Width Profile menu, roughly).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidthProfile {
    Uniform,
    TaperBoth,
    TaperStart,
    TaperEnd,
    Bulge,
    Pinch,
}

impl WidthProfile {
    pub const ALL: [WidthProfile; 6] = [Self::Uniform, Self::TaperBoth, Self::TaperStart, Self::TaperEnd, Self::Bulge, Self::Pinch];

    pub fn label(self) -> &'static str {
        match self {
            Self::Uniform => "Uniform",
            Self::TaperBoth => "Taper both ends",
            Self::TaperStart => "Taper start",
            Self::TaperEnd => "Taper end",
            Self::Bulge => "Bulge",
            Self::Pinch => "Pinch",
        }
    }

    pub fn widths(self) -> Option<Vec<WidthPoint>> {
        let w = |pts: &[(f64, f64)]| Some(pts.iter().map(|&(t, w)| WidthPoint { t, w }).collect());
        match self {
            Self::Uniform => None,
            Self::TaperBoth => w(&[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)]),
            Self::TaperStart => w(&[(0.0, 0.0), (1.0, 1.0)]),
            Self::TaperEnd => w(&[(0.0, 1.0), (1.0, 0.0)]),
            Self::Bulge => w(&[(0.0, 0.4), (0.5, 1.6), (1.0, 0.4)]),
            Self::Pinch => w(&[(0.0, 1.4), (0.5, 0.3), (1.0, 1.4)]),
        }
    }
}

/// A flattened run of the stroke with the half-width at each point.
#[derive(Clone, Debug, PartialEq)]
pub struct WidthLine {
    pub pts: Vec<Pt>,
    pub r: Vec<f64>,
    pub closed: bool,
}

fn dash_of(s: &PathStroke) -> Option<Vec<f64>> {
    let d = s.dash.as_deref()?;
    if d.is_empty() || !d.iter().all(|v| v.is_finite() && *v >= 0.0) || !d.iter().any(|v| *v > 0.0) {
        return None;
    }
    Some(if d.len() % 2 == 1 { [d, d].concat() } else { d.to_vec() })
}

/// The "on" stretches of a dash pattern over a run of length `l`.
fn dash_intervals(l: f64, dash: &[f64]) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    let (mut s, mut k) = (0.0, 0usize);
    while s < l && k < 100_000 {
        let len = dash[k % dash.len()];
        if k % 2 == 0 && len > 0.0 {
            out.push([s, l.min(s + len)]);
        }
        s += len;
        k += 1;
    }
    out
}

fn dist(a: Pt, b: Pt) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// The stroke's runs, flattened, resampled so the width is followed (no
/// piece longer than L/128, nor than 8 px), dashed, with half-widths.
pub fn width_lines(spec: &PathSpec) -> Vec<WidthLine> {
    let Some(s) = spec.stroke.as_ref().filter(|s| s.size > 0.0) else { return Vec::new() };
    let ws = s.widths.as_deref().and_then(clean_widths).unwrap_or_default();
    let half = s.size / 2.0;
    let dash = dash_of(s);
    let mut out = Vec::new();
    for sub in geometry_of(spec).iter() {
        let raw = subpath_points(sub);
        let closed = sub.closed;
        let Some(&first) = raw.first() else { continue };
        let ring: Vec<Pt> = if closed && raw.len() > 2 { raw.iter().copied().chain([first]).collect() } else { raw.clone() };
        let mut cum = vec![0.0];
        for i in 1..ring.len() {
            cum.push(cum[i - 1] + dist(ring[i - 1], ring[i]));
        }
        let l = cum[cum.len() - 1];
        if l <= 1e-9 {
            out.push(WidthLine { pts: vec![ring[0]], r: vec![half * width_at(&ws, 0.0)], closed: false });
            continue;
        }
        let step = (l / 128.0).clamp(1.0, 8.0);
        let (mut p, mut sl) = (vec![ring[0]], vec![0.0]);
        for i in 1..ring.len() {
            let (a, b) = (ring[i - 1], ring[i]);
            let seg = cum[i] - cum[i - 1];
            let n = (seg / step).ceil().max(1.0) as usize;
            for k in 1..=n {
                let u = k as f64 / n as f64;
                p.push([a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u]);
                sl.push(cum[i - 1] + seg * u);
            }
        }
        let r_at = |len: f64| half * width_at(&ws, len / l);
        let Some(dash) = &dash else {
            let keep = if closed && ring.len() > raw.len() { p.len() - 1 } else { p.len() };
            p.truncate(keep);
            let r = sl[..keep].iter().map(|&x| r_at(x)).collect();
            out.push(WidthLine { pts: p, r, closed: closed && raw.len() > 2 });
            continue;
        };
        // Dashes: each "on" stretch is an open run of its own.
        let at = |len: f64| -> Pt {
            let (mut lo, mut hi) = (0, sl.len() - 1);
            while hi - lo > 1 {
                let mid = (lo + hi) / 2;
                if sl[mid] <= len {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let span = if sl[hi] - sl[lo] != 0.0 { sl[hi] - sl[lo] } else { 1.0 };
            let u = ((len - sl[lo]) / span).clamp(0.0, 1.0);
            [p[lo][0] + (p[hi][0] - p[lo][0]) * u, p[lo][1] + (p[hi][1] - p[lo][1]) * u]
        };
        for [s0, s1] in dash_intervals(l, dash) {
            let (mut pts, mut r) = (vec![at(s0)], vec![r_at(s0)]);
            for (i, &x) in sl.iter().enumerate() {
                if x > s0 + 1e-9 && x < s1 - 1e-9 {
                    pts.push(p[i]);
                    r.push(r_at(x));
                }
            }
            if s1 - s0 > 1e-9 {
                pts.push(at(s1));
                r.push(r_at(s1));
            }
            out.push(WidthLine { pts, r, closed: false });
        }
    }
    out
}

fn disc_segments(r: f64) -> usize {
    if r <= 0.25 { 12 } else { ((std::f64::consts::PI / (1.0 - 0.25 / r).acos()).ceil() as usize).clamp(16, 96) }
}

/// Bends whose normals turn less than this get a wedge, not a disc.
fn disc_turn(r: f64) -> f64 {
    2.0 * (1.0 - 0.25 / r.max(0.25)).max(0.0).acos()
}

fn disc(c: Pt, r: f64) -> Ring {
    let n = disc_segments(r);
    (0..n)
        .map(|i| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            [c[0] + a.cos() * r, c[1] + a.sin() * r]
        })
        .collect()
}

/// Twice the signed area.
fn area2(ring: &[Pt]) -> f64 {
    let n = ring.len();
    (0..n).map(|i| (ring[(i + n - 1) % n][0] - ring[i][0]) * (ring[(i + n - 1) % n][1] + ring[i][1])).sum()
}

/// The stroke's pieces, every one wound the same way (positive area), so a
/// nonzero fill of them all is their union. Empty for a stroke without size.
pub fn width_rings(spec: &PathSpec) -> Vec<Ring> {
    let Some(s) = spec.stroke.as_ref().filter(|s| s.size > 0.0) else { return Vec::new() };
    let cap = s.cap.unwrap_or(LineCap::Round);
    let join = s.join.unwrap_or(LineJoin::Round);
    let miter_limit = s.miter_limit.unwrap_or(4.0).max(1.0);
    let mut rings: Vec<Ring> = Vec::new();
    let mut push = |mut ring: Ring| {
        if ring.len() < 3 {
            return;
        }
        let a = area2(&ring);
        if a.abs() < 1e-12 {
            return;
        }
        if a < 0.0 {
            ring.reverse();
        }
        rings.push(ring);
    };
    for line in width_lines(spec) {
        let WidthLine { pts, r, closed } = line;
        let n = pts.len();
        if n == 1 {
            if cap == LineCap::Round && r[0] > 0.0 {
                push(disc(pts[0], r[0]));
            }
            continue;
        }
        let segs = if closed { n } else { n - 1 };
        // Per segment: the two side normals, or None when one end's disc
        // holds the other.
        let mut normals: Vec<Option<(Pt, Pt)>> = Vec::with_capacity(segs);
        for i in 0..segs {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            let (ra, rb) = (r[i], r[(i + 1) % n]);
            let l = dist(a, b);
            if l < 1e-9 || (ra <= 1e-9 && rb <= 1e-9) {
                normals.push(None);
                continue;
            }
            let (ux, uy) = ((b[0] - a[0]) / l, (b[1] - a[1]) / l);
            let k = (ra - rb) / l;
            if k.abs() >= 1.0 {
                push(if ra > rb { disc(a, ra) } else { disc(b, rb) });
                normals.push(None);
                continue;
            }
            let q = (1.0 - k * k).sqrt();
            let n1 = [k * ux - q * uy, k * uy + q * ux];
            let n2 = [k * ux + q * uy, k * uy - q * ux];
            normals.push(Some((n1, n2)));
            // Through the centre points too, so neighbouring pieces share
            // exact vertices: a clean union for export, no slivers.
            push(vec![
                a,
                [a[0] + ra * n1[0], a[1] + ra * n1[1]],
                [b[0] + rb * n1[0], b[1] + rb * n1[1]],
                b,
                [b[0] + rb * n2[0], b[1] + rb * n2[1]],
                [a[0] + ra * n2[0], a[1] + ra * n2[1]],
            ]);
        }
        for i in 0..n {
            let (p, ri) = (pts[i], r[i]);
            if !closed && (i == 0 || i == n - 1) {
                if ri <= 1e-9 {
                    continue;
                }
                match cap {
                    LineCap::Round => push(disc(p, ri)),
                    LineCap::Square => {
                        let q = pts[if i == 0 { 1 } else { n - 2 }];
                        let l = dist(p, q);
                        let l = if l != 0.0 { l } else { 1.0 };
                        let (tx, ty) = ((p[0] - q[0]) / l * ri, (p[1] - q[1]) / l * ri);
                        push(vec![
                            [p[0] - ty, p[1] + tx],
                            [p[0] - ty + tx, p[1] + tx + ty],
                            [p[0] + ty + tx, p[1] - tx + ty],
                            [p[0] + ty, p[1] - tx],
                        ]);
                    }
                    LineCap::Butt => {}
                }
                continue;
            }
            if ri <= 1e-9 {
                continue;
            }
            let (Some(before), Some(after)) = (normals[(i + segs - 1) % segs], normals[i % segs]) else {
                push(disc(p, ri));
                continue;
            };
            // The outside of the bend in the join's style, the inside (overlapped
            // anyway) as a plain wedge, so a miter never spikes inward.
            let (pv, nx) = (pts[(i + n - 1) % n], pts[(i + 1) % n]);
            let cross = (p[0] - pv[0]) * (nx[1] - p[1]) - (p[1] - pv[1]) * (nx[0] - p[0]);
            let mut round = false;
            for (na, nb, side) in [(before.0, after.0, -1.0), (before.1, after.1, 1.0)] {
                let th = (na[0] * nb[0] + na[1] * nb[1]).clamp(-1.0, 1.0).acos();
                if th < 1e-9 {
                    continue;
                }
                let a = [p[0] + ri * na[0], p[1] + ri * na[1]];
                let b = [p[0] + ri * nb[0], p[1] + ri * nb[1]];
                let outer = cross == 0.0 || cross.signum() == side;
                if !outer || th <= disc_turn(ri) || join == LineJoin::Bevel {
                    push(vec![p, a, b]);
                } else if join == LineJoin::Round {
                    push(vec![p, a, b]);
                    round = true;
                } else {
                    // Miter: the tip where the two outer edges meet, within the limit.
                    let (mx, my) = (na[0] + nb[0], na[1] + nb[1]);
                    let ml = mx.hypot(my);
                    let c = (th / 2.0).cos();
                    if ml > 1e-9 && c > 1e-9 && 1.0 / c <= miter_limit {
                        let reach = ri / c;
                        push(vec![p, a, [p[0] + mx / ml * reach, p[1] + my / ml * reach], b]);
                    } else {
                        push(vec![p, a, b]);
                    }
                }
            }
            if round {
                push(disc(p, ri));
            }
        }
    }
    rings
}

/// The stroke's shape as one clean multipolygon (export, Outline Stroke).
pub fn width_outline(spec: &PathSpec) -> MultiPoly {
    let polys: Vec<MultiPoly> = width_rings(spec).into_iter().map(|r| vec![vec![r]]).collect();
    let refs: Vec<&MultiPoly> = polys.iter().collect();
    if refs.is_empty() { Vec::new() } else { union(&refs) }
}

fn seg_param(p: Pt, a: Pt, b: Pt) -> (f64, f64) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let u = if l2 > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    ((p[0] - (a[0] + dx * u)).hypot(p[1] - (a[1] + dy * u)), u)
}

/// Does the variable-width stroke cover `p` (within `slack`)?
pub fn width_stroke_hit(spec: &PathSpec, p: Pt, slack: f64) -> bool {
    for WidthLine { pts, r, closed } in width_lines(spec) {
        let n = pts.len();
        if n == 1 {
            if dist(p, pts[0]) <= r[0] + slack {
                return true;
            }
            continue;
        }
        let segs = if closed { n } else { n - 1 };
        for i in 0..segs {
            let j = (i + 1) % n;
            let (d, u) = seg_param(p, pts[i], pts[j]);
            if d <= r[i] + (r[j] - r[i]) * u + slack {
                return true;
            }
        }
    }
    false
}

/// The nearest point of a shape's outline (as drawn) to `p`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrokeSpot {
    /// Which subpath, and how far along it (0..1 of its length).
    pub sub: usize,
    pub t: f64,
    pub point: Pt,
    /// Unit normal of the path there.
    pub normal: Pt,
    pub dist: f64,
}

/// Each subpath flattened, with its cumulative lengths.
fn runs(spec: &PathSpec) -> Vec<(Vec<Pt>, Vec<f64>)> {
    geometry_of(spec)
        .iter()
        .map(|sub| {
            let raw = subpath_points(sub);
            let pts: Vec<Pt> = match raw.first() {
                Some(&f) if sub.closed && raw.len() > 2 => raw.iter().copied().chain([f]).collect(),
                _ => raw,
            };
            let mut cum = vec![0.0];
            for i in 1..pts.len() {
                cum.push(cum[i - 1] + dist(pts[i - 1], pts[i]));
            }
            (pts, cum)
        })
        .collect()
}

fn normal(a: Pt, b: Pt) -> Pt {
    let l = dist(a, b);
    let l = if l != 0.0 { l } else { 1.0 };
    [-(b[1] - a[1]) / l, (b[0] - a[0]) / l]
}

/// Where on the shape's outline `p` is nearest.
pub fn locate_on_stroke(spec: &PathSpec, p: Pt) -> Option<StrokeSpot> {
    let mut best: Option<StrokeSpot> = None;
    for (si, (pts, cum)) in runs(spec).iter().enumerate() {
        let l = cum[cum.len() - 1];
        if l <= 0.0 {
            continue;
        }
        for i in 1..pts.len() {
            let (a, b) = (pts[i - 1], pts[i]);
            let (d, u) = seg_param(p, a, b);
            if best.is_some_and(|b| d >= b.dist) {
                continue;
            }
            best = Some(StrokeSpot {
                sub: si,
                t: (cum[i - 1] + (cum[i] - cum[i - 1]) * u) / l,
                point: [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u],
                normal: normal(a, b),
                dist: d,
            });
        }
    }
    best
}

/// The point `t` of the way along subpath `sub` of the outline, and the normal there.
pub fn point_along(spec: &PathSpec, sub: usize, t: f64) -> Option<(Pt, Pt)> {
    let all = runs(spec);
    let (pts, cum) = all.get(sub).filter(|(p, _)| p.len() >= 2)?;
    let target = t * cum[cum.len() - 1];
    let mut i = 1;
    while i < pts.len() - 1 && cum[i] < target {
        i += 1;
    }
    let (a, b) = (pts[i - 1], pts[i]);
    let seg = if cum[i] - cum[i - 1] != 0.0 { cum[i] - cum[i - 1] } else { 1.0 };
    let u = ((target - cum[i - 1]) / seg).clamp(0.0, 1.0);
    Some(([a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u], normal(a, b)))
}

/// The stroke with a width point at `t` set to `w` (added if none is near).
pub fn set_width_point(s: &PathStroke, t: f64, w: f64, near: f64) -> PathStroke {
    let base = s.widths.clone().unwrap_or_else(|| vec![WidthPoint { t: 0.0, w: 1.0 }, WidthPoint { t: 1.0, w: 1.0 }]);
    let mut list: Vec<WidthPoint> = base.into_iter().filter(|p| (p.t - t).abs() > near).collect();
    list.push(WidthPoint { t, w });
    with_widths(s, clean_widths(&list))
}

/// The stroke without the width point at index `i`.
pub fn remove_width_point(s: &PathStroke, i: usize) -> PathStroke {
    let Some(ws) = &s.widths else { return s.clone() };
    let list: Vec<WidthPoint> = ws.iter().enumerate().filter(|&(k, _)| k != i).map(|(_, p)| *p).collect();
    with_widths(s, clean_widths(&list))
}

/// The stroke with `widths` set (`None` = a plain, even stroke).
pub fn with_widths(s: &PathStroke, widths: Option<Vec<WidthPoint>>) -> PathStroke {
    PathStroke { widths: widths.filter(|w| !w.is_empty()), ..s.clone() }
}

/// A width-profile stroke as a filled shape in its colour (for SVG and PDF,
/// which have no variable-width stroke).
pub fn width_stroke_as_fill(spec: &PathSpec) -> Option<PathSpec> {
    let s = spec.stroke.as_ref().filter(|s| has_widths(Some(s)) && s.size > 0.0 && s.opacity > 0.0)?;
    let subpaths = width_subpaths(&width_outline(spec));
    (!subpaths.is_empty()).then(|| PathSpec {
        subpaths,
        fill: Some(PathFill { color: s.color, opacity: s.opacity, ..Default::default() }),
        fill_rule: Some(FillRule::Nonzero),
        ..Default::default()
    })
}

fn poly_area(pts: &[Pt]) -> f64 {
    area2(pts) / 2.0
}

/// Douglas–Peucker on a closed ring: no dropped point strays over `tol`.
fn thin_ring(pts: &[Pt], tol: f64) -> Vec<Pt> {
    let n = pts.len();
    if n <= 3 {
        return pts.to_vec();
    }
    let far = (1..n).max_by(|&a, &b| dist(pts[a], pts[0]).total_cmp(&dist(pts[b], pts[0]))).unwrap_or(1);
    let mut keep = vec![false; n];
    (keep[0], keep[far]) = (true, true);
    let mut stack = vec![(0, far), (far, n)];
    while let Some((i0, i1)) = stack.pop() {
        let (a, b) = (pts[i0], pts[i1 % n]);
        let (lx, ly) = (b[0] - a[0], b[1] - a[1]);
        let l = lx.hypot(ly);
        let (mut worst, mut wd) = (None, tol);
        for (i, q) in pts.iter().enumerate().take(i1).skip(i0 + 1) {
            let d = if l > 1e-12 { (lx * (a[1] - q[1]) - (a[0] - q[0]) * ly).abs() / l } else { dist(*q, a) };
            if d > wd {
                (wd, worst) = (d, Some(i));
            }
        }
        if let Some(w) = worst {
            keep[w] = true;
            stack.push((i0, w));
            stack.push((w, i1));
        }
    }
    let out: Vec<Pt> = pts.iter().zip(&keep).filter(|(_, k)| **k).map(|(p, _)| *p).collect();
    if out.len() >= 3 { out } else { pts.to_vec() }
}

/// A width outline as subpaths: refitted to curves where the refit keeps the
/// area (within 1 %), else the polygon itself thinned to 0.05 px.
pub fn width_subpaths(mp: &MultiPoly) -> Vec<Subpath> {
    let mut out = Vec::new();
    for ring in mp.iter().flatten() {
        let mut pts = ring.clone();
        if pts.len() > 1 && pts[0] == pts[pts.len() - 1] {
            pts.pop();
        }
        if pts.len() < 3 {
            continue;
        }
        let want = poly_area(&pts).abs();
        let anchors = crate::refit::refit_closed_ring(&pts);
        if anchors.len() >= 3 {
            let sub = Subpath { closed: true, anchors };
            let got = poly_area(&onepaint_stroke::bezier::flatten_subpath(&sub, 1.0)).abs();
            if (got - want).abs() <= want * 0.01 + 0.5 {
                out.push(sub);
                continue;
            }
        }
        let kept = thin_ring(&pts, 0.05);
        if kept.len() >= 3 {
            out.push(Subpath {
                closed: true,
                anchors: kept.iter().map(|p| PathAnchor { x: p[0], y: p[1], kind: AnchorKind::Corner, ..Default::default() }).collect(),
            });
        }
    }
    out
}
