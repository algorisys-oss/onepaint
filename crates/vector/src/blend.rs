//! Blend (happypaint `engine/vector/blend.ts`, v0.262.0; Illustrator's
//! Object ▸ Blend): in-between shapes from one shape to the next.
//!
//! A blend is a group whose shapes are its ends, in stacking order. The steps
//! between each pair of ends are real shapes in the same group, each marked
//! with the group's id, so everything that draws, exports or hit-tests shapes
//! takes them as they are. [`settle_blends`] makes them again from the ends
//! after every change to a layer, in the same undo step, so a blend stays
//! live.
//!
//! Outlines are matched subpath by subpath (one with no partner shrinks to
//! its centre): each pair is split at its longest segments until both have as
//! many, wound the same way, and a closed pair turned until the starts line
//! up. Points, colours, opacity and stroke width go straight from one end to
//! the other; what can't be in between comes from the nearer end.
//!
//! With a spine, the steps' centres follow that path by arc length, bent
//! along with the ends when they are not on its ends.

use crate::PathSpec;
use crate::edit::{self, Place};
use crate::tree::{Group, VectorNode, flatten_ids};
use onepaint_stroke::bezier::{
    Affine, AnchorKind, GradientStop, PathAnchor, PathFill, PathStroke, Pt, Subpath, affine, flatten_subpath, segment_controls,
    segment_is_curved, segment_length,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;

pub const MAX_BLEND_STEPS: usize = 256;
/// The group's key for its options, and the step's for its mark.
const BLEND: &str = "blend";
const STEP: &str = "blendStep";

/// How a blend decides its number of steps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Spacing {
    #[default]
    Steps,
    /// A step every so many px.
    Distance,
    /// As many as the colour change needs, so no band shows.
    Smooth,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BlendOptions {
    pub spacing: Spacing,
    /// Between each pair of ends (`Spacing::Steps`).
    pub steps: usize,
    /// Document px between step centres (`Spacing::Distance`).
    pub distance: f64,
    /// Each step turns with the spine.
    pub along_path: bool,
    /// The shape in the group the steps follow; `None`: a straight line.
    pub spine: Option<String>,
}

impl Default for BlendOptions {
    fn default() -> Self {
        Self { spacing: Spacing::Steps, steps: 5, distance: 20.0, along_path: false, spine: None }
    }
}

impl BlendOptions {
    /// From a file: numbers brought into range, a bad spacing is `Steps`.
    fn from_json(v: &Value) -> Option<Self> {
        let v = v.as_object()?;
        let d = Self::default();
        let num = |k: &str, or: f64| v.get(k).and_then(Value::as_f64).filter(|n| n.is_finite()).unwrap_or(or);
        Some(Self {
            spacing: v.get("spacing").and_then(|s| Spacing::deserialize(s).ok()).unwrap_or_default(),
            steps: num("steps", d.steps as f64).round().clamp(1.0, MAX_BLEND_STEPS as f64) as usize,
            distance: num("distance", d.distance).max(0.5),
            along_path: v.get("orient").and_then(Value::as_str) == Some("path"),
            spine: v.get("spine").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from),
        })
    }

    fn to_json(&self) -> Value {
        let mut v = json!({ "spacing": self.spacing, "steps": self.steps, "distance": self.distance });
        if self.along_path {
            v["orient"] = "path".into();
        }
        if let Some(s) = &self.spine {
            v["spine"] = s.as_str().into();
        }
        v
    }
}

/// The options of a blend group; `None` when it isn't one.
pub fn blend_of(group: &Group) -> Option<BlendOptions> {
    BlendOptions::from_json(group.extra.get(BLEND)?)
}

fn set_blend(group: &mut Group, o: &BlendOptions) {
    group.extra.insert(BLEND.into(), o.to_json());
}

/// The blend group a step belongs to; `None` for an ordinary shape.
pub fn step_of(s: &PathSpec) -> Option<&str> {
    s.extra.get(STEP)?.get(BLEND)?.as_str()
}

pub fn is_step(s: &PathSpec) -> bool {
    s.extra.contains_key(STEP)
}

fn without_mark(s: &PathSpec) -> PathSpec {
    let mut s = s.clone();
    s.extra.remove(STEP);
    s
}

// ── Outline matching ──

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn mid(p: Pt, q: Pt) -> Pt {
    [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0]
}

