//! Simplify (Path ▾ ▸ Simplify…; happypaint `engine/vector/simplify.ts`,
//! v0.242.0). Fewer anchors, the same outline within a distance tolerance:
//!
//! 1. Split each subpath at its real corners (the tangent turns more than
//!    [`CORNER_DEG`]); they are kept exactly.
//! 2. Flatten each run between corners to a polyline.
//! 3. Fit the fewest cubics within `tolerance` of it: Schneider's algorithm
//!    (Graphics Gems, 1990), as Inkscape does. Fit, measure the worst point,
//!    refine by Newton steps if close, else split there with a shared tangent.
//!
//! Never returns more anchors than a subpath had. [`fit_cubics`] is shared
//! with the Pencil and Image Trace. Iterative (no recursion), O(n log n) in
//! the flattened points for a typical run.

use onepaint_stroke::bezier::{
    AnchorKind, PathAnchor, PathSpec, Pt, Subpath, cubic_at, segment_controls, segment_is_curved, segment_length,
};
use onepaint_stroke::corners::bake_corners;

/// An anchor where the tangent turns more than this is a corner, kept as is.
pub const CORNER_DEG: f64 = 10.0;
/// Newton reparameterization passes before splitting (Schneider uses 4).
const MAX_ITER: usize = 4;
/// Refine only when the worst squared error is within this factor of the
/// squared tolerance (worst error < 64 × tolerance); further off splits at
/// once. happypaint measured this band as the fastest with the fewest anchors.
const ITER_BAND: f64 = 4096.0;

pub type Cubic = [Pt; 4];

fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}
fn add(a: Pt, b: Pt) -> Pt {
    [a[0] + b[0], a[1] + b[1]]
}
fn scale(a: Pt, s: f64) -> Pt {
    [a[0] * s, a[1] * s]
}
fn dot(a: Pt, b: Pt) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn len(a: Pt) -> f64 {
    a[0].hypot(a[1])
}
fn unit(a: Pt) -> Pt {
    let l = len(a);
    if l > 1e-12 { [a[0] / l, a[1] / l] } else { [0.0, 0.0] }
}

fn deriv(c: &Cubic, t: f64) -> Pt {
    let mt = 1.0 - t;
    add(add(scale(sub(c[1], c[0]), 3.0 * mt * mt), scale(sub(c[2], c[1]), 6.0 * mt * t)), scale(sub(c[3], c[2]), 3.0 * t * t))
}
fn deriv2(c: &Cubic, t: f64) -> Pt {
    let a = scale(add(sub(c[2], scale(c[1], 2.0)), c[0]), 6.0 * (1.0 - t));
    let b = scale(add(sub(c[3], scale(c[2], 2.0)), c[1]), 6.0 * t);
    add(a, b)
}

/// Least-squares cubic through pts[first..=last] with fixed end tangents.
fn generate_bezier(pts: &[Pt], first: usize, last: usize, u: &[f64], t1: Pt, t2: Pt) -> Cubic {
    let (p0, p3) = (pts[first], pts[last]);
    let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (i, &t) in u.iter().enumerate() {
        let mt = 1.0 - t;
        let (b0, b1, b2, b3) = (mt * mt * mt, 3.0 * t * mt * mt, 3.0 * t * t * mt, t * t * t);
        let (a1x, a1y) = (t1[0] * b1, t1[1] * b1);
        let (a2x, a2y) = (t2[0] * b2, t2[1] * b2);
        c00 += a1x * a1x + a1y * a1y;
        c01 += a1x * a2x + a1y * a2y;
        c11 += a2x * a2x + a2y * a2y;
        let p = pts[first + i];
        let tx = p[0] - (p0[0] * (b0 + b1) + p3[0] * (b2 + b3));
        let ty = p[1] - (p0[1] * (b0 + b1) + p3[1] * (b2 + b3));
        x0 += a1x * tx + a1y * ty;
        x1 += a2x * tx + a2y * ty;
    }
    let det = c00 * c11 - c01 * c01;
    let (mut al, mut ar) = (0.0, 0.0);
    if det.abs() > 1e-12 {
        al = (x0 * c11 - x1 * c01) / det;
        ar = (c00 * x1 - c01 * x0) / det;
    }
    let seg_len = len(sub(p3, p0));
    let eps = 1e-6 * seg_len;
    // Wilson's heuristic: a non-positive or tiny alpha is unusable; use a
    // third of the chord. (NaN fails both tests and falls through too.)
    if al.is_nan() || ar.is_nan() || al < eps || ar < eps {
        al = seg_len / 3.0;
        ar = al;
    }
    [p0, add(p0, scale(t1, al)), add(p3, scale(t2, ar)), p3]
}

