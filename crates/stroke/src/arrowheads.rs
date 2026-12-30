//! Heads at the ends of an open plain stroke (happypaint
//! `engine/vector/arrowheads.ts`, v0.253.13 and v0.255.0; Illustrator's
//! Arrowheads).
//!
//! Stored as `stroke.startHead` / `stroke.endHead`; absent = no head. Every
//! reader goes through [`crate::appearance::paints_of`], which turns a part
//! whose stroke has heads into its fill, the line cut back so it never pokes
//! past a head, and the heads as one filled shape in the stroke's colour.
//!
//! A head is built in its own frame (tip at the origin, pointing along +x)
//! and sized from the stroke width: one unit is the width, at least 2 px. It
//! points along the chord from one head length back to the line's end, so a
//! head on a curved end sits on the curve.

use serde::{Deserialize, Serialize};
use std::borrow::Cow;

use crate::bezier::{
    AnchorKind, FillRule, PathAnchor, PathFill, PathSpec, PathStroke, Pt, Subpath, cubic_at, segment_controls, segment_is_curved,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArrowHeadKind {
    #[default]
    Arrow,
    Triangle,
    Diamond,
    Dot,
    Circle,
    Bar,
}

impl ArrowHeadKind {
    pub const ALL: [Self; 6] = [Self::Arrow, Self::Triangle, Self::Diamond, Self::Dot, Self::Circle, Self::Bar];

    pub fn label(self) -> &'static str {
        match self {
            Self::Arrow => "Arrow",
            Self::Triangle => "Triangle",
            Self::Diamond => "Diamond",
            Self::Dot => "Dot",
            Self::Circle => "Circle",
            Self::Bar => "Bar",
        }
    }

    /// Does flipping change this kind? Only the pointed ones.
    pub fn flips(self) -> bool {
        matches!(self, Self::Arrow | Self::Triangle)
    }
}

/// One end's head.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ArrowHead {
    pub kind: ArrowHeadKind,
    /// 1 = 100 % (absent = 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
    /// Px along the line: + out past its end, − back over it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<f64>,
    /// Turned round, pointing back into the line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flip: Option<bool>,
}

pub const HEAD_SCALE_MIN: f64 = 0.1;
pub const HEAD_SCALE_MAX: f64 = 10.0;
pub const HEAD_OFFSET_MAX: f64 = 1000.0;

impl ArrowHead {
    pub fn new(kind: ArrowHeadKind) -> Self {
        Self { kind, ..Default::default() }
    }

    fn unit(&self, stroke: &PathStroke) -> f64 {
        let k = self.scale.filter(|k| k.is_finite()).map_or(1.0, |k| k.clamp(HEAD_SCALE_MIN, HEAD_SCALE_MAX));
        stroke.size.max(2.0) * k
    }

    fn offset(&self) -> f64 {
        self.offset.filter(|o| o.is_finite()).map_or(0.0, |o| o.clamp(-HEAD_OFFSET_MAX, HEAD_OFFSET_MAX))
    }
}

/// What a derived part is to its shape's arrowheads or brush.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum HeadRole {
    #[default]
    None,
    /// Heads with no line left between them.
    Alone,
    /// The heads of the line part just before this one.
    OfLine,
    /// One piece of a brush's artwork (`crate::art_brush`), in a stroke of
    /// this opacity; `first` starts the stroke's run of pieces.
    Art { first: bool, opacity: f32 },
}

/// `spec` with its heads' scale set so that, drawn `k` times as big, they
/// look `k` times as big: a head's least size is in document px.
pub fn zoomed(spec: &PathSpec, k: f64) -> PathSpec {
    if !crate::appearance::any_heads(spec) {
        return spec.clone();
    }
    crate::appearance::map_paints(spec, Clone::clone, |s| {
        let by = s.size.max(2.0) * k / (s.size * k).max(2.0);
        let mut s = s.clone();
        for h in [&mut s.start_head, &mut s.end_head].into_iter().flatten() {
            h.scale = Some(h.scale.unwrap_or(1.0) * by);
        }
        s
    })
}