/// The segment split at its middle; a straight one stays straight.
fn split_segment(a: &PathAnchor, b: &PathAnchor) -> [PathAnchor; 3] {
    if !segment_is_curved(a, b) {
        return [*a, PathAnchor::corner((a.x + b.x) / 2.0, (a.y + b.y) / 2.0), *b];
    }
    let [p0, p1, p2, p3] = segment_controls(a, b);
    let (q0, q1, q2) = (mid(p0, p1), mid(p1, p2), mid(p2, p3));
    let (r0, r1) = (mid(q0, q1), mid(q1, q2));
    let s = mid(r0, r1);
    let (from, to) = (|p: Pt, o: Pt| Some(p[0] - o[0]), |p: Pt, o: Pt| Some(p[1] - o[1]));
    [
        PathAnchor { out_x: from(q0, p0), out_y: to(q0, p0), ..*a },
        PathAnchor {
            x: s[0],
            y: s[1],
            kind: AnchorKind::Smooth,
            in_x: from(r0, s),
            in_y: to(r0, s),
            out_x: from(r1, s),
            out_y: to(r1, s),
            radius: None,
        },
        PathAnchor { in_x: from(q2, p3), in_y: to(q2, p3), ..*b },
    ]
}

fn seg_count(s: &Subpath) -> usize {
    if s.closed { s.anchors.len() } else { s.anchors.len().saturating_sub(1) }
}

fn split_longest(sub: &mut Subpath) {
    let n = sub.anchors.len();
    let (mut best, mut len) = (0, -1.0);
    for s in 0..seg_count(sub) {
        let l = segment_length(&segment_controls(&sub.anchors[s], &sub.anchors[(s + 1) % n]));
        if l > len {
            (best, len) = (s, l);
        }
    }
    let j = (best + 1) % n;
    let [a, m, b] = split_segment(&sub.anchors[best], &sub.anchors[j]);
    sub.anchors[best] = a;
    if j == best {
        // One anchor closed on itself: its two sides are both ends.
        (sub.anchors[j].in_x, sub.anchors[j].in_y) = (b.in_x, b.in_y);
    } else {
        sub.anchors[j] = b;
    }
    sub.anchors.insert(best + 1, m);
}

/// A closed subpath as an open one, its closing segment explicit.
fn opened(sub: &Subpath) -> Subpath {
    let Some(first) = sub.anchors.first().filter(|_| sub.closed) else { return sub.clone() };
    let mut anchors = sub.anchors.clone();
    anchors.push(PathAnchor { out_x: None, out_y: None, radius: None, ..*first });
    (anchors[0].in_x, anchors[0].in_y) = (None, None);
    Subpath { closed: false, anchors }
}

fn reversed(sub: &Subpath) -> Subpath {
    let turn = |a: &PathAnchor| PathAnchor { in_x: a.out_x, in_y: a.out_y, out_x: a.in_x, out_y: a.in_y, ..*a };
    Subpath { closed: sub.closed, anchors: sub.anchors.iter().rev().map(turn).collect() }
}

fn signed_area(sub: &Subpath) -> f64 {
    let p = flatten_subpath(sub, 4.0);
    (0..p.len()).map(|i| (p[i], p[(i + 1) % p.len()])).map(|(p, q)| p[0] * q[1] - q[0] * p[1]).sum::<f64>() / 2.0
}

