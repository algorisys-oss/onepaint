//! The Select Shape tool's pure logic (happypaint `engine/vector/hit-test.ts`,
//! `object-ops.ts`, `selection-transform.ts`, `node-edit.ts`): which shape
//! is under the pointer, click and marquee selection, arrange, the scale
//! and rotate handles, and point editing. Every function returns new data;
//! the engine applies a result as one undo step.

use onepaint_stroke::bezier::{
    Affine, AnchorKind, FillRule, HandleSide, PathSpec, Pt, Subpath, bounds, closest_segment, constrain_handle, delete_anchor,
    flatten_subpath, insert_anchor_at, move_anchor, set_handle, toggle_anchor_kind,
};

// ── Hit testing ─────────────────────────────────────────────────────────

fn seg_dist(p: Pt, a: Pt, b: Pt) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    (p[0] - (a[0] + t * dx)).hypot(p[1] - (a[1] + t * dy))
}

/// Point in polygon over several contours, by the fill rule.
pub(crate) fn inside(p: Pt, contours: &[Vec<Pt>], rule: FillRule) -> bool {
    let (mut crossings, mut winding) = (0u32, 0i32);
    for c in contours.iter().filter(|c| !c.is_empty()) {
        let mut j = c.len() - 1;
        for i in 0..c.len() {
            let (a, b) = (c[i], c[j]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
                crossings += 1;
                winding += if b[1] > a[1] { 1 } else { -1 };
            }
            j = i;
        }
    }
    match rule {
        FillRule::Nonzero => winding != 0,
        FillRule::Evenodd => crossings % 2 == 1,
    }
}

/// Does `spec` cover `p`? Inside a visible fill (closed subpaths, by the
/// rule), or within half the stroke width plus `slack` of any outline.
pub fn spec_hit(spec: &PathSpec, p: Pt, slack: f64) -> bool {
    // A brush's artwork hits along its line, as wide as the stroke.
    let spec = &*onepaint_stroke::appearance::without_art(spec);
    // A width-profile stroke hits by its width (v0.248.0); the drop shadow
    // never hits.
    if onepaint_stroke::appearance::paints_of(spec)
        .iter()
        .any(|part| crate::widths::has_widths(part.stroke.as_ref()) && crate::widths::width_stroke_hit(part, p, slack))
    {
        return true;
    }
    let polys: Vec<(bool, Vec<Pt>)> =
        onepaint_stroke::corners::geometry_of(spec).iter().map(|s| (s.closed, flatten_subpath(s, 2.0))).collect();
    let has_fill = onepaint_stroke::appearance::all_fills(spec).iter().any(|f| f.opacity > 0.0);
    if has_fill {
        let contours: Vec<Vec<Pt>> = polys.iter().filter(|(c, q)| *c && q.len() >= 3).map(|(_, q)| q.clone()).collect();
        if !contours.is_empty() && inside(p, &contours, spec.fill_rule()) {
            return true;
        }
    }
    // The widest stroke the shape draws, its appearance stack's included.
    let reach = onepaint_stroke::appearance::all_strokes(spec)
        .iter()
        .filter(|s| !crate::widths::has_widths(Some(s)))
        .map(|s| s.size / 2.0)
        .fold(0.0, f64::max)
        + slack;
    for (closed, q) in &polys {
        if q.len() == 1 && (p[0] - q[0][0]).hypot(p[1] - q[0][1]) <= reach {
            return true;
        }
        let close = (*closed && q.len() > 1).then(|| (q[q.len() - 1], q[0]));
        if q.windows(2).map(|w| (w[0], w[1])).chain(close).any(|(a, b)| seg_dist(p, a, b) <= reach) {
            return true;
        }
    }
    false
}

/// The topmost shape under `p`.
pub fn hit_test(specs: &[PathSpec], p: Pt, slack: f64) -> Option<usize> {
    (0..specs.len()).rev().find(|&i| spec_hit(&specs[i], p, slack))
}

