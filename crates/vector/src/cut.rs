//! Scissors and Knife (Select Shape's Cut mode; happypaint
//! `engine/vector/cut.ts`, v0.243.0).
//!
//! Scissors cuts a path where you click, on the real outline: inside a curve
//! it splits exactly (de Casteljau), so nothing moves. A closed path opens
//! there; an open one becomes two (two objects, or two subpaths of a
//! compound shape).
//!
//! Knife cuts closed shapes along a drag: a hair-thin band ([`KNIFE_GAP`])
//! around the drag is subtracted from the shape's area, and each piece
//! becomes its own object with the shape's style. A drag that does not cross
//! a shape all the way leaves it alone (Illustrator's rule). Pure.

use crate::pathfinder::{MultiPoly, Poly, Ring, multi_poly_to_subpaths, spec_area, styled, subtract};
use onepaint_stroke::bezier::{AnchorKind, PathAnchor, PathSpec, Pt, Subpath, cubic_at, segment_controls, segment_is_curved};
use onepaint_stroke::corners::bake_corners;

/// Where on a shape's outline a point lands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathLocation {
    pub sub: usize,
    pub seg: usize,
    /// Parameter along the segment's cubic, 0..1.
    pub t: f64,
    /// Distance from the query point to the outline.
    pub dist: f64,
    pub x: f64,
    pub y: f64,
}

const COARSE: usize = 24;

/// The point of `spec`'s outline (as drawn) nearest `p`, within `tol`. A
/// coarse scan per segment, then golden-section refinement in the best cell.
pub fn locate_on_spec(spec: &PathSpec, p: Pt, tol: f64) -> Option<PathLocation> {
    let spec = bake_corners(spec);
    let phi = (5f64.sqrt() - 1.0) / 2.0;
    let mut best: Option<PathLocation> = None;
    for (s, sp) in spec.subpaths.iter().enumerate() {
        let a = &sp.anchors;
        let n = a.len();
        let segs = if n < 2 {
            0
        } else if sp.closed {
            n
        } else {
            n - 1
        };
        for g in 0..segs {
            let c = segment_controls(&a[g], &a[(g + 1) % n]);
            // Cheap reject: the control hull is farther than tol (and the best).
            let lim = tol.min(best.map_or(f64::INFINITY, |b| b.dist));
            let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            for q in &c {
                (x0, y0, x1, y1) = (x0.min(q[0]), y0.min(q[1]), x1.max(q[0]), y1.max(q[1]));
            }
            if p[0] < x0 - lim || p[0] > x1 + lim || p[1] < y0 - lim || p[1] > y1 + lim {
                continue;
            }
            let dist_at = |t: f64| {
                let q = cubic_at(&c, t);
                (q[0] - p[0]).hypot(q[1] - p[1])
            };
            let (mut bt, mut bd) = (0.0, f64::INFINITY);
            for k in 0..=COARSE {
                let t = k as f64 / COARSE as f64;
                let d = dist_at(t);
                if d < bd {
                    (bt, bd) = (t, d);
                }
            }
            let (mut lo, mut hi) = ((bt - 1.0 / COARSE as f64).max(0.0), (bt + 1.0 / COARSE as f64).min(1.0));
            let (mut x, mut y) = (hi - phi * (hi - lo), lo + phi * (hi - lo));
            let (mut fx, mut fy) = (dist_at(x), dist_at(y));
            for _ in 0..30 {
                if hi - lo <= 1e-9 {
                    break;
                }
                if fx < fy {
                    (hi, y, fy) = (y, x, fx);
                    x = hi - phi * (hi - lo);
                    fx = dist_at(x);
                } else {
                    (lo, x, fx) = (x, y, fy);
                    y = lo + phi * (hi - lo);
                    fy = dist_at(y);
                }
            }
            let (mut t, mut dist) = ((lo + hi) / 2.0, dist_at((lo + hi) / 2.0));
            // The ends of the cell may beat the interior.
            if bd < dist {
                (t, dist) = (bt, bd);
            }
            if dist <= tol && best.is_none_or(|b| dist < b.dist) {
                let q = cubic_at(&c, t);
                best = Some(PathLocation { sub: s, seg: g, t, dist, x: q[0], y: q[1] });
            }
        }
    }
    best
}

/// Cuts within this parameter distance of an anchor cut at the anchor.
const T_EPS: f64 = 1e-4;

