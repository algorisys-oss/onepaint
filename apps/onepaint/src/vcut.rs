//! Select Shape's Cut mode and point selection (happypaint v0.243.0;
//! `paint-canvas.tsx` endCut, toggleCut, average). C toggles Cut mode: a
//! click on an outline cuts the path there (Scissors), a drag across closed
//! shapes cuts them into pieces (Knife; Alt cuts straight). It works on the
//! selection, or on every shape when nothing is selected. While editing
//! points, picked points are deleted, averaged or joined together.

use crate::App;
use crate::vselect::{VectorState, active_editable, commit, indices_of, pickable, with_ids};
use egui::Ui;
use onepaint_engine::Session;
use onepaint_engine::vector::cut::{cut_spec_at, knife_spec, locate_on_spec, thin_polyline};
use onepaint_engine::vector::points::{self, AverageAxis};
use onepaint_licence::features::Feature;
use onepaint_stroke::bezier::{PathSpec, Pt};
use std::collections::HashSet;

/// Screen px: how near an outline a Scissors click must land.
const SCISSORS_SLACK: f64 = 6.0;

/// Cut mode on or off (C).
pub fn toggle(app: &mut App, now: f64) {
    if app.canvas.vector.cutting {
        app.canvas.vector.cutting = false;
        return;
    }
    if !app.require(Feature::VectorPathOps) {
        return;
    }
    let id = app.session.active().to_string();
    if !app.session.is_path_layer(&id) {
        app.notify("Cut works on a vector layer — pick one in Layers", now);
        return;
    }
    if active_editable(app).is_none() {
        app.notify("Layer is locked", now);
        return;
    }
    if app.session.tool() != onepaint_engine::Tool::SelectShape {
        app.set_tool(onepaint_engine::Tool::SelectShape);
        // Take the tool change now, or the next frame's sync clears Cut mode.
        app.canvas.vector.sync(&app.session);
    }
    let vs = &mut app.canvas.vector;
    (vs.nodes, vs.aiming, vs.building, vs.widthing) = (false, false, false, false);
    vs.anchors.clear();
    // Cut mode belongs to this layer: a press elsewhere would clear it.
    vs.set_layer(&id);
    vs.cutting = true;
    vs.mode = Default::default();
    app.notify("Cut: click an outline to cut the path there · drag across closed shapes to cut them (Alt: straight) · Esc to finish", now);
}

/// Cut mode's release: Scissors for a click, the Knife for a drag. Returns
/// the notice to show.
pub fn end_cut(vs: &mut VectorState, session: &mut Session, pts: &[Pt], far: bool, straight: bool) -> Option<String> {
    let id = session.active().to_string();
    if !session.is_editable_vector_layer(&id) {
        return None;
    }
    let specs = session.paths(&id);
    let pick = pickable(&specs, session.vector_tree(&id).as_deref());
    let had_sel = !vs.sel.is_empty();
    let pool: Vec<usize> = if had_sel { vs.sel.clone() } else { (0..specs.len()).collect() }
        .into_iter()
        .filter(|&i| pick.get(i).is_some_and(|s| !s.subpaths.is_empty()))
        .collect();
    let scale = vs.snap_scale.max(1e-6);
    let mut cuts: Vec<(usize, Vec<PathSpec>)> = Vec::new();
    let notice = if !far {
        // Scissors: the frontmost outline under the click.
        let at = *pts.first()?;
        let hit = pool.iter().rev().find_map(|&i| locate_on_spec(&specs[i], at, SCISSORS_SLACK / scale).map(|loc| (i, loc)));
        let Some((i, loc)) = hit else {
            return Some("Click on a path’s outline to cut it there · drag across closed shapes to cut them".into());
        };
        let Some(pieces) = cut_spec_at(&specs[i], loc.sub, loc.seg, loc.t) else {
            return Some("That is the end of the path — cut it between its ends".into());
        };
        cuts.push((i, pieces));
        None
    } else {
        // Knife: every closed shape the drag crosses all the way.
        let line = match (straight, pts.first(), pts.last()) {
            (true, Some(a), Some(b)) => vec![*a, *b],
            _ => thin_polyline(pts, 0.5 / scale),
        };
        cuts = pool.iter().filter_map(|&i| knife_spec(&specs[i], &line).map(|p| (i, p))).collect();
        if cuts.is_empty() {
            return Some("Drag all the way across a closed shape to cut it".into());
        }
        let n: usize = cuts.iter().map(|(_, p)| p.len()).sum();
        Some(if cuts.len() == 1 { format!("Cut into {n} pieces") } else { format!("Cut {} shapes into {n} pieces", cuts.len()) })
    };
    // Each shape's pieces take its place, as one undo step.
    let mut out = Vec::with_capacity(specs.len() + cuts.len());
    let mut added = Vec::new();
    for (i, s) in specs.iter().enumerate() {
        match cuts.iter().find(|(k, _)| *k == i) {
            Some((_, pieces)) => {
                for p in pieces {
                    added.push(out.len());
                    out.push(p.clone());
                }
            }
            None => out.push(s.clone()),
        }
    }
    let out = with_ids(out);
    let ids: HashSet<String> = added.iter().filter_map(|&i| out[i].id.clone()).collect();
    commit(session, &id, out, false);
    // A selection carries on to the pieces; none stays none, so the next
    // cut still reaches every shape.
    if had_sel {
        let sel = indices_of(session, &id, &ids);
        vs.select(&id, sel);
    } else {
        vs.sel.clear();
    }
    notice
}