/// Click selection: a plain click selects just the hit shape (keeping the
/// set when it is already in it, so the set can be dragged); Shift toggles;
/// a click on nothing clears, Shift on nothing keeps.
pub fn next_selection(current: &[usize], hit: Option<usize>, shift: bool) -> Vec<usize> {
    let Some(hit) = hit else { return if shift { current.to_vec() } else { Vec::new() } };
    if !shift {
        return if current.contains(&hit) { current.to_vec() } else { vec![hit] };
    }
    if current.contains(&hit) {
        current.iter().copied().filter(|&i| i != hit).collect()
    } else {
        let mut v = current.to_vec();
        v.push(hit);
        v.sort_unstable();
        v
    }
}

/// What part of a shape a point edit grabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeTarget {
    Anchor,
    In,
    Out,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeHit {
    pub sub: usize,
    pub anchor: usize,
    pub target: NodeTarget,
}

/// The anchor or handle tip of `spec` within `r` of `p`: out tips, then in
/// tips, then anchors, the nearest of each kind (`nodeAt`).
pub fn node_at(spec: &PathSpec, p: Pt, r: f64) -> Option<NodeHit> {
    for target in [NodeTarget::Out, NodeTarget::In, NodeTarget::Anchor] {
        let mut best: Option<(NodeHit, f64)> = None;
        for (sub, s) in spec.subpaths.iter().enumerate() {
            for (anchor, a) in s.anchors.iter().enumerate() {
                let at = match target {
                    NodeTarget::Anchor => [a.x, a.y],
                    NodeTarget::Out if a.out_x.is_some() => [a.x + a.out_handle()[0], a.y + a.out_handle()[1]],
                    NodeTarget::In if a.in_x.is_some() => [a.x + a.in_handle()[0], a.y + a.in_handle()[1]],
                    _ => continue,
                };
                let d = (p[0] - at[0]).hypot(p[1] - at[1]);
                if d < best.map_or(r, |b| b.1) {
                    best = Some((NodeHit { sub, anchor, target }, d));
                }
            }
        }
        if let Some((h, _)) = best {
            return Some(h);
        }
    }
    None
}

// ── Several shapes ──────────────────────────────────────────────────────

pub use crate::edit::Arrange;

/// Restack the selected items (`arrangeObjects`): front/back move them as a
/// block in their order; forward/backward swap each with its nearest
/// unselected neighbour, stopping at the edge. Returns the list and where
/// the selection ended up.
pub fn arrange_objects<T: Clone>(items: &[T], selected: &[usize], dir: Arrange) -> (Vec<T>, Vec<usize>) {
    let on: Vec<bool> = (0..items.len()).map(|i| selected.contains(&i)).collect();
    if !on.iter().any(|b| *b) {
        return (items.to_vec(), Vec::new());
    }
    let mut order: Vec<usize> = (0..items.len()).collect();
    match dir {
        Arrange::Front | Arrange::Back => {
            let (picked, rest): (Vec<usize>, Vec<usize>) = order.iter().partition(|&&i| on[i]);
            order = if dir == Arrange::Front { [rest, picked].concat() } else { [picked, rest].concat() };
        }
        Arrange::Forward => {
            for k in (0..order.len().saturating_sub(1)).rev() {
                if on[order[k]] && !on[order[k + 1]] {
                    order.swap(k, k + 1);
                }
            }
        }
        Arrange::Backward => {
            for k in 1..order.len() {
                if on[order[k]] && !on[order[k - 1]] {
                    order.swap(k, k - 1);
                }
            }
        }
    }
    let sel = order.iter().enumerate().filter(|(_, i)| on[**i]).map(|(k, _)| k).collect();
    (order.iter().map(|&i| items[i].clone()).collect(), sel)
}

/// Shapes whose bounds touch the rectangle a–b, dragged either way.
pub fn objects_in_rect(specs: &[PathSpec], a: Pt, b: Pt) -> Vec<usize> {
    let (x0, y0, x1, y1) = (a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1]));
    (0..specs.len())
        .filter(|&i| {
            bounds(std::slice::from_ref(&specs[i])).is_some_and(|r| r[0] <= x1 && r[0] + r[2] >= x0 && r[1] <= y1 && r[1] + r[3] >= y0)
        })
        .collect()
}

