//! Transform Again (Ctrl+D) and Select Same (happypaint v0.252.11) on the
//! Select Shape selection. The maths is in `onepaint_vector::{
//! transform_again, select_same}`.

use crate::App;
use onepaint_engine::Command;
use onepaint_engine::vector::edit::{expand_to_units, units_of};
use onepaint_engine::vector::select::geometry_box;
use onepaint_engine::vector::select_same::{SameKind, select_same};
use onepaint_engine::vector::transform_again::{AgainStep, again_map};
use onepaint_engine::vector::transform_each::transform_each;
use onepaint_stroke::bezier::{PathSpec, affine};
use std::collections::BTreeMap;

/// The selection the vector commands work on: its layer and indices, or a
/// notice saying what is missing.
fn target(app: &App, missing: &str) -> Result<(String, Vec<usize>), String> {
    let layer = app.session.active().to_string();
    let sel = app.canvas.vector.sel.clone();
    if !app.session.is_path_layer(&layer) || sel.is_empty() || app.canvas.vector.layer() != Some(layer.as_str()) {
        return Err(missing.into());
    }
    Ok((layer, sel))
}

/// Repeat the last move, scale, turn or Transform Each on the selection;
/// false (with a notice) when there is nothing to do.
pub fn transform_again(app: &mut App, now: f64) -> bool {
    let Some(step) = app.canvas.vector.again else {
        app.notify("Nothing to repeat yet: move, scale, turn or Transform Each the selection first", now);
        return false;
    };
    let (layer, sel) = match target(app, "Select the shapes to transform, with Select Shape (A)") {
        Ok(t) => t,
        Err(msg) => {
            app.notify(msg, now);
            return false;
        }
    };
    if !app.session.is_editable_vector_layer(&layer) {
        app.notify("Layer is locked", now);
        return false;
    }
    let base = app.session.paths(&layer);
    let (out, copy): (BTreeMap<usize, PathSpec>, bool) = match step {
        AgainStep::Each { options, seed, copy } => {
            let tree = app.session.vector_tree(&layer);
            let scope = crate::vops::scope(&app.canvas.vector);
            let units = units_of(tree.as_deref(), &base, &sel, scope.as_deref());
            (transform_each(&base, &units, &options, &mut onepaint_stroke::effects::rng(seed)), copy)
        }
        AgainStep::Map { map, bx, copy } => {
            let Some(now_box) = geometry_box(sel.iter().filter_map(|&i| base.get(i))) else { return false };
            let m = again_map(&map, bx, now_box);
            // The next repeat measures from here.
            app.canvas.vector.again = Some(AgainStep::Map { map, bx: now_box, copy });
            (sel.iter().filter_map(|&i| Some((i, affine(base.get(i)?, &m)))).collect(), copy)
        }
    };
    if out.is_empty() {
        return false;
    }
    // A drag still coalescing must not take this into its step.
    let _ = app.session.execute(Command::SealHistory);
    if copy {
        // Copies of the copies, selected, so the next Ctrl+D copies again.
        crate::vselect::add_and_select(app, &layer, out.into_values().collect());
    } else {
        let mut specs = base;
        for (i, s) in out {
            specs[i] = s;
        }
        crate::vselect::commit(&mut app.session, &layer, specs, false);
    }
    true
}

/// Select ▸ Same: every shape on the layer sharing `kind` with the
/// selection. A match inside a group picks the group, as a click does.
pub fn select_same_as(app: &mut App, kind: SameKind, now: f64) {
    let (layer, sel) = match target(app, "Select a shape first: Select Same picks the shapes that match it") {
        Ok(t) => t,
        Err(msg) => return app.notify(msg, now),
    };
    let specs = app.session.paths(&layer);
    let tree = app.session.vector_tree(&layer);
    let pick = crate::vselect::pickable(&specs, tree.as_deref());
    let hits = select_same(&specs, &sel, kind, |i| pick[i].subpaths.is_empty());
    let label = kind.label().to_lowercase();
    if hits.is_empty() {
        return app.notify(format!("The selection has no {label} to match"), now);
    }
    let vs = &app.canvas.vector;
    let next = expand_to_units(tree.as_deref(), &specs, &hits, crate::vops::scope(vs).as_deref());
    let next = if vs.isolation.as_ref().is_some_and(|i| i.symbol.is_some()) { next } else { crate::symbols_ui::whole_copies(&specs, next) };
    let n = next.len();
    app.canvas.vector.select(&layer, next);
    app.notify(format!("{n} shape{} with the same {label}", if n == 1 { "" } else { "s" }), now);
}
