//! Lines that join two shapes and follow them (happypaint
//! `engine/vector/connectors.ts`, v0.254.0 and v0.255.0).
//!
//! An attached end names a point on its shape's outline, so it follows
//! moves, scaling, rotation and point edits. The connector's own subpaths
//! always hold the last route. Routes: straight; elbow (runs square out of
//! each side, around the other shapes, [`crate::elbow`]); curved (one cubic
//! along the outward normals).
//!
//! [`settle_connectors`] runs after every change to a layer:
//! - shapes changed and the connector did not: it is routed again;
//! - moved together with its shapes: it stays attached;
//! - moved or edited on its own: the ends whose shape stayed let go;
//! - one end dragged: it attaches where it is dropped, or goes free;
//! - a joined shape deleted: that end stays put and keeps the link, so
//!   undoing the delete makes it follow again.

use std::collections::{HashMap, HashSet};

use onepaint_stroke::bezier::{Affine, FillRule, PathAnchor, PathSpec, Pt, Subpath, affine, cubic_at, flatten_subpath, segment_controls};
use onepaint_stroke::connector::{ConnectorEnd, ConnectorRoute, GluePoint};

use crate::connector_jumps::curved;
use crate::elbow::{LaneRun, Obstacle, Side, elbow_route};

/// `[x, y, w, h]`.
type Box4 = [f64; 4];

fn dist(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

// ── Points on an outline ──

fn seg_count(sub: &Subpath) -> usize {
    let n = sub.anchors.len();
    if n < 2 { 0 } else { n - usize::from(!sub.closed) }
}

fn controls_of(sub: &Subpath, seg: usize) -> Option<[Pt; 4]> {
    (seg < seg_count(sub)).then(|| segment_controls(&sub.anchors[seg], &sub.anchors[(seg + 1) % sub.anchors.len()]))
}

/// The box of a shape's anchors.
pub fn shape_box(spec: &PathSpec) -> Option<Box4> {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for a in spec.subpaths.iter().flat_map(|s| &s.anchors) {
        b = [b[0].min(a.x), b[1].min(a.y), b[2].max(a.x), b[3].max(a.y)];
    }
    (b[2] >= b[0]).then(|| [b[0], b[1], b[2] - b[0], b[3] - b[1]])
}

fn centre(b: Box4) -> Pt {
    [b[0] + b[2] / 2.0, b[1] + b[3] / 2.0]
}

/// The point an end names and the outward normal there (`None`: the shape
/// has no such segment any more).
pub fn end_point(target: &PathSpec, sub: usize, seg: usize, t: f64) -> Option<(Pt, Pt)> {
    let c = controls_of(target.subpaths.get(sub)?, seg)?;
    let t = t.clamp(0.0, 1.0);
    let p = cubic_at(&c, t);
    // A central difference: a straight side's cubic has no derivative at its ends.
    let (a, b) = (cubic_at(&c, (t - 1e-3).max(0.0)), cubic_at(&c, (t + 1e-3).min(1.0)));
    let (mut tx, mut ty) = (b[0] - a[0], b[1] - a[1]);
    let mut len = tx.hypot(ty);
    if len < 1e-9 {
        (tx, ty) = (c[3][0] - c[0][0], c[3][1] - c[0][1]);
        len = tx.hypot(ty);
        if len == 0.0 {
            len = 1.0;
        }
    }
    let mut n = [ty / len, -tx / len];
    if let Some(b) = shape_box(target) {
        let m = centre(b);
        if n[0] * (p[0] - m[0]) + n[1] * (p[1] - m[1]) < 0.0 {
            n = [-n[0], -n[1]];
        }
    }
    Some((p, n))
}

fn at_end(target: &PathSpec, e: &ConnectorEnd) -> Option<(Pt, Pt)> {
    end_point(target, e.sub, e.seg, e.t)
}

/// A place an end can attach; `glue` marks one the user added.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttachPoint {
    pub at: GluePoint,
    pub p: Pt,
    pub glue: bool,
}

impl AttachPoint {
    /// This point as an end on shape `id`.
    pub fn end(&self, id: &str) -> ConnectorEnd {
        ConnectorEnd { id: id.into(), sub: self.at.sub, seg: self.at.seg, t: self.at.t }
    }
}