/// Swap the selected items for `added`, at the frontmost (or backmost)
/// selected place; the rest keep their order (`replaceObjects`). Returns
/// the list and the indices of the added items.
pub fn replace_objects<T: Clone>(items: &[T], selected: &[usize], added: &[T], front: bool) -> (Vec<T>, Vec<usize>) {
    let mut sel: Vec<usize> = selected.iter().copied().filter(|&i| i < items.len()).collect();
    sel.sort_unstable();
    sel.dedup();
    let Some(&anchor) = (if front { sel.last() } else { sel.first() }) else { return (items.to_vec(), Vec::new()) };
    let keep = |i: &usize| !sel.contains(i);
    let below: Vec<T> = (0..anchor).filter(keep).map(|i| items[i].clone()).collect();
    let above: Vec<T> = (anchor + 1..items.len()).filter(keep).map(|i| items[i].clone()).collect();
    let at = below.len();
    ([below, added.to_vec(), above].concat(), (at..at + added.len()).collect())
}

// ── Handles ─────────────────────────────────────────────────────────────

/// `[x, y, w, h]`.
pub type Box2 = [f64; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Nw,
    N,
    Ne,
    E,
    Se,
    S,
    Sw,
    W,
    Rot,
}

impl Handle {
    pub const SCALE: [Handle; 8] = [Handle::Nw, Handle::N, Handle::Ne, Handle::E, Handle::Se, Handle::S, Handle::Sw, Handle::W];

    fn opposite(self) -> Handle {
        match self {
            Handle::Nw => Handle::Se,
            Handle::N => Handle::S,
            Handle::Ne => Handle::Sw,
            Handle::E => Handle::W,
            Handle::Se => Handle::Nw,
            Handle::S => Handle::N,
            Handle::Sw => Handle::Ne,
            Handle::W => Handle::E,
            Handle::Rot => Handle::Rot,
        }
    }
}

/// The box of the outline as drawn (no stroke: the handles sit on the shape).
pub fn geometry_box<'a>(specs: impl IntoIterator<Item = &'a PathSpec>) -> Option<Box2> {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for s in specs {
        for sub in onepaint_stroke::corners::geometry_of(s).iter() {
            for p in flatten_subpath(sub, 2.0) {
                (x0, y0, x1, y1) = (x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1]));
            }
        }
    }
    (x1 >= x0).then_some([x0, y0, x1 - x0, y1 - y0])
}

/// Where a handle sits; the rotate knob is `knob` doc px above the top
/// edge's middle.
pub fn handle_point(b: Box2, h: Handle, knob: f64) -> Pt {
    let (cx, cy, r, bot) = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0, b[0] + b[2], b[1] + b[3]);
    match h {
        Handle::Nw => [b[0], b[1]],
        Handle::N => [cx, b[1]],
        Handle::Ne => [r, b[1]],
        Handle::E => [r, cy],
        Handle::Se => [r, bot],
        Handle::S => [cx, bot],
        Handle::Sw => [b[0], bot],
        Handle::W => [b[0], cy],
        Handle::Rot => [cx, b[1] - knob],
    }
}

/// The handle within `tol` of `p`: the knob, then corners, then edges.
pub fn handle_at(b: Box2, p: Pt, tol: f64, knob: f64) -> Option<Handle> {
    use Handle::*;
    [Rot, Nw, Ne, Se, Sw, N, E, S, W].into_iter().find(|&h| {
        let q = handle_point(b, h, knob);
        (p[0] - q[0]).hypot(p[1] - q[1]) <= tol
    })
}

/// Smallest a dragged side may get, in doc px.
const MIN_SIDE: f64 = 1.0;

