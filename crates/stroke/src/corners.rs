//! Round Corners and live corners (happypaint `engine/vector/round-corners.ts`,
//! v0.242.0, and `live-corners.ts`, v0.247.0).
//!
//! Round Corners replaces every corner anchor (a tangent break; an open
//! path's ends are left alone) with a circular arc of radius `r` tangent to
//! both sides. With α the interior angle, the cut-back is d = r / tan(α/2),
//! clamped to half of each neighbouring side, so a square rounded by more
//! than half its side becomes a circle. The arc is one cubic with handles
//! h = (4/3)·tan(φ/4)·r along the side tangents (φ = π − α). Curved sides are
//! cut at the matching arc length and keep their shape.
//!
//! A live corner keeps its radius on the anchor (`PathAnchor::radius`): the
//! stored points stay sharp, and [`geometry_of`] is the outline as drawn.
//! Everything that draws, exports, measures or hit-tests a shape reads
//! `geometry_of`; point editing reads `spec.subpaths`. happypaint caches the
//! rounded outline per subpaths array; here it is borrowed unchanged when no
//! anchor has a radius (one scan) and rebuilt otherwise (O(anchors)).

use std::borrow::Cow;

use crate::bezier::{AnchorKind, PathAnchor, PathSpec, Pt, Subpath, cubic_at, segment_controls, segment_is_curved};

/// A turn sharper than this is a corner for Round Corners… (simplify's test).
pub const CORNER_DEG: f64 = 10.0;
/// The largest radius a live corner keeps.
pub const MAX_CORNER_RADIUS: f64 = 10000.0;

type Cubic = [Pt; 4];

fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}
fn len(a: Pt) -> f64 {
    a[0].hypot(a[1])
}
fn lerp(a: Pt, b: Pt, t: f64) -> Pt {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}
fn unit(a: Pt) -> Pt {
    let l = len(a);
    if l > 1e-12 { [a[0] / l, a[1] / l] } else { [0.0, 0.0] }
}

/// de Casteljau split of a cubic at t.
fn split(c: &Cubic, t: f64) -> (Cubic, Cubic) {
    let (ab, bc, cd) = (lerp(c[0], c[1], t), lerp(c[1], c[2], t), lerp(c[2], c[3], t));
    let (abc, bcd) = (lerp(ab, bc, t), lerp(bc, cd, t));
    let m = lerp(abc, bcd, t);
    ([c[0], ab, abc, m], [m, bcd, cd, c[3]])
}

const SAMPLES: usize = 48;

/// Cumulative arc length at SAMPLES+1 even t steps.
fn length_table(c: &Cubic) -> [f64; SAMPLES + 1] {
    let mut tab = [0.0; SAMPLES + 1];
    let mut prev = c[0];
    for i in 1..=SAMPLES {
        let p = cubic_at(c, i as f64 / SAMPLES as f64);
        tab[i] = tab[i - 1] + len(sub(p, prev));
        prev = p;
    }
    tab
}

