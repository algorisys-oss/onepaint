//! Select Shape's Repeat mode and commands (happypaint v0.264.0;
//! Illustrator's Object ▸ Repeat): live copies of the selected shapes round a
//! centre, in rows and columns, or mirrored. The copies are made again from
//! the shapes after every edit (`onepaint_vector::repeat`).

use crate::App;
use crate::vselect::{active_editable, store_group, with_ids};
use crate::vtools::Mode;
use egui::Ui;
use onepaint_engine::vector::repeat::{self, Found, MAX_GRID_SIDE, MAX_RADIAL, RepeatKind, RepeatOp};
use onepaint_ui_kit::inline;
use serde_json::{Value, json};
use std::ops::RangeInclusive;

/// Farthest a gap or an offset can be typed, document px.
const FAR: f64 = 100_000.0;
const KINDS: [(RepeatKind, &str, &str); 3] = [
    (RepeatKind::Radial, "Radial", "Radial: copies round a circle below the shapes"),
    (RepeatKind::Grid, "Grid", "Grid: copies in rows and columns"),
    (RepeatKind::Mirror, "Mirror", "Mirror: one mirrored copy beside the shapes"),
];

/// Do `op` on the active layer and select the repeat's shapes. False when it
/// changes nothing.
fn run(app: &mut App, op: &RepeatOp, live: bool) -> bool {
    let Some(id) = active_editable(app) else { return false };
    let specs = with_ids(app.session.paths(&id));
    let Some(r) = repeat::run(app.session.vector_tree(&id).as_deref(), &specs, op) else { return false };
    store_group(app, &id, r.paths, r.tree, &r.group, live);
    true
}

/// The repeat the selection is in.
fn selected(app: &App) -> Option<Found> {
    let (vs, id) = (&app.canvas.vector, app.session.active());
    if vs.layer() != Some(id) || vs.sel.is_empty() {
        return None;
    }
    repeat::selected_repeat(Some(&app.session.vector_tree(id)?), &app.session.paths(id), &vs.sel)
}

fn locked(app: &mut App, now: f64) -> bool {
    let locked = active_editable(app).is_none();
    if locked {
        app.notify(crate::vtools::LOCKED, now);
    }
    locked
}

/// Repeat the selected shapes; all in one repeat already, give that another
/// layout.
pub fn make(app: &mut App, kind: RepeatKind, now: f64) {
    if app.canvas.vector.sel.is_empty() {
        app.notify("Select shapes to repeat first", now);
        return;
    }
    if locked(app, now) {
        return;
    }
    let specs = app.session.paths(app.session.active());
    let vs = &app.canvas.vector;
    let inside = |f: &Found| vs.sel.iter().filter_map(|&i| specs.get(i)?.id.as_ref()).all(|id| f.ids.contains(id));
    let patch = json!({ "kind": kind });
    if let Some(f) = selected(app).filter(inside) {
        run(app, &RepeatOp::Options { group: f.group.id, patch }, false);
        return;
    }
    let op = RepeatOp::Make { indices: vs.sel.clone(), scope: crate::vops::scope(vs), options: patch };
    if !run(app, &op, false) {
        app.notify("Repeat needs shapes (not steps of a blend or copies of another repeat)", now);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Release,
    Expand,
}

/// A command on the selected repeat.
pub fn act(app: &mut App, what: Act, now: f64) {
    let Some(f) = selected(app) else {
        app.notify("Select a repeat first", now);
        return;
    };
    if locked(app, now) {
        return;
    }
    let group = f.group.id;
    let (op, done) = match what {
        Act::Release => (RepeatOp::Release { group }, "Repeat released: the copies are gone, the shapes stay grouped"),
        Act::Expand => (RepeatOp::Expand { group }, "Repeat expanded: the copies are plain shapes now"),
    };
    if run(app, &op, false) {
        app.notify(done, now);
    }
}

/// One number of the layout: its label, key, value, range, unit and tip.
type Field = (&'static str, &'static str, f64, RangeInclusive<f64>, &'static str, &'static str);

/// The selected repeat's options; with the Repeat tool and none selected, the
/// layouts to make one.
pub fn bar(app: &mut App, ui: &mut Ui) {
    let vs = &app.canvas.vector;
    let other = matches!(vs.mode, Mode::Distort | Mode::Puppet);
    if other || !crate::tool_flyout::plain(vs) || !app.session.is_path_layer(app.session.active()) {
        return;
    }
    let now = ui.input(|i| i.time);
    let Some(f) = selected(app) else {
        if app.canvas.vector.mode == Mode::Repeat {
            ui.label("Repeat the selection:");
            for (kind, label, tip) in KINDS {
                if inline::chip(ui, label, false).on_hover_text(tip).clicked() {
                    make(app, kind, now);
                }
            }
        }
        return;
    };
    let o = &f.options;
    let set = |app: &mut App, patch: Value, live: bool| {
        run(app, &RepeatOp::Options { group: f.group.id.clone(), patch }, live);
    };
    let at = KINDS.iter().position(|k| k.0 == o.kind).unwrap_or(0);
    if let Some(i) = inline::dropdown(ui, "Repeat layout", &KINDS.map(|k| k.1), at, false) {
        set(app, json!({ "kind": KINDS[i].0 }), false);
    }
    let side = 1.0..=MAX_GRID_SIDE as f64;
    let fields: Vec<Field> = match o.kind {
        RepeatKind::Radial => vec![
            ("Instances", "count", o.count as f64, 2.0..=MAX_RADIAL as f64, "", "How many round the circle, the original included (2–64)"),
            ("Radius", "radius", o.radius, 0.0..=FAR, "px", "Distance from the shapes to the centre they turn about"),
        ],
        RepeatKind::Grid => vec![
            ("Columns", "cols", o.cols as f64, side.clone(), "", "Columns of copies (1–32)"),
            ("Rows", "rows", o.rows as f64, side, "", "Rows of copies (1–32); at most 256 copies in all"),
            ("Gap X", "gapX", o.gap_x, -FAR..=FAR, "px", "Space between columns (below 0 they overlap)"),
            ("Gap Y", "gapY", o.gap_y, -FAR..=FAR, "px", "Space between rows (below 0 they overlap)"),
        ],
        RepeatKind::Mirror => vec![
            ("Offset", "offset", o.offset, -FAR..=FAR, "px", "Distance from the shapes to the mirror line"),
            ("Angle", "angle", o.angle, -360.0..=360.0, "°", "Tilt of the mirror line from upright"),
        ],
    };
    for (label, key, mut v, range, unit, tip) in fields {
        let r = inline::inline_number(ui, label, &mut v, range, unit, 0).on_hover_text(tip);
        if r.changed() {
            // A drag is one undo step, and so is a typed number.
            set(app, json!({ key: v.round() }), r.dragged());
        }
        crate::vprops::seal(app, &r);
    }
    let chips = [
        ("Release", Act::Release, "Release: take the copies away; the shapes stay grouped"),
        ("Expand", Act::Expand, "Expand: the copies become plain shapes (no longer a live repeat)"),
    ];
    for (label, what, tip) in chips {
        if inline::chip(ui, label, false).on_hover_text(tip).clicked() {
            act(app, what, now);
        }
    }
}