fn no_in(a: PathAnchor) -> PathAnchor {
    PathAnchor { in_x: None, in_y: None, ..a }
}
fn no_out(a: PathAnchor) -> PathAnchor {
    PathAnchor { out_x: None, out_y: None, ..a }
}

/// The anchors with one split in segment `seg` at `t`, and the cut's index.
fn split_at(anchors: &[PathAnchor], seg: usize, t: f64) -> (Vec<PathAnchor>, usize) {
    let mut a = anchors.to_vec();
    let n = a.len();
    if t <= T_EPS {
        return (a, seg);
    }
    if t >= 1.0 - T_EPS {
        return (a, (seg + 1) % n);
    }
    let (p, q) = (a[seg], a[(seg + 1) % n]);
    let lerp = |u: Pt, v: Pt| [u[0] + (v[0] - u[0]) * t, u[1] + (v[1] - u[1]) * t];
    let mid = if !segment_is_curved(&p, &q) {
        // A straight segment's cubic has its handles on the ends: the point
        // at parameter t is 3t² − 2t³ of the way along.
        let u = t * t * (3.0 - 2.0 * t);
        PathAnchor::corner(p.x + (q.x - p.x) * u, p.y + (q.y - p.y) * u)
    } else {
        let c = segment_controls(&p, &q);
        let (pp, qq, rr) = (lerp(c[0], c[1]), lerp(c[1], c[2]), lerp(c[2], c[3]));
        let (ss, tt) = (lerp(pp, qq), lerp(qq, rr));
        let f = lerp(ss, tt);
        (a[seg].out_x, a[seg].out_y) = (Some(pp[0] - p.x), Some(pp[1] - p.y));
        let bi = (seg + 1) % n;
        (a[bi].in_x, a[bi].in_y) = (Some(rr[0] - q.x), Some(rr[1] - q.y));
        PathAnchor {
            x: f[0],
            y: f[1],
            in_x: Some(ss[0] - f[0]),
            in_y: Some(ss[1] - f[1]),
            out_x: Some(tt[0] - f[0]),
            out_y: Some(tt[1] - f[1]),
            kind: AnchorKind::Smooth,
            radius: None,
        }
    };
    a.insert(seg + 1, mid);
    (a, seg + 1)
}

/// Scissors: `spec` cut at (`sub`, `seg`, `t`). A closed subpath opens there;
/// an open one splits in two: two objects when it was the only subpath (the
/// second has no id), two subpaths otherwise. `None` when the cut divides
/// nothing (an open path's very end). The result leaves any symbol instance.
pub fn cut_spec_at(spec: &PathSpec, sub: usize, seg: usize, t: f64) -> Option<Vec<PathSpec>> {
    let spec = bake_corners(spec);
    let sp = spec.subpaths.get(sub).filter(|s| s.anchors.len() >= 2)?;
    let (a, k) = split_at(&sp.anchors, seg, t);
    let base = PathSpec { symbol: None, ..spec.as_ref().clone() };
    let with_subs = |subs: Vec<Subpath>| PathSpec { subpaths: subs, ..base.clone() };
    if sp.closed {
        let m = a.len();
        let mut ring: Vec<PathAnchor> = (0..=m).map(|i| a[(k + i) % m]).collect();
        ring[0] = no_in(ring[0]);
        ring[m] = no_out(ring[m]);
        let subs = spec
            .subpaths
            .iter()
            .enumerate()
            .map(|(i, s)| if i == sub { Subpath { anchors: ring.clone(), closed: false } } else { s.clone() })
            .collect();
        return Some(vec![with_subs(subs)]);
    }
    if k == 0 || k >= a.len() - 1 {
        return None;
    }
    let mut first = a[..k].to_vec();
    first.push(no_out(a[k]));
    let mut second = vec![no_in(a[k])];
    second.extend_from_slice(&a[k + 1..]);
    let (first, second) = (Subpath { anchors: first, closed: false }, Subpath { anchors: second, closed: false });
    if spec.subpaths.len() == 1 {
        return Some(vec![with_subs(vec![first]), PathSpec { subpaths: vec![second], id: None, ..base.clone() }]);
    }
    let subs = spec
        .subpaths
        .iter()
        .enumerate()
        .flat_map(|(i, s)| if i == sub { vec![first.clone(), second.clone()] } else { vec![s.clone()] })
        .collect();
    Some(vec![with_subs(subs)])
}