/// The middle of the box round the outlines; `None` when there are none.
pub fn centre_of(subs: &[Subpath]) -> Option<Pt> {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in subs.iter().flat_map(|s| flatten_subpath(s, 4.0)) {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (hi[0] >= lo[0]).then(|| mid(lo, hi))
}

/// Two subpaths made ready to blend: as many anchors each, wound the same
/// way, the starts lined up. Open with closed: both open.
pub fn match_subpaths(a: &Subpath, b: &Subpath) -> (Subpath, Subpath) {
    let (mut a, mut b) = if a.closed == b.closed { (a.clone(), b.clone()) } else { (opened(a), opened(b)) };
    if a.anchors.is_empty() || b.anchors.is_empty() {
        return (a, b);
    }
    let closed = a.closed && b.closed;
    if closed && a.anchors.len() > 2 && b.anchors.len() > 2 && signed_area(&a) * signed_area(&b) < 0.0 {
        b = reversed(&b);
    }
    while seg_count(&a) != seg_count(&b) {
        let fewer = if seg_count(&a) < seg_count(&b) { &mut a } else { &mut b };
        if seg_count(fewer) == 0 {
            // An open subpath of one anchor has no segment to split.
            break;
        }
        split_longest(fewer);
    }
    if closed
        && a.anchors.len() == b.anchors.len()
        && let (Some(ca), Some(cb)) = (centre_of(std::slice::from_ref(&a)), centre_of(std::slice::from_ref(&b)))
    {
        // Turn b until its points sit nearest a's, each about its centre.
        let n = a.anchors.len();
        let off = |r: usize| -> f64 {
            let pairs = a.anchors.iter().zip(b.anchors.iter().cycle().skip(r));
            pairs.map(|(p, q)| (p.x - ca[0] - (q.x - cb[0])).powi(2) + (p.y - ca[1] - (q.y - cb[1])).powi(2)).sum()
        };
        let (mut best, mut least) = (0, f64::INFINITY);
        for r in 0..n {
            let d = off(r);
            if d < least - 1e-9 {
                (best, least) = (r, d);
            }
        }
        b.anchors.rotate_left(best);
    }
    (a, b)
}

/// The outlines of two whole shapes, matched.
fn match_shapes(a: &PathSpec, b: &PathSpec) -> Vec<(Subpath, Subpath)> {
    let drawn = |s: &PathSpec| -> Vec<Subpath> { s.subpaths.iter().filter(|s| !s.anchors.is_empty()).cloned().collect() };
    let (a, b) = (drawn(a), drawn(b));
    let point = |s: &Subpath| {
        let c = centre_of(std::slice::from_ref(s)).unwrap_or_default();
        Subpath { closed: s.closed, anchors: vec![PathAnchor::corner(c[0], c[1]); s.anchors.len()] }
    };
    (0..a.len().max(b.len()))
        .filter_map(|i| match (a.get(i), b.get(i)) {
            (Some(p), Some(q)) => Some(match_subpaths(p, q)),
            (Some(p), None) => Some((p.clone(), point(p))),
            (None, Some(q)) => Some((point(q), q.clone())),
            (None, None) => None,
        })
        .collect()
}

fn lerp_anchor(p: &PathAnchor, q: &PathAnchor, t: f64) -> PathAnchor {
    let side = |on: bool, a: Option<f64>, b: Option<f64>| on.then(|| lerp(a.unwrap_or(0.0), b.unwrap_or(0.0), t));
    let (i, o) = (p.has_in() || q.has_in(), p.has_out() || q.has_out());
    PathAnchor {
        x: lerp(p.x, q.x, t),
        y: lerp(p.y, q.y, t),
        kind: if t < 0.5 { p.kind } else { q.kind },
        in_x: side(i, p.in_x, q.in_x),
        in_y: side(i, p.in_y, q.in_y),
        out_x: side(o, p.out_x, q.out_x),
        out_y: side(o, p.out_y, q.out_y),
        radius: side(true, p.radius, q.radius).filter(|r| *r > 1e-6),
    }
}

// ── Paint ──

fn lerp32(a: f32, b: f32, t: f64) -> f32 {
    lerp(f64::from(a), f64::from(b), t) as f32
}

fn lerp_rgb(a: [f32; 3], b: [f32; 3], t: f64) -> [f32; 3] {
    [0, 1, 2].map(|k| lerp32(a[k], b[k], t))
}

fn lerp_stop(s: &GradientStop, o: &GradientStop, t: f64) -> GradientStop {
    let mid = lerp(s.mid.unwrap_or(0.5), o.mid.unwrap_or(0.5), t);
    GradientStop {
        offset: lerp(s.offset, o.offset, t),
        color: lerp_rgb(s.color, o.color, t),
        opacity: lerp32(s.opacity, o.opacity, t),
        mid: ((mid - 0.5).abs() > 1e-6).then_some(mid),
        ..Default::default()
    }
}

fn lerp_affine(a: &Affine, b: &Affine, t: f64) -> Affine {
    let l = |p, q| lerp(p, q, t);
    Affine { a: l(a.a, b.a), b: l(a.b, b.b), c: l(a.c, b.c), d: l(a.d, b.d), e: l(a.e, b.e), f: l(a.f, b.f) }
}

/// Both ends' paint, a missing one as the other gone clear.
fn both<T: Clone>(a: Option<&T>, b: Option<&T>, clear: impl Fn(&mut T)) -> Option<(T, T)> {
    let gone = |x: &T| {
        let mut x = x.clone();
        clear(&mut x);
        x
    };
    match (a, b) {
        (Some(a), Some(b)) => Some((a.clone(), b.clone())),
        (Some(a), None) => Some((a.clone(), gone(a))),
        (None, Some(b)) => Some((gone(b), b.clone())),
        (None, None) => None,
    }
}

fn lerp_fill(a: Option<&PathFill>, b: Option<&PathFill>, t: f64) -> Option<PathFill> {
    let (p, q) = both(a, b, |f| f.opacity = 0.0)?;
    let near = if t < 0.5 { &p } else { &q };
    let gradient = match (&p.gradient, &q.gradient) {
        (Some(g), Some(h)) if g.kind == h.kind && g.stops.len() == h.stops.len() => {
            let mut out = if t < 0.5 { g.clone() } else { h.clone() };
            out.transform = lerp_affine(&g.transform, &h.transform, t);
            out.stops = g.stops.iter().zip(&h.stops).map(|(s, o)| lerp_stop(s, o, t)).collect();
            Some(out)
        }
        _ => near.gradient.clone(),
    };
    Some(PathFill { color: lerp_rgb(p.color, q.color, t), opacity: lerp32(p.opacity, q.opacity, t), gradient, ..Default::default() })
}

fn lerp_stroke(a: Option<&PathStroke>, b: Option<&PathStroke>, t: f64) -> Option<PathStroke> {
    let (p, q) = both(a, b, |s| s.opacity = 0.0)?;
    let near = if t < 0.5 { &p } else { &q };
    Some(PathStroke {
        size: lerp(p.size, q.size, t),
        color: lerp_rgb(p.color, q.color, t),
        opacity: lerp32(p.opacity, q.opacity, t),
        swatch: None,
        ..near.clone()
    })
}

/// The shape `t` of the way from `a` to `b`, without the ends' ids, links
/// and flags.
pub fn lerp_shape(a: &PathSpec, b: &PathSpec, t: f64) -> PathSpec {
    lerp_matched(a, b, &match_shapes(a, b), t)
}

fn lerp_matched(a: &PathSpec, b: &PathSpec, matched: &[(Subpath, Subpath)], t: f64) -> PathSpec {
    let near = if t < 0.5 { a } else { b };
    let subpaths = matched
        .iter()
        .map(|(p, q)| Subpath {
            closed: if t < 0.5 { p.closed } else { q.closed },
            anchors: p.anchors.iter().zip(&q.anchors).map(|(p, q)| lerp_anchor(p, q, t)).collect(),
        })
        .collect();
    let opacity = match (a.opacity, b.opacity) {
        (None, None) => None,
        (p, q) => Some(lerp(p.unwrap_or(1.0), q.unwrap_or(1.0), t)).filter(|o| *o < 1.0 - 1e-6),
    };
    PathSpec {
        subpaths,
        fill: lerp_fill(a.fill.as_ref(), b.fill.as_ref(), t),
        stroke: lerp_stroke(a.stroke.as_ref(), b.stroke.as_ref(), t),
        opacity,
        id: None,
        symbol: None,
        connector: None,
        label_for: None,
        glue: None,
        hidden: false,
        locked: false,
        ..without_mark(near)
    }
}

// ── Spine ──

/// A spine's first subpath, walked by arc length.
pub struct SpineWalk {
    pts: Vec<Pt>,
    /// The length up to each point.
    acc: Vec<f64>,
}

impl SpineWalk {
    pub fn new(spine: &PathSpec) -> Option<Self> {
        let sub = spine.subpaths.iter().find(|s| s.anchors.len() >= 2)?;
        let pts = flatten_subpath(&opened(sub), 2.0);
        let mut acc = vec![0.0];
        for w in pts.windows(2) {
            acc.push(acc[acc.len() - 1] + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]));
        }
        let walk = Self { pts, acc };
        (walk.pts.len() >= 2 && walk.length() >= 1e-6).then_some(walk)
    }

    pub fn length(&self) -> f64 {
        self.acc.last().copied().unwrap_or(0.0)
    }

    /// The piece holding `u` (0 to 1 of the length) and how far along it.
    fn find(&self, u: f64) -> (usize, f64) {
        let d = u.clamp(0.0, 1.0) * self.length();
        let i = self.acc.partition_point(|a| *a <= d).saturating_sub(1).min(self.acc.len() - 2);
        let seg = self.acc[i + 1] - self.acc[i];
        (i, if seg > 0.0 { (d - self.acc[i]) / seg } else { 0.0 })
    }

    pub fn at(&self, u: f64) -> Pt {
        let (i, f) = self.find(u);
        [lerp(self.pts[i][0], self.pts[i + 1][0], f), lerp(self.pts[i][1], self.pts[i + 1][1], f)]
    }

    fn angle(&self, u: f64) -> f64 {
        let (i, _) = self.find(u);
        (self.pts[i + 1][1] - self.pts[i][1]).atan2(self.pts[i + 1][0] - self.pts[i][0])
    }
}

