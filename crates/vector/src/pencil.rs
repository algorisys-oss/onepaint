//! The Pencil: a freehand drag as an editable path (the Shape tool's Pencil;
//! happypaint `engine/vector/pencil.ts`, v0.244.0).
//!
//! The pointer's points are fitted with Schneider's least squares
//! ([`fit_cubics`], shared with Simplify) to within `tol` doc px, so a
//! hand-drawn curve comes back as a handful of smooth anchors. Sharp turns
//! stay corners: where the direction over a window of the stroke turns more
//! than [`CORNER_DEG`]. A stroke that ends near its start closes. Pure, O(n).

use crate::simplify::{Cubic, fit_cubics};
use onepaint_stroke::bezier::{AnchorKind, PathAnchor, Pt, Subpath};

/// A turn sharper than this over the corner window is a corner.
pub const CORNER_DEG: f64 = 60.0;

/// Pencil smoothing: how far (screen px) the fitted path may stray.
pub const MIN_PENCIL_SMOOTH: f64 = 0.5;
pub const MAX_PENCIL_SMOOTH: f64 = 20.0;
pub const DEFAULT_PENCIL_SMOOTH: f64 = 2.5;

pub fn clamp_pencil_smooth(n: f64) -> f64 {
    if n.is_finite() { n.clamp(MIN_PENCIL_SMOOTH, MAX_PENCIL_SMOOTH) } else { DEFAULT_PENCIL_SMOOTH }
}

fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}
fn len(a: Pt) -> f64 {
    a[0].hypot(a[1])
}
fn unit(a: Pt) -> Pt {
    let l = len(a);
    if l > 1e-12 { [a[0] / l, a[1] / l] } else { [0.0, 0.0] }
}

/// The points with near-duplicates (closer than `min`) dropped; the last kept.
fn dedupe(pts: &[Pt], min: f64) -> Vec<Pt> {
    let fin = |p: &Pt| p[0].is_finite() && p[1].is_finite();
    let mut out: Vec<Pt> = Vec::with_capacity(pts.len());
    for p in pts.iter().filter(|p| fin(p)) {
        if out.last().is_none_or(|q| (p[0] - q[0]).hypot(p[1] - q[1]) >= min) {
            out.push(*p);
        }
    }
    if let (Some(last), Some(q)) = (pts.last().filter(|p| fin(p)), out.last_mut()) {
        *q = *last;
    }
    out
}

fn arc_lengths(pts: &[Pt]) -> Vec<f64> {
    let mut s = vec![0.0; pts.len()];
    for i in 1..pts.len() {
        s[i] = s[i - 1] + len(sub(pts[i], pts[i - 1]));
    }
    s
}

/// Corner indexes of an open run: where the direction from `w` behind to
/// here and from here to `w` ahead turns more than CORNER_DEG, at the
/// sharpest point of each such stretch, at least `w` apart. O(n).
fn find_corners(pts: &[Pt], s: &[f64], w: f64) -> Vec<usize> {
    let n = pts.len();
    let limit = CORNER_DEG.to_radians().cos();
    let mut turn = vec![1.0; n];
    let (mut j, mut k) = (0, 0);
    for i in 1..n.saturating_sub(1) {
        while j < i && s[i] - s[j + 1] >= w {
            j += 1;
        }
        k = k.max(i);
        while k < n - 1 && s[k] - s[i] < w {
            k += 1;
        }
        if s[i] - s[j] < w * 0.5 || s[k] - s[i] < w * 0.5 {
            continue; // too near an end
        }
        let (a, b) = (unit(sub(pts[i], pts[j])), unit(sub(pts[k], pts[i])));
        turn[i] = a[0] * b[0] + a[1] * b[1];
    }
    let mut corners: Vec<usize> = Vec::new();
    let mut i = 1;
    while i + 1 < n {
        if turn[i] >= limit {
            i += 1;
            continue;
        }
        let mut best = i;
        while i + 1 < n && turn[i] < limit {
            if turn[i] < turn[best] {
                best = i;
            }
            i += 1;
        }
        if corners.last().is_none_or(|&c| s[best] - s[c] >= w) {
            corners.push(best);
        }
    }
    corners
}