/// Does this stroke draw a head at either end? Plain strokes only.
pub fn has_heads(s: Option<&PathStroke>) -> bool {
    s.is_some_and(|s| s.is_plain() && s.size > 0.0 && (s.start_head.is_some() || s.end_head.is_some()))
}

// ── Heads in their own frame ──

fn poly(pts: &[Pt]) -> Subpath {
    Subpath { closed: true, anchors: pts.iter().map(|p| PathAnchor::corner(p[0], p[1])).collect() }
}

/// A circle of radius `r` about (`cx`, 0), wound one way or the other.
fn circle(cx: f64, r: f64, cw: bool) -> Subpath {
    let k = r * 0.552_284_749_8;
    let at = |x: f64, y: f64, i: Pt, o: Pt| {
        let (i, o) = if cw { (i, o) } else { (o, i) };
        PathAnchor {
            x,
            y,
            in_x: Some(i[0]),
            in_y: Some(i[1]),
            out_x: Some(o[0]),
            out_y: Some(o[1]),
            kind: AnchorKind::Smooth,
            radius: None,
        }
    };
    let mut anchors = vec![
        at(cx + r, 0.0, [0.0, -k], [0.0, k]),
        at(cx, r, [k, 0.0], [-k, 0.0]),
        at(cx - r, 0.0, [0.0, k], [0.0, -k]),
        at(cx, -r, [-k, 0.0], [k, 0.0]),
    ];
    if !cw {
        anchors.reverse();
    }
    Subpath { closed: true, anchors }
}

/// A head's outline (tip at the origin, pointing +x) and how far back from
/// the tip the line stops, so that its cap ends inside the head. `w` is the
/// stroke width, `u` the head unit.
pub fn head_shape(kind: ArrowHeadKind, w: f64, u: f64) -> (Vec<Subpath>, f64) {
    let (l, h) = (4.0 * u, 1.5 * u);
    match kind {
        ArrowHeadKind::Triangle => (vec![poly(&[[0.0, 0.0], [-l, h], [-l, -h]])], (l - w / 2.0).max(0.0)),
        ArrowHeadKind::Diamond => (vec![poly(&[[0.0, 0.0], [-l / 2.0, h], [-l, 0.0], [-l / 2.0, -h]])], (l - w / 2.0).max(0.0)),
        ArrowHeadKind::Dot => {
            let r = 1.25 * u;
            (vec![circle(-r, r, false)], r)
        }
        ArrowHeadKind::Circle => {
            // A ring as thick as the line; the line stops at its back edge.
            let r = 1.25 * u;
            let t = w.min(r * 0.8);
            (vec![circle(-r, r, false), circle(-r, r - t, true)], 2.0 * r - t / 2.0)
        }
        ArrowHeadKind::Bar => {
            let t = w.max(1.0);
            (vec![poly(&[[0.0, -h], [0.0, h], [-t, h], [-t, -h]])], t / 2.0)
        }
        ArrowHeadKind::Arrow => {
            // An open V as thick as the line, its wing ends cut square.
            let t = w.max(1.0);
            let len = l.hypot(h);
            let inner = -t * len / h; // where the inner edges meet
            let w2 = [-l - h / len * t, h - l / len * t];
            (vec![poly(&[[0.0, 0.0], [-l, h], w2, [inner, 0.0], [w2[0], -w2[1]], [-l, -h]])], -inner)
        }
    }
}

/// The head turned round within the same length; the line then runs up to
/// the head's back edge, less half its width.
fn flipped_shape(kind: ArrowHeadKind, w: f64, u: f64) -> (Vec<Subpath>, f64) {
    let (mut subs, trim) = head_shape(kind, w, u);
    if !kind.flips() {
        return (subs, trim);
    }
    let l = 4.0 * u;
    for s in &mut subs {
        s.anchors.iter_mut().for_each(|a| a.x = -l - a.x);
        s.anchors.reverse();
    }
    (subs, (w / 2.0).min(l))
}