/// t at arc length s (linear in the table).
fn t_at(tab: &[f64; SAMPLES + 1], s: f64) -> f64 {
    if s <= 0.0 {
        return 0.0;
    }
    if s >= tab[SAMPLES] {
        return 1.0;
    }
    let (mut lo, mut hi) = (0, SAMPLES);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if tab[mid] < s {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let f = (s - tab[lo]) / (tab[hi] - tab[lo]).max(1e-12);
    (lo as f64 + f) / SAMPLES as f64
}

fn deriv(c: &Cubic, t: f64) -> Pt {
    let mt = 1.0 - t;
    let (a, b, d) = (3.0 * mt * mt, 6.0 * mt * t, 3.0 * t * t);
    [
        a * (c[1][0] - c[0][0]) + b * (c[2][0] - c[1][0]) + d * (c[3][0] - c[2][0]),
        a * (c[1][1] - c[0][1]) + b * (c[2][1] - c[1][1]) + d * (c[3][1] - c[2][1]),
    ]
}

fn start_dir(c: &Cubic) -> Pt {
    [c[1], c[2], c[3]].into_iter().find(|&q| len(sub(q, c[0])) > 1e-9).map_or([0.0, 0.0], |q| unit(sub(q, c[0])))
}
fn end_dir(c: &Cubic) -> Pt {
    [c[2], c[1], c[0]].into_iter().find(|&q| len(sub(c[3], q)) > 1e-9).map_or([0.0, 0.0], |q| unit(sub(c[3], q)))
}

/// The radius for each corner: one for all (Round Corners…), or one per
/// anchor (live corners; 0 = leave sharp).
pub enum Radius<'a> {
    All(f64),
    Each(&'a dyn Fn(usize) -> f64),
}

struct Seg {
    c: Cubic,
    straight: bool,
    tab: Option<[f64; SAMPLES + 1]>,
    l: f64,
    start: Pt,
    end: Pt,
}

struct Side {
    c: Cubic,
    straight: bool,
    d0: Pt,
    d1: Pt,
}

fn plain(x: f64, y: f64, kind: AnchorKind) -> PathAnchor {
    PathAnchor { x, y, kind, ..Default::default() }
}

fn handle_out(a: &mut PathAnchor, g: &Side) {
    if !g.straight {
        (a.out_x, a.out_y) = (Some(g.c[1][0] - g.c[0][0]), Some(g.c[1][1] - g.c[0][1]));
    }
}
fn handle_in(a: &mut PathAnchor, g: &Side) {
    if !g.straight {
        (a.in_x, a.in_y) = (Some(g.c[2][0] - g.c[3][0]), Some(g.c[2][1] - g.c[3][1]));
    }
}

/// Round the corners of one subpath; `None` when there is none to round.
pub fn round_subpath_corners(sp: &Subpath, r: Radius) -> Option<Subpath> {
    let a = &sp.anchors;
    let n = a.len();
    if matches!(r, Radius::All(v) if v.is_nan() || v <= 0.0) || n < 2 {
        return None;
    }
    let r_at = |i: usize| match &r {
        Radius::All(v) => *v,
        Radius::Each(f) => f(i),
    };
    let seg_count = if sp.closed { n } else { n - 1 };
    let segs: Vec<Seg> = (0..seg_count)
        .map(|s| {
            let (p, q) = (&a[s], &a[(s + 1) % n]);
            let c = segment_controls(p, q);
            let straight = !segment_is_curved(p, q);
            // A straight side needs only its length; the table is for curves.
            let tab = (!straight).then(|| length_table(&c));
            let l = tab.map_or(len(sub(c[3], c[0])), |t| t[SAMPLES]);
            Seg { c, straight, tab, l, start: start_dir(&c), end: end_dir(&c) }
        })
        .collect();
    // Cut-back per anchor (0 = not rounded).
    let mut cut = vec![0.0; n];
    let mut any = false;
    // The command rounds only real corners; a live radius (set on that very
    // point) rounds any turn of at least 1°.
    let min_turn = if matches!(r, Radius::All(_)) { CORNER_DEG } else { 1.0 };
    for (i, c) in cut.iter_mut().enumerate() {
        if !sp.closed && (i == 0 || i == n - 1) {
            continue;
        }
        let ri = r_at(i);
        if ri.is_nan() || ri <= 0.0 {
            continue;
        }
        let in_seg = &segs[(i + seg_count - 1) % seg_count];
        let out_seg = &segs[i % seg_count];
        let (arrive, leave) = (in_seg.end, out_seg.start);
        let cos_a = (-(arrive[0] * leave[0] + arrive[1] * leave[1])).clamp(-1.0, 1.0);
        let alpha = cos_a.acos();
        if alpha > std::f64::consts::PI - min_turn.to_radians() || alpha < 1f64.to_radians() {
            continue;
        }
        let d = (ri / (alpha / 2.0).tan()).min(in_seg.l / 2.0).min(out_seg.l / 2.0);
        if d > 1e-6 {
            *c = d;
            any = true;
        }
    }
    if !any {
        return None;
    }
    // Trim each side by the cut-backs at its two ends. Each trimmed side keeps
    // the original curve's direction at its two cut points: where two fillets
    // meet mid-side the side shrinks to nothing and has no direction of its own.
    let trimmed: Vec<Side> = segs
        .iter()
        .enumerate()
        .map(|(s, g)| {
            let (d0, d1) = (cut[s], cut[(s + 1) % n]);
            if g.straight {
                let dir = unit(sub(g.c[3], g.c[0]));
                if d0 == 0.0 && d1 == 0.0 {
                    return Side { c: g.c, straight: true, d0: dir, d1: dir };
                }
                // A straight side's cubic has collapsed handles, so it does not
                // move linearly in t: trim it as the line it is.
                let p = lerp(g.c[0], g.c[3], d0 / g.l);
                let q = lerp(g.c[0], g.c[3], 1.0 - d1 / g.l);
                return Side { c: [p, p, q, q], straight: true, d0: dir, d1: dir };
            }
            // Curved sides always carry a table.
            let Some(tab) = &g.tab else { return Side { c: g.c, straight: true, d0: g.start, d1: g.end } };
            let t0 = if d0 != 0.0 { t_at(tab, d0) } else { 0.0 };
            let t1 = if d1 != 0.0 { t_at(tab, g.l - d1) } else { 1.0 };
            let mut c = g.c;
            if t0 > 0.0 {
                c = split(&c, t0).1;
            }
            if t1 < 1.0 {
                c = split(&c, if t0 < 1.0 { (t1 - t0) / (1.0 - t0) } else { 1.0 }).0;
            }
            let dir_at = |t: f64, fallback: Pt| {
                let v = unit(deriv(&g.c, t));
                if len(v) > 0.0 { v } else { fallback }
            };
            Side { c, straight: false, d0: dir_at(t0, start_dir(&c)), d1: dir_at(t1, end_dir(&c)) }
        })
        .collect();
    let mut out: Vec<PathAnchor> = Vec::with_capacity(n * 2);
    for i in 0..n {
        let in_g = (sp.closed || i > 0).then(|| &trimmed[(i + seg_count - 1) % seg_count]);
        let out_g = (sp.closed || i < n - 1).then(|| &trimmed[i % seg_count]);
        let (Some(ig), Some(og)) = (in_g, out_g) else {
            out.push(keep(&a[i], in_g, out_g));
            continue;
        };
        if cut[i] == 0.0 {
            out.push(keep(&a[i], in_g, out_g));
            continue;
        }
        // The fillet: from the end of the trimmed incoming side to the start
        // of the trimmed outgoing side, tangent to both.
        let (p1, p2, u1, u2) = (ig.c[3], og.c[0], ig.d1, og.d0);
        let phi = (u1[0] * u2[0] + u1[1] * u2[1]).clamp(-1.0, 1.0).acos();
        // Radius actually used (the cut may have been clamped), then the handle.
        let rr = cut[i] / (phi / 2.0).tan();
        let rr = if rr.is_finite() { rr } else { 0.0 };
        let h = 4.0 / 3.0 * (phi / 4.0).tan() * rr;
        let mut q1 = PathAnchor { out_x: Some(u1[0] * h), out_y: Some(u1[1] * h), ..plain(p1[0], p1[1], AnchorKind::Corner) };
        handle_in(&mut q1, ig);
        let mut q2 = PathAnchor { in_x: Some(-u2[0] * h), in_y: Some(-u2[1] * h), ..plain(p2[0], p2[1], AnchorKind::Corner) };
        handle_out(&mut q2, og);
        if q1.in_x.is_some() {
            q1.kind = AnchorKind::Smooth;
        }
        if q2.out_x.is_some() {
            q2.kind = AnchorKind::Smooth;
        }
        out.push(q1);
        out.push(q2);
    }
    // Where two fillets met in the middle of a side (clamped cuts), the side
    // has shrunk to nothing: merge its two ends into one smooth anchor.
    let both = |p: &PathAnchor| if p.in_x.is_some() && p.out_x.is_some() { AnchorKind::Smooth } else { AnchorKind::Corner };
    let mut merged: Vec<PathAnchor> = Vec::with_capacity(out.len());
    for a in out {
        if let Some(prev) = merged.last_mut()
            && (prev.x - a.x).abs() < 1e-6
            && (prev.y - a.y).abs() < 1e-6
        {
            (prev.out_x, prev.out_y) = (a.out_x, a.out_y);
            prev.kind = both(prev);
            continue;
        }
        merged.push(a);
    }
    if sp.closed && merged.len() > 1 {
        let (first, last) = (merged[0], merged[merged.len() - 1]);
        if (first.x - last.x).abs() < 1e-6 && (first.y - last.y).abs() < 1e-6 {
            merged.pop();
            if last.in_x.is_some() {
                (merged[0].in_x, merged[0].in_y) = (last.in_x, last.in_y);
            }
            merged[0].kind = both(&merged[0]);
        }
    }
    Some(Subpath { closed: sp.closed, anchors: merged })
}

/// An anchor that is not rounded: its point and kind, with handles from the
/// trimmed sides (or its own where an open path ends).
fn keep(a: &PathAnchor, in_g: Option<&Side>, out_g: Option<&Side>) -> PathAnchor {
    let mut o = plain(a.x, a.y, a.kind);
    match in_g {
        Some(g) => handle_in(&mut o, g),
        None if a.in_x.is_some() => (o.in_x, o.in_y) = (a.in_x, a.in_y),
        None => {}
    }
    match out_g {
        Some(g) => handle_out(&mut o, g),
        None if a.out_x.is_some() => (o.out_x, o.out_y) = (a.out_x, a.out_y),
        None => {}
    }
    o
}

/// Round every corner of a shape (Path ▸ Round Corners…); the style stays.
/// Live corners become real points first. `None` when nothing changed.
pub fn round_spec_corners(spec: &PathSpec, r: f64) -> Option<PathSpec> {
    let base = bake_corners(spec);
    let mut changed = false;
    let subpaths = base
        .subpaths
        .iter()
        .map(|sp| match round_subpath_corners(sp, Radius::All(r)) {
            Some(s) => {
                changed = true;
                s
            }
            None => sp.clone(),
        })
        .collect();
    // New geometry leaves the symbol instance; the id stays.
    changed.then(|| PathSpec { subpaths, symbol: None, ..base.into_owned() })
}

// ── Live corners ──

fn has_radius(sp: &Subpath) -> bool {
    sp.anchors.iter().any(|a| a.radius.is_some_and(|r| r > 0.0))
}

/// Whether any point of the shape has a live corner.
pub fn has_live_corners(spec: &PathSpec) -> bool {
    spec.subpaths.iter().any(has_radius)
}

/// One subpath with its live corners rounded; borrowed if it has none.
pub fn live_subpath(sp: &Subpath) -> Cow<'_, Subpath> {
    if !has_radius(sp) {
        return Cow::Borrowed(sp);
    }
    let each = |i: usize| sp.anchors[i].radius.unwrap_or(0.0);
    match round_subpath_corners(sp, Radius::Each(&each)) {
        Some(s) => Cow::Owned(s),
        None => Cow::Owned(Subpath { closed: sp.closed, anchors: sp.anchors.iter().map(without_radius).collect() }),
    }
}

