//! Select Shape's Distort mode (happypaint v0.261.0; Illustrator's Free
//! Distort, Perspective and envelope mesh): a grid over the selected shapes,
//! whose points bend them. The bend is a live effect on each shape
//! (`onepaint_stroke::envelope`), so it can be changed, hidden or taken off
//! later. Shapes distorted together share one grid.

use crate::App;
use crate::vselect::{DRAG_SLOP, GRAB, VDrag, VectorState, commit};
use crate::vtools::{Mode, ToolDrag};
use egui::{Color32, Pos2, Stroke, Ui, vec2};
use onepaint_engine::Session;
use onepaint_engine::vector::{repeat, select};
use onepaint_stroke::bezier::{PathSpec, Pt};
use onepaint_stroke::corners::bake_corners;
use onepaint_stroke::effects::{with_envelope, without_envelope};
use onepaint_stroke::envelope::{Envelope, EnvelopeMode, MAX_MESH, box_frame, envelope_of};
use onepaint_ui_kit::{Tokens, inline};

/// The kind of grid and a mesh's cells down and across.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lattice {
    pub mode: EnvelopeMode,
    pub rows: usize,
    pub cols: usize,
}

impl Default for Lattice {
    fn default() -> Self {
        Self { mode: EnvelopeMode::Free, rows: 2, cols: 2 }
    }
}

/// A drag of one point of the grid.
#[derive(Debug)]
pub struct PointDrag {
    point: usize,
    start: Pt,
    press: Pos2,
    env: Envelope,
    base: Vec<PathSpec>,
    /// The drag has moved far enough to bend the shapes.
    pub live: bool,
}

/// The grid all of `specs` share: the same one, or one group's.
fn shared<'a>(specs: &[&'a PathSpec]) -> Option<&'a Envelope> {
    let first = envelope_of(specs.first()?)?;
    let same = |e: &Envelope| {
        (first.group.as_ref().is_some_and(|g| !g.is_empty()) && e.group == first.group)
            || (e.frame, &e.pts, e.mode) == (first.frame, &first.pts, first.mode)
    };
    specs.iter().all(|s| envelope_of(s).is_some_and(same)).then_some(first)
}

/// The selected shapes to bend; a repeat's copies follow their sources.
fn picked<'a>(vs: &VectorState, specs: &'a [PathSpec]) -> Vec<&'a PathSpec> {
    vs.sel.iter().filter_map(|&i| specs.get(i)).filter(|s| !repeat::is_copy(s)).collect()
}

/// The grid over the selection and whether the shapes hold it already:
/// theirs, else a flat one over their undistorted box, kept once a point is
/// dragged.
fn lattice(vs: &VectorState, specs: &[PathSpec]) -> Option<(Envelope, bool)> {
    let sel = picked(vs, specs);
    if let Some(e) = shared(&sel) {
        return Some((e.clone(), true));
    }
    let plain: Vec<PathSpec> = sel.into_iter().map(without_envelope).collect();
    let Lattice { mode, rows, cols } = vs.distort;
    Some((Envelope::flat(box_frame(select::geometry_box(&plain)?), mode, rows, cols), false))
}

/// The grid points the shapes hold, document px.
pub fn points(specs: &[PathSpec]) -> Vec<Pt> {
    specs.iter().filter_map(envelope_of).flat_map(|e| e.pts.iter().copied()).collect()
}

/// A press on a point of the grid bends the selection; anywhere else selects
/// as Select Shape does.
pub fn press(vs: &VectorState, specs: &[PathSpec], pick: &[PathSpec], d: Pt, p: Pos2, scale: f64, editable: bool) -> Option<VDrag> {
    if vs.nodes {
        return None;
    }
    let Some((mut env, _)) = lattice(vs, specs) else {
        let on_shape = select::hit_test(pick, d, 6.0 / scale).is_some();
        return (!on_shape).then(|| VDrag::Say("Distort: select shapes first, then drag a point of the grid over them".into()));
    };
    if !editable {
        return None;
    }
    let reach = GRAB * if vs.touch { 2.0 } else { 1.25 } / scale;
    let off = |q: &Pt| (q[0] - d[0]).hypot(q[1] - d[1]);
    let (point, _) = env.pts.iter().map(off).enumerate().filter(|(_, r)| *r <= reach).min_by(|a, b| a.1.total_cmp(&b.1))?;
    if vs.sel.len() > 1 && env.group.is_none() {
        env.group = Some(onepaint_doc::new_id());
    }
    Some(VDrag::Tool(ToolDrag::Distort(PointDrag { point, start: d, press: p, env, base: specs.to_vec(), live: false })))
}

pub fn map_selection(vs: &VectorState, specs: &[PathSpec], f: impl Fn(&PathSpec) -> PathSpec) -> Vec<PathSpec> {
    specs.iter().enumerate().map(|(i, s)| if vs.sel.contains(&i) { f(s) } else { s.clone() }).collect()
}