/// An angle as the shortest turn.
fn short_turn(mut a: f64) -> f64 {
    while a > PI {
        a -= 2.0 * PI;
    }
    while a < -PI {
        a += 2.0 * PI;
    }
    a
}

/// Steps between two ends whose steps run along `len` px.
pub fn step_count(o: &BlendOptions, a: &PathSpec, b: &PathSpec, len: f64) -> usize {
    let n = match o.spacing {
        Spacing::Steps => o.steps as f64,
        Spacing::Distance => (len / o.distance).floor() - 1.0,
        // About one step per two levels (of 255) of the largest colour
        // change, at most one every 2 px; no change: one every 2 px.
        Spacing::Smooth => {
            let main = |s: &PathSpec| s.fill.as_ref().map(|f| f.color).or(s.stroke.as_ref().map(|s| s.color));
            let diff = match (main(a), main(b)) {
                (Some(p), Some(q)) => (0..3).map(|k| (f64::from(p[k]) - f64::from(q[k])).abs()).fold(0.0, f64::max),
                _ => 0.0,
            };
            let (by_colour, by_length) = ((diff * 255.0 / 2.0).ceil(), (len / 2.0).ceil());
            if by_colour > 0.0 { by_colour.min(by_length.max(1.0)) } else { by_length }
        }
    };
    n.clamp(1.0, MAX_BLEND_STEPS as f64) as usize
}