/// Worst squared distance from the points to the curve at their parameters, and where.
fn max_error(pts: &[Pt], first: usize, last: usize, c: &Cubic, u: &[f64]) -> (f64, usize) {
    let (mut err, mut at) = (0.0, (first + last) / 2);
    for (i, &t) in u.iter().enumerate().take(u.len().saturating_sub(1)).skip(1) {
        let p = cubic_at(c, t);
        let q = pts[first + i];
        let d = (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2);
        if d >= err {
            err = d;
            at = first + i;
        }
    }
    (err, at)
}

fn chord_params(pts: &[Pt], first: usize, last: usize, u: &mut Vec<f64>) {
    u.clear();
    u.push(0.0);
    for i in first + 1..=last {
        let prev = u[u.len() - 1];
        u.push(prev + len(sub(pts[i], pts[i - 1])));
    }
    let total = u[u.len() - 1];
    if total > 0.0 {
        u.iter_mut().skip(1).for_each(|v| *v /= total);
    }
}

/// One Newton–Raphson step per point toward its nearest spot on the curve.
fn reparameterize(pts: &[Pt], first: usize, c: &Cubic, u: &mut [f64]) {
    for (i, t) in u.iter_mut().enumerate() {
        let d = sub(cubic_at(c, *t), pts[first + i]);
        let (q1, q2) = (deriv(c, *t), deriv2(c, *t));
        let den = dot(q1, q1) + dot(d, q2);
        let nt = if den.abs() > 1e-12 { *t - dot(d, q1) / den } else { *t };
        *t = nt.clamp(0.0, 1.0);
    }
}

/// Fit cubics to a polyline within `tolerance` (doc px). `t1` is the unit
/// tangent leaving pts[0], `t2` the unit tangent leaving the last point
/// backwards (into the run); absent ones come from the polyline.
/// `split_tangent(i)` is the forward unit tangent through pts[i] where the
/// fit splits; absent, it comes from the two neighbours.
pub fn fit_cubics(pts: &[Pt], tolerance: f64, t1: Option<Pt>, t2: Option<Pt>, split_tangent: Option<&dyn Fn(usize) -> Pt>) -> Vec<Cubic> {
    let n = pts.len();
    if n < 2 {
        return Vec::new();
    }
    let tol2 = tolerance.max(1e-6).powi(2);
    let lt = t1.filter(|t| len(*t) > 0.0).unwrap_or_else(|| unit(sub(pts[1], pts[0])));
    let rt = t2.filter(|t| len(*t) > 0.0).unwrap_or_else(|| unit(sub(pts[n - 2], pts[n - 1])));
    let mut out = Vec::new();
    let mut u = Vec::with_capacity(n);
    // Explicit stack; the last pushed is the leftmost piece, so output stays in order.
    let mut stack = vec![(0usize, n - 1, lt, rt)];
    while let Some((first, last, ta, tb)) = stack.pop() {
        if last - first == 1 {
            let d = len(sub(pts[last], pts[first])) / 3.0;
            out.push([pts[first], add(pts[first], scale(ta, d)), add(pts[last], scale(tb, d)), pts[last]]);
            continue;
        }
        chord_params(pts, first, last, &mut u);
        let mut c = generate_bezier(pts, first, last, &u, ta, tb);
        let (mut err, mut at) = max_error(pts, first, last, &c, &u);
        if err > tol2 && err < tol2 * ITER_BAND {
            let mut k = 0;
            while k < MAX_ITER && err > tol2 {
                reparameterize(pts, first, &c, &mut u);
                c = generate_bezier(pts, first, last, &u, ta, tb);
                (err, at) = max_error(pts, first, last, &c, &u);
                k += 1;
            }
        }
        if err <= tol2 {
            out.push(c);
            continue;
        }
        // Split at the worst point, sharing a tangent so the join is smooth.
        let split = at.clamp(first + 1, last - 1);
        let mut tc = match split_tangent {
            Some(f) => scale(f(split), -1.0),
            None => unit(sub(pts[split - 1], pts[split + 1])),
        };
        if len(tc) == 0.0 {
            tc = unit(sub(pts[split - 1], pts[split]));
        }
        stack.push((split, last, scale(tc, -1.0), tb));
        stack.push((first, split, ta, tc));
    }
    out
}