/// The map a scale drag means: the dragged handle follows `p`, the opposite
/// one (or the centre, `from_centre`) stays; `keep_aspect` (corners) uses
/// the larger factor both ways; past the fixed side it mirrors.
pub fn scale_map(b: Box2, handle: Handle, p: Pt, from_centre: bool, keep_aspect: bool) -> Affine {
    let h = handle_point(b, handle, 0.0);
    let fixed = if from_centre { [b[0] + b[2] / 2.0, b[1] + b[3] / 2.0] } else { handle_point(b, handle.opposite(), 0.0) };
    let uses_x = !matches!(handle, Handle::N | Handle::S);
    let uses_y = !matches!(handle, Handle::E | Handle::W);
    let factor = |to: f64, from: f64, origin: f64, size: f64| {
        let span = from - origin;
        if span.abs() < 1e-9 {
            return 1.0;
        }
        let f = (to - origin) / span;
        let min = MIN_SIDE / size.max(MIN_SIDE);
        if f.abs() < min { if f < 0.0 { -min } else { min } } else { f }
    };
    let mut sx = if uses_x { factor(p[0], h[0], fixed[0], b[2]) } else { 1.0 };
    let mut sy = if uses_y { factor(p[1], h[1], fixed[1], b[3]) } else { 1.0 };
    if keep_aspect && uses_x && uses_y {
        let m = sx.abs().max(sy.abs());
        (sx, sy) = (m.copysign(sx), m.copysign(sy));
    }
    Affine { a: sx, b: 0.0, c: 0.0, d: sy, e: fixed[0] - sx * fixed[0], f: fixed[1] - sy * fixed[1] }
}

/// A handle in the middle of a side.
pub fn is_side(h: Handle) -> bool {
    matches!(h, Handle::N | Handle::E | Handle::S | Handle::W)
}

/// Free Transform's side handle (happypaint v0.259.1): a drag across the
/// side scales that axis, a drag along it shears, both at once, about the
/// opposite side (`from_centre`: the centre). `constrain` keeps only the
/// larger of the two.
///
/// East handle, fixed x0, span = hx − x0: sx = (p.x − x0)/span and
/// k = (p.y − hy)/span, so x' = x0 + sx·(x − x0) and y' = y + k·(x − x0).
pub fn side_shear_map(b: Box2, handle: Handle, p: Pt, from_centre: bool, constrain: bool) -> Affine {
    let h = handle_point(b, handle, 0.0);
    let fixed = if from_centre { [b[0] + b[2] / 2.0, b[1] + b[3] / 2.0] } else { handle_point(b, handle.opposite(), 0.0) };
    // The axis across the side, and the one along it.
    let (x, y) = if matches!(handle, Handle::E | Handle::W) { (0, 1) } else { (1, 0) };
    let span = h[x] - fixed[x];
    if span.abs() < 1e-9 {
        return Affine::default();
    }
    let mut s = (p[x] - fixed[x]) / span;
    let min = MIN_SIDE / b[2 + x].max(MIN_SIDE);
    if s.abs() < min {
        s = if s < 0.0 { -min } else { min };
    }
    let mut k = (p[y] - h[y]) / span;
    if constrain {
        if k.abs() > (s - 1.0).abs() { s = 1.0 } else { k = 0.0 }
    }
    if x == 0 {
        Affine { a: s, b: k, c: 0.0, d: 1.0, e: fixed[0] - s * fixed[0], f: -k * fixed[0] }
    } else {
        Affine { a: 1.0, b: 0.0, c: k, d: s, e: -k * fixed[1], f: fixed[1] - s * fixed[1] }
    }
}

/// Rotation by `angle` radians about the box centre.
pub fn rotate_about(b: Box2, angle: f64) -> Affine {
    let (cx, cy) = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
    let (sin, cos) = angle.sin_cos();
    Affine { a: cos, b: sin, c: -sin, d: cos, e: cx - cos * cx + sin * cy, f: cy - sin * cx - cos * cy }
}

/// The map a rotate drag means: about the centre by the angle swept from
/// `start` to `p`; `snap` rounds to 15°. Returns the map and the angle.
pub fn rotate_map(b: Box2, start: Pt, p: Pt, snap: bool) -> (Affine, f64) {
    let (cx, cy) = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
    let mut angle = (p[1] - cy).atan2(p[0] - cx) - (start[1] - cy).atan2(start[0] - cx);
    if snap {
        let step = std::f64::consts::PI / 12.0;
        angle = (angle / step).round() * step;
    }
    (rotate_about(b, angle), angle)
}

// ── Point editing ───────────────────────────────────────────────────────

fn with_sub(spec: &PathSpec, i: usize, f: impl FnOnce(&mut Subpath)) -> PathSpec {
    let mut out = spec.clone();
    if let Some(s) = out.subpaths.get_mut(i) {
        f(s);
    }
    out
}

