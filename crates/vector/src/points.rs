//! Several points at once (happypaint `node-edit.ts`, v0.243.0). Point
//! editing selects anchors by click, Shift+click or a box; these act on
//! such a selection. Pure, O(anchors).

use crate::join::{JOIN_SNAP, merge_anchors, reverse_subpath};
use onepaint_stroke::bezier::{PathAnchor, PathSpec, Pt, Subpath};
use std::collections::HashSet;

/// One anchor of a shape: which subpath, which anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AnchorRef {
    pub sub: usize,
    pub anchor: usize,
}

fn set(refs: &[AnchorRef]) -> HashSet<AnchorRef> {
    refs.iter().copied().collect()
}

/// The anchors of `spec` inside the box from `a` to `b` (any two corners).
pub fn anchors_in_rect(spec: &PathSpec, a: Pt, b: Pt) -> Vec<AnchorRef> {
    let (x0, x1, y0, y1) = (a[0].min(b[0]), a[0].max(b[0]), a[1].min(b[1]), a[1].max(b[1]));
    spec.subpaths
        .iter()
        .enumerate()
        .flat_map(|(sub, sp)| {
            sp.anchors
                .iter()
                .enumerate()
                .filter(move |(_, p)| p.x >= x0 && p.x <= x1 && p.y >= y0 && p.y <= y1)
                .map(move |(anchor, _)| AnchorRef { sub, anchor })
        })
        .collect()
}

/// `refs` toggled in or out of `current` (Shift+click), or replacing it.
pub fn next_anchor_selection(current: &[AnchorRef], refs: &[AnchorRef], toggle: bool) -> Vec<AnchorRef> {
    if !toggle {
        return refs.to_vec();
    }
    let (have, flip) = (set(current), set(refs));
    current.iter().filter(|r| !flip.contains(r)).chain(refs.iter().filter(|r| !have.contains(r))).copied().collect()
}

fn map_picked(spec: &PathSpec, refs: &[AnchorRef], f: impl Fn(&PathAnchor) -> PathAnchor) -> PathSpec {
    let pick = set(refs);
    let subpaths = spec
        .subpaths
        .iter()
        .enumerate()
        .map(|(sub, sp)| Subpath {
            anchors: sp
                .anchors
                .iter()
                .enumerate()
                .map(|(anchor, p)| if pick.contains(&AnchorRef { sub, anchor }) { f(p) } else { *p })
                .collect(),
            closed: sp.closed,
        })
        .collect();
    PathSpec { subpaths, ..spec.clone() }
}

/// The selected anchors moved by (dx, dy), handles and all, from `base`.
pub fn move_anchors(base: &PathSpec, refs: &[AnchorRef], dx: f64, dy: f64) -> PathSpec {
    map_picked(base, refs, |p| PathAnchor { x: p.x + dx, y: p.y + dy, ..*p })
}

/// The selected anchors removed, the outline kept going around them. A
/// subpath left with fewer than two anchors goes; `None` when nothing is left.
pub fn delete_anchors(spec: &PathSpec, refs: &[AnchorRef]) -> Option<PathSpec> {
    let pick = set(refs);
    let subpaths: Vec<Subpath> = spec
        .subpaths
        .iter()
        .enumerate()
        .filter_map(|(sub, sp)| {
            let anchors: Vec<PathAnchor> = sp
                .anchors
                .iter()
                .enumerate()
                .filter(|(anchor, _)| !pick.contains(&AnchorRef { sub, anchor: *anchor }))
                .map(|(_, p)| *p)
                .collect();
            if anchors.len() == sp.anchors.len() {
                Some(sp.clone())
            } else {
                (anchors.len() >= 2).then_some(Subpath { anchors, closed: sp.closed })
            }
        })
        .collect();
    (!subpaths.is_empty()).then(|| PathSpec { subpaths, ..spec.clone() })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AverageAxis {
    /// One level: the mean y.
    Horizontal,
    /// One upright: the mean x.
    Vertical,
    /// One point.
    Both,
}

/// Average (Illustrator's Object ▸ Path ▸ Average): the selected anchors
/// moved to their mean position on `axis`; handles travel with them.
pub fn average_anchors(spec: &PathSpec, refs: &[AnchorRef], axis: AverageAxis) -> PathSpec {
    let pts: Vec<&PathAnchor> = refs.iter().filter_map(|r| spec.subpaths.get(r.sub).and_then(|s| s.anchors.get(r.anchor))).collect();
    if pts.len() < 2 {
        return spec.clone();
    }
    let n = pts.len() as f64;
    let mx = pts.iter().map(|p| p.x).sum::<f64>() / n;
    let my = pts.iter().map(|p| p.y).sum::<f64>() / n;
    map_picked(spec, refs, |p| PathAnchor {
        x: if axis == AverageAxis::Horizontal { p.x } else { mx },
        y: if axis == AverageAxis::Vertical { p.y } else { my },
        ..*p
    })
}

/// Why a point join was refused.
pub const NEEDS_ENDS: &str = "Join needs two end points of open paths";

/// Join two selected end points. Both ends of one open subpath: it closes.
/// Ends of two open subpaths: one subpath, end to end (one reversed if need
/// be). Touching ends merge; otherwise a straight side bridges them.
pub fn join_anchors(spec: &PathSpec, a: AnchorRef, b: AnchorRef) -> Result<PathSpec, &'static str> {
    let is_end = |r: AnchorRef| {
        spec.subpaths
            .get(r.sub)
            .is_some_and(|sp| !sp.closed && sp.anchors.len() >= 2 && (r.anchor == 0 || r.anchor == sp.anchors.len() - 1))
    };
    if !is_end(a) || !is_end(b) || a == b {
        return Err(NEEDS_ENDS);
    }
    let near = |p: &PathAnchor, q: &PathAnchor| (p.x - q.x).hypot(p.y - q.y) <= JOIN_SNAP;
    let (sa, sb) = (&spec.subpaths[a.sub], &spec.subpaths[b.sub]);
    let unlinked = |subpaths: Vec<Subpath>| PathSpec { subpaths, symbol: None, ..spec.clone() };
    if a.sub == b.sub {
        let mut an = sa.anchors.clone();
        if an.len() > 2 && near(&an[0], &an[an.len() - 1]) {
            let last = an.pop().unwrap_or_default();
            an[0] = merge_anchors(&last, &an[0]);
        }
        let closed = Subpath { anchors: an, closed: true };
        return Ok(unlinked(spec.subpaths.iter().enumerate().map(|(i, s)| if i == a.sub { closed.clone() } else { s.clone() }).collect()));
    }
    // Orient: a's subpath ends at a, b's subpath starts at b.
    let pa = if a.anchor == 0 { reverse_subpath(sa).anchors } else { sa.anchors.clone() };
    let pb = if b.anchor == 0 { sb.anchors.clone() } else { reverse_subpath(sb).anchors };
    let (last, first) = (&pa[pa.len() - 1], &pb[0]);
    let anchors = if near(last, first) {
        let mut v = pa[..pa.len() - 1].to_vec();
        v.push(merge_anchors(last, first));
        v.extend_from_slice(&pb[1..]);
        v
    } else {
        [pa.clone(), pb].concat()
    };
    let (lo, hi) = (a.sub.min(b.sub), a.sub.max(b.sub));
    let joined = Subpath { anchors, closed: false };
    let subs =
        spec.subpaths.iter().enumerate().filter(|(i, _)| *i != hi).map(|(i, s)| if i == lo { joined.clone() } else { s.clone() }).collect();
    Ok(unlinked(subs))
}