/// The points an end can snap to: the shape's glue points, every anchor and
/// every segment's middle.
pub fn attach_points(target: &PathSpec) -> Vec<AttachPoint> {
    let mut out: Vec<AttachPoint> = target
        .glue
        .iter()
        .flatten()
        .filter_map(|g| end_point(target, g.sub, g.seg, g.t).map(|(p, _)| AttachPoint { at: *g, p, glue: true }))
        .collect();
    for (sub, s) in target.subpaths.iter().enumerate() {
        let m = seg_count(s);
        for seg in 0..m {
            let Some(c) = controls_of(s, seg) else { continue };
            let mut add = |t: f64, p: Pt| out.push(AttachPoint { at: GluePoint { sub, seg, t }, p, glue: false });
            add(0.0, c[0]);
            add(0.5, cubic_at(&c, 0.5));
            if !s.closed && seg == m - 1 {
                add(1.0, c[3]);
            }
        }
    }
    out
}

/// The attach point nearest `p` within `r`.
pub fn nearest_attach(target: &PathSpec, p: Pt, r: f64) -> Option<AttachPoint> {
    let mut best = None;
    let mut bd = r;
    for a in attach_points(target) {
        let d = dist(a.p, p);
        if d <= bd {
            (bd, best) = (d, Some(a));
        }
    }
    best
}

/// Side middles and glue points only, where the shape has them: a connector
/// into a corner reads badly.
fn sides(target: &PathSpec) -> Vec<AttachPoint> {
    let all = attach_points(target);
    let mids: Vec<AttachPoint> = all.iter().copied().filter(|a| a.glue || a.at.t == 0.5).collect();
    if mids.is_empty() { all } else { mids }
}

/// The closest pair of side middles between two shapes.
pub fn closest_pair(a: &PathSpec, a_id: &str, b: &PathSpec, b_id: &str) -> Option<[ConnectorEnd; 2]> {
    let pb = sides(b);
    let mut best = None;
    let mut bd = f64::INFINITY;
    for x in sides(a) {
        for y in &pb {
            let d = dist(x.p, y.p);
            if d < bd {
                (bd, best) = (d, Some((x, *y)));
            }
        }
    }
    best.map(|(x, y)| [x.end(a_id), y.end(b_id)])
}

/// The side middle of `target` nearest a free point.
pub fn nearest_to(target: &PathSpec, id: &str, p: Pt) -> Option<ConnectorEnd> {
    sides(target).iter().min_by(|a, b| dist(a.p, p).total_cmp(&dist(b.p, p))).map(|a| a.end(id))
}

/// The point of a shape's outline nearest `p`, and its distance.
pub fn nearest_on_outline(target: &PathSpec, p: Pt) -> Option<(GluePoint, f64)> {
    let mut best: Option<(GluePoint, f64)> = None;
    for (sub, s) in target.subpaths.iter().enumerate() {
        for seg in 0..seg_count(s) {
            let Some(c) = controls_of(s, seg) else { continue };
            // Coarse samples, then halvings around the best one.
            const N: usize = 24;
            let at = |t: f64| dist(cubic_at(&c, t), p);
            let (mut bt, mut bd) = (0.0, f64::INFINITY);
            for k in 0..=N {
                let t = k as f64 / N as f64;
                if at(t) < bd {
                    (bt, bd) = (t, at(t));
                }
            }
            let mut step = 1.0 / N as f64;
            for _ in 0..12 {
                step /= 2.0;
                for t in [bt - step, bt + step] {
                    if (0.0..=1.0).contains(&t) && at(t) < bd {
                        (bt, bd) = (t, at(t));
                    }
                }
            }
            if best.is_none_or(|b| bd < b.1) {
                best = Some((GluePoint { sub, seg, t: bt }, bd));
            }
        }
    }
    best
}

/// Add a glue point on the outline at `p`, or take away the one there.
/// `None` when `p` is not within `r` of the outline.
pub fn toggle_glue(target: &PathSpec, p: Pt, r: f64) -> Option<PathSpec> {
    let mut list = target.glue.clone().unwrap_or_default();
    match list.iter().position(|g| end_point(target, g.sub, g.seg, g.t).is_some_and(|(q, _)| dist(q, p) <= r)) {
        Some(i) => {
            list.remove(i);
        }
        None => {
            let (g, _) = nearest_on_outline(target, p).filter(|n| n.1 <= r)?;
            list.push(GluePoint { t: (g.t * 1e6).round() / 1e6, ..g });
        }
    }
    Some(PathSpec { glue: (!list.is_empty()).then_some(list), ..target.clone() })
}