/// The steps for each pair of neighbouring ends, bottom to top. `counts`
/// fixes a gap's number of steps.
pub fn blend_steps(ends: &[&PathSpec], o: &BlendOptions, spine: Option<&PathSpec>, counts: &[Option<usize>]) -> Vec<Vec<PathSpec>> {
    if ends.len() < 2 {
        return Vec::new();
    }
    let walk = spine.and_then(SpineWalk::new);
    let centres: Vec<Pt> = ends.iter().map(|e| centre_of(&e.subpaths).unwrap_or_default()).collect();
    let gaps = ends.len() - 1;
    (0..gaps)
        .map(|g| {
            let (a, b) = (ends[g], ends[g + 1]);
            let len = match &walk {
                Some(w) => w.length() / gaps as f64,
                None => (centres[g + 1][0] - centres[g][0]).hypot(centres[g + 1][1] - centres[g][1]),
            };
            let n = counts.get(g).copied().flatten().unwrap_or_else(|| step_count(o, a, b, len));
            let matched = match_shapes(a, b);
            (1..=n)
                .map(|k| {
                    let t = k as f64 / (n + 1) as f64;
                    let s = lerp_matched(a, b, &matched, t);
                    match &walk {
                        Some(w) => on_spine(&s, w, (g as f64 + t) / gaps as f64, centres[0], centres[gaps], o.along_path),
                        None => s,
                    }
                })
                .collect()
        })
        .collect()
}

/// A step put `u` along the spine, bent by however far the first and last
/// ends (`c0`, `c1`) are off the spine's own.
fn on_spine(s: &PathSpec, w: &SpineWalk, u: f64, c0: Pt, c1: Pt, turn: bool) -> PathSpec {
    let (s0, s1, on) = (w.at(0.0), w.at(1.0), w.at(u));
    let want = [0, 1].map(|k| on[k] + (1.0 - u) * (c0[k] - s0[k]) + u * (c1[k] - s1[k]));
    let have = centre_of(&s.subpaths).unwrap_or(want);
    // The ends themselves are never turned, so the turn between them is
    // taken out along the way.
    let rot = if turn {
        let a0 = w.angle(0.0);
        short_turn(w.angle(u) - a0) - u * short_turn(w.angle(1.0) - a0)
    } else {
        0.0
    };
    let (sin, cos) = rot.sin_cos();
    let e = want[0] - (cos * have[0] - sin * have[1]);
    let f = want[1] - (sin * have[0] + cos * have[1]);
    affine(s, &Affine { a: cos, b: sin, c: -sin, d: cos, e, f })
}

// ── Settling a layer ──

fn groups<'a>(nodes: &'a [VectorNode], out: &mut Vec<(&'a Group, &'a [VectorNode], BlendOptions)>) {
    for n in nodes {
        if let VectorNode::Group { group, children } = n {
            if let Some(o) = blend_of(group) {
                out.push((group, children, o));
            }
            groups(children, out);
        }
    }
}

fn step_id(group: &str, gap: usize, k: usize) -> String {
    format!("{group}~b{gap}~{k}")
}

