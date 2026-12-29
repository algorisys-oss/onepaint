//! Fit the fewest cubics to a polyline within a tolerance: Schneider's
//! algorithm (Graphics Gems, 1990), as Inkscape does (happypaint
//! `engine/vector/simplify.ts`). Shared by Simplify, the Pencil, Image Trace
//! and the outline effects.

use crate::bezier::{Pt, cubic_at};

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
