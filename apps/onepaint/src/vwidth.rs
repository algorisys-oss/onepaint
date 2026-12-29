//! Select Shape's Width mode (happypaint v0.248.0; Illustrator's Width
//! tool). Shift+W: a drag on a plain stroke makes it wider or thinner
//! there (a width point); drag a point's dot or ends to change it,
//! Alt+click one to remove it. It works on the selection, or on every
//! plain stroke when nothing is selected. Profile… gives the selected
//! strokes a ready-made width (Uniform resets).

use crate::App;
use crate::vselect::{VDrag, VectorState, active_editable, commit};
use egui::{Pos2, Stroke, Ui};
use onepaint_engine::Session;
use onepaint_engine::vector::widths::{WidthProfile, locate_on_stroke, point_along, remove_width_point, set_width_point, with_widths};
use onepaint_licence::features::Feature;
use onepaint_stroke::bezier::{PathSpec, Pt, StrokeKind, flatten_subpath};
use onepaint_stroke::width_profile::{clean_widths, width_at};
use onepaint_ui_kit::Tokens;

/// The most a width point can widen a stroke (× its size).
const MAX_DRAG_MUL: f64 = 20.0;

const HINT: &str = "Width: drag on a stroke to make it wider or thinner there · Alt+click a width point to remove it · Esc to finish";

/// Width mode on or off (Shift+W).
pub fn toggle(app: &mut App, now: f64) {
    if app.canvas.vector.widthing {
        app.canvas.vector.widthing = false;
        return;
    }
    if !app.require(Feature::VectorPathOps) {
        return;
    }
    let id = app.session.active().to_string();
    if !app.session.is_path_layer(&id) {
        app.notify("Width works on a vector layer — pick one in Layers", now);
        return;
    }
    if active_editable(app).is_none() {
        app.notify("Layer is locked", now);
        return;
    }
    if app.session.tool() != onepaint_engine::Tool::SelectShape {
        app.set_tool(onepaint_engine::Tool::SelectShape);
        // Take the tool change now, or the next frame's sync clears the mode.
        app.canvas.vector.sync(&app.session);
    }
    let vs = &mut app.canvas.vector;
    (vs.nodes, vs.aiming, vs.building, vs.cutting) = (false, false, false, false);
    vs.anchors.clear();
    vs.set_layer(&id);
    vs.widthing = true;
    vs.mode = Default::default();
    app.notify(HINT, now);
}

fn plain(spec: &PathSpec) -> bool {
    !spec.hidden && spec.stroke.as_ref().is_some_and(|s| s.kind == Some(StrokeKind::Plain) && s.size > 0.0)
}

/// The shapes Width works on: the selection, or every shape, with a plain stroke.
pub fn targets(vs: &VectorState, specs: &[PathSpec]) -> Vec<usize> {
    let pool: Vec<usize> = if vs.sel.is_empty() { (0..specs.len()).collect() } else { vs.sel.clone() };
    pool.into_iter().filter(|&i| specs.get(i).is_some_and(plain)).collect()
}

/// A width point as drawn: on the path, and the two ends of its width.
pub struct Marker {
    pub k: usize,
    pub t: f64,
    pub on: Pt,
    pub ends: [Pt; 2],
}

pub fn markers(spec: &PathSpec) -> Vec<Marker> {
    let Some(s) = &spec.stroke else { return Vec::new() };
    let ws = s.widths.as_deref().and_then(clean_widths).unwrap_or_default();
    let mut out = Vec::new();
    for si in 0..spec.subpaths.len() {
        for (k, wp) in ws.iter().enumerate() {
            let Some((on, n)) = point_along(spec, si, wp.t) else { continue };
            let h = s.size / 2.0 * wp.w;
            out.push(Marker { k, t: wp.t, on, ends: [[on[0] + n[0] * h, on[1] + n[1] * h], [on[0] - n[0] * h, on[1] - n[1] * h]] });
        }
    }
    out
}

fn near(a: Pt, b: Pt, r: f64) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) <= r
}

