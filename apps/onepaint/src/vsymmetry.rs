//! Symmetry on vector layers (happypaint v0.264.0) while a shape is drawn.
//! The copies show live; a brush stroke's copies show as plain lines until
//! the pointer lifts, because the brush engine is too slow to draw up to 23
//! of them each frame.

use crate::vselect::{VectorState, commit};
use onepaint_engine::Session;
use onepaint_stroke::bezier::{LineCap, LineJoin, PathSpec, StrokeKind};

fn is_brushed(s: &PathSpec) -> bool {
    s.stroke.as_ref().is_some_and(|st| st.kind != Some(StrokeKind::Plain))
}

/// The shape being drawn and its copies, for a live frame.
pub fn preview(session: &Session, spec: PathSpec) -> Vec<PathSpec> {
    let brushed = is_brushed(&spec);
    let mut made = session.with_symmetry(spec);
    for st in made[1..].iter_mut().filter(|_| brushed).filter_map(|s| s.stroke.as_mut()) {
        (st.kind, st.cap, st.join) = (Some(StrokeKind::Plain), Some(LineCap::Round), Some(LineJoin::Round));
    }
    made
}

/// The place in the list of the shape just drawn: the last one below its copies.
fn drawn_at(session: &Session, id: &str) -> Option<usize> {
    session.paths(id).len().checked_sub(session.shape_symmetry().len() + 1)
}

/// The drag ended: draw a brushed shape's copies with the brush.
pub fn finish(session: &mut Session, id: &str) {
    let Some(at) = drawn_at(session, id) else { return };
    let mut specs = session.paths(id);
    if at + 1 == specs.len() || !is_brushed(&specs[at]) {
        return;
    }
    let made = session.with_symmetry(specs[at].clone());
    for (slot, copy) in specs[at + 1..].iter_mut().zip(made.into_iter().skip(1)) {
        *slot = PathSpec { id: slot.id.take(), ..copy };
    }
    commit(session, id, specs, true);
}

/// Select the shape just drawn, without its copies.
pub fn select_drawn(vs: &mut VectorState, session: &Session, id: &str) {
    if let Some(i) = drawn_at(session, id) {
        vs.select(id, vec![i]);
    }
}