pub fn drag(q: &mut PointDrag, vs: &VectorState, session: &mut Session, d: Pt, p: Pos2) {
    if !q.live && p.distance(q.press) < DRAG_SLOP {
        return;
    }
    q.live = true;
    let mut env = q.env.clone();
    let at = &mut env.pts[q.point];
    *at = [at[0] + d[0] - q.start[0], at[1] + d[1] - q.start[1]];
    let id = session.active().to_string();
    commit(session, &id, map_selection(vs, &q.base, |s| with_envelope(s, &env)), true);
}

/// The grid, its lines bent as it bends the shapes, with a handle on each
/// point; dashed until the shapes hold it. False when Distort has none to
/// show, so the selection's own box is drawn.
pub fn overlay(ui: &Ui, vs: &VectorState, vd: &VDrag, specs: &[PathSpec], to: &impl Fn(Pt) -> Pos2) -> bool {
    let moving = matches!(vd, VDrag::Move { live: true, .. });
    if vs.mode != Mode::Distort || vs.nodes || moving || !crate::tool_flyout::plain(vs) {
        return false;
    }
    let Some((env, stored)) = lattice(vs, specs) else { return false };
    let t = Tokens::get(ui.ctx());
    let painter = ui.painter();
    let line = Stroke::new(1.0, t.accent);
    for l in env.lines() {
        let l: Vec<Pos2> = l.into_iter().map(to).collect();
        if stored {
            painter.add(egui::Shape::line(l, line));
        } else {
            painter.add(egui::Shape::dashed_line(&l, line, 4.0, 3.0));
        }
    }
    for p in &env.pts {
        painter.rect(egui::Rect::from_center_size(to(*p), vec2(8.0, 8.0)), 0.0, Color32::WHITE, line, egui::StrokeKind::Middle);
    }
    true
}

/// Change the selected shapes as one undo step.
pub fn edit(app: &mut App, now: f64, f: impl Fn(&PathSpec) -> PathSpec) {
    let id = app.session.active().to_string();
    if !app.session.is_editable_vector_layer(&id) {
        app.notify("Layer is locked", now);
        return;
    }
    let specs = app.session.paths(&id);
    let out = map_selection(&app.canvas.vector, &specs, f);
    if out != specs {
        commit(&mut app.session, &id, out, false);
    }
}

/// Another kind or size of grid: for the next distortion, and for the
/// selection's, which keeps its look as far as the new grid can.
fn set_lattice(app: &mut App, held: Option<Envelope>, next: Lattice, now: f64) {
    app.canvas.vector.distort = next;
    if let Some(env) = held {
        let env = env.relattice(next.mode, next.rows, next.cols);
        edit(app, now, |s| if envelope_of(s).is_some() { with_envelope(s, &env) } else { s.clone() });
    }
}

/// Distort's options: the grid's kind and size, Reset and Expand.
pub fn bar(app: &mut App, ui: &mut Ui) {
    let vs = &app.canvas.vector;
    let id = app.session.active();
    if vs.mode != Mode::Distort || !crate::tool_flyout::plain(vs) || !app.session.is_path_layer(id) {
        return;
    }
    let now = ui.input(|i| i.time);
    let specs = if vs.layer() == Some(id) { app.session.paths(id) } else { Vec::new() };
    let held = shared(&picked(vs, &specs)).cloned();
    // A Free grid has one cell; the mesh size stays the last one set.
    let shown = match &held {
        Some(e) if e.mode == EnvelopeMode::Mesh => Lattice { mode: e.mode, rows: e.rows, cols: e.cols },
        Some(e) => Lattice { mode: e.mode, ..vs.distort },
        None => vs.distort,
    };
    let mut next = shown;
    let modes = [EnvelopeMode::Free, EnvelopeMode::Perspective, EnvelopeMode::Mesh];
    let at = modes.iter().position(|m| *m == shown.mode).unwrap_or(0);
    if let Some(i) = inline::dropdown(ui, "Distort kind", &["Free distort", "Perspective", "Mesh"], at, false) {
        next.mode = modes[i];
    }
    if shown.mode == EnvelopeMode::Mesh {
        for (label, cells) in [("Rows", &mut next.rows), ("Cols", &mut next.cols)] {
            let mut v = *cells as f64;
            if inline::inline_number(ui, label, &mut v, 1.0..=MAX_MESH as f64, "", 0).changed() {
                *cells = (v.round() as usize).clamp(1, MAX_MESH);
            }
        }
    }
    if next != shown {
        set_lattice(app, held.clone(), next, now);
    }
    ui.add_enabled_ui(held.is_some(), |ui| {
        if inline::chip(ui, "Reset", false).on_hover_text("Take the distortion off the selected shapes").clicked() {
            edit(app, now, without_envelope);
        }
        let tip = "Make the distorted outline the shape's own points (no longer editable as a distortion)";
        if inline::chip(ui, "Expand", false).on_hover_text(tip).clicked() {
            edit(app, now, |s| if envelope_of(s).is_some() { bake_corners(s).into_owned() } else { s.clone() });
        }
    });
}
