//! Join (Path ▾ ▸ Join, Ctrl+Alt+J; happypaint `engine/vector/join.ts`,
//! v0.242.0). Illustrator's Object ▸ Path ▸ Join at the object level:
//!
//! - one open path → it closes (a straight side from its last point to its
//!   first; ends that already touch become one anchor);
//! - two open paths → one path, connected at their nearest ends (either one
//!   reversed if need be). Ends that touch merge. The result takes the front
//!   shape's style, as Illustrator does.
//!
//! Anything else (closed shapes, compound shapes) is refused with a reason.
//! Pure; O(anchors).

use onepaint_stroke::bezier::{AnchorKind, PathAnchor, PathSpec, Subpath};

/// Ends closer than this (doc px) are the same point and merge.
pub const JOIN_SNAP: f64 = 0.5;

/// Why a join was refused.
pub const NEEDS_OPEN: &str = "Join needs one or two open paths";

/// The subpath run backwards: anchors reversed, in- and out-handles swapped.
/// A live corner keeps its radius (happypaint's copy drops it).
pub fn reverse_subpath(sp: &Subpath) -> Subpath {
    let anchors =
        sp.anchors.iter().rev().map(|a| PathAnchor { in_x: a.out_x, in_y: a.out_y, out_x: a.in_x, out_y: a.in_y, ..*a }).collect();
    Subpath { anchors, closed: sp.closed }
}

fn near(a: &PathAnchor, b: &PathAnchor) -> bool {
    (a.x - b.x).hypot(a.y - b.y) <= JOIN_SNAP
}

/// `a` then `b` as one corner anchor: a's in-handle, b's out-handle.
pub fn merge_anchors(a: &PathAnchor, b: &PathAnchor) -> PathAnchor {
    PathAnchor { x: a.x, y: a.y, in_x: a.in_x, in_y: a.in_y, out_x: b.out_x, out_y: b.out_y, kind: AnchorKind::Corner, radius: None }
}

/// The shape's one open subpath, if that is all it has.
fn sole_open(spec: &PathSpec) -> Option<&Subpath> {
    match spec.subpaths.as_slice() {
        [sp] if !sp.closed && sp.anchors.len() >= 2 => Some(sp),
        _ => None,
    }
}

/// `spec` with new geometry, outside any symbol instance. The id (a
/// type-on-path link) stays, so text on the path keeps following it.
fn with_subpath(spec: &PathSpec, sp: Subpath) -> PathSpec {
    PathSpec { subpaths: vec![sp], symbol: None, ..spec.clone() }
}

/// Close an open shape.
pub fn close_spec(spec: &PathSpec) -> Result<PathSpec, &'static str> {
    let sp = sole_open(spec).ok_or(NEEDS_OPEN)?;
    let mut a = sp.anchors.clone();
    if a.len() > 2 && near(&a[0], &a[a.len() - 1]) {
        let last = a.pop().unwrap_or_default();
        a[0] = merge_anchors(&last, &a[0]);
    }
    Ok(with_subpath(spec, Subpath { anchors: a, closed: true }))
}

/// Join two open shapes into one. `back` is behind `front` in the stack; the
/// result keeps `front`'s style, id and flags, outside any symbol instance.
pub fn join_specs(back: &PathSpec, front: &PathSpec) -> Result<PathSpec, &'static str> {
    let (a, b) = (sole_open(back).ok_or(NEEDS_OPEN)?, sole_open(front).ok_or(NEEDS_OPEN)?);
    let d = |p: &PathAnchor, q: &PathAnchor| (p.x - q.x).hypot(p.y - q.y);
    let (a_s, a_e) = (&a.anchors[0], &a.anchors[a.anchors.len() - 1]);
    let (b_s, b_e) = (&b.anchors[0], &b.anchors[b.anchors.len() - 1]);
    // Nearest pair of ends; a stable sort keeps the first of equal options.
    let mut options = [(d(a_e, b_s), false, false), (d(a_e, b_e), false, true), (d(a_s, b_s), true, false), (d(a_s, b_e), true, true)];
    options.sort_by(|x, y| x.0.total_cmp(&y.0));
    let (_, rev_a, rev_b) = options[0];
    let a = if rev_a { reverse_subpath(a).anchors } else { a.anchors.clone() };
    let b = if rev_b { reverse_subpath(b).anchors } else { b.anchors.clone() };
    let (last, first) = (&a[a.len() - 1], &b[0]);
    let anchors = if near(last, first) {
        let mut out = a[..a.len() - 1].to_vec();
        out.push(merge_anchors(last, first));
        out.extend_from_slice(&b[1..]);
        out
    } else {
        [a, b].concat()
    };
    Ok(with_subpath(front, Subpath { anchors, closed: false }))
}