/// The gap a step is in, from its id.
fn gap_of(id: &str) -> Option<usize> {
    let (rest, k) = id.rsplit_once('~')?;
    k.parse::<usize>().ok()?;
    rest.rsplit_once("~b")?.1.parse().ok()
}

/// Make every blend's steps again from its ends. A blend's children become
/// end, its steps, end, …, end, then the spine, then any groups. One left
/// with fewer than two ends becomes a plain group, without its steps; a step
/// whose blend is gone becomes a plain shape. `None` when nothing changes.
///
/// `keep_counts`: a drag is under way; each gap keeps its number of steps, so
/// no shape changes its place in the list until the drag ends.
///
/// `tree` and `paths` are in step (`reconcile_tree`).
pub fn settle_blends(
    tree: Option<&[VectorNode]>,
    paths: &[PathSpec],
    keep_counts: bool,
) -> Option<(Option<Vec<VectorNode>>, Vec<PathSpec>)> {
    let nodes = tree.unwrap_or_default();
    let mut blends = Vec::new();
    groups(nodes, &mut blends);
    if blends.is_empty() && !paths.iter().any(is_step) {
        return None;
    }
    let by_id: HashMap<&str, &PathSpec> = paths.iter().filter_map(|p| Some((p.id.as_deref()?, p))).collect();
    let mut made: HashMap<String, PathSpec> = HashMap::new();
    let mut kids: HashMap<&str, Vec<VectorNode>> = HashMap::new();
    let mut dissolved: HashSet<&str> = HashSet::new();
    let shape = |id: &str| VectorNode::Shape { id: id.into() };
    for (group, children, o) in &blends {
        let gid = group.id.as_str();
        let mine = |s: &PathSpec| step_of(s) == Some(gid);
        let shapes: Vec<&PathSpec> =
            children.iter().filter_map(|c| if let VectorNode::Shape { id } = c { by_id.get(id.as_str()).copied() } else { None }).collect();
        let inner = children.iter().filter(|c| matches!(c, VectorNode::Group { .. })).cloned();
        let ends: Vec<&PathSpec> = shapes.iter().copied().filter(|s| !mine(s) && s.id != o.spine).collect();
        if ends.len() < 2 {
            dissolved.insert(gid);
            let left = shapes.iter().filter(|s| !mine(s)).filter_map(|s| s.id.as_deref()).map(shape);
            kids.insert(gid, left.chain(inner).collect());
            continue;
        }
        let mut counts = vec![None; ends.len() - 1];
        if keep_counts {
            for s in shapes.iter().filter(|s| mine(s)) {
                if let Some(n) = s.id.as_deref().and_then(gap_of).and_then(|g| counts.get_mut(g)) {
                    *n = Some(n.unwrap_or(0) + 1);
                }
            }
        }
        // A spine dragged out of the group is one no more.
        let spine = o.spine.as_deref().and_then(|id| shapes.iter().copied().find(|s| s.id.as_deref() == Some(id)));
        let steps = blend_steps(&ends, o, spine, &counts);
        let mut out = Vec::new();
        for (g, end) in ends.iter().enumerate() {
            out.extend(end.id.as_deref().map(shape));
            for (k, mut s) in steps.get(g).into_iter().flatten().cloned().enumerate() {
                let id = step_id(gid, g, k);
                s.id = Some(id.clone());
                s.extra.insert(STEP.into(), json!({ BLEND: gid }));
                out.push(shape(&id));
                made.insert(id, s);
            }
        }
        out.extend(spine.and_then(|s| s.id.as_deref()).map(shape));
        out.extend(inner);
        kids.insert(gid, out);
    }
    // Steps made again below, or gone with their blend.
    let ours = |s: &PathSpec| step_of(s).is_some_and(|g| kids.contains_key(g));
    let old: HashSet<&str> = paths.iter().filter(|s| ours(s)).filter_map(|s| s.id.as_deref()).collect();
    let next = rebuild(nodes, &kids, &dissolved, &old, false);
    let plain = |p: &PathSpec| if is_step(p) { without_mark(p) } else { p.clone() };
    let out: Vec<PathSpec> = if tree.is_some() {
        let order = flatten_ids(&next);
        order.iter().filter_map(|id| made.remove(id).or_else(|| by_id.get(id.as_str()).map(|p| plain(p)))).collect()
    } else {
        paths.iter().map(plain).collect()
    };
    let next = tree.map(|_| next);
    (out != paths || next.as_deref() != tree).then_some((next, out))
}