/// Unit tangent at pts[i], looking forward (`fwd`) or back over arc length
/// `w`: a least-squares quadratic q(s) = a·s + b·s² through pts[i]; the
/// quadratic term takes up the bend so the window can average out wobble.
/// Looking back, it points back into the stroke.
fn tangent_at(pts: &[Pt], s: &[f64], i: usize, fwd: bool, w: f64) -> Pt {
    let (mut s2, mut s3, mut s4, mut xs, mut ys, mut xs2, mut ys2) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    let mut far = i;
    let step = |k: usize| if fwd { k.checked_add(1).filter(|&x| x < pts.len()) } else { k.checked_sub(1) };
    let mut next = step(i);
    while let Some(k) = next {
        let d = (s[k] - s[i]).abs();
        if d > w {
            break;
        }
        let (dx, dy) = (pts[k][0] - pts[i][0], pts[k][1] - pts[i][1]);
        let d2 = d * d;
        s2 += d2;
        s3 += d2 * d;
        s4 += d2 * d2;
        xs += dx * d;
        ys += dy * d;
        xs2 += dx * d2;
        ys2 += dy * d2;
        far = k;
        next = step(k);
    }
    if far == i {
        let j = step(i).unwrap_or(i);
        return unit(sub(pts[j], pts[i]));
    }
    let det = s2 * s4 - s3 * s3;
    if det.abs() < 1e-12 * (s4 * s2).max(1.0) {
        return unit(sub(pts[far], pts[i]));
    }
    unit([(xs * s4 - xs2 * s3) / det, (ys * s4 - ys2 * s3) / det])
}

/// The run with its wobble averaged out: each interior point becomes the
/// mean of the points within arc distance `h` (symmetric about it), two
/// passes, the ends pinned. O(n) with prefix sums.
fn smooth_run(run: Vec<Pt>, h: f64) -> Vec<Pt> {
    let mut cur = run;
    for _ in 0..2 {
        let n = cur.len();
        if n < 3 {
            return cur;
        }
        let s = arc_lengths(&cur);
        let (mut px, mut py) = (vec![0.0; n + 1], vec![0.0; n + 1]);
        for i in 0..n {
            px[i + 1] = px[i] + cur[i][0];
            py[i + 1] = py[i] + cur[i][1];
        }
        let mut out = Vec::with_capacity(n);
        out.push(cur[0]);
        let (mut lo, mut hi) = (0, 0);
        for i in 1..n - 1 {
            while s[i] - s[lo] > h {
                lo += 1;
            }
            hi = hi.max(i);
            while hi + 1 < n && s[hi + 1] - s[i] <= h {
                hi += 1;
            }
            let r = (i - lo).min(hi - i);
            let (a, b) = (i - r, i + r);
            let m = (b - a + 1) as f64;
            out.push([(px[b + 1] - px[a]) / m, (py[b + 1] - py[a]) / m]);
        }
        out.push(cur[n - 1]);
        cur = out;
    }
    cur
}

/// The tangent window for a run: long enough to average out wobble, at
/// most half the run.
fn window_for(run_len: f64, t: f64, w: f64) -> f64 {
    w.max((run_len * 0.5).min(40.0 * t))
}

/// Cubics as anchors: the first is `first_kind`, joins smooth; plus the
/// in-handle for the anchor that ends the last cubic.
fn anchors_of(cubics: &[Cubic], first_kind: AnchorKind) -> (Vec<PathAnchor>, Option<Pt>) {
    let anchors = cubics
        .iter()
        .enumerate()
        .map(|(k, c)| {
            let mut a = PathAnchor {
                x: c[0][0],
                y: c[0][1],
                kind: if k == 0 { first_kind } else { AnchorKind::Smooth },
                out_x: Some(c[1][0] - c[0][0]),
                out_y: Some(c[1][1] - c[0][1]),
                ..Default::default()
            };
            if k > 0 {
                let q2 = cubics[k - 1][2];
                (a.in_x, a.in_y) = (Some(q2[0] - c[0][0]), Some(q2[1] - c[0][1]));
            }
            a
        })
        .collect();
    (anchors, cubics.last().map(|l| [l[2][0] - l[3][0], l[2][1] - l[3][1]]))
}

fn set_in(a: &mut PathAnchor, h: Option<Pt>) {
    if let Some(h) = h {
        (a.in_x, a.in_y) = (Some(h[0]), Some(h[1]));
    }
}

/// Fit one run between cuts with tangents from its own points.
fn fit_run(run: &[Pt], t: f64, w: f64, ends: Option<(Pt, Pt)>, first_kind: AnchorKind) -> (Vec<PathAnchor>, Option<Pt>) {
    let rs = arc_lengths(run);
    let rw = window_for(rs[rs.len() - 1] - rs[0], t, w);
    let (t1, t2) = ends.unwrap_or_else(|| (tangent_at(run, &rs, 0, true, rw), tangent_at(run, &rs, run.len() - 1, false, rw)));
    let through = |i: usize| unit(sub(tangent_at(run, &rs, i, true, rw), tangent_at(run, &rs, i, false, rw)));
    anchors_of(&fit_cubics(run, t, Some(t1), Some(t2), Some(&through)), first_kind)
}