/// Unit tangent leaving anchor `a` along a→b.
fn out_tangent(a: &PathAnchor, b: &PathAnchor) -> Pt {
    let p = segment_controls(a, b);
    p[1..].iter().map(|&q| sub(q, p[0])).find(|v| len(*v) > 1e-9).map_or([0.0, 0.0], unit)
}

/// Unit tangent arriving at `b` along a→b, pointing backwards (into the segment).
fn in_tangent(a: &PathAnchor, b: &PathAnchor) -> Pt {
    let p = segment_controls(a, b);
    [p[2], p[1], p[0]].into_iter().map(|q| sub(q, p[3])).find(|v| len(*v) > 1e-9).map_or([0.0, 0.0], unit)
}

/// Is anchor `i` a corner (a tangent break)? An open path's ends always are.
pub fn is_corner_anchor(sp: &Subpath, i: usize) -> bool {
    let a = &sp.anchors;
    let n = a.len();
    if !sp.closed && (i == 0 || i == n - 1) {
        return true;
    }
    let back = in_tangent(&a[(i + n - 1) % n], &a[i]);
    let fwd = out_tangent(&a[i], &a[(i + 1) % n]);
    if len(back) == 0.0 || len(fwd) == 0.0 {
        return true;
    }
    // Smooth when leaving is the exact opposite of arriving-backwards.
    (-dot(back, fwd)).clamp(-1.0, 1.0).acos().to_degrees() > CORNER_DEG
}

/// Flatten segments [from, from+count) to points (shared joints once).
fn flatten_run(a: &[PathAnchor], from: usize, count: usize, step: f64) -> Vec<Pt> {
    let n = a.len();
    let mut out = vec![[a[from % n].x, a[from % n].y]];
    for s in 0..count {
        let (p, q) = (&a[(from + s) % n], &a[(from + s + 1) % n]);
        if !segment_is_curved(p, q) {
            out.push([q.x, q.y]);
            continue;
        }
        let c = segment_controls(p, q);
        let k = (segment_length(&c) / step).ceil().clamp(2.0, 256.0) as usize;
        out.extend((1..=k).map(|j| cubic_at(&c, j as f64 / k as f64)));
    }
    // Repeated points carry no shape and break the parameterization.
    out.dedup_by(|p, q| (p[0] - q[0]).abs() <= 1e-7 && (p[1] - q[1]).abs() <= 1e-7);
    out
}

/// A cubic whose handles lie on its chord (within 0.01 px) is a straight line.
fn is_straight(c: &Cubic) -> bool {
    let d = sub(c[3], c[0]);
    let l = len(d);
    if l < 1e-9 {
        return false;
    }
    let off = |q: Pt| ((q[0] - c[0][0]) * d[1] - (q[1] - c[0][1]) * d[0]).abs() / l;
    let along = |q: Pt| dot(sub(q, c[0]), d) / (l * l);
    off(c[1]) < 0.01 && off(c[2]) < 0.01 && (0.0..=1.0).contains(&along(c[1])) && (0.0..=1.0).contains(&along(c[2]))
}

/// One output segment: straight (no handles) or a cubic; `kind` is its start anchor's.
struct Seg {
    c: Cubic,
    straight: bool,
    kind: AnchorKind,
}