// ── Lengths and cuts along a subpath ──

const SAMPLES: usize = 24;

struct Seg {
    p: [Pt; 4],
    curved: bool,
    /// Arc length at each sample (curved segments only).
    acc: Vec<f64>,
    len: f64,
}

fn dist(a: Pt, b: Pt) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

fn lerp(a: Pt, b: Pt, t: f64) -> Pt {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

impl Seg {
    fn of(a: &PathAnchor, b: &PathAnchor) -> Self {
        let p = segment_controls(a, b);
        if !segment_is_curved(a, b) {
            return Self { p, curved: false, acc: Vec::new(), len: dist(p[0], p[3]) };
        }
        let mut acc = vec![0.0];
        let (mut prev, mut len) = (p[0], 0.0);
        for k in 1..=SAMPLES {
            let q = cubic_at(&p, k as f64 / SAMPLES as f64);
            len += dist(prev, q);
            acc.push(len);
            prev = q;
        }
        Self { p, curved: true, acc, len }
    }

    /// The parameter at arc length `d`.
    fn param_at(&self, d: f64) -> f64 {
        if self.len <= 0.0 {
            return 0.0;
        }
        if !self.curved {
            return (d / self.len).clamp(0.0, 1.0);
        }
        let k = (1..SAMPLES).find(|&k| self.acc[k] >= d).unwrap_or(SAMPLES);
        let span = self.acc[k] - self.acc[k - 1];
        let f = if span > 0.0 { (d - self.acc[k - 1]) / span } else { 0.0 };
        (((k - 1) as f64 + f) / SAMPLES as f64).clamp(0.0, 1.0)
    }

    fn point(&self, t: f64) -> Pt {
        if self.curved { cubic_at(&self.p, t) } else { lerp(self.p[0], self.p[3], t) }
    }
}

fn segs_of(sub: &Subpath) -> Vec<Seg> {
    sub.anchors.windows(2).map(|w| Seg::of(&w[0], &w[1])).collect()
}

/// De Casteljau: the cubic on [0, t] and on [t, 1].
fn split(p: &[Pt; 4], t: f64) -> ([Pt; 4], [Pt; 4]) {
    let (a, b, c) = (lerp(p[0], p[1], t), lerp(p[1], p[2], t), lerp(p[2], p[3], t));
    let (d, e) = (lerp(a, b, t), lerp(b, c, t));
    let f = lerp(d, e, t);
    ([p[0], a, d, f], [f, e, c, p[3]])
}

/// The point `d` along the segments from the start, or from the end.
fn point_along(segs: &[Seg], d: f64, from_end: bool) -> Pt {
    let mut left = d;
    let n = segs.len();
    for i in 0..n {
        let s = &segs[if from_end { n - 1 - i } else { i }];
        if left <= s.len {
            return s.point(s.param_at(if from_end { s.len - left } else { left }));
        }
        left -= s.len;
    }
    if from_end { segs[0].p[0] } else { segs[n - 1].p[3] }
}

/// The open subpath with `d0` of its length cut off its start and `d1` off
/// its end (cut segments are split, not flattened). `None` when nothing is
/// left.
pub fn trim_subpath(sub: &Subpath, d0: f64, d1: f64) -> Option<Subpath> {
    let segs = segs_of(sub);
    let total: f64 = segs.iter().map(|s| s.len).sum();
    if total.is_nan() || total <= d0 + d1 + 1e-6 {
        return None;
    }
    if d0 <= 0.0 && d1 <= 0.0 {
        return Some(sub.clone());
    }
    let find = |mut left: f64| {
        for (i, s) in segs.iter().enumerate() {
            if left <= s.len {
                return (i, s.param_at(left));
            }
            left -= s.len;
        }
        (segs.len() - 1, 1.0)
    };
    let (ai, at) = find(d0.max(0.0));
    let (bi, bt) = find(total - d1.max(0.0));
    let mut anchors: Vec<PathAnchor> = Vec::with_capacity(bi - ai + 2);
    for i in ai..=bi {
        let seg = &segs[i];
        let (t0, t1) = (if i == ai { at } else { 0.0 }, if i == bi { bt } else { 1.0 });
        let c = if seg.curved {
            let mut p = seg.p;
            if t1 < 1.0 {
                p = split(&p, t1).0;
            }
            if t0 > 0.0 {
                // t0 on the whole segment is t0 / t1 on the part kept.
                p = split(&p, if t1 > 0.0 { (t0 / t1).min(1.0) } else { 0.0 }).1;
            }
            p
        } else {
            let (q0, q1) = (seg.point(t0), seg.point(t1));
            [q0, q0, q1, q1]
        };
        if i == ai {
            let kind = if at > 0.0 { AnchorKind::Corner } else { sub.anchors[ai].kind };
            anchors.push(PathAnchor { x: c[0][0], y: c[0][1], kind, ..Default::default() });
        }
        let kind = if i == bi && bt < 1.0 { AnchorKind::Corner } else { sub.anchors[i + 1].kind };
        let mut next = PathAnchor { x: c[3][0], y: c[3][1], kind, ..Default::default() };
        if seg.curved {
            if let Some(prev) = anchors.last_mut() {
                (prev.out_x, prev.out_y) = (Some(c[1][0] - c[0][0]), Some(c[1][1] - c[0][1]));
            }
            (next.in_x, next.in_y) = (Some(c[2][0] - c[3][0]), Some(c[2][1] - c[3][1]));
        }
        anchors.push(next);
    }
    Some(Subpath { closed: false, anchors })
}

// ── Placing heads on a shape ──

/// Unit direction out of the line at one end (`None`: no length there).
fn end_direction(segs: &[Seg], tip: Pt, back: f64, at_end: bool) -> Option<Pt> {
    let s = if at_end { segs.last()? } else { segs.first()? };
    // Where a tiny loop or a folded handle gives no chord, the end segment's
    // nearest control point off the tip.
    let cands = if at_end { [s.p[2], s.p[1], s.p[0]] } else { [s.p[1], s.p[2], s.p[3]] };
    std::iter::once(point_along(segs, back.max(1e-3), at_end)).chain(cands).find_map(|c| {
        let n = dist(c, tip);
        (n > 1e-6).then(|| [(tip[0] - c[0]) / n, (tip[1] - c[1]) / n])
    })
}

fn place(mut sub: Subpath, tip: Pt, d: Pt) -> Subpath {
    let turn = |x: f64, y: f64| [x * d[0] - y * d[1], x * d[1] + y * d[0]];
    for a in &mut sub.anchors {
        let p = turn(a.x, a.y);
        if a.has_in() {
            let v = turn(a.in_handle()[0], a.in_handle()[1]);
            (a.in_x, a.in_y) = (Some(v[0]), Some(v[1]));
        }
        if a.has_out() {
            let v = turn(a.out_handle()[0], a.out_handle()[1]);
            (a.out_x, a.out_y) = (Some(v[0]), Some(v[1]));
        }
        (a.x, a.y) = (tip[0] + p[0], tip[1] + p[1]);
    }
    sub
}

/// The drawn subpaths with the heads' room cut off, and the heads.
fn head_geometry(subpaths: &[Subpath], s: &PathStroke) -> (Vec<Subpath>, Vec<Subpath>) {
    let (mut lines, mut heads) = (Vec::new(), Vec::new());
    for sub in subpaths {
        let segs = if sub.closed { Vec::new() } else { segs_of(sub) };
        let total: f64 = segs.iter().map(|g| g.len).sum();
        if total.is_nan() || total <= 1e-6 {
            lines.push(sub.clone());
            continue;
        }
        let mut cut = [0.0; 2];
        for (h, at_end) in [(&s.start_head, false), (&s.end_head, true)] {
            let Some(h) = h else { continue };
            let u = h.unit(s);
            let (shape, trim) = if h.flip == Some(true) { flipped_shape(h.kind, s.size, u) } else { head_shape(h.kind, s.size, u) };
            let end = if at_end { segs[segs.len() - 1].p[3] } else { segs[0].p[0] };
            // On a line shorter than two heads, aim along what there is.
            let Some(d) = end_direction(&segs, end, (4.0 * u).min(total / 2.0), at_end) else { continue };
            // The offset moves the tip; the line is cut back by what of the
            // head still covers it.
            let off = h.offset();
            let tip = [end[0] + d[0] * off, end[1] + d[1] * off];
            heads.extend(shape.into_iter().map(|p| place(p, tip, d)));
            cut[usize::from(at_end)] = (trim - off).max(0.0);
        }
        lines.extend(trim_subpath(sub, cut[0], cut[1]));
    }
    // Live corners are already in the drawn geometry.
    lines.iter_mut().flat_map(|l| &mut l.anchors).for_each(|a| a.radius = None);
    (lines, heads)
}

/// A part whose stroke has heads as parts in drawing order: its fill, the
/// line cut back at its heads, then the heads. The line and heads carry no
/// effects: the drawn geometry is already in them.
pub(crate) fn headed_parts(part: PathSpec) -> Vec<PathSpec> {
    let Some(s) = part.stroke.clone().filter(|s| has_heads(Some(s))) else { return vec![part] };
    let (lines, heads) = head_geometry(&crate::corners::geometry_of(&part), &s);
    let bare = PathSpec { subpaths: Vec::new(), stroke: None, fill: None, effects: None, appearance: None, ..part.clone() };
    let fill = PathFill { color: s.color, opacity: s.opacity, ..Default::default() };
    let mut out = Vec::with_capacity(3);
    if part.fill.is_some() {
        out.push(PathSpec { stroke: None, ..part });
    }
    let head = if lines.is_empty() { HeadRole::Alone } else { HeadRole::OfLine };
    if !lines.is_empty() {
        out.push(PathSpec { subpaths: lines, stroke: Some(PathStroke { start_head: None, end_head: None, ..s }), ..bare.clone() });
    }
    if !heads.is_empty() {
        out.push(PathSpec { subpaths: heads, fill: Some(fill), fill_rule: Some(FillRule::Nonzero), head, ..bare });
    }
    out
}

/// Parts to draw together.
#[derive(Clone, Debug, PartialEq)]
pub enum PaintGroup<'a> {
    Part(&'a PathSpec),
    /// A line and its heads, or a brush's artwork, all opaque: draw them,
    /// then the group at this opacity, so that overlaps show no darker.
    Group(Cow<'a, [PathSpec]>, f32),
}

/// The parts as drawing units: a translucent line and its heads are one
/// group, and so is a translucent stroke's artwork.
pub fn paint_groups(parts: &[PathSpec]) -> Vec<PaintGroup<'_>> {
    let mut out = Vec::with_capacity(parts.len());
    let mut i = 0;
    while let Some(p) = parts.get(i) {
        let next = parts.get(i + 1).filter(|h| h.head == HeadRole::OfLine);
        if let HeadRole::Art { opacity, .. } = p.head
            && opacity < 1.0
        {
            let more = parts[i + 1..].iter().take_while(|p| matches!(p.head, HeadRole::Art { first: false, .. })).count();
            out.push(PaintGroup::Group(Cow::Borrowed(&parts[i..=i + more]), opacity));
            i += more;
        } else if let (Some(s), Some(h)) = (p.stroke.as_ref().filter(|s| s.opacity < 1.0), next) {
            let line = PathSpec { stroke: Some(PathStroke { opacity: 1.0, ..s.clone() }), ..p.clone() };
            let head = PathSpec { fill: h.fill.clone().map(|f| PathFill { opacity: 1.0, ..f }), ..h.clone() };
            out.push(PaintGroup::Group(Cow::Owned(vec![line, head]), s.opacity));
            i += 1;
        } else {
            out.push(PaintGroup::Part(p));
        }
        i += 1;
    }
    out
}