/// `base` with the point `hit` dragged to `p` (`dragNode`): an anchor
/// carries its handles; a handle on a smooth anchor swings its partner
/// unless `break_smooth` (Alt) makes it a corner; `constrain` (Shift) snaps
/// a handle to 45°.
pub fn drag_node(base: &PathSpec, hit: NodeHit, p: Pt, constrain: bool, break_smooth: bool) -> PathSpec {
    let Some(a) = base.subpaths.get(hit.sub).and_then(|s| s.anchors.get(hit.anchor)).copied() else { return base.clone() };
    with_sub(base, hit.sub, |s| {
        let side = match hit.target {
            NodeTarget::Anchor => return move_anchor(&mut s.anchors, hit.anchor, p[0], p[1]),
            NodeTarget::In => HandleSide::In,
            NodeTarget::Out => HandleSide::Out,
        };
        let mut h = [p[0] - a.x, p[1] - a.y];
        if constrain {
            h = constrain_handle(h[0], h[1]);
        }
        if break_smooth && a.kind == AnchorKind::Smooth {
            s.anchors[hit.anchor].kind = AnchorKind::Corner;
        }
        set_handle(&mut s.anchors, hit.anchor, side, h);
    })
}

/// Delete an anchor; a subpath keeps at least two (`None` when refused).
pub fn delete_node(spec: &PathSpec, sub: usize, anchor: usize) -> Option<PathSpec> {
    let n = spec.subpaths.get(sub)?.anchors.len();
    if n <= 2 || anchor >= n {
        return None;
    }
    Some(with_sub(spec, sub, |s| delete_anchor(s, anchor)))
}

/// Corner ⇄ smooth.
pub fn convert_node(spec: &PathSpec, sub: usize, anchor: usize) -> PathSpec {
    with_sub(spec, sub, |s| toggle_anchor_kind(&mut s.anchors, anchor))
}

/// Add an anchor on the outline nearest `p` within `tol`, keeping the
/// curve (de Casteljau); `None` off the outline.
pub fn insert_node(spec: &PathSpec, p: Pt, tol: f64) -> Option<PathSpec> {
    let (si, seg, t, _) = spec
        .subpaths
        .iter()
        .enumerate()
        .filter_map(|(si, s)| closest_segment(s, p, tol).map(|(seg, t, d)| (si, seg, t, d)))
        .min_by(|a, b| a.3.total_cmp(&b.3))?;
    Some(with_sub(spec, si, |s| insert_anchor_at(s, seg, t)))
}

#[cfg(test)]
mod tests {
    //! Ported from `hit-test.test.ts`, `object-ops.test.ts`,
    //! `selection-transform.test.ts` and `node-edit.test.ts`.
    use super::*;
    use onepaint_stroke::bezier::{PathAnchor, PathFill, PathStroke, StrokeKind};

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Subpath {
        let c = PathAnchor::corner;
        Subpath { anchors: vec![c(x0, y0), c(x1, y0), c(x1, y1), c(x0, y1)], closed: true }
    }
    fn stroke(size: f64) -> Option<PathStroke> {
        Some(PathStroke { kind: Some(StrokeKind::Plain), size, opacity: 1.0, ..Default::default() })
    }
    fn fill() -> Option<PathFill> {
        Some(PathFill { color: [1.0, 0.0, 0.0], opacity: 1.0, ..Default::default() })
    }
    fn close(a: Pt, x: f64, y: f64) {
        assert!((a[0] - x).abs() < 1e-6 && (a[1] - y).abs() < 1e-6, "{a:?} vs {x},{y}");
    }