/// The tree with the blends' new children (`kids`). A step dragged out of
/// its blend (`old`, in any other place) goes, and so does a group it leaves
/// empty.
fn rebuild(
    nodes: &[VectorNode],
    kids: &HashMap<&str, Vec<VectorNode>>,
    dissolved: &HashSet<&str>,
    old: &HashSet<&str>,
    fresh: bool,
) -> Vec<VectorNode> {
    let one = |n: &VectorNode| match n {
        VectorNode::Shape { id } => (fresh || !old.contains(id.as_str())).then(|| n.clone()),
        VectorNode::Group { group, children } => {
            let children = match kids.get(group.id.as_str()) {
                Some(k) => rebuild(k, kids, dissolved, old, true),
                None => rebuild(children, kids, dissolved, old, false),
            };
            let mut group = group.clone();
            if dissolved.contains(group.id.as_str()) {
                group.extra.remove(BLEND);
            }
            (!children.is_empty()).then_some(VectorNode::Group { group, children })
        }
    };
    nodes.iter().filter_map(one).collect()
}

// ── Commands ──

/// What the Blend tool and its bar do (happypaint `blendOp`, whose recordings
/// hold it as JSON).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum BlendOp {
    /// The shapes at `indices` (within group `scope`) become the ends.
    Make {
        indices: Vec<usize>,
        #[serde(default)]
        scope: Option<String>,
        /// Changes to the default options.
        #[serde(default)]
        options: Value,
    },
    /// Change some of the options (an `orient` of null takes it off).
    Options { group: String, patch: Value },
    /// The shape at `index` becomes the path the steps follow, without paint.
    Spine { group: String, index: usize },
    /// A straight line again; the spine path goes.
    Straight { group: String },
    /// The ends swap their stacking order.
    Reverse { group: String },
    /// The steps go; the ends stay grouped.
    Release { group: String },
    /// The steps become plain shapes.
    Expand { group: String },
}

/// A layer after a [`BlendOp`]; its steps are not settled yet.
#[derive(Debug)]
pub struct Blended {
    pub tree: Vec<VectorNode>,
    pub paths: Vec<PathSpec>,
    /// The blend's group.
    pub group: String,
}

/// Do `op` on a layer whose shapes all have ids. `None` when it changes
/// nothing or can't be done.
pub fn run(tree: Option<&[VectorNode]>, paths: &[PathSpec], op: &BlendOp) -> Option<Blended> {
    let tree = edit::tree_of(tree, paths);
    let all = edit::list_groups(Some(&tree));
    let gid = match op {
        BlendOp::Make { indices, scope, options } => return make(&tree, paths, indices, scope.as_deref(), options),
        BlendOp::Options { group, .. }
        | BlendOp::Spine { group, .. }
        | BlendOp::Straight { group }
        | BlendOp::Reverse { group }
        | BlendOp::Release { group }
        | BlendOp::Expand { group } => group.as_str(),
    };
    let entry = all.iter().find(|g| g.group.id == gid)?;
    let o = blend_of(&entry.group)?;
    let mine = |s: &PathSpec| step_of(s) == Some(gid);
    let with = |tree: &[VectorNode], o: &BlendOptions| edit::patch_group(tree, gid, &|g| set_blend(g, o));
    let without = |id: Option<&str>| paths.iter().filter(|p| id.is_none() || p.id.as_deref() != id).cloned().collect::<Vec<_>>();
    let (tree, paths) = match op {
        BlendOp::Make { .. } => return None,
        BlendOp::Options { patch, .. } => {
            let next = patched(&o, patch).filter(|next| *next != o)?;
            (with(&tree, &next)?, paths.to_vec())
        }
        BlendOp::Spine { index, .. } => {
            let sp = paths.get(*index).filter(|s| !is_step(s) && s.id != o.spine)?;
            let id = sp.id.as_deref()?;
            let moved = if entry.ids.iter().any(|i| i == id) { tree } else { edit::move_node(&tree, id, gid, Place::Inside)? };
            let next = with(&moved, &BlendOptions { spine: Some(id.into()), ..o.clone() })?;
            // An older spine left in the group would be another end.
            let bare = |s: PathSpec| if s.id == sp.id { PathSpec { fill: None, stroke: None, appearance: None, ..s } } else { s };
            (next, without(o.spine.as_deref()).into_iter().map(bare).collect())
        }
        BlendOp::Straight { .. } => {
            let spine = o.spine.as_deref()?;
            (with(&tree, &BlendOptions { spine: None, ..o.clone() })?, without(Some(spine)))
        }
        BlendOp::Reverse { .. } => {
            let ends: HashSet<&str> = paths.iter().filter(|s| !mine(s) && s.id != o.spine).filter_map(|s| s.id.as_deref()).collect();
            let mut out = tree;
            reverse(&mut out, gid, &ends);
            (out, paths.to_vec())
        }
        BlendOp::Release { .. } | BlendOp::Expand { .. } => {
            let tree = edit::patch_group(&tree, gid, &|g| {
                g.extra.remove(BLEND);
            })?;
            let steps = paths.iter().filter(|s| matches!(op, BlendOp::Expand { .. }) || !mine(s));
            (tree, steps.map(|s| if mine(s) { without_mark(s) } else { s.clone() }).collect())
        }
    };
    Some(Blended { tree, paths, group: gid.into() })
}

