//! Select Shape's Blend mode and commands (happypaint v0.262.0;
//! Illustrator's Object ▸ Blend): click one shape, then another, and
//! in-between shapes go from one to the other. The steps are made again from
//! the ends after every edit (`onepaint_vector::blend`).

use crate::App;
use crate::vselect::{VDrag, VectorState, active_editable, indices_of, with_ids};
use crate::vtools::Mode;
use egui::{Pos2, Stroke, Ui};
use onepaint_engine::Command;
use onepaint_engine::vector::blend::{self, BlendOp, Found, MAX_BLEND_STEPS, Spacing, SpineWalk};
use onepaint_engine::vector::{edit, select, tree::VectorNode};
use onepaint_stroke::bezier::{PathSpec, Pt};
use onepaint_ui_kit::{Tokens, inline};
use serde_json::{Value, json};

const HOW: &str = "Blend: click one shape, then the shape to blend it to";

/// The Blend tool's clicks.
#[derive(Debug, Default)]
pub struct Taps {
    /// The first shape clicked, waiting for the second: its layer and id.
    first: Option<(String, String)>,
    /// Both ends clicked: the layer and their indices, blended at the end of
    /// the frame.
    pair: Option<(String, [usize; 2])>,
}

/// A press with the Blend tool.
pub fn press(vs: &mut VectorState, specs: &[PathSpec], pick: &[PathSpec], d: Pt, scale: f64, editable: bool) -> VDrag {
    let say = |s: &str| VDrag::Say(s.into());
    if !editable {
        return say(crate::vtools::LOCKED);
    }
    let first = vs.blend.first.take();
    let Some(layer) = vs.layer().map(String::from) else { return VDrag::Idle };
    let reach = if vs.touch { 10.0 } else { 6.0 } / scale;
    let hit = select::hit_test(pick, d, reach).filter(|&i| !blend::is_step(&specs[i]));
    // Shapes on a layer without groups can lack an id until an edit.
    let ids = with_ids(specs.to_vec());
    let Some((hit, id)) = hit.and_then(|i| Some((i, ids[i].id.clone()?))) else { return say(HOW) };
    let before = first.filter(|(l, _)| *l == layer).and_then(|(_, f)| ids.iter().position(|s| s.id.as_ref() == Some(&f)));
    match before.filter(|&f| f != hit) {
        Some(f) => {
            vs.blend.pair = Some((layer, [f, hit]));
            VDrag::Idle
        }
        None => {
            vs.select(&layer, vec![hit]);
            vs.blend.first = Some((layer, id));
            say("Now click the shape to blend to")
        }
    }
}

/// Blend the two shapes just clicked.
pub fn finish(app: &mut App, now: f64) {
    let Some((layer, ends)) = app.canvas.vector.blend.pair.take() else { return };
    if app.session.active() == layer {
        app.canvas.vector.select(&layer, ends.to_vec());
        make(app, now);
    }
}

/// Do `op` on the active layer and select the blend's shapes. False when it
/// changes nothing.
fn run(app: &mut App, op: &BlendOp, live: bool) -> bool {
    let Some(id) = active_editable(app) else { return false };
    let specs = with_ids(app.session.paths(&id));
    let Some(b) = blend::run(app.session.vector_tree(&id).as_deref(), &specs, op) else { return false };
    let _ = app.session.execute(Command::SetPathObjects { id: id.clone(), specs: b.paths, tree: Some(b.tree), live });
    let all = edit::list_groups(app.session.vector_tree(&id).as_deref());
    let members = all.into_iter().find(|g| g.group.id == b.group).map(|g| g.ids).unwrap_or_default();
    let sel = indices_of(&app.session, &id, &members.into_iter().collect());
    app.canvas.vector.nodes = false;
    app.canvas.vector.select(&id, sel);
    true
}

/// The blend the selection is in.
fn selected(app: &App) -> Option<Found> {
    let (vs, id) = (&app.canvas.vector, app.session.active());
    if vs.layer() != Some(id) || vs.sel.is_empty() {
        return None;
    }
    let tree = app.session.vector_tree(id)?;
    blend::selected_blend(Some(&tree), &app.session.paths(id), &vs.sel)
}

fn locked(app: &mut App, now: f64) -> bool {
    let locked = active_editable(app).is_none();
    if locked {
        app.notify(crate::vtools::LOCKED, now);
    }
    locked
}