/// The outline as drawn: the subpaths with every live corner rounded, then
/// any Roughen (v0.251.0), then any Distort (v0.261.0) and Puppet Warp
/// (v0.263.0), which bend the outline as drawn. Borrowed when there is none (most shapes), so this
/// costs one scan.
pub fn geometry_of(spec: &PathSpec) -> Cow<'_, [Subpath]> {
    let mut out = Cow::Borrowed(&spec.subpaths[..]);
    if has_live_corners(spec) {
        out = Cow::Owned(out.iter().map(|s| live_subpath(s).into_owned()).collect());
    }
    if let Some(r) = crate::effects::roughen_of(spec) {
        out = Cow::Owned(crate::effects::roughen_subpaths(&out, &r));
    }
    if let Some(e) = crate::envelope::envelope_of(spec) {
        out = Cow::Owned(crate::envelope::envelope_subpaths(&out, e));
    }
    if let Some(e) = crate::puppet::puppet_of(spec) {
        out = Cow::Owned(crate::puppet::puppet_subpaths(&out, e));
    }
    out
}

/// The shape with its live corners, Roughen, Distort and Puppet Warp made real points
/// (none of them left, so nothing is applied twice), for operations that
/// rebuild the outline. Borrowed when it has none.
pub fn bake_corners(spec: &PathSpec) -> Cow<'_, PathSpec> {
    let bent = crate::effects::reshapes(spec);
    if !has_live_corners(spec) && !bent {
        return Cow::Borrowed(spec);
    }
    let base = if bent { crate::effects::without_reshaping(spec) } else { spec.clone() };
    Cow::Owned(PathSpec { subpaths: geometry_of(spec).into_owned(), ..base })
}

