//! Line jumps (happypaint `engine/vector/connector-jumps.ts`, v0.255.0): a
//! small arc where a connector crosses another, so two lines that only cross
//! never read as a junction.
//!
//! A connector with `jumps` on jumps each straight or elbow connector below
//! it on the layer. Only straight runs jump, and a crossing too near a run's
//! end, a corner or another jump is skipped. Jumps are drawn, not stored:
//! every reader that draws a layer draws [`jumped`]'s shapes.

use std::borrow::Cow;

use onepaint_stroke::bezier::{PathAnchor, PathSpec, Pt, Subpath};
use onepaint_stroke::connector::ConnectorRoute;

pub const JUMP_RADIUS: f64 = 6.0;

/// The jump radius for a stroke this wide.
pub fn jump_radius(width: f64) -> f64 {
    JUMP_RADIUS.max(2.0 * width)
}

fn jumps(s: &PathSpec) -> bool {
    s.connector.as_ref().is_some_and(|c| c.jumps && c.route != ConnectorRoute::Curved)
}

pub(crate) fn curved(a: &PathAnchor, b: &PathAnchor) -> bool {
    a.out_handle() != [0.0; 2] || b.in_handle() != [0.0; 2]
}

type Seg = [Pt; 2];

fn straight_runs(s: &PathSpec) -> impl Iterator<Item = Seg> + '_ {
    s.subpaths.iter().flat_map(|sub| sub.anchors.windows(2)).filter(|w| !curved(&w[0], &w[1])).map(|w| [[w[0].x, w[0].y], [w[1].x, w[1].y]])
}

/// Where two segments cross, as t along `s`.
fn cross(s: Seg, o: Seg) -> Option<f64> {
    let (rx, ry) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
    let (qx, qy) = (o[1][0] - o[0][0], o[1][1] - o[0][1]);
    let den = rx * qy - ry * qx;
    if den.abs() < 1e-9 {
        return None;
    }
    let (dx, dy) = (o[0][0] - s[0][0], o[0][1] - s[0][1]);
    let (t, u) = ((dx * qy - dy * qx) / den, (dx * ry - dy * rx) / den);
    (t > 0.0 && t < 1.0 && u > 0.0 && u < 1.0).then_some(t)
}

/// One subpath with a jump at each usable crossing (`None`: it has none):
/// the piece between c − r and c + r becomes one cubic bulging up, or left
/// on a vertical run. Crossings too near to jump apart share one jump.
fn jump_subpath(sub: &Subpath, others: &[Seg], r: f64) -> Option<Subpath> {
    let mut out: Vec<PathAnchor> = Vec::new();
    let mut any = false;
    for (i, p) in sub.anchors.iter().enumerate() {
        out.push(*p);
        let Some(q) = sub.anchors.get(i + 1).filter(|q| !curved(p, q)) else { continue };
        let len = (q.x - p.x).hypot(q.y - p.y);
        if len < 4.0 * r {
            continue;
        }
        // Clear of the run's ends and their rounded corners.
        let keep = r + p.radius.unwrap_or(0.0).max(q.radius.unwrap_or(0.0)) + 1.0;
        let seg = [[p.x, p.y], [q.x, q.y]];
        let mut at: Vec<f64> =
            others.iter().filter_map(|o| cross(seg, *o)).map(|t| t * len).filter(|d| *d > keep && len - d > keep).collect();
        at.sort_by(f64::total_cmp);
        let (ux, uy) = ((q.x - p.x) / len, (q.y - p.y) / len);
        let (mut nx, mut ny) = (uy, -ux);
        if ny > 1e-9 || (ny.abs() <= 1e-9 && nx > 0.0) {
            (nx, ny) = (-nx, -ny);
        }
        let k = 4.0 / 3.0 * r;
        let mut groups: Vec<[f64; 2]> = Vec::new();
        for d in at {
            match groups.last_mut() {
                Some(g) if d - g[1] < 2.0 * r + 2.0 => g[1] = d,
                _ => groups.push([d, d]),
            }
        }
        let mut end = f64::NEG_INFINITY;
        for [d0, d1] in groups {
            let (a, b) = (d0 - r, d1 + r);
            if a < end + 1.0 || b > len - keep + r {
                continue;
            }
            end = b;
            out.push(PathAnchor { out_x: Some(nx * k), out_y: Some(ny * k), ..PathAnchor::corner(p.x + ux * a, p.y + uy * a) });
            out.push(PathAnchor { in_x: Some(nx * k), in_y: Some(ny * k), ..PathAnchor::corner(p.x + ux * b, p.y + uy * b) });
            any = true;
        }
    }
    any.then_some(Subpath { closed: sub.closed, anchors: out })
}

/// A layer's shapes (in paint order) as they are drawn: each connector that
/// jumps replaced by its jumped copy, which itself jumps no further.
pub fn jumped(specs: &[PathSpec]) -> Cow<'_, [PathSpec]> {
    if !specs.iter().any(jumps) {
        return Cow::Borrowed(specs);
    }
    let mut below: Vec<Seg> = Vec::new();
    let mut out = specs.to_vec();
    for (s, o) in specs.iter().zip(&mut out) {
        let Some(c) = s.connector.as_ref().filter(|_| !s.hidden) else { continue };
        if jumps(s) {
            let r = jump_radius(s.stroke.as_ref().map_or(1.0, |s| s.size));
            for sub in &mut o.subpaths {
                if let Some(j) = jump_subpath(sub, &below, r) {
                    *sub = j;
                }
            }
        }
        if c.route != ConnectorRoute::Curved {
            below.extend(straight_runs(s));
        }
    }
    out.iter_mut().filter_map(|o| o.connector.as_mut()).for_each(|c| c.jumps = false);
    Cow::Owned(out)
}