/// Simplify one subpath; `None` when nothing is gained.
pub fn simplify_subpath(sp: &Subpath, tolerance: f64) -> Option<Subpath> {
    let a = &sp.anchors;
    let n = a.len();
    if n < 3 {
        return None;
    }
    let corners: Vec<usize> = (0..n).filter(|&i| is_corner_anchor(sp, i)).collect();
    // A closed loop with no corner is cut into quarters at anchors: one cubic
    // cannot close on itself, and fewer than four anchors edit poorly.
    let breaks = if sp.closed && corners.is_empty() {
        let mut b = vec![0, n / 4, n / 2, 3 * n / 4];
        b.dedup();
        b
    } else {
        corners
    };
    let runs: Vec<(usize, usize)> = if sp.closed {
        (0..breaks.len())
            .map(|k| {
                let to = if k + 1 < breaks.len() { breaks[k + 1] } else { breaks[0] + n };
                (breaks[k], to - breaks[k])
            })
            .collect()
    } else {
        breaks.windows(2).map(|w| (w[0], w[1] - w[0])).collect()
    };
    let step = tolerance.clamp(0.5, 4.0);
    let mut segs: Vec<Seg> = Vec::new();
    for (from, count) in runs {
        let at = |k: usize| &a[(from + k) % n];
        let mut cubics = None;
        if count > 1 {
            let pts = flatten_run(a, from, count, step);
            if pts.len() >= 2 {
                cubics =
                    Some(fit_cubics(&pts, tolerance, Some(out_tangent(at(0), at(1))), Some(in_tangent(at(count - 1), at(count))), None));
            }
        }
        match cubics {
            Some(mut cs) if cs.len() < count => {
                let last = cs.len() - 1;
                for (k, c) in cs.iter_mut().enumerate() {
                    // Snap the run's ends onto the original anchors: drift must
                    // not open a gap at a corner.
                    if k == 0 {
                        c[0] = [at(0).x, at(0).y];
                    }
                    if k == last {
                        c[3] = [at(count).x, at(count).y];
                    }
                    segs.push(Seg { c: *c, straight: is_straight(c), kind: if k == 0 { at(0).kind } else { AnchorKind::Smooth } });
                }
            }
            _ => {
                // No gain: the run's own segments, exactly.
                for k in 0..count {
                    let (p, q) = (at(k), at(k + 1));
                    segs.push(Seg { c: segment_controls(p, q), straight: !segment_is_curved(p, q), kind: p.kind });
                }
            }
        }
    }
    let total = if sp.closed { segs.len() } else { segs.len() + 1 };
    if total >= n || total < 2 {
        return None;
    }
    let mut out: Vec<PathAnchor> = segs
        .iter()
        .map(|g| {
            let mut p = PathAnchor { x: g.c[0][0], y: g.c[0][1], kind: g.kind, ..Default::default() };
            if !g.straight {
                (p.out_x, p.out_y) = (Some(g.c[1][0] - g.c[0][0]), Some(g.c[1][1] - g.c[0][1]));
            }
            p
        })
        .collect();
    if !sp.closed {
        let last = &a[n - 1];
        out.push(PathAnchor { x: last.x, y: last.y, kind: last.kind, ..Default::default() });
    }
    // In-handles come from the segment arriving at each anchor.
    let m = out.len();
    for (i, g) in segs.iter().enumerate() {
        if !g.straight {
            let t = &mut out[(i + 1) % m];
            (t.in_x, t.in_y) = (Some(g.c[2][0] - g.c[3][0]), Some(g.c[2][1] - g.c[3][1]));
        }
    }
    // An open path's first anchor keeps the in-handle it had (it draws nothing).
    if !sp.closed && a[0].in_x.is_some() {
        (out[0].in_x, out[0].in_y) = (a[0].in_x, a[0].in_y);
    }
    Some(Subpath { anchors: out, closed: sp.closed })
}

/// Simplify every subpath, style untouched; `None` when nothing changed. Live
/// corners become real points first. A changed shape leaves its symbol
/// instance; its id (a type-on-path link) stays.
pub fn simplify_spec(spec: &PathSpec, tolerance: f64) -> Option<PathSpec> {
    let spec = bake_corners(spec);
    // Baking live corners is a change of its own, as in happypaint.
    let mut changed = matches!(spec, std::borrow::Cow::Owned(_));
    let subpaths = spec
        .subpaths
        .iter()
        .map(|sp| match simplify_subpath(sp, tolerance) {
            Some(s) => {
                changed = true;
                s
            }
            None => sp.clone(),
        })
        .collect();
    changed.then(|| PathSpec { subpaths, symbol: None, ..spec.into_owned() })
}

/// Total anchors in a shape (for the "N → M points" notice).
pub fn anchor_count(spec: &PathSpec) -> usize {
    spec.subpaths.iter().map(|s| s.anchors.len()).sum()
}