/// The picked points removed; the shape goes when none are left.
pub fn delete_points(app: &mut App) {
    let Some(id) = active_editable(app) else { return };
    let Some(&index) = app.canvas.vector.sel.first() else { return };
    let mut specs = app.session.paths(&id);
    let Some(spec) = specs.get(index) else { return };
    let next = points::delete_anchors(spec, &app.canvas.vector.anchors);
    app.canvas.vector.anchors.clear();
    match next {
        Some(n) => {
            specs[index] = n;
            commit(&mut app.session, &id, specs, false);
        }
        None => {
            crate::vselect::delete(app);
        }
    }
}

/// Average the picked points (Illustrator's Object ▸ Path ▸ Average).
pub fn average(app: &mut App, axis: AverageAxis, now: f64) {
    let vs = &app.canvas.vector;
    if !vs.nodes || vs.anchors.len() < 2 {
        app.notify("Edit a shape’s points and select two or more of them (Shift+click, or drag a box) to average them", now);
        return;
    }
    let Some(id) = crate::vops::editable_or_say(app, now) else { return };
    let Some(&index) = app.canvas.vector.sel.first() else { return };
    let mut specs = app.session.paths(&id);
    let Some(spec) = specs.get(index) else { return };
    specs[index] = points::average_anchors(spec, &app.canvas.vector.anchors, axis);
    commit(&mut app.session, &id, specs, false);
}

/// Join while editing points: the two picked end points. `false` when no
/// points are picked (Join works on whole shapes then).
pub fn join_points(app: &mut App, now: f64) -> bool {
    let vs = &app.canvas.vector;
    if !vs.nodes || vs.anchors.is_empty() {
        return false;
    }
    let &[a, b] = vs.anchors.as_slice() else {
        app.notify("Select two end points (Shift+click) to join them", now);
        return true;
    };
    let Some(id) = crate::vops::editable_or_say(app, now) else { return true };
    let Some(&index) = app.canvas.vector.sel.first() else { return true };
    let mut specs = app.session.paths(&id);
    let Some(spec) = specs.get(index) else { return true };
    match points::join_anchors(spec, a, b) {
        Ok(next) => {
            specs[index] = next;
            commit(&mut app.session, &id, specs, false);
            app.canvas.vector.anchors.clear();
        }
        Err(reason) => app.notify(reason, now),
    }
    true
}

/// The Cut chip on Select Shape's bar.
pub fn bar(app: &mut App, ui: &mut Ui) {
    if !app.session.is_path_layer(app.session.active()) {
        return;
    }
    let tip = "Cut (C) — click a path's outline to cut it there (Scissors); drag across closed shapes to cut them into pieces (Knife; Alt+drag cuts straight). Works on the selection, or on every shape when nothing is selected. Esc to finish";
    if onepaint_ui_kit::inline::chip(ui, "Cut", app.canvas.vector.cutting).on_hover_text(tip).clicked() {
        toggle(app, ui.input(|i| i.time));
    }
}

/// Average… while two or more points are picked.
pub fn average_menu(app: &mut App, ui: &mut Ui) {
    if !app.canvas.vector.nodes || app.canvas.vector.anchors.len() < 2 {
        return;
    }
    let names = ["Level (horizontal)", "Upright (vertical)", "One spot (both)"];
    if let Some(i) = onepaint_ui_kit::inline::menu_dropdown(ui, "Average…", &names, None) {
        let axis = [AverageAxis::Horizontal, AverageAxis::Vertical, AverageAxis::Both][i];
        average(app, axis, ui.input(|i| i.time));
    }
}