// ── A connector's geometry ──

/// The shapes a route steers around: the visible ones near it, not a
/// connector or a label, nor one that holds an end.
fn obstacles_for(start: Pt, end: Pt, all: &[PathSpec], own: [Option<&str>; 2]) -> Vec<Obstacle> {
    const PAD: f64 = 100.0;
    use crate::elbow::MARGIN;
    let mut b = [start[0].min(end[0]) - PAD, start[1].min(end[1]) - PAD, start[0].max(end[0]) + PAD, start[1].max(end[1]) + PAD];
    let holds = |o: Box4, p: Pt| p[0] > o[0] + 1.0 && p[0] < o[0] + o[2] - 1.0 && p[1] > o[1] + 1.0 && p[1] < o[1] + o[3] - 1.0;
    let mut cands: Vec<Obstacle> = all
        .iter()
        .filter(|s| !s.hidden && s.connector.is_none() && s.label_for.is_none())
        .filter_map(|s| {
            let own = own.contains(&Some(s.id.as_deref()?));
            let bx = shape_box(s).filter(|b| b[2] >= 1.0 || b[3] >= 1.0)?;
            (own || !(holds(bx, start) || holds(bx, end))).then_some(Obstacle { bx, own })
        })
        .collect();
    // The region grows by each shape taken: its grid lines reach past it.
    let mut out = Vec::new();
    for _ in 0..4 {
        let mut grew = false;
        cands.retain(|c| {
            let o = c.bx;
            if o[0] > b[2] || o[0] + o[2] < b[0] || o[1] > b[3] || o[1] + o[3] < b[1] {
                return true;
            }
            let n = [b[0].min(o[0] - MARGIN), b[1].min(o[1] - MARGIN), b[2].max(o[0] + o[2] + MARGIN), b[3].max(o[1] + o[3] + MARGIN)];
            grew |= n != b;
            b = n;
            out.push(*c);
            false
        });
        if !grew {
            break;
        }
    }
    out
}

/// Axis-aligned runs of a straight or elbow route.
fn runs_of(spec: &PathSpec) -> impl Iterator<Item = LaneRun> + '_ {
    spec.subpaths.iter().flat_map(|s| s.anchors.windows(2)).filter_map(|w| {
        let (a, b) = (&w[0], &w[1]);
        let (dx, dy) = ((a.x - b.x).abs(), (a.y - b.y).abs());
        if curved(a, b) {
            None
        } else if dy < 0.1 && dx > 0.1 {
            Some(LaneRun { h: true, c: a.y, lo: a.x.min(b.x), hi: a.x.max(b.x) })
        } else if dx < 0.1 && dy > 0.1 {
            Some(LaneRun { h: false, c: a.x, lo: a.y.min(b.y), hi: a.y.max(b.y) })
        } else {
            None
        }
    })
}

/// The runs of the connectors `below` near p0–p1, which an elbow keeps off.
fn lanes_under(below: &[PathSpec], p0: Pt, p1: Pt) -> Vec<LaneRun> {
    const PAD: f64 = 100.0;
    const MAX_LANES: usize = 48;
    let x = [p0[0].min(p1[0]) - PAD, p0[0].max(p1[0]) + PAD];
    let y = [p0[1].min(p1[1]) - PAD, p0[1].max(p1[1]) + PAD];
    below
        .iter()
        .filter(|o| !o.hidden && o.connector.as_ref().is_some_and(|c| c.route != ConnectorRoute::Curved))
        .flat_map(runs_of)
        .filter(|r| {
            let (across, along) = if r.h { (y, x) } else { (x, y) };
            r.c >= across[0] && r.c <= across[1] && r.hi >= along[0] && r.lo <= along[1]
        })
        .take(MAX_LANES)
        .collect()
}

fn first_point(s: &PathSpec) -> Option<Pt> {
    s.subpaths.first()?.anchors.first().map(|a| [a.x, a.y])
}

fn last_point(s: &PathSpec) -> Option<Pt> {
    s.subpaths.last()?.anchors.last().map(|a| [a.x, a.y])
}