/// A freehand stroke (doc px, drawing order) as one subpath within `tol` px,
/// or `None` for a tap. Ends closer than `close_dist` close it (0 never).
pub fn fit_freehand(raw: &[Pt], tol: f64, close_dist: f64) -> Option<Subpath> {
    let t = tol.max(0.05);
    let mut pts = dedupe(raw, t * 0.25);
    if pts.len() < 2 {
        return None;
    }
    let s = arc_lengths(&pts);
    let total = s[s.len() - 1];
    if total < 2.0 * t {
        return None;
    }
    let w = (3.0 * t).max(2.0);
    let ends = len(sub(pts[0], pts[pts.len() - 1]));
    let closed = close_dist > 0.0 && ends <= close_dist && total > 4.0 * close_dist && pts.len() >= 4;

    if !closed {
        let corners = find_corners(&pts, &s, w);
        let cuts: Vec<usize> = std::iter::once(0).chain(corners).chain(std::iter::once(pts.len() - 1)).collect();
        let mut anchors = Vec::new();
        let mut pending = None;
        for c in cuts.windows(2) {
            let run = smooth_run(pts[c[0]..=c[1]].to_vec(), t);
            let (mut part, end_in) = fit_run(&run, t, w, None, AnchorKind::Corner);
            if let Some(first) = part.first_mut() {
                set_in(first, pending);
            }
            anchors.extend(part);
            pending = end_in;
        }
        let end = pts[pts.len() - 1];
        let mut last = PathAnchor::corner(end[0], end[1]);
        set_in(&mut last, pending);
        anchors.push(last);
        return Some(Subpath { anchors, closed: false });
    }

    // Closed: drop the stretch that doubles back over the start, find corners
    // across the seam (the loop walked twice), and start at a corner.
    pts.pop();
    while pts.len() > 3 && len(sub(pts[pts.len() - 1], pts[0])) < t * 0.5 {
        pts.pop();
    }
    let n = pts.len();
    let twice: Vec<Pt> = pts.iter().chain(pts.iter()).copied().chain(std::iter::once(pts[0])).collect();
    let s2 = arc_lengths(&twice);
    let mut loop_corners: Vec<usize> =
        find_corners(&twice, &s2, w).into_iter().filter(|&i| i >= n / 2 && i < n / 2 + n).map(|i| i % n).collect();
    loop_corners.sort_unstable();
    loop_corners.dedup();
    let start = loop_corners.first().copied().unwrap_or(0);
    let ring: Vec<Pt> = pts[start..].iter().chain(pts[..start].iter()).copied().chain(std::iter::once(pts[start])).collect();
    let rs = arc_lengths(&ring);
    // Cut at the corners, or (none) at two opposite points with a shared
    // smooth tangent.
    let smooth_cuts = loop_corners.is_empty();
    let mut cuts: Vec<usize> =
        if smooth_cuts { vec![0, n / 2, n] } else { loop_corners.iter().map(|&c| (c + n - start) % n).chain(std::iter::once(n)).collect() };
    cuts.sort_unstable();
    cuts.dedup();
    let loop_w = window_for(rs[rs.len() - 1] / 2.0, t, w);
    let tan_through = |i: usize| {
        let back = tangent_at(&ring, &rs, if i == 0 { n } else { i }, false, loop_w);
        let fwd = tangent_at(&ring, &rs, if i == n { 0 } else { i }, true, loop_w);
        unit(sub(fwd, back))
    };
    let mut anchors: Vec<PathAnchor> = Vec::new();
    let mut pending = None;
    for c in cuts.windows(2) {
        let (a, b) = (c[0], c[1]);
        let run = smooth_run(ring[a..=b].to_vec(), t);
        if run.len() < 2 {
            continue;
        }
        let ends = smooth_cuts.then(|| {
            let tb = tan_through(b);
            (tan_through(a), [-tb[0], -tb[1]])
        });
        let (mut part, end_in) = fit_run(&run, t, w, ends, if smooth_cuts { AnchorKind::Smooth } else { AnchorKind::Corner });
        if let Some(first) = part.first_mut() {
            set_in(first, pending);
        }
        anchors.extend(part);
        pending = end_in;
    }
    if let Some(first) = anchors.first_mut() {
        set_in(first, pending);
    }
    (anchors.len() >= 2).then_some(Subpath { anchors, closed: true })
}