    #[test]
    fn fills_hit_inside_and_outlines_near() {
        let filled = PathSpec { subpaths: vec![rect(0.0, 0.0, 100.0, 100.0)], fill: fill(), ..Default::default() };
        let outline = PathSpec { subpaths: vec![rect(0.0, 0.0, 100.0, 100.0)], stroke: stroke(2.0), ..Default::default() };
        assert!(spec_hit(&filled, [50.0, 50.0], 3.0));
        assert!(!spec_hit(&outline, [50.0, 50.0], 3.0));
        assert!(spec_hit(&outline, [100.0, 50.0], 3.0));
        assert!(spec_hit(&outline, [104.0, 50.0], 3.0), "1 (half width) + 3 slack");
        assert!(!spec_hit(&outline, [105.0, 50.0], 3.0));
        assert!(spec_hit(&outline, [0.0, 50.0], 1.0), "the closing side");
        let donut =
            PathSpec { subpaths: vec![rect(0.0, 0.0, 100.0, 100.0), rect(40.0, 40.0, 60.0, 60.0)], fill: fill(), ..Default::default() };
        assert!(spec_hit(&donut, [20.0, 20.0], 0.0));
        assert!(!spec_hit(&donut, [50.0, 50.0], 0.0));
        let line = PathSpec {
            subpaths: vec![Subpath { anchors: vec![PathAnchor::corner(0.0, 0.0), PathAnchor::corner(100.0, 0.0)], closed: false }],
            fill: fill(),
            stroke: stroke(10.0),
            ..Default::default()
        };
        assert!(spec_hit(&line, [50.0, 4.0], 0.0));
        assert!(!spec_hit(&line, [50.0, 40.0], 0.0), "an open path is a line, even with a fill");
    }

    #[test]
    fn fill_rules_in_hit_tests() {
        let two = |inner: Subpath, rule| PathSpec {
            subpaths: vec![rect(0.0, 0.0, 100.0, 100.0), inner],
            fill: fill(),
            fill_rule: rule,
            ..Default::default()
        };
        assert!(!spec_hit(&two(rect(40.0, 40.0, 60.0, 60.0), None), [50.0, 50.0], 0.0));
        assert!(spec_hit(&two(rect(40.0, 40.0, 60.0, 60.0), Some(FillRule::Nonzero)), [50.0, 50.0], 0.0));
        let mut rev = rect(40.0, 40.0, 60.0, 60.0);
        rev.anchors.reverse();
        assert!(!spec_hit(&two(rev, Some(FillRule::Nonzero)), [50.0, 50.0], 0.0));
    }

    #[test]
    fn the_topmost_wins_and_clicks_select() {
        let a = PathSpec { subpaths: vec![rect(0.0, 0.0, 100.0, 100.0)], fill: fill(), ..Default::default() };
        let b = PathSpec { subpaths: vec![rect(50.0, 50.0, 150.0, 150.0)], fill: fill(), ..Default::default() };
        let both = [a, b];
        assert_eq!(hit_test(&both, [75.0, 75.0], 0.0), Some(1));
        assert_eq!(hit_test(&both, [25.0, 25.0], 0.0), Some(0));
        assert_eq!(hit_test(&both, [300.0, 300.0], 0.0), None);
        assert_eq!(next_selection(&[0, 2], Some(1), false), [1]);
        assert_eq!(next_selection(&[0, 2], Some(2), false), [0, 2]);
        assert_eq!(next_selection(&[0, 2], Some(1), true), [0, 1, 2]);
        assert_eq!(next_selection(&[0, 2], Some(2), true), [0]);
        assert!(next_selection(&[0, 2], None, false).is_empty());
        assert_eq!(next_selection(&[0, 2], None, true), [0, 2]);
    }