/// The connector routed against the shapes in `all` as they are now, or
/// `None` when nothing changes. `index` is its place in `all` (`all.len()`
/// for one not there yet): it keeps off the lanes of the connectors below.
/// An end whose shape is gone stays where it is.
pub fn route_connector(spec: &PathSpec, all: &[PathSpec], index: usize) -> Option<PathSpec> {
    let c = spec.connector.as_ref()?;
    let resolve = |e: &Option<ConnectorEnd>| {
        let e = e.as_ref()?;
        at_end(all.iter().find(|s| s.id.as_ref() == Some(&e.id))?, e)
    };
    let (a, b) = (resolve(&c.from), resolve(&c.to));
    let p0 = a.map(|a| a.0).or_else(|| first_point(spec))?;
    let p1 = b.map(|b| b.0).or_else(|| last_point(spec))?;
    let (n0, n1) = (a.map(|a| a.1), b.map(|b| b.1));
    let corner = |p: Pt| PathAnchor::corner(p[0], p[1]);
    let anchors = match c.route {
        ConnectorRoute::Straight => vec![corner(p0), corner(p1)],
        ConnectorRoute::Curved => {
            let d = dist(p0, p1);
            let k = (d * 0.4).max(12.0);
            let u = if d > 1e-9 { [(p1[0] - p0[0]) / d, (p1[1] - p0[1]) / d] } else { [1.0, 0.0] };
            // A free end leaves along the chord.
            let (o, i) = (n0.unwrap_or(u), n1.unwrap_or([-u[0], -u[1]]));
            vec![
                PathAnchor { out_x: Some(o[0] * k), out_y: Some(o[1] * k), ..corner(p0) },
                PathAnchor { in_x: Some(i[0] * k), in_y: Some(i[1] * k), ..corner(p1) },
            ]
        }
        ConnectorRoute::Elbow => {
            let own = [&c.from, &c.to].map(|e| e.as_ref().map(|e| e.id.as_str()));
            let obstacles = obstacles_for(p0, p1, all, own);
            let lanes = lanes_under(&all[..index.min(all.len())], p0, p1);
            let pts = elbow_route(p0, p1, &obstacles, n0.map(Side::of), n1.map(Side::of), &lanes);
            let r = c.radius.filter(|r| *r > 0.0);
            let last = pts.len() - 1;
            pts.iter().enumerate().map(|(i, p)| PathAnchor { radius: r.filter(|_| i > 0 && i < last), ..corner(*p) }).collect()
        }
    };
    let sub = Subpath { closed: false, anchors };
    if spec.subpaths.len() == 1 && same_subpath(&spec.subpaths[0], &sub) {
        return None;
    }
    Some(PathSpec { subpaths: vec![sub], ..spec.clone() })
}

fn same_subpath(a: &Subpath, b: &Subpath) -> bool {
    let near = |x: f64, y: f64| (x - y).abs() < 1e-6;
    let near2 = |x: Pt, y: Pt| near(x[0], y[0]) && near(x[1], y[1]);
    a.closed == b.closed
        && a.anchors.len() == b.anchors.len()
        && a.anchors.iter().zip(&b.anchors).all(|(p, q)| {
            near2([p.x, p.y], [q.x, q.y])
                && near2(p.in_handle(), q.in_handle())
                && near2(p.out_handle(), q.out_handle())
                && near(p.radius.unwrap_or(0.0), q.radius.unwrap_or(0.0))
        })
}

fn same_geometry(a: &PathSpec, b: &PathSpec) -> bool {
    a.subpaths.len() == b.subpaths.len() && a.subpaths.iter().zip(&b.subpaths).all(|(a, b)| same_subpath(a, b))
}

/// Was `now` `prev` moved (every point shifted alike, by something)?
fn moved_by(prev: &PathSpec, now: &PathSpec) -> bool {
    let (Some(a), Some(b)) = (first_point(prev), first_point(now)) else { return false };
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    (dx.abs() >= 1e-6 || dy.abs() >= 1e-6)
        && prev.subpaths.len() == now.subpaths.len()
        && prev.subpaths.iter().zip(&now.subpaths).all(|(a, b)| {
            a.anchors.len() == b.anchors.len()
                && a.anchors.iter().zip(&b.anchors).all(|(p, q)| (q.x - p.x - dx).abs() < 1e-6 && (q.y - p.y - dy).abs() < 1e-6)
        })
}

/// Can a connector's end attach to this shape?
pub fn joinable(s: &PathSpec) -> bool {
    s.connector.is_none() && s.label_for.is_none() && !s.hidden && !s.locked
}