/// A press in Width mode: a width point (Alt removes it), or a new one on
/// the nearest stroke under the pointer; `r` is the grab radius, doc px.
pub fn press(vs: &mut VectorState, session: &mut Session, specs: &[PathSpec], d: Pt, alt: bool, r: f64) -> VDrag {
    let id = session.active().to_string();
    if !session.is_editable_vector_layer(&id) {
        return VDrag::Say("Layer is locked".into());
    }
    let targets = targets(vs, specs);
    for &i in targets.iter().rev() {
        let spec = &specs[i];
        let Some(m) = markers(spec).into_iter().find(|q| [q.on, q.ends[0], q.ends[1]].iter().any(|&p| near(p, d, r))) else {
            continue;
        };
        if alt {
            let mut all = specs.to_vec();
            if let Some(s) = &spec.stroke {
                all[i] = PathSpec { stroke: Some(remove_width_point(s, m.k)), ..spec.clone() };
                commit(session, &id, all, false);
            }
            return VDrag::Idle;
        }
        return VDrag::Width { index: i, base: Box::new(spec.clone()), t: m.t, on: m.on, live: false };
    }
    let mut best: Option<(usize, onepaint_engine::vector::widths::StrokeSpot)> = None;
    for &i in &targets {
        let spec = &specs[i];
        let Some(spot) = locate_on_stroke(spec, d) else { continue };
        let Some(s) = &spec.stroke else { continue };
        let ws = s.widths.as_deref().and_then(clean_widths).unwrap_or_default();
        let reach = s.size / 2.0 * width_at(&ws, spot.t) + r;
        if spot.dist <= reach && best.as_ref().is_none_or(|(_, b)| spot.dist < b.dist) {
            best = Some((i, spot));
        }
    }
    let Some((i, spot)) = best else {
        let brush = specs.iter().any(|p| p.stroke.as_ref().is_some_and(|s| s.kind != Some(StrokeKind::Plain)));
        let msg = if brush { "Width works on plain strokes — set the stroke to Plain to shape its width" } else { HINT };
        return VDrag::Say(msg.into());
    };
    VDrag::Width { index: i, base: Box::new(specs[i].clone()), t: spot.t, on: spot.point, live: false }
}

/// The width a drag to `d` sets: twice the distance from the path, over the size.
pub fn drag_width(base: &PathSpec, on: Pt, d: Pt) -> f64 {
    let size = base.stroke.as_ref().map_or(1.0, |s| s.size).max(1e-6);
    let w = (2.0 * (d[0] - on[0]).hypot(d[1] - on[1]) / size).min(MAX_DRAG_MUL);
    (w * 100.0).round() / 100.0
}

/// A Width drag's move: the point's width follows the pointer (a live edit).
pub fn drag(session: &mut Session, index: usize, base: &PathSpec, t: f64, on: Pt, d: Pt, live: &mut bool) {
    let id = session.active().to_string();
    let Some(s) = &base.stroke else { return };
    let mut all = session.paths(&id);
    let Some(slot) = all.get_mut(index) else { return };
    *slot = PathSpec { stroke: Some(set_width_point(s, t, drag_width(base, on, d), 0.004)), ..base.clone() };
    commit(session, &id, all, true);
    *live = true;
}

