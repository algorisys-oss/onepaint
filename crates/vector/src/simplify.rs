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
pub use onepaint_stroke::fit::{Cubic, fit_cubics};

fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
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
