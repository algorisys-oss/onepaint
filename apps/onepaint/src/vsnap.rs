//! Smart guides on the canvas (happypaint v0.239–0.241): Select Shape's
//! moves, resizes, turns, point drags and new shapes line up with the other
//! shapes on visible vector layers and with the document, and the overlay
//! draws what they lined up with. Ctrl/⌘ held turns them off for a drag;
//! View ▸ Smart guides (Ctrl+U) turns them off for good.

use crate::vselect::VectorState;
use egui::{Pos2, Stroke, vec2};
use onepaint_engine::Session;
use onepaint_engine::vector::select;
use onepaint_engine::vector::snap::{self, Axis, Box4, Edge, SnapHint, SnapTargets};
use onepaint_stroke::bezier::{PathSpec, Pt};
use onepaint_ui_kit::Tokens;

/// The snap distance in screen px (`SMART_SNAP_PX`).
const SNAP_PX: f64 = 6.0;
/// Turns come parallel to an edge within this many degrees (`ROT_SNAP`).
const ROT_SNAP_DEG: f64 = 2.0;

/// What a drag snaps to, built on its first move: the other shapes' boxes
/// and anchors (on the active layer, all but `skip`; every shape of the
/// other visible vector layers), the document box, the artboards, and
/// straight edges for turns.
pub struct Targets {
    pub snap: SnapTargets,
    pub edges: Vec<Edge>,
}

fn build(session: &Session, skip: &[usize]) -> Targets {
    let active = session.active().to_string();
    let doc = session.doc();
    let (w, h) = (f64::from(doc.width), f64::from(doc.height));
    let mut boxes: Vec<Box4> = vec![[0.0, 0.0, w, h]];
    boxes.extend(session.artboards().iter().map(onepaint_doc::artboards::Artboard::rect));
    let mut anchors: Vec<Pt> = Vec::new();
    let mut others: Vec<PathSpec> = Vec::new();
    for id in doc.layer_ids() {
        let Some(l) = doc.layer(&id) else { continue };
        if !l.visible || !l.extra.contains_key("paths") {
            continue;
        }
        let specs = session.paths(&id);
        for (i, s) in specs.into_iter().enumerate() {
            if (id == active && skip.contains(&i)) || s.hidden {
                continue;
            }
            if let Some(b) = select::geometry_box([&s]) {
                boxes.push(b);
            }
            anchors.extend(s.subpaths.iter().flat_map(|sp| sp.anchors.iter().map(|a| [a.x, a.y])));
            others.push(s);
        }
    }
    let mut edges = snap::straight_edges(&others, 4.0, 4000);
    // The document's axes.
    edges.push(Edge { angle: 0.0, a: [0.0, 0.0], b: [w, 0.0] });
    edges.push(Edge { angle: std::f64::consts::FRAC_PI_2, a: [0.0, 0.0], b: [0.0, h] });
    Targets { snap: snap::build_snap_targets(&boxes, &anchors, &[], 0.0), edges }
}

fn tol(vs: &VectorState) -> f64 {
    SNAP_PX / vs.snap_scale.max(1e-6)
}

fn targets<'a>(vs: &'a mut VectorState, session: &Session, skip: &[usize]) -> Option<&'a Targets> {
    if !vs.snap_on {
        return None;
    }
    if vs.targets.is_none() {
        vs.targets = Some(build(session, skip));
    }
    vs.targets.as_ref()
}

/// A move of the selection by (dx, dy): the snapped shift.
pub fn snap_move(vs: &mut VectorState, session: &Session, base: &[PathSpec], dx: f64, dy: f64) -> (f64, f64) {
    let sel = vs.sel.clone();
    let tol = tol(vs);
    let Some(bx) = select::geometry_box(sel.iter().filter_map(|&i| base.get(i))) else { return (dx, dy) };
    let Some(t) = targets(vs, session, &sel) else { return (dx, dy) };
    let r = snap::snap_move(&t.snap, [bx[0] + dx, bx[1] + dy, bx[2], bx[3]], tol);
    vs.hint = r.hint;
    (dx + r.dx, dy + r.dy)
}

/// A dragged point (a resize handle, a node, a new shape's corner); `sides`
/// says which axes may move; `skip` the active layer's shapes left out.
pub fn snap_point(vs: &mut VectorState, session: &Session, p: Pt, sides: (bool, bool), skip: &[usize]) -> Pt {
    let tol = tol(vs);
    let Some(t) = targets(vs, session, skip) else { return p };
    let r = snap::snap_point(&t.snap, p, tol, sides);
    vs.hint = r.hint;
    r.p
}

/// A turn of the selection (`base` as it was): the angle brought parallel
/// to a nearby straight edge, or `angle` unchanged.
pub fn snap_turn(vs: &mut VectorState, session: &Session, base: &[PathSpec], angle: f64) -> Option<f64> {
    let sel = vs.sel.clone();
    let own = snap::straight_edges(sel.iter().filter_map(|&i| base.get(i)), 4.0, 4000);
    let t = targets(vs, session, &sel)?;
    let (a, e) = snap::snap_rotation(&own, &t.edges, angle, ROT_SNAP_DEG.to_radians())?;
    vs.hint = SnapHint { segs: vec![(e.a, e.b)], ..Default::default() };
    Some(a)
}

/// Which axes a resize handle moves.
pub fn handle_sides(h: select::Handle) -> (bool, bool) {
    use select::Handle::*;
    match h {
        N | S => (false, true),
        E | W => (true, false),
        _ => (true, true),
    }
}

/// The guides: lines, × marks, the anchor ring, equal-gap bars and the
/// edge a turn lined up with; infinite guides cut to the document.
pub fn overlay(painter: &egui::Painter, t: &Tokens, hint: &SnapHint, doc: [f64; 2], to: &impl Fn(Pt) -> Pos2) {
    let c = t.smart_guide;
    let s = Stroke::new(1.0, c);
    let clamp = |v: f64, max: f64| {
        if v.is_finite() {
            v
        } else if v < 0.0 {
            0.0
        } else {
            max
        }
    };
    for l in &hint.lines {
        let (a, b) = match l.axis {
            Axis::X => ([l.at, clamp(l.from, doc[1])], [l.at, clamp(l.to, doc[1])]),
            Axis::Y => ([clamp(l.from, doc[0]), l.at], [clamp(l.to, doc[0]), l.at]),
        };
        painter.line_segment([to(a), to(b)], s);
    }
    for p in &hint.points {
        let q = to(*p);
        painter.line_segment([q - vec2(3.0, 3.0), q + vec2(3.0, 3.0)], s);
        painter.line_segment([q + vec2(-3.0, 3.0), q + vec2(3.0, -3.0)], s);
    }
    if let Some(r) = hint.ring {
        painter.circle_stroke(to(r), 6.0, Stroke::new(1.5, c));
    }
    for g in &hint.gaps {
        let (a, b, tick) = match g.axis {
            Axis::X => (to([g.from, g.at]), to([g.to, g.at]), vec2(0.0, 4.0)),
            Axis::Y => (to([g.at, g.from]), to([g.at, g.to]), vec2(4.0, 0.0)),
        };
        painter.line_segment([a, b], s);
        painter.line_segment([a - tick, a + tick], s);
        painter.line_segment([b - tick, b + tick], s);
    }
    for (a, b) in &hint.segs {
        painter.line_segment([to(*a), to(*b)], Stroke::new(1.5, c));
    }
}