/// A copy of an anchor without its radius.
pub fn without_radius(a: &PathAnchor) -> PathAnchor {
    PathAnchor { radius: None, ..*a }
}

/// Clean a stored radius: a finite positive number, or nothing.
pub fn clean_radius(v: f64) -> Option<f64> {
    (v.is_finite() && v > 0.0).then(|| v.min(MAX_CORNER_RADIUS))
}

/// Where a corner points and how sharp it is, for its on-canvas widget.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CornerInfo {
    /// Unit vector from the point into the corner (halfway between its sides).
    pub inward: Pt,
    /// Interior angle between the two sides, radians (π = straight).
    pub alpha: f64,
}

/// Point `i` of `sp` as a corner that can be rounded. `None` for an open
/// path's ends, a smooth point, or a turn under 1° (nothing to round).
pub fn corner_info(sp: &Subpath, i: usize) -> Option<CornerInfo> {
    let a = &sp.anchors;
    let n = a.len();
    if (n < 3 && !(sp.closed && n >= 2)) || i >= n {
        return None;
    }
    if !sp.closed && (i == 0 || i == n - 1) {
        return None;
    }
    if a[i].kind == AnchorKind::Smooth {
        return None;
    }
    let (prev, next) = (&a[(i + n - 1) % n], &a[(i + 1) % n]);
    // Leaving the point along each side: toward the nearest control point
    // that is not on it (a straight side's handles sit on its ends).
    let b = segment_controls(prev, &a[i]);
    let f = segment_controls(&a[i], next);
    let toward = |from: Pt, cands: [Pt; 3]| cands.into_iter().find(|&q| len(sub(q, from)) > 1e-9).map(|q| unit(sub(q, from)));
    let back = toward(b[3], [b[2], b[1], b[0]])?;
    let fwd = toward(f[0], [f[1], f[2], f[3]])?;
    let alpha = (back[0] * fwd[0] + back[1] * fwd[1]).clamp(-1.0, 1.0).acos();
    if alpha > std::f64::consts::PI - 1f64.to_radians() {
        return None;
    }
    Some(CornerInfo { inward: unit([back[0] + fwd[0], back[1] + fwd[1]]), alpha })
}