/// Where an end dropped at `p` attaches: the topmost shape there, at an
/// attach point within 10 px, else, on or inside the shape, at its nearest
/// side middle. `None`: on no shape, the end is free.
pub fn drop_target(p: Pt, all: &[PathSpec]) -> Option<ConnectorEnd> {
    const SNAP: f64 = 10.0;
    const EDGE: f64 = 4.0;
    all.iter().rev().filter(|t| joinable(t)).find_map(|t| {
        let id = t.id.as_deref()?;
        let b = shape_box(t)?;
        if p[0] < b[0] - SNAP || p[0] > b[0] + b[2] + SNAP || p[1] < b[1] - SNAP || p[1] > b[1] + b[3] + SNAP {
            return None;
        }
        if let Some(a) = nearest_attach(t, p, SNAP) {
            return Some(a.end(id));
        }
        let contours: Vec<Vec<Pt>> = t.subpaths.iter().filter(|s| s.closed).map(|s| flatten_subpath(s, 4.0)).collect();
        let on = nearest_on_outline(t, p).is_some_and(|n| n.1 <= EDGE) || crate::select::inside(p, &contours, FillRule::Nonzero);
        if on { nearest_to(t, id, p) } else { None }
    })
}

// ── Labels ──

fn route_points(spec: &PathSpec) -> Vec<Pt> {
    spec.subpaths.iter().flat_map(|s| flatten_subpath(s, 2.0)).collect()
}

/// The point `at` (0..1 by length) along a route and the direction there.
fn point_along_route(spec: &PathSpec, at: f64) -> Option<(Pt, Pt)> {
    let pts = route_points(spec);
    let total: f64 = pts.windows(2).map(|w| dist(w[0], w[1])).sum();
    if total.is_nan() || total <= 1e-9 {
        return None;
    }
    let mut left = at.clamp(0.0, 1.0) * total;
    let last = pts.len() - 2;
    for (i, w) in pts.windows(2).enumerate() {
        let len = dist(w[0], w[1]);
        if (left <= len && len > 0.0) || i == last {
            let f = if len > 0.0 { (left / len).min(1.0) } else { 0.0 };
            let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
            let n = if len > 0.0 { len } else { 1.0 };
            return Some(([w[0][0] + d[0] * f, w[0][1] + d[1] * f], [d[0] / n, d[1] / n]));
        }
        left -= len;
    }
    None
}

/// How far along the route (0..1) its point nearest `p` is.
fn nearest_at(spec: &PathSpec, p: Pt) -> f64 {
    let (mut acc, mut best) = (0.0, (f64::INFINITY, 0.0));
    for w in route_points(spec).windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = dist(a, b);
        let t =
            if len > 0.0 { (((p[0] - a[0]) * (b[0] - a[0]) + (p[1] - a[1]) * (b[1] - a[1])) / (len * len)).clamp(0.0, 1.0) } else { 0.0 };
        let d = dist([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t], p);
        if d < best.0 {
            best = (d, acc + t * len);
        }
        acc += len;
    }
    if acc > 0.0 { (best.1 / acc * 1e4).round() / 1e4 } else { 0.5 }
}

/// The label moved to its place beside its connector's line (above a run
/// more across than up, else to its right), or `None` when it is there.
pub fn place_label(label: &PathSpec, conn: &PathSpec) -> Option<PathSpec> {
    let b = shape_box(label)?;
    let l = conn.connector.as_ref()?.label.as_ref()?;
    let (p, u) = point_along_route(conn, l.at)?;
    let gap = conn.stroke.as_ref().map_or(1.0, |s| s.size) / 2.0 + l.size * 0.25;
    let to = if u[0].abs() >= u[1].abs() { [p[0], p[1] - (b[3] / 2.0 + gap)] } else { [p[0] + (b[2] / 2.0 + gap), p[1]] };
    let c = centre(b);
    let (dx, dy) = (to[0] - c[0], to[1] - c[1]);
    (dx.abs() >= 1e-6 || dy.abs() >= 1e-6).then(|| affine(label, &Affine { e: dx, f: dy, ..Default::default() }))
}

// ── Settling ──

