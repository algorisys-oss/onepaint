//! The Smooth, Path Eraser and Join tools (happypaint v0.259.1,
//! `path-brushes.ts`), each working along a drag in document space:
//!
//! - Smooth: the part of an outline under the drag is resampled, relaxed and
//!   refitted with fewer points; each pass smooths more. The ends of the part
//!   keep their tangents, so it meets the rest without a kink.
//! - Path Eraser: the part under the drag goes; a closed outline opens, an
//!   open one splits.
//! - Join: a drag from one open end to another joins them (the same path's
//!   two ends close it).
//!
//! Live corners and Roughen are baked first, as Scissors does, so the tools
//! work on the outline as drawn.

use crate::join::{JOIN_SNAP, merge_anchors, reverse_subpath};
use crate::simplify::{Cubic, fit_cubics};
use onepaint_stroke::bezier::{AnchorKind, PathAnchor, PathSpec, Pt, Subpath, cubic_at, segment_controls, segment_is_curved};
use onepaint_stroke::corners::bake_corners;

fn dist(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn lerp(p: Pt, q: Pt, t: f64) -> Pt {
    [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]
}

/// Distance from `p` to the polyline (a single point is a dot).
pub fn dist_to_polyline(p: Pt, poly: &[Pt]) -> f64 {
    if let [only] = poly {
        return dist(p, *only);
    }
    poly.windows(2)
        .map(|w| {
            let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
            let l2 = d[0] * d[0] + d[1] * d[1];
            let t = if l2 > 0.0 { (((p[0] - w[0][0]) * d[0] + (p[1] - w[0][1]) * d[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
            dist(p, lerp(w[0], w[1], t))
        })
        .fold(f64::INFINITY, f64::min)
}

/// A cubic split at `t` (de Casteljau).
fn split(q: &Cubic, t: f64) -> (Cubic, Cubic) {
    let (p, m, r) = (lerp(q[0], q[1], t), lerp(q[1], q[2], t), lerp(q[2], q[3], t));
    let (s, u) = (lerp(p, m, t), lerp(m, r, t));
    let mid = lerp(s, u, t);
    ([q[0], p, s, mid], [mid, u, r, q[3]])
}

/// The part of a cubic between `t0` and `t1`.
fn sub_cubic(c: &Cubic, t0: f64, t1: f64) -> Cubic {
    let left = if t1 < 1.0 { split(c, t1).0 } else { *c };
    if t0 > 0.0 { split(&left, t0 / t1).1 } else { left }
}

/// How many samples put points about `step` apart along a segment.
fn samples(c: &Cubic, step: f64) -> usize {
    let l = dist(c[0], c[1]) + dist(c[1], c[2]) + dist(c[2], c[3]);
    ((l / step.max(0.25)).ceil() as usize).clamp(8, 512)
}

fn seg_count(sp: &Subpath) -> usize {
    match sp.anchors.len() {
        0 | 1 => 0,
        n if sp.closed => n,
        n => n - 1,
    }
}

fn segment(sp: &Subpath, g: usize) -> Cubic {
    segment_controls(&sp.anchors[g], &sp.anchors[(g + 1) % sp.anchors.len()])
}

fn set_out(a: &mut PathAnchor, c: &Cubic) {
    (a.out_x, a.out_y) = (Some(c[1][0] - c[0][0]), Some(c[1][1] - c[0][1]));
}

fn set_in(a: &mut PathAnchor, c: &Cubic) {
    (a.in_x, a.in_y) = (Some(c[2][0] - c[3][0]), Some(c[2][1] - c[3][1]));
}

// ── Path Eraser ─────────────────────────────────────────────────────────

/// A kept piece of segment `seg`.
#[derive(Clone, Copy, Debug)]
struct Span {
    seg: usize,
    t0: f64,
    t1: f64,
}

/// The pieces of segment `g` farther than `r` from the drag, and whether any
/// of it was erased.
fn kept(sp: &Subpath, g: usize, poly: &[Pt], r: f64) -> (Vec<Span>, bool) {
    let c = segment(sp, g);
    let under = |t: f64| dist_to_polyline(cubic_at(&c, t), poly) <= r;
    let k = samples(&c, r / 4.0);
    let mut prev = (0.0, under(0.0));
    let mut erased = prev.1;
    let mut start = (!prev.1).then_some(0.0);
    let mut out = Vec::new();
    for j in 1..=k {
        let t = j as f64 / k as f64;
        let on = under(t);
        if on != prev.1 {
            // Bisect to the brush's edge.
            let (mut lo, mut hi) = (prev.0, t);
            for _ in 0..18 {
                let m = (lo + hi) / 2.0;
                if under(m) == prev.1 { lo = m } else { hi = m }
            }
            let edge = (lo + hi) / 2.0;
            if !on {
                start = Some(edge);
            } else if let Some(t0) = start.take() {
                out.push(Span { seg: g, t0, t1: edge });
            }
        }
        erased |= on;
        prev = (t, on);
    }
    if let Some(t0) = start {
        out.push(Span { seg: g, t0, t1: 1.0 });
    }
    (out, erased)
}

/// One run of pieces as an open subpath; `None` when next to nothing is left.
fn run_to_subpath(sp: &Subpath, run: &[Span]) -> Option<Subpath> {
    let (a, n) = (&sp.anchors, sp.anchors.len());
    let mut out: Vec<PathAnchor> = Vec::with_capacity(run.len() + 1);
    let mut length = 0.0;
    for (i, s) in run.iter().enumerate() {
        let (from, to) = (&a[s.seg], &a[(s.seg + 1) % n]);
        let c = sub_cubic(&segment(sp, s.seg), s.t0, s.t1);
        length += dist(c[0], c[3]);
        let curved = segment_is_curved(from, to);
        if i == 0 {
            let kind = if s.t0 == 0.0 { from.kind } else { AnchorKind::Corner };
            out.push(PathAnchor { kind, ..PathAnchor::corner(c[0][0], c[0][1]) });
        }
        if curved && let Some(prev) = out.last_mut() {
            set_out(prev, &c);
        }
        let kind = if s.t1 == 1.0 && i + 1 < run.len() { to.kind } else { AnchorKind::Corner };
        let mut end = PathAnchor { kind, ..PathAnchor::corner(c[3][0], c[3][1]) };
        if curved {
            set_in(&mut end, &c);
        }
        out.push(end);
    }
    (out.len() >= 2 && length >= 0.5).then_some(Subpath { closed: false, anchors: out })
}

/// The open subpaths left of `sp`; `None` when the drag missed it.
fn erase_subpath(sp: &Subpath, poly: &[Pt], r: f64) -> Option<Vec<Subpath>> {
    let segs = seg_count(sp);
    let mut runs: Vec<Vec<Span>> = Vec::new();
    let mut erased = false;
    for g in 0..segs {
        let (spans, hit) = kept(sp, g, poly, r);
        erased |= hit;
        for s in spans {
            // A piece from a segment's start goes on from one that reached
            // the end of the segment before.
            match runs.last_mut().filter(|run| s.t0 == 0.0 && run.last().is_some_and(|p| p.t1 == 1.0 && p.seg + 1 == s.seg)) {
                Some(run) => run.push(s),
                None => runs.push(vec![s]),
            }
        }
    }
    if !erased {
        return None;
    }
    // A closed outline: the run through its first anchor goes on from the last.
    if sp.closed
        && runs.len() > 1
        && runs[0].first().is_some_and(|s| s.seg == 0 && s.t0 == 0.0)
        && runs[runs.len() - 1].last().is_some_and(|s| s.seg == segs - 1 && s.t1 == 1.0)
        && let Some(mut last) = runs.pop()
    {
        last.append(&mut runs[0]);
        runs[0] = last;
    }
    Some(runs.iter().filter_map(|run| run_to_subpath(sp, run)).collect())
}

/// The Path Eraser on one shape: `None` when the drag missed its outline,
/// else what is left. A one-outline shape that splits becomes several (the
/// first keeps the id, the rest are new objects); a shape of several outlines
/// stays one; nothing is left when all of it went.
pub fn erase_along(spec: &PathSpec, poly: &[Pt], radius: f64) -> Option<Vec<PathSpec>> {
    let baked = bake_corners(spec);
    let subs: Vec<Option<Vec<Subpath>>> = baked.subpaths.iter().map(|sp| erase_subpath(sp, poly, radius)).collect();
    if subs.iter().all(Option::is_none) {
        return None;
    }
    let mut rest = PathSpec { symbol: None, subpaths: Vec::new(), ..baked.clone().into_owned() };
    // A width profile runs along the whole old outline: the pieces lose it.
    if let Some(s) = &mut rest.stroke {
        s.widths = None;
    }
    let single = subs.len() == 1;
    let left: Vec<Subpath> = subs.into_iter().zip(&baked.subpaths).flat_map(|(s, old)| s.unwrap_or_else(|| vec![old.clone()])).collect();
    if !single {
        return Some(if left.is_empty() { Vec::new() } else { vec![PathSpec { subpaths: left, ..rest }] });
    }
    let piece = |(i, sp)| PathSpec { subpaths: vec![sp], id: rest.id.clone().filter(|_| i == 0), ..rest.clone() };
    Some(left.into_iter().enumerate().map(piece).collect())
}

// ── Smooth ──────────────────────────────────────────────────────────────

/// Points every `step` along a polyline, both ends kept.
fn resample(pts: &[Pt], step: f64) -> Vec<Pt> {
    let mut out = vec![pts[0]];
    let mut carry = 0.0;
    for w in pts.windows(2) {
        let l = dist(w[0], w[1]);
        let mut d = step - carry;
        while d < l {
            out.push(lerp(w[0], w[1], d / l));
            d += step;
        }
        carry = l - (d - step);
    }
    let (last, n) = (pts[pts.len() - 1], out.len());
    if n > 1 && dist(last, out[n - 1]) < step * 0.4 {
        out[n - 1] = last
    } else {
        out.push(last)
    }
    out
}

/// The unit tangent leaving anchor `a` toward `b`.
fn leaving(a: &PathAnchor, b: &PathAnchor) -> Option<Pt> {
    let c = segment_controls(a, b);
    c[1..].iter().map(|q| (q, dist(*q, c[0]))).find(|(_, l)| *l > 1e-9).map(|(q, l)| [(q[0] - c[0][0]) / l, (q[1] - c[0][1]) / l])
}

/// Smooth `count` segments of `sp` from anchor `from` (wrapping on a closed
/// outline): the run is flattened, relaxed and refitted. Its ends stay put
/// and keep the tangent of the outline beyond them. `None`: nothing gained.
fn smooth_run(sp: &Subpath, from: usize, count: usize, step: f64, tol: f64) -> Option<Vec<PathAnchor>> {
    let (a, n) = (&sp.anchors, sp.anchors.len());
    let at = |k: usize| &a[(from + k) % n];
    let mut pts = vec![[at(0).x, at(0).y]];
    for s in 0..count {
        let c = segment(sp, (from + s) % n);
        let k = samples(&c, 1.0);
        pts.extend((1..=k).map(|j| cubic_at(&c, j as f64 / k as f64)));
    }
    let mut q = resample(&pts, step);
    if q.len() < 3 {
        return None;
    }
    // Relax: each inner point moves toward its neighbours' midpoint.
    for _ in 0..4 {
        let old = q.clone();
        for (p, w) in q[1..].iter_mut().zip(old.windows(3)) {
            *p = [(w[0][0] + 2.0 * w[1][0] + w[2][0]) / 4.0, (w[0][1] + 2.0 * w[1][1] + w[2][1]) / 4.0];
        }
    }
    let end = (from + count) % n;
    let back = |v: Pt| [-v[0], -v[1]];
    let free = |open_end: bool, k: usize| open_end || at(k).kind == AnchorKind::Corner;
    let t1 = if free(!sp.closed && from == 0, 0) { None } else { leaving(at(0), &a[(from + n - 1) % n]).map(back) };
    let t2 = if free(!sp.closed && end == n - 1, count) { None } else { leaving(at(count), &a[(end + 1) % n]).map(back) };
    let cubics = fit_cubics(&q, tol, t1, t2, None);
    // No fewer segments than before is still worth it when the old run had
    // corners inside it: rounding them off is what the tool is for.
    let corners = (1..count).any(|k| at(k).kind == AnchorKind::Corner);
    if cubics.is_empty() || cubics.len() > count && !corners {
        return None;
    }
    let mut out = vec![*at(0)];
    for (i, c) in cubics.iter().enumerate() {
        if let Some(prev) = out.last_mut() {
            set_out(prev, c);
        }
        // The run's ends are the original anchors at their original place.
        let mut next = if i + 1 == cubics.len() {
            *at(count)
        } else {
            PathAnchor { kind: AnchorKind::Smooth, ..PathAnchor::corner(c[3][0], c[3][1]) }
        };
        set_in(&mut next, c);
        out.push(next);
    }
    Some(out)
}

/// The runs of touched segments, as (first segment, how many).
fn touched_runs(sp: &Subpath, poly: &[Pt], radius: f64) -> Vec<(usize, usize)> {
    let segs = seg_count(sp);
    let hit: Vec<bool> = (0..segs)
        .map(|g| {
            let c = segment(sp, g);
            let k = samples(&c, radius / 3.0);
            (0..=k).any(|j| dist_to_polyline(cubic_at(&c, j as f64 / k as f64), poly) <= radius)
        })
        .collect();
    if sp.closed && hit.iter().all(|h| *h) {
        // The whole loop: two halves, so the fit has ends to hold.
        let half = segs / 2;
        return vec![(0, half), (half, segs - half)];
    }
    // A closed outline starts after an untouched segment.
    let offset = if sp.closed { hit.iter().rposition(|h| !h).map_or(0, |i| i + 1) } else { 0 };
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut open = false;
    for g in (0..segs).map(|k| (offset + k) % segs) {
        match runs.last_mut().filter(|_| open && hit[g]) {
            Some(run) => run.1 += 1,
            None if hit[g] => runs.push((g, 1)),
            None => {}
        }
        open = hit[g];
    }
    runs
}

fn smooth_subpath(sp: &Subpath, poly: &[Pt], radius: f64, tol: f64, step: f64) -> Option<Subpath> {
    if seg_count(sp) < 2 {
        return None;
    }
    let n = sp.anchors.len();
    let (wrap, mut plain): (Vec<_>, Vec<_>) = touched_runs(sp, poly, radius).into_iter().partition(|r| r.0 + r.1 > n - 1);
    // Replaced from the last run to the first, so earlier indexes stay put.
    // The one that wraps past the first anchor goes last, moved by what the
    // others before it added or took.
    plain.sort_unstable_by_key(|r| std::cmp::Reverse(r.0));
    let mut out = sp.clone();
    let mut changed = false;
    let wrap = wrap.first().copied();
    let mut wrap_from = wrap.map_or(0, |w| w.0);
    for (from, count) in plain {
        let Some(new) = smooth_run(&out, from, count, step, tol) else { continue };
        changed = true;
        if wrap.is_some_and(|w| from < w.0) {
            wrap_from = wrap_from + new.len() - (count + 1);
        }
        out.anchors.splice(from..=from + count, new);
    }
    if let Some((_, count)) = wrap
        && let Some(new) = smooth_run(&out, wrap_from, count, step, tol)
    {
        changed = true;
        out.anchors.rotate_left(wrap_from);
        out.anchors.splice(..=count, new);
    }
    changed.then_some(out)
}

/// Smooth on one shape: the outline segments within `radius` of the drag,
/// resampled every `step` px, relaxed and refitted within `tol`. `None` when
/// the drag missed or nothing changed.
pub fn smooth_along(spec: &PathSpec, poly: &[Pt], radius: f64, tol: f64, step: f64) -> Option<PathSpec> {
    let baked = bake_corners(spec);
    let subs: Vec<Option<Subpath>> = baked.subpaths.iter().map(|sp| smooth_subpath(sp, poly, radius, tol, step)).collect();
    if subs.iter().all(Option::is_none) {
        return None;
    }
    let subpaths = subs.into_iter().zip(&baked.subpaths).map(|(s, old)| s.unwrap_or_else(|| old.clone())).collect();
    Some(PathSpec { symbol: None, subpaths, ..baked.into_owned() })
}

// ── Join ────────────────────────────────────────────────────────────────

/// An open end of a path: which shape, and its first or last anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenEnd {
    pub index: usize,
    pub at_start: bool,
}

/// The one open outline of a shape that has just that.
fn sole_open(spec: &PathSpec) -> Option<&Subpath> {
    match spec.subpaths.as_slice() {
        [sp] if !sp.closed && sp.anchors.len() >= 2 => Some(sp),
        _ => None,
    }
}

/// The open end nearest `p` within `tol`, among one-outline open shapes,
/// skipping `not`.
pub fn open_end_near<'a>(specs: impl IntoIterator<Item = (usize, &'a PathSpec)>, p: Pt, tol: f64, not: Option<OpenEnd>) -> Option<OpenEnd> {
    let mut best: Option<(f64, OpenEnd)> = None;
    for (index, spec) in specs {
        let Some(sp) = sole_open(spec) else { continue };
        for (at_start, a) in [(true, &sp.anchors[0]), (false, &sp.anchors[sp.anchors.len() - 1])] {
            let (end, d) = (OpenEnd { index, at_start }, dist([a.x, a.y], p));
            if d <= best.map_or(tol, |b| b.0) && not != Some(end) {
                best = Some((d, end));
            }
        }
    }
    best.map(|b| b.1)
}

/// Join two chosen ends of two shapes: one open path from `a`'s other end
/// through the joined ends to `b`'s other end. Ends within a hair merge;
/// farther ones get a straight segment. Keeps `keep`'s style and id.
pub fn join_ends(a: &PathSpec, a_at_start: bool, b: &PathSpec, b_at_start: bool, keep: &PathSpec) -> Option<PathSpec> {
    let (sa, sb) = (sole_open(a)?, sole_open(b)?);
    let mut anchors = if a_at_start { reverse_subpath(sa).anchors } else { sa.anchors.clone() };
    let other = if b_at_start { sb.anchors.clone() } else { reverse_subpath(sb).anchors };
    let (end, start) = (*anchors.last()?, *other.first()?);
    if dist([end.x, end.y], [start.x, start.y]) <= JOIN_SNAP {
        anchors.pop();
        anchors.push(merge_anchors(&end, &start));
        anchors.extend_from_slice(&other[1..]);
    } else {
        anchors.extend(other);
    }
    Some(PathSpec { subpaths: vec![Subpath { closed: false, anchors }], symbol: None, ..keep.clone() })
}