    #[test]
    fn arrange_and_marquee() {
        let l = ["a", "b", "c", "d", "e"];
        assert_eq!(arrange_objects(&l, &[1, 3], Arrange::Front), (vec!["a", "c", "e", "b", "d"], vec![3, 4]));
        assert_eq!(arrange_objects(&l, &[1, 3], Arrange::Back), (vec!["b", "d", "a", "c", "e"], vec![0, 1]));
        assert_eq!(arrange_objects(&l, &[1], Arrange::Forward), (vec!["a", "c", "b", "d", "e"], vec![2]));
        assert_eq!(arrange_objects(&l, &[1, 2], Arrange::Forward), (vec!["a", "d", "b", "c", "e"], vec![2, 3]));
        assert_eq!(arrange_objects(&l, &[3], Arrange::Backward), (vec!["a", "b", "d", "c", "e"], vec![2]));
        assert_eq!(arrange_objects(&l, &[4], Arrange::Forward).0, l);
        assert_eq!(arrange_objects(&l, &[0], Arrange::Backward).0, l);
        assert_eq!(arrange_objects(&l, &[3, 4], Arrange::Forward), (l.to_vec(), vec![3, 4]));
        assert_eq!(arrange_objects(&l, &[], Arrange::Front), (l.to_vec(), vec![]));
        assert_eq!(arrange_objects(&l, &[9], Arrange::Front), (l.to_vec(), vec![]));
        let tri = |x0: f64, y0: f64, x1: f64, y1: f64| PathSpec {
            subpaths: vec![Subpath {
                anchors: vec![PathAnchor::corner(x0, y0), PathAnchor::corner(x1, y0), PathAnchor::corner(x1, y1)],
                closed: true,
            }],
            ..Default::default()
        };
        let specs = [tri(0.0, 0.0, 10.0, 10.0), tri(50.0, 50.0, 60.0, 60.0), tri(100.0, 0.0, 110.0, 10.0)];
        assert_eq!(objects_in_rect(&specs, [5.0, 5.0], [55.0, 55.0]), [0, 1]);
        assert_eq!(objects_in_rect(&specs, [55.0, 55.0], [5.0, 5.0]), [0, 1]);
        assert!(objects_in_rect(&specs, [20.0, 20.0], [40.0, 40.0]).is_empty());
        assert_eq!(objects_in_rect(&specs, [-10.0, -10.0], [200.0, 200.0]), [0, 1, 2]);
        assert_eq!(replace_objects(&l, &[1, 3], &["X"], true), (vec!["a", "c", "X", "e"], vec![2]));
        assert_eq!(replace_objects(&l, &[1, 3], &["X"], false), (vec!["a", "X", "c", "e"], vec![1]));
        assert_eq!(replace_objects(&l, &[0, 4], &["X", "Y"], true), (vec!["b", "c", "d", "X", "Y"], vec![3, 4]));
        assert!(replace_objects(&l, &[], &["X"], true).1.is_empty());
    }

    #[test]
    fn the_box_and_handles() {
        let spec = PathSpec {
            subpaths: vec![Subpath {
                anchors: vec![PathAnchor::corner(10.0, 20.0), PathAnchor::corner(50.0, 20.0), PathAnchor::corner(50.0, 60.0)],
                closed: true,
            }],
            stroke: stroke(30.0),
            ..Default::default()
        };
        assert_eq!(geometry_box([&spec]), Some([10.0, 20.0, 40.0, 40.0]), "geometry, not the stroke");
        assert_eq!(geometry_box([]), None);
        let b = [100.0, 100.0, 200.0, 100.0];
        assert_eq!(handle_at(b, [200.0, 76.0], 5.0, 24.0), Some(Handle::Rot));
        assert_eq!(handle_at(b, [302.0, 199.0], 5.0, 24.0), Some(Handle::Se));
        assert_eq!(handle_at(b, [100.0, 150.0], 5.0, 24.0), Some(Handle::W));
        assert_eq!(handle_at(b, [200.0, 150.0], 5.0, 24.0), None);
    }