/// How far into the corner the centre of a radius-r fillet sits.
pub fn centre_distance(r: f64, alpha: f64) -> f64 {
    r / (alpha / 2.0).sin()
}

/// The radius whose fillet centre sits `d` into the corner.
pub fn radius_at_distance(d: f64, alpha: f64) -> f64 {
    (d * (alpha / 2.0).sin()).max(0.0)
}

/// A corner by subpath and anchor index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CornerRef {
    pub sub: usize,
    pub anchor: usize,
}

/// The spec with the given corners set to radius `r` (0 removes it).
/// `None` when nothing changed.
pub fn set_corner_radius(spec: &PathSpec, refs: &[CornerRef], r: f64) -> Option<PathSpec> {
    let radius = clean_radius(r);
    let mut out = spec.clone();
    let mut changed = false;
    for c in refs {
        let Some(sp) = spec.subpaths.get(c.sub) else { continue };
        if corner_info(sp, c.anchor).is_none() {
            continue;
        }
        let a = &mut out.subpaths[c.sub].anchors[c.anchor];
        if a.radius != radius {
            a.radius = radius;
            changed = true;
        }
    }
    changed.then_some(out)
}

/// Every roundable corner of the spec.
pub fn all_corners(spec: &PathSpec) -> Vec<CornerRef> {
    let mut out = Vec::new();
    for (si, sp) in spec.subpaths.iter().enumerate() {
        for ai in 0..sp.anchors.len() {
            if corner_info(sp, ai).is_some() {
                out.push(CornerRef { sub: si, anchor: ai });
            }
        }
    }
    out
}