/// Width of the band the Knife removes, doc px: far below a pixel.
pub const KNIFE_GAP: f64 = 0.02;
/// Pieces smaller than this (px²) are float slivers.
const MIN_PIECE: f64 = 0.5;

/// Ramer–Douglas–Peucker: the drag thinned to what matters (`eps` px).
pub fn thin_polyline(pts: &[Pt], eps: f64) -> Vec<Pt> {
    if pts.len() <= 2 {
        return pts.to_vec();
    }
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut stack = vec![(0, pts.len() - 1)];
    while let Some((lo, hi)) = stack.pop() {
        let (a, b) = (pts[lo], pts[hi]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        let (mut worst, mut at) = (-1.0, 0);
        for (i, p) in pts.iter().enumerate().take(hi).skip(lo + 1) {
            let d = if len < 1e-12 { (p[0] - a[0]).hypot(p[1] - a[1]) } else { ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / len };
            if d > worst {
                (worst, at) = (d, i);
            }
        }
        if worst > eps && at > 0 {
            keep[at] = true;
            stack.push((lo, at));
            stack.push((at, hi));
        }
    }
    pts.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

/// The band around the cut: a rectangle per segment, each reaching past its
/// ends so consecutive ones overlap at every bend.
fn band_around(cut: &[Pt]) -> MultiPoly {
    let h = KNIFE_GAP / 2.0;
    cut.windows(2)
        .filter_map(|w| {
            let (a, b) = (w[0], w[1]);
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            if len < 1e-9 {
                return None;
            }
            let (ux, uy) = ((b[0] - a[0]) / len * h, (b[1] - a[1]) / len * h);
            let (ax, ay, bx, by) = (a[0] - ux, a[1] - uy, b[0] + ux, b[1] + uy);
            let ring: Ring = vec![[ax - uy, ay + ux], [bx - uy, by + ux], [bx + uy, by - ux], [ax + uy, ay - ux]];
            Some(vec![ring])
        })
        .collect()
}

/// The outer ring's area of one polygon.
fn outer_area(poly: &Poly) -> f64 {
    let Some(r) = poly.first() else { return 0.0 };
    let n = r.len();
    (0..n).map(|i| r[i][0] * r[(i + 1) % n][1] - r[(i + 1) % n][0] * r[i][1]).sum::<f64>().abs() / 2.0
}

/// Does the cut's box meet the shape's box? (A cheap skip.)
fn boxes_meet(mp: &MultiPoly, cut: &[Pt]) -> bool {
    let bbox = |pts: &mut dyn Iterator<Item = Pt>| {
        pts.fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| {
            [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
        })
    };
    let c = bbox(&mut cut.iter().copied());
    let s = bbox(&mut mp.iter().filter_map(|p| p.first()).flatten().copied());
    !(c[2] < s[0] || c[0] > s[2] || c[3] < s[1] || c[1] > s[3])
}

/// A shape the Knife can cut: it encloses an area.
pub fn knifeable(spec: &PathSpec) -> bool {
    spec.fill.is_some() || spec.subpaths.iter().any(|s| s.closed)
}

/// Knife: `spec` cut along the polyline `cut` (doc px, already thinned), as
/// its pieces in paint order, or `None` when the cut does not divide it.
pub fn knife_spec(spec: &PathSpec, cut: &[Pt]) -> Option<Vec<PathSpec>> {
    let spec = bake_corners(spec);
    if cut.len() < 2 || !knifeable(&spec) {
        return None;
    }
    let area = spec_area(&spec);
    if area.is_empty() || !boxes_meet(&area, cut) {
        return None;
    }
    let band = band_around(cut);
    if band.is_empty() {
        return None;
    }
    let before = area.iter().filter(|p| outer_area(p) >= MIN_PIECE).count();
    // The band's rectangles go in as one input, unioned in one sweep.
    let pieces: Vec<Poly> =
        subtract(&area, &[&band]).into_iter().filter(|p| p.first().is_some_and(|r| r.len() >= 3) && outer_area(p) >= MIN_PIECE).collect();
    if pieces.len() <= before {
        return None;
    }
    let out: Vec<PathSpec> = pieces
        .into_iter()
        .filter_map(|poly| {
            let subpaths = multi_poly_to_subpaths(&vec![poly]);
            (!subpaths.is_empty()).then(|| styled(&spec, subpaths))
        })
        .collect();
    (out.len() > 1).then_some(out)
}