/// Ctrl/⌘+Alt+B: blend between the selected shapes.
pub fn make(app: &mut App, now: f64) {
    let vs = &app.canvas.vector;
    let op = BlendOp::Make { indices: vs.sel.clone(), scope: crate::vops::scope(vs), options: Value::Null };
    if vs.sel.len() < 2 {
        app.notify("Select two or more shapes to blend between them", now);
    } else if !locked(app, now) && !run(app, &op, false) {
        app.notify("Blend needs two or more single shapes (not groups or steps of another blend)", now);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Spine,
    Straight,
    Reverse,
    Release,
    Expand,
}

/// A command on the selected blend.
pub fn act(app: &mut App, what: Act, now: f64) {
    let Some(b) = selected(app) else {
        app.notify("Select a blend first", now);
        return;
    };
    if locked(app, now) {
        return;
    }
    let group = b.group.id.clone();
    let op = match what {
        Act::Spine => {
            let specs = app.session.paths(app.session.active());
            let outside = |&i: &usize| specs.get(i).and_then(|s| s.id.as_ref()).is_some_and(|id| !b.ids.contains(id));
            let Some(index) = app.canvas.vector.sel.iter().copied().find(outside) else {
                app.notify("Replace Spine: select the blend and the path its steps should follow", now);
                return;
            };
            BlendOp::Spine { group, index }
        }
        Act::Straight => BlendOp::Straight { group },
        Act::Reverse => BlendOp::Reverse { group },
        Act::Release => BlendOp::Release { group },
        Act::Expand => BlendOp::Expand { group },
    };
    let done = run(app, &op, false);
    match what {
        Act::Straight if !done => app.notify("The blend already runs in a straight line", now),
        Act::Release if done => app.notify("Blend released: the steps are gone, the ends stay grouped", now),
        Act::Expand if done => app.notify("Blend expanded: the steps are plain shapes now", now),
        _ => {}
    }
}

/// The selected blend's options; with the Blend tool and none selected, how
/// to make one.
pub fn bar(app: &mut App, ui: &mut Ui) {
    let vs = &app.canvas.vector;
    if matches!(vs.mode, Mode::Distort | Mode::Puppet) || !crate::tool_flyout::plain(vs) || !app.session.is_path_layer(app.session.active())
    {
        return;
    }
    let Some(b) = selected(app) else {
        if vs.mode == Mode::Blend {
            ui.label(HOW);
        }
        return;
    };
    let now = ui.input(|i| i.time);
    let o = &b.options;
    let set = |app: &mut App, patch: Value, live: bool| {
        run(app, &BlendOp::Options { group: b.group.id.clone(), patch }, live);
    };
    let kinds = [Spacing::Steps, Spacing::Distance, Spacing::Smooth];
    let at = kinds.iter().position(|k| *k == o.spacing).unwrap_or(0);
    if let Some(i) = inline::dropdown(ui, "Blend spacing", &["Specified steps", "Specified distance", "Smooth colour"], at, false) {
        set(app, json!({ "spacing": kinds[i] }), false);
    }
    let number = match o.spacing {
        Spacing::Steps => {
            Some(("Steps", "steps", o.steps as f64, 1.0..=MAX_BLEND_STEPS as f64, "", "Steps between each pair of ends (1–256)"))
        }
        Spacing::Distance => Some(("Every", "distance", o.distance, 1.0..=10_000.0, "px", "Distance between step centres")),
        Spacing::Smooth => None,
    };
    if let Some((label, key, mut v, range, unit, tip)) = number {
        let r = inline::inline_number(ui, label, &mut v, range, unit, 0).on_hover_text(tip);
        if r.changed() {
            // A drag is one undo step, and so is a typed number.
            set(app, json!({ key: v.round() }), r.dragged());
        }
        crate::vprops::seal(app, &r);
    }
    let turns = ["Align to page", "Align to path"];
    if let Some(i) = inline::dropdown(ui, "Blend orientation", &turns, usize::from(o.along_path), false) {
        set(app, json!({ "orient": (i == 1).then_some("path") }), false);
    }
    let chips = [
        ("Spine", Act::Spine, "Replace Spine: select the blend and a path; the steps follow that path"),
        ("Straight", Act::Straight, "The steps go in a straight line again (the spine path is removed)"),
        ("Reverse", Act::Reverse, "Reverse front to back: the ends swap stacking order"),
        ("Release", Act::Release, "Release (Ctrl+Alt+Shift+B): take the steps away; the ends stay"),
        ("Expand", Act::Expand, "Expand: the steps become plain shapes (no longer a live blend)"),
    ];
    for (label, what, tip) in chips {
        if (what != Act::Straight || o.spine.is_some()) && inline::chip(ui, label, false).on_hover_text(tip).clicked() {
            act(app, what, now);
        }
    }
}

/// The path the selected blend's steps follow, dashed: its spine, or the
/// line through its ends' centres.
pub fn overlay(ui: &Ui, vs: &VectorState, tree: Option<&[VectorNode]>, specs: &[PathSpec], to: &impl Fn(Pt) -> Pos2) {
    let Some(b) = blend::selected_blend(tree, specs, &vs.sel).filter(|b| b.ends.len() > 1) else { return };
    let line: Vec<Pos2> = match b.spine.as_ref().and_then(SpineWalk::new) {
        Some(w) => (0..=64).map(|k| to(w.at(f64::from(k) / 64.0))).collect(),
        None => {
            let middle = |e: &PathSpec| select::geometry_box([e]).map(|b| to([b[0] + b[2] / 2.0, b[1] + b[3] / 2.0]));
            b.ends.iter().filter_map(middle).collect()
        }
    };
    ui.painter().add(egui::Shape::dashed_line(&line, Stroke::new(1.0, Tokens::get(ui.ctx()).accent), 5.0, 4.0));
}