/// The options with `patch`'s keys in place of theirs, cleaned.
fn patched(o: &BlendOptions, patch: &Value) -> Option<BlendOptions> {
    let mut v = o.to_json();
    for (k, x) in patch.as_object().into_iter().flatten() {
        v[k] = x.clone();
    }
    BlendOptions::from_json(&v)
}

fn make(tree: &[VectorNode], paths: &[PathSpec], indices: &[usize], scope: Option<&str>, options: &Value) -> Option<Blended> {
    let ids: HashSet<String> =
        indices.iter().filter_map(|&i| paths.get(i)).filter(|s| !crate::repeat::is_made(s)).filter_map(|s| s.id.clone()).collect();
    if ids.len() < 2 {
        return None;
    }
    let all = edit::list_groups(Some(tree));
    let name = format!("Blend {}", all.iter().filter(|g| blend_of(&g.group).is_some()).count() + 1);
    // Unused in the whole layer, not only within the scope.
    let mut group = Group { id: edit::fresh_group_id(tree), name, ..Default::default() };
    set_blend(&mut group, &patched(&BlendOptions::default(), options)?);
    let id = group.id.clone();
    let tree = edit::map_scope(tree, scope, |items| {
        let (next, _) = edit::group_items(items, &ids, group)?;
        // Whole groups can't be ends, so two loose shapes must be among them.
        let made = edit::scope_items(&next, Some(&id))?;
        (made.iter().filter(|n| matches!(n, VectorNode::Shape { .. })).count() >= 2).then_some(next)
    })?;
    Some(Blended { tree, paths: paths.to_vec(), group: id })
}

fn reverse(nodes: &mut [VectorNode], gid: &str, ends: &HashSet<&str>) {
    let is_end = |n: &VectorNode| matches!(n, VectorNode::Shape { id } if ends.contains(id.as_str()));
    for n in nodes {
        let VectorNode::Group { group, children } = n else { continue };
        if group.id == gid {
            let mut turned: Vec<VectorNode> = children.iter().filter(|c| is_end(c)).cloned().collect();
            for c in children.iter_mut().filter(|c| is_end(c)) {
                if let Some(e) = turned.pop() {
                    *c = e;
                }
            }
        } else {
            reverse(children, gid, ends);
        }
    }
}

/// A blend a selection is in.
#[derive(Clone, Debug)]
pub struct Found {
    pub group: Group,
    pub options: BlendOptions,
    /// Every shape in the group.
    pub ids: Vec<String>,
    pub ends: Vec<PathSpec>,
    pub spine: Option<PathSpec>,
}

/// The first blend holding one of the shapes at `sel`.
pub fn selected_blend(tree: Option<&[VectorNode]>, paths: &[PathSpec], sel: &[usize]) -> Option<Found> {
    let sel: HashSet<&str> = sel.iter().filter_map(|&i| paths.get(i)?.id.as_deref()).collect();
    if sel.is_empty() {
        return None;
    }
    edit::list_groups(tree).into_iter().find_map(|g| {
        let options = blend_of(&g.group)?;
        g.ids.iter().any(|id| sel.contains(id.as_str())).then_some(())?;
        let inside: HashSet<&str> = g.ids.iter().map(String::as_str).collect();
        let shapes = paths.iter().filter(|s| s.id.as_deref().is_some_and(|id| inside.contains(id)));
        let (spine, rest): (Vec<_>, Vec<_>) =
            shapes.filter(|s| !is_step(s)).cloned().partition(|s| options.spine.is_some() && s.id == options.spine);
        Some(Found { options, ends: rest, spine: spine.into_iter().next(), ids: g.ids, group: g.group })
    })
}