/// Width mode's markers over every target stroke, and the width being dragged.
pub fn overlay(ui: &Ui, vs: &VectorState, vd: &VDrag, session: &Session, scale: f64, to: &impl Fn(Pt) -> Pos2) {
    let painter = ui.painter();
    let t = Tokens::get(ui.ctx());
    let specs = session.paths(session.active());
    let line = Stroke::new(1.0, t.accent);
    for i in targets(vs, &specs) {
        let spec = &specs[i];
        // The path itself, so a thin or tapered stroke can still be found.
        for sub in onepaint_stroke::corners::geometry_of(spec).iter() {
            let mut pts: Vec<Pos2> = flatten_subpath(sub, 1.0 / scale.max(1e-3)).into_iter().map(to).collect();
            if sub.closed
                && let Some(f) = pts.first().copied()
            {
                pts.push(f);
            }
            painter.add(egui::Shape::line(pts, line));
        }
        for m in markers(spec) {
            let (a, b, o) = (to(m.ends[0]), to(m.ends[1]), to(m.on));
            painter.line_segment([a, b], line);
            for q in [a, b] {
                painter.circle(q, 3.0, t.accent, Stroke::new(1.0, t.bg));
            }
            painter.circle(o, 4.0, egui::Color32::WHITE, line);
        }
    }
    if let VDrag::Width { index, t: at, on, live: true, .. } = vd
        && let Some(s) = specs.get(*index).and_then(|spec| spec.stroke.as_ref())
    {
        let ws = s.widths.as_deref().and_then(clean_widths).unwrap_or_default();
        let px = (s.size * width_at(&ws, *at) * 10.0).round() / 10.0;
        let p = to(*on) + egui::vec2(12.0, -18.0);
        let galley = painter.layout_no_wrap(format!("Width {px} px"), onepaint_ui_kit::theme::medium(12.0), t.fg);
        let r = egui::Rect::from_min_size(p, galley.size() + egui::vec2(12.0, 6.0));
        painter.rect_filled(r, 4.0, t.bg_elevated);
        painter.galley(r.min + egui::vec2(6.0, 3.0), galley, t.fg);
    }
}

/// Profile…: the selected plain strokes take a ready-made width.
pub fn apply_profile(app: &mut App, profile: WidthProfile, now: f64) {
    if !app.require(Feature::VectorPathOps) {
        return;
    }
    let Some(id) = active_editable(app) else {
        app.notify("Select shapes with a plain stroke to give them a width profile", now);
        return;
    };
    let specs = app.session.paths(&id);
    let sel = app.canvas.vector.sel.clone();
    if sel.is_empty() {
        app.notify("Select shapes with a plain stroke to give them a width profile", now);
        return;
    }
    let picked: Vec<usize> = sel
        .iter()
        .copied()
        .filter(|&i| specs.get(i).and_then(|s| s.stroke.as_ref()).is_some_and(|s| s.kind == Some(StrokeKind::Plain)))
        .collect();
    if picked.is_empty() {
        app.notify("Width profiles work on plain strokes — set the stroke to Plain first", now);
        return;
    }
    let widths = profile.widths();
    let mut changed = false;
    let next: Vec<PathSpec> = specs
        .iter()
        .enumerate()
        .map(|(i, spec)| match spec.stroke.as_ref().filter(|_| picked.contains(&i)) {
            Some(s) => {
                let ns = with_widths(s, widths.clone());
                changed |= ns.widths != s.widths;
                PathSpec { stroke: Some(ns), ..spec.clone() }
            }
            None => spec.clone(),
        })
        .collect();
    if changed {
        commit(&mut app.session, &id, next, false);
        app.canvas.vector.select(&id, sel);
    }
}

/// The style bar's Width chip (with no selection, or while Width is on:
/// the bar is full with a selection, where Path ▾ ▸ Width and Shift+W
/// reach it), and Profile… in Width mode with a plain stroke selected.
pub fn bar(app: &mut App, ui: &mut Ui) {
    let vs = &app.canvas.vector;
    if !app.session.is_path_layer(app.session.active()) || !(vs.sel.is_empty() || vs.widthing) {
        return;
    }
    let tip = "Width (Shift+W) — drag on a plain stroke to make it wider or thinner there; drag a width point to change it, Alt+click to remove it. Works on the selection, or on every stroke when nothing is selected. Esc to finish";
    if onepaint_ui_kit::inline::chip(ui, "Width", app.canvas.vector.widthing).on_hover_text(tip).clicked() {
        toggle(app, ui.input(|i| i.time));
    }
    // Profile… only where it can do something: a selected plain stroke.
    let specs = app.session.paths(app.session.active());
    if !app.canvas.vector.widthing || !app.canvas.vector.sel.iter().any(|&i| specs.get(i).is_some_and(plain)) {
        return;
    }
    let names: Vec<&str> = WidthProfile::ALL.iter().map(|p| p.label()).collect();
    if let Some(i) = onepaint_ui_kit::inline::menu_dropdown(ui, "Profile…", &names, None) {
        apply_profile(app, WidthProfile::ALL[i], ui.input(|i| i.time));
    }
}