    #[test]
    fn scale_and_rotate_maps() {
        let b = [100.0, 100.0, 200.0, 100.0];
        let m = scale_map(b, Handle::Se, [500.0, 300.0], false, false);
        close(m.apply([100.0, 100.0]), 100.0, 100.0);
        close(m.apply([300.0, 200.0]), 500.0, 300.0);
        let e = scale_map(b, Handle::E, [400.0, 999.0], false, false);
        close(e.apply([300.0, 200.0]), 400.0, 200.0);
        assert_eq!(e.d, 1.0);
        let c = scale_map(b, Handle::E, [400.0, 150.0], true, false);
        close(c.apply([200.0, 150.0]), 200.0, 150.0);
        close(c.apply([100.0, 150.0]), 0.0, 150.0);
        let k = scale_map(b, Handle::Se, [500.0, 220.0], false, true);
        assert!((k.a - 2.0).abs() < 1e-9 && (k.d - 2.0).abs() < 1e-9);
        assert!(scale_map(b, Handle::E, [100.0, 150.0], false, false).a.abs() > 0.0, "never zero");
        assert!((scale_map(b, Handle::E, [0.0, 150.0], false, false).a + 0.5).abs() < 1e-9, "mirrors");
        let (map, angle) = rotate_map(b, [300.0, 150.0], [200.0, 250.0], false);
        assert!((angle - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
        close(map.apply([200.0, 150.0]), 200.0, 150.0);
        close(map.apply([300.0, 150.0]), 200.0, 250.0);
        assert!((rotate_map(b, [300.0, 150.0], [300.0, 168.0], true).1 - std::f64::consts::PI / 12.0).abs() < 1e-9);
        assert!(rotate_map(b, [300.0, 150.0], [300.0, 160.0], true).1.abs() < 1e-9);
    }

    fn square() -> PathSpec {
        let mut s = rect(0.0, 0.0, 100.0, 100.0);
        s.anchors[1] = PathAnchor {
            x: 100.0,
            y: 0.0,
            kind: AnchorKind::Smooth,
            in_x: Some(-20.0),
            in_y: Some(0.0),
            out_x: Some(20.0),
            out_y: Some(0.0),
            radius: None,
        };
        PathSpec { subpaths: vec![s], stroke: stroke(2.0), ..Default::default() }
    }

    #[test]
    fn node_hits_prefer_handles() {
        let s = square();
        let h = |sub, anchor, target| Some(NodeHit { sub, anchor, target });
        assert_eq!(node_at(&s, [120.0, 1.0], 6.0), h(0, 1, NodeTarget::Out));
        assert_eq!(node_at(&s, [81.0, 0.0], 6.0), h(0, 1, NodeTarget::In));
        assert_eq!(node_at(&s, [99.0, 98.0], 6.0), h(0, 2, NodeTarget::Anchor));
        assert_eq!(node_at(&s, [50.0, 50.0], 6.0), None);
    }

    #[test]
    fn dragging_points() {
        let s = square();
        let a =
            drag_node(&s, NodeHit { sub: 0, anchor: 1, target: NodeTarget::Anchor }, [110.0, 10.0], false, false).subpaths[0].anchors[1];
        assert_eq!((a.x, a.y, a.out_x, a.in_x), (110.0, 10.0, Some(20.0), Some(-20.0)));
        assert_eq!(s.subpaths[0].anchors[1].x, 100.0, "the base is untouched");
        let hit = NodeHit { sub: 0, anchor: 1, target: NodeTarget::Out };
        let sm = drag_node(&s, hit, [100.0, 30.0], false, false).subpaths[0].anchors[1];
        assert_eq!((sm.out_x, sm.out_y, sm.in_x, sm.in_y), (Some(0.0), Some(30.0), Some(-0.0), Some(-30.0)));
        let br = drag_node(&s, hit, [100.0, 30.0], false, true).subpaths[0].anchors[1];
        assert_eq!(br.kind, AnchorKind::Corner);
        assert_eq!((br.out_x, br.out_y, br.in_x, br.in_y), (Some(0.0), Some(30.0), Some(-20.0), Some(0.0)));
        let c = drag_node(&s, hit, [130.0, 28.0], true, false).subpaths[0].anchors[1];
        assert!((c.out_x.unwrap().abs() - c.out_y.unwrap().abs()).abs() < 1e-9, "45°");
    }

    #[test]
    fn delete_convert_insert() {
        let mut s = square();
        s = delete_node(&s, 0, 0).unwrap();
        s = delete_node(&s, 0, 0).unwrap();
        assert_eq!(s.subpaths[0].anchors.len(), 2);
        assert!(delete_node(&s, 0, 0).is_none(), "keeps two");
        let c = convert_node(&square(), 0, 2);
        assert_eq!(c.subpaths[0].anchors[2].kind, AnchorKind::Smooth);
        assert_eq!(convert_node(&c, 0, 2).subpaths[0].anchors[2].kind, AnchorKind::Corner);
        let ins = insert_node(&square(), [2.0, 50.0], 5.0).unwrap();
        assert_eq!(ins.subpaths[0].anchors.len(), 5);
        assert!(ins.subpaths[0].anchors.iter().any(|a| a.x == 0.0 && (a.y - 50.0).abs() < 5.0));
        assert!(insert_node(&square(), [50.0, 50.0], 5.0).is_none());
    }
}