/// The layer's shapes after a change (`before` → `after`, each with ids):
/// see the module notes. Connectors are routed in layer order, so each keeps
/// off the lanes of those below, then labels go back beside their lines.
pub fn settle_connectors(before: &[PathSpec], after: Vec<PathSpec>) -> Vec<PathSpec> {
    if !after.iter().any(|s| s.connector.is_some() || s.label_for.is_some()) {
        return after;
    }
    let was: HashMap<&str, &PathSpec> = before.iter().filter_map(|s| s.id.as_deref().map(|i| (i, s))).collect();
    let mut cur = after;
    for i in 0..cur.len() {
        if cur[i].connector.is_none() {
            continue;
        }
        let prev = cur[i].id.as_deref().and_then(|id| was.get(id).copied());
        let routed = route_connector(&cur[i], &cur, i);
        // Changed, and not just routed to its moved shapes: the user moved
        // or edited it.
        if let Some(prev) = prev.filter(|p| p.connector.is_some() && !same_geometry(p, &cur[i]) && routed.is_some()) {
            detach(&mut cur, i, prev, &was);
            let c = cur[i].connector.as_ref();
            // Free at both ends: its own geometry stands.
            if c.is_some_and(|c| c.from.is_some() || c.to.is_some())
                && let Some(r) = route_connector(&cur[i], &cur, i)
            {
                cur[i] = r;
            }
        } else if let Some(r) = routed {
            if prev.is_some() {
                cur[i] = r;
            } else {
                // New here but not on its route: a pasted or duplicated copy.
                // It stays where it was put, as a plain line.
                cur[i].connector = None;
            }
        }
    }
    settle_labels(before, &was, &mut cur);
    cur
}

fn detach(cur: &mut [PathSpec], i: usize, prev: &PathSpec, was: &HashMap<&str, &PathSpec>) {
    let near = |a: Option<Pt>, b: Option<Pt>| a.zip(b).is_some_and(|(a, b)| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6);
    let (p0, p1) = (first_point(&cur[i]), last_point(&cur[i]));
    let (moved0, moved1) = (!near(first_point(prev), p0), !near(last_point(prev), p1));
    let Some(mut c) = cur[i].connector.clone() else { return };
    if moved0 != moved1 {
        // One end dragged: it attaches where it is dropped; the other stays.
        let hit = if moved0 { p0 } else { p1 }.and_then(|p| drop_target(p, cur));
        *(if moved0 { &mut c.from } else { &mut c.to }) = hit;
    } else {
        // Moved or edited as a whole: an end whose shape stayed lets go.
        for end in [&mut c.from, &mut c.to] {
            let stayed = end.as_ref().is_some_and(|e| {
                let now = cur.iter().find(|s| s.id.as_ref() == Some(&e.id));
                match (was.get(e.id.as_str()), now) {
                    (Some(a), Some(b)) => same_geometry(a, b),
                    (a, b) => a.is_none() && b.is_none(),
                }
            });
            if stayed {
                *end = None;
            }
        }
    }
    cur[i].connector = Some(c);
}

fn settle_labels(before: &[PathSpec], was: &HashMap<&str, &PathSpec>, cur: &mut [PathSpec]) {
    // A label shape deleted on its own takes its text off the connector.
    let now: HashSet<&str> = cur.iter().filter_map(|s| s.label_for.as_deref()).collect();
    let gone: HashSet<&str> = before.iter().filter_map(|s| s.label_for.as_deref()).filter(|id| !now.contains(id)).collect();
    for s in cur.iter_mut() {
        if s.id.as_deref().is_some_and(|id| gone.contains(id))
            && let Some(c) = &mut s.connector
        {
            c.label = None;
        }
    }
    for i in 0..cur.len() {
        let Some(owner) = cur[i].label_for.clone() else { continue };
        let Some(ci) = cur.iter().position(|s| s.id.as_ref() == Some(&owner) && s.connector.as_ref().is_some_and(|c| c.label.is_some()))
        else {
            continue;
        };
        let Some(prev) = cur[i].id.as_deref().and_then(|id| was.get(id)) else {
            // New here, not where its connector puts it: a pasted copy.
            if place_label(&cur[i], &cur[ci]).is_some() {
                cur[i].label_for = None;
            }
            continue;
        };
        let still = was.get(owner.as_str()).is_some_and(|c| same_geometry(c, &cur[ci]));
        if still
            && moved_by(prev, &cur[i])
            && let Some(b) = shape_box(&cur[i])
        {
            // The label alone was dragged: it slides along the line.
            let at = nearest_at(&cur[ci], centre(b));
            if let Some(l) = cur[ci].connector.as_mut().and_then(|c| c.label.as_mut()) {
                l.at = at;
            }
        }
        if let Some(p) = place_label(&cur[i], &cur[ci]) {
            cur[i] = p;
        }
    }
}
