//! Select Shape's shape operations (spec 66 V3; happypaint
//! `paint-canvas.tsx` 5634-5905, `toolbar.tsx` 2405-2490): the Fill picker
//! and on-canvas gradient aiming, Pathfinder, Shape Builder, Offset Path
//! and Outline Stroke. Each is one undo step; the results are selected.

use crate::App;
use crate::ask::{Ask, AskFor};
use crate::vselect::{VDrag, VectorState, active_editable, commit, indices_of, with_ids};
use egui::{Color32, Modifiers, Pos2, Stroke, Ui, vec2};
use onepaint_engine::vector::gradient::{self, FillKind};
use onepaint_engine::vector::offset;
use onepaint_engine::vector::pathfinder::{self, DIVIDE_MAX, PathfinderOp, ShapeFace};
use onepaint_engine::vector::tree::{self, VectorNode};
use onepaint_engine::vector::{compound, edit, join, repeat, simplify};
use onepaint_engine::{Command, Session};
use onepaint_licence::features::Feature;
use onepaint_stroke::bezier::{Gradient, PathSpec, Pt, flatten_subpath};
use onepaint_stroke::corners::round_spec_corners;
use onepaint_ui_kit::{Tokens, icons};
use std::collections::HashSet;

/// Which end of a gradient a drag moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AimEnd {
    Start,
    End,
}

/// A new aim starts after this much pointer travel, screen px.
const AIM_SLOP: f32 = 3.0;
/// Offset Path's largest distance, px.
const OFFSET_MAX: f64 = 1000.0;

fn gradient_of(spec: &PathSpec) -> Option<&Gradient> {
    spec.fill.as_ref().and_then(|f| f.gradient.as_ref())
}

/// One shape is selected and it has a gradient fill.
pub fn can_aim(vs: &VectorState, session: &Session) -> bool {
    let specs = session.paths(session.active());
    vs.sel.len() == 1 && vs.sel.first().and_then(|&i| specs.get(i)).and_then(gradient_of).is_some()
}

/// Keep Shape Builder's pieces in step with the selection's geometry.
pub fn refresh_faces(vs: &mut VectorState, session: &Session) {
    if !vs.building {
        vs.faces = None;
        return;
    }
    let specs = session.paths(session.active());
    let picked: Vec<&PathSpec> = vs.sel.iter().filter_map(|&i| specs.get(i)).collect();
    let key = serde_json::to_string(&picked.iter().map(|s| (&s.subpaths, &s.effects, s.fill_rule)).collect::<Vec<_>>()).unwrap_or_default();
    if vs.faces.as_ref().is_some_and(|(k, _)| *k == key) {
        return;
    }
    let owned: Vec<PathSpec> = picked.into_iter().cloned().collect();
    vs.faces = Some((key, pathfinder::shape_faces(&owned).unwrap_or_default()));
}

fn faces(vs: &VectorState) -> &[ShapeFace] {
    vs.faces.as_ref().map_or(&[], |(_, f)| f.as_slice())
}

/// The piece under `d`: the last one holding it.
fn face_at(faces: &[ShapeFace], d: Pt) -> Option<usize> {
    faces.iter().rposition(|f| pathfinder::point_in_region(&f.region, d[0], d[1]))
}

fn dist(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// A press while aiming or building; `None` lets Select Shape have it.
pub fn press(vs: &mut VectorState, session: &Session, specs: &[PathSpec], d: Pt, p: Pos2, m: Modifiers, r: f64) -> Option<VDrag> {
    let _ = session;
    if vs.aiming {
        let &index = vs.sel.first()?;
        let g = gradient_of(specs.get(index)?)?;
        let (a, b) = gradient::gradient_handles(g);
        let base = specs.to_vec();
        let (end, fixed) = if dist(d, b) <= r {
            (Some(AimEnd::End), a)
        } else if dist(d, a) <= r {
            (Some(AimEnd::Start), b)
        } else {
            (None, d)
        };
        return Some(VDrag::Aim { index, base, end, fixed, press: p, live: false });
    }
    if vs.building {
        let picked = face_at(faces(vs), d).into_iter().collect();
        return Some(VDrag::Build { picked, remove: m.alt });
    }
    None
}

pub fn drag(vd: &mut VDrag, vs: &VectorState, session: &mut Session, d: Pt, p: Pos2, m: Modifiers) {
    let id = session.active().to_string();
    match vd {
        VDrag::Aim { index, base, end, fixed, press, live } => {
            if end.is_none() && !*live && p.distance(*press) < AIM_SLOP {
                return;
            }
            *live = true;
            let v = [d[0] - fixed[0], d[1] - fixed[1]];
            let v = if m.shift { gradient::snap_45(v) } else { v };
            let moving = [fixed[0] + v[0], fixed[1] + v[1]];
            let (start, stop) = if *end == Some(AimEnd::Start) { (moving, *fixed) } else { (*fixed, moving) };
            let Some(spec) = base.get(*index) else { return };
            let mut all = base.clone();
            all[*index] = gradient::aim_spec_gradient(spec, start, stop);
            commit(session, &id, all, true);
        }
        VDrag::Build { picked, .. } => {
            if let Some(k) = face_at(faces(vs), d)
                && !picked.contains(&k)
            {
                picked.push(k);
            }
        }
        _ => {}
    }
}

pub fn release(vd: VDrag, vs: &mut VectorState, session: &mut Session) {
    match vd {
        VDrag::Aim { live: true, .. } => {
            let _ = session.execute(Command::SealHistory);
        }
        // A click without a drag: off the handles it ends aiming.
        VDrag::Aim { end: None, .. } => vs.aiming = false,
        VDrag::Build { picked, remove } if !picked.is_empty() => build(vs, session, &picked, remove),
        _ => {}
    }
}

/// Shape Builder's release: merge (or delete) the picked pieces.
fn build(vs: &mut VectorState, session: &mut Session, picked: &[usize], remove: bool) {
    let id = session.active().to_string();
    let specs = session.paths(&id);
    let sel = vs.sel.clone();
    let chosen: Vec<PathSpec> = sel.iter().filter_map(|&i| specs.get(i).cloned()).collect();
    let (out, _) = pathfinder::build_shapes(&chosen, faces(vs), picked, remove);
    vs.faces = None;
    if out.is_empty() {
        let rest = specs.into_iter().enumerate().filter(|(i, _)| !sel.contains(i)).map(|(_, s)| s).collect();
        commit(session, &id, rest, false);
        vs.sel.clear();
        vs.building = false;
        return;
    }
    let (next, added) = repeat::replace_shapes(&specs, &sel, &out, true);
    if commit_select(session, vs, &id, next, &added) < 2 {
        vs.building = false;
    }
}

// ── Commands ────────────────────────────────────────────────────────────

/// The active vector layer, or a notice saying why there is none to edit.
pub(crate) fn editable_or_say(app: &mut App, now: f64) -> Option<String> {
    let id = active_editable(app);
    if id.is_none() && app.session.is_path_layer(app.session.active()) {
        app.notify("Layer is locked", now);
    }
    id
}

fn swatches(app: &App) -> ([f32; 3], [f32; 3]) {
    let (c, b) = (app.session.color(), app.canvas.options.background);
    ([c.r, c.g, c.b], [b.r, b.g, b.b])
}

/// The Fill picker: a new gradient runs foreground → background.
pub fn set_fill_kind(app: &mut App, kind: FillKind) {
    if matches!(kind, FillKind::Linear | FillKind::Radial) && !app.require(Feature::VectorGradients) {
        return;
    }
    let Some(id) = active_editable(app) else { return };
    let (from, to) = swatches(app);
    let sel = app.canvas.vector.sel.clone();
    let specs = app.session.paths(&id);
    let next: Vec<PathSpec> = specs
        .iter()
        .enumerate()
        .map(|(i, s)| if sel.contains(&i) { gradient::with_fill_kind(s, kind, from, to) } else { s.clone() })
        .collect();
    if next != specs {
        commit(&mut app.session, &id, next, false);
    }
    if matches!(kind, FillKind::None | FillKind::Solid) {
        app.canvas.vector.aiming = false;
    }
}

pub fn toggle_aim(app: &mut App, now: f64) {
    let vs = &mut app.canvas.vector;
    if vs.aiming {
        vs.aiming = false;
    } else if can_aim(vs, &app.session) {
        (vs.aiming, vs.building, vs.nodes) = (true, false, false);
    } else {
        app.notify("Select one shape with a gradient fill to aim it", now);
    }
}

pub fn toggle_builder(app: &mut App, now: f64) {
    if !app.canvas.vector.building && !app.require(Feature::VectorPathfinder) {
        return;
    }
    if app.canvas.vector.building {
        app.canvas.vector.building = false;
        return;
    }
    if app.canvas.vector.sel.len() < 2 {
        app.notify("Select two or more shapes (Shift+click) for Shape Builder", now);
        return;
    }
    if editable_or_say(app, now).is_none() {
        return;
    }
    if app.canvas.vector.sel.len() > DIVIDE_MAX {
        app.notify(format!("Shape Builder takes up to {DIVIDE_MAX} shapes at a time"), now);
        return;
    }
    let vs = &mut app.canvas.vector;
    (vs.building, vs.aiming, vs.nodes) = (true, false, false);
    vs.mode = Default::default();
}

/// Swap the selection for `added` (at the front, or the back for Minus
/// Front) and select the new shapes.
fn replace_selection(app: &mut App, id: &str, added: &[PathSpec], front: bool) {
    let specs = app.session.paths(id);
    let (next, fresh) = repeat::replace_shapes(&specs, &app.canvas.vector.sel, added, front);
    commit_and_select(app, id, next, fresh);
}

pub fn run_pathfinder(app: &mut App, op: PathfinderOp, now: f64) {
    if !app.require(Feature::VectorPathfinder) {
        return;
    }
    if app.canvas.vector.sel.len() < 2 {
        app.notify("Select two or more shapes (Shift+click) for Pathfinder", now);
        return;
    }
    let Some(id) = editable_or_say(app, now) else { return };
    let specs = app.session.paths(&id);
    let picked: Vec<PathSpec> = app.canvas.vector.sel.iter().filter_map(|&i| specs.get(i).cloned()).collect();
    let r = pathfinder::pathfinder(&picked, op);
    if r.too_many {
        app.notify(format!("Divide takes up to {DIVIDE_MAX} shapes at a time"), now);
        return;
    }
    if r.specs.is_empty() {
        let msg = if op == PathfinderOp::Intersect {
            "These shapes do not overlap — nothing to keep"
        } else {
            "Nothing would be left — nothing was changed"
        };
        app.notify(msg, now);
        return;
    }
    replace_selection(app, &id, &r.specs, op != PathfinderOp::Subtract);
}

/// Offset Path: a new shape `d` px outside each selected one (behind it),
/// or inside (in front of it); the originals stay.
pub fn offset_path(app: &mut App, d: f64, now: f64) {
    if app.canvas.vector.sel.is_empty() {
        app.notify("Select shapes to offset", now);
        return;
    }
    let Some(id) = editable_or_say(app, now) else { return };
    let specs = app.session.paths(&id);
    let sel = app.canvas.vector.sel.clone();
    let mut out = Vec::with_capacity(specs.len() + sel.len());
    let mut added = Vec::new();
    for (i, s) in specs.iter().enumerate() {
        let made = if sel.contains(&i) { offset::offset_spec(s, d) } else { None };
        if let Some(m) = made.clone().filter(|_| d > 0.0) {
            added.push(out.len());
            out.push(m);
        }
        out.push(s.clone());
        if let Some(m) = made.filter(|_| d < 0.0) {
            added.push(out.len());
            out.push(m);
        }
    }
    if added.is_empty() {
        app.notify(if d < 0.0 { "Nothing is left that far inside" } else { "Nothing to offset" }, now);
        return;
    }
    commit_and_select(app, &id, out, added);
}

/// Outline Stroke: each selected shape's stroke becomes a filled shape
/// (its fill, if any, stays as a shape of its own).
pub fn outline_stroke(app: &mut App, now: f64) {
    if !app.require(Feature::VectorPathOps) {
        return;
    }
    if app.canvas.vector.sel.is_empty() {
        app.notify("Select stroked shapes to outline", now);
        return;
    }
    let Some(id) = editable_or_say(app, now) else { return };
    let specs = app.session.paths(&id);
    let sel = app.canvas.vector.sel.clone();
    let (mut out, mut added, mut changed) = (Vec::new(), Vec::new(), false);
    for (i, s) in specs.iter().enumerate() {
        if !sel.contains(&i) {
            out.push(s.clone());
            continue;
        }
        let made = offset::outline_stroke_specs(s);
        if made.is_empty() {
            added.push(out.len());
            out.push(s.clone());
            continue;
        }
        changed = true;
        for m in made {
            added.push(out.len());
            out.push(m);
        }
    }
    if !changed {
        app.notify("No stroke to outline", now);
        return;
    }
    commit_and_select(app, &id, out, added);
}

fn commit_and_select(app: &mut App, id: &str, out: Vec<PathSpec>, added: Vec<usize>) {
    commit_select(&mut app.session, &mut app.canvas.vector, id, out, &added);
}

/// Commit `out` and select its `added` items, found again by id (a grouped
/// layer re-sorts its list into tree order).
fn commit_select(session: &mut Session, vs: &mut VectorState, id: &str, out: Vec<PathSpec>, added: &[usize]) -> usize {
    let out = with_ids(out);
    let ids: HashSet<String> = added.iter().filter_map(|&i| out.get(i).and_then(|s| s.id.clone())).collect();
    commit(session, id, out, false);
    let sel = indices_of(session, id, &ids);
    (vs.aiming, vs.nodes) = (false, false);
    let n = sel.len();
    vs.select(id, sel);
    n
}

/// A typed offset: finite, not 0, at most ±1000 px.
pub fn parse_offset(text: &str) -> Option<f64> {
    let d: f64 = text.trim().parse().ok()?;
    (d.is_finite() && d != 0.0 && d.abs() <= OFFSET_MAX).then_some(d)
}

pub fn ask_offset(app: &mut App) {
    if !app.require(Feature::VectorPathOps) {
        return;
    }
    let d = app.settings.offset_distance;
    let d = if d.is_finite() && d != 0.0 { d.clamp(-OFFSET_MAX, OFFSET_MAX) } else { 10.0 };
    app.ask = Some(Ask {
        title: "Offset Path".into(),
        message: Some(
            "Offset (px) — negative goes inside. A new shape, this far outside each selected shape (inside, if negative), with round corners. The originals stay."
                .into(),
        ),
        confirm: "Offset".into(),
        danger: false,
        text: Some(format!("{d}")),
        what: AskFor::OffsetPath,
    });
}

// ── Simplify, Round Corners, Join (happypaint v0.242.0) ────────────────

/// Simplify… and Round Corners… share one dialog: an amount in px,
/// remembered per command (happypaint `shape-ops-store.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Amount {
    Simplify,
    Round,
}

impl Amount {
    pub fn default_value(self) -> f64 {
        match self {
            Amount::Simplify => 1.0,
            Amount::Round => 10.0,
        }
    }

    pub fn range(self) -> (f64, f64) {
        match self {
            Amount::Simplify => (0.05, 50.0),
            Amount::Round => (0.1, 5000.0),
        }
    }

    /// A typed amount inside the command's range.
    pub fn parse(self, text: &str) -> Option<f64> {
        let v: f64 = text.trim().parse().ok()?;
        let (lo, hi) = self.range();
        (v.is_finite() && (lo..=hi).contains(&v)).then_some(v)
    }

    /// The remembered amount, or the default when it is out of range.
    pub fn remembered(self, s: &crate::settings::Settings) -> f64 {
        let v = match self {
            Amount::Simplify => s.simplify_precision,
            Amount::Round => s.round_radius,
        };
        let (lo, hi) = self.range();
        if v.is_finite() && (lo..=hi).contains(&v) { v } else { self.default_value() }
    }

    pub fn remember(self, s: &mut crate::settings::Settings, v: f64) {
        match self {
            Amount::Simplify => s.simplify_precision = v,
            Amount::Round => s.round_radius = v,
        }
    }

    pub fn run(self, app: &mut App, v: f64, now: f64) {
        match self {
            Amount::Simplify => simplify(app, v, now),
            Amount::Round => round_corners(app, v, now),
        }
    }
}

pub fn ask_amount(app: &mut App, cmd: Amount) {
    if !app.require(Feature::VectorPathOps) {
        return;
    }
    let (title, label, hint) = match cmd {
        Amount::Simplify => (
            "Simplify",
            "Precision (px) — how far the outline may move",
            "Fewer points, the same outline to within this distance. Corners stay sharp; a shape that cannot get simpler is left as it is.",
        ),
        Amount::Round => (
            "Round Corners",
            "Radius (px)",
            "Every corner of the selected shapes becomes an arc of this radius. Where a side is too short, its two corners meet in the middle.",
        ),
    };
    app.ask = Some(Ask {
        title: title.into(),
        message: Some(format!("{label}. {hint}")),
        confirm: "OK".into(),
        danger: false,
        text: Some(format!("{}", cmd.remembered(&app.settings))),
        what: AskFor::PathAmount(cmd),
    });
}

/// Replace the selected shapes that `f` changes, in place, as one undo step.
/// Returns how many changed.
fn map_selected(app: &mut App, id: &str, f: impl Fn(&PathSpec) -> Option<PathSpec>) -> usize {
    let specs = app.session.paths(id);
    let sel = app.canvas.vector.sel.clone();
    let mut changed = 0;
    let next: Vec<PathSpec> = specs
        .iter()
        .enumerate()
        .map(|(i, s)| match sel.contains(&i).then(|| f(s)).flatten() {
            Some(n) => {
                changed += 1;
                n
            }
            None => s.clone(),
        })
        .collect();
    if changed > 0 {
        commit_and_select(app, id, next, sel);
    }
    changed
}

/// Simplify: fewer anchors within `tolerance` px; reports the saving.
pub fn simplify(app: &mut App, tolerance: f64, now: f64) {
    if app.canvas.vector.sel.is_empty() {
        app.notify("Select shapes to simplify", now);
        return;
    }
    let Some(id) = editable_or_say(app, now) else { return };
    let specs = app.session.paths(&id);
    let (mut before, mut after) = (0, 0);
    for &i in &app.canvas.vector.sel {
        let Some(s) = specs.get(i) else { continue };
        before += simplify::anchor_count(s);
        after += simplify::simplify_spec(s, tolerance).as_ref().map_or_else(|| simplify::anchor_count(s), simplify::anchor_count);
    }
    if map_selected(app, &id, |s| simplify::simplify_spec(s, tolerance)) == 0 {
        app.notify("Already as simple as it gets at this precision", now);
        return;
    }
    app.notify(format!("Simplified: {before} → {after} points"), now);
}

/// Round Corners: every corner becomes an arc of `radius` px.
pub fn round_corners(app: &mut App, radius: f64, now: f64) {
    if app.canvas.vector.sel.is_empty() {
        app.notify("Select shapes to round", now);
        return;
    }
    let Some(id) = editable_or_say(app, now) else { return };
    if map_selected(app, &id, |s| round_spec_corners(s, radius)) == 0 {
        app.notify("No corners to round", now);
    }
}

/// Join: close one open path, or join two at their nearest ends.
pub fn join(app: &mut App, now: f64) {
    // Editing points with points picked: join those two ends (v0.243.0).
    if crate::vcut::join_points(app, now) {
        return;
    }
    let mut sel = app.canvas.vector.sel.clone();
    sel.sort_unstable();
    if sel.is_empty() || sel.len() > 2 {
        app.notify("Select one open path to close, or two to join", now);
        return;
    }
    let Some(id) = editable_or_say(app, now) else { return };
    let specs = app.session.paths(&id);
    let picked: Vec<&PathSpec> = sel.iter().filter_map(|&i| specs.get(i)).collect();
    let r = match picked.as_slice() {
        [one] => join::close_spec(one),
        [back, front] => join::join_specs(back, front),
        _ => return,
    };
    match r {
        Ok(spec) => replace_selection(app, &id, &[spec], true),
        Err(reason) => app.notify(reason, now),
    }
}

// ── Structure: groups, clipping masks, compound paths (V4) ──────────────

/// The isolated group, when the canvas is inside one.
pub fn scope(vs: &VectorState) -> Option<String> {
    vs.isolation.as_ref().map(|i| i.group.clone())
}

/// Edit the layer's tree inside the isolation scope (`mapScope`) for the
/// selected shapes; one undo step; the same shapes stay selected, grown to
/// whole items of the scope. `false` when `f` changes nothing.
fn tree_edit(app: &mut App, id: &str, f: impl FnOnce(&[VectorNode], &HashSet<String>) -> Option<Vec<VectorNode>>) -> bool {
    let specs = with_ids(app.session.paths(id));
    let ids: HashSet<String> = app.canvas.vector.sel.iter().filter_map(|&i| specs.get(i).and_then(|s| s.id.clone())).collect();
    let sc = scope(&app.canvas.vector);
    let t = edit::tree_of(app.session.vector_tree(id).as_deref(), &specs);
    let Some(next) = edit::map_scope(&t, sc.as_deref(), |items| f(items, &ids)) else { return false };
    let _ = app.session.execute(Command::SetPathObjects { id: id.to_string(), specs, tree: Some(next), live: false });
    let sel = indices_of(&app.session, id, &ids);
    let all = app.session.paths(id);
    let sel = edit::expand_to_units(app.session.vector_tree(id).as_deref(), &all, &sel, sc.as_deref());
    app.canvas.vector.select(id, sel);
    true
}

/// Ctrl/⌘+G and Ctrl/⌘+Shift+G, inside the isolation scope.
pub fn group(app: &mut App, ungroup: bool, now: f64) {
    if app.canvas.vector.sel.is_empty() {
        if !ungroup {
            app.notify("Select shapes to group", now);
        }
        return;
    }
    let Some(id) = editable_or_say(app, now) else { return };
    let n = app.canvas.vector.sel.len();
    if ungroup {
        if !tree_edit(app, &id, edit::ungroup_items) {
            app.notify("No group in the selection", now);
        }
        return;
    }
    let made = tree_edit(app, &id, |items, ids| {
        let name = format!("Group {}", edit::list_groups(Some(items)).len() + 1);
        edit::group_items(items, ids, tree::Group { name, ..Default::default() }).map(|r| r.0)
    });
    if made {
        app.notify(format!("Grouped {n} shape{}", if n == 1 { "" } else { "s" }), now);
    }
}

/// Ctrl/⌘+7: the topmost selected shape clips the rest.
pub fn make_clip(app: &mut App, now: f64) {
    if app.canvas.vector.sel.len() < 2 {
        app.notify("Select a shape on top and what it should clip", now);
        return;
    }
    let Some(id) = editable_or_say(app, now) else { return };
    let whole = edit::tree_of(app.session.vector_tree(&id).as_deref(), &app.session.paths(&id));
    let name = format!("Clip Group {}", edit::list_groups(Some(&whole)).len() + 1);
    if !tree_edit(app, &id, |items, ids| edit::make_clip_group(items, ids, &name).map(|r| r.0)) {
        app.notify("The topmost selected item must be a single shape (the clip path)", now);
    }
}

/// Ctrl/⌘+Alt+7: unwrap the clip groups in the selection.
pub fn release_clip(app: &mut App, now: f64) {
    let Some(id) = editable_or_say(app, now) else { return };
    if app.canvas.vector.sel.is_empty() || !tree_edit(app, &id, edit::release_clip_groups) {
        app.notify("No clipping mask in the selection", now);
    }
}

/// Ctrl/⌘+8: the selected shapes as one compound shape, where the
/// frontmost was.
pub fn make_compound_path(app: &mut App, now: f64) {
    if app.canvas.vector.sel.len() < 2 {
        app.notify("Select two or more shapes to make a compound path", now);
        return;
    }
    let Some(id) = editable_or_say(app, now) else { return };
    let specs = app.session.paths(&id);
    let picked: Vec<PathSpec> = app.canvas.vector.sel.iter().filter_map(|&i| specs.get(i).cloned()).collect();
    let Some(one) = compound::make_compound(&picked) else { return };
    replace_selection(app, &id, &[one], true);
}

/// Ctrl/⌘+Alt+Shift+8: each selected compound shape back into pieces.
pub fn release_compound_path(app: &mut App, now: f64) {
    let Some(id) = editable_or_say(app, now) else { return };
    let specs = app.session.paths(&id);
    let sel = app.canvas.vector.sel.clone();
    let mut out = Vec::with_capacity(specs.len());
    let mut changed = false;
    for (i, s) in specs.iter().enumerate() {
        match sel.contains(&i).then(|| compound::release_compound(s)).flatten() {
            Some(pieces) => {
                changed = true;
                out.extend(pieces);
            }
            None => out.push(s.clone()),
        }
    }
    if !changed {
        app.notify("No compound path in the selection", now);
        return;
    }
    commit(&mut app.session, &id, out, false);
    app.canvas.vector.sel.clear();
}

// ── The bar ─────────────────────────────────────────────────────────────

/// Fill on/off, the Fill kind, and Aim and Colours… for one
/// gradient-filled shape. Returns where Colours… was clicked, so the row
/// can open the stop editor under it.
pub fn fill_picker(app: &mut App, ui: &mut Ui) -> Option<egui::Rect> {
    use onepaint_ui_kit::inline::dropdown;
    let now = ui.input(|i| i.time);
    if icons::button(ui, "paint-bucket", 26.0, false, "Fill on / off for the selection (a new fill takes the Fill from swatch)").clicked() {
        crate::vselect::toggle_fill(app);
    }
    let specs = app.session.paths(app.session.active());
    let kind = app.canvas.vector.sel.first().and_then(|&i| specs.get(i)).map_or(FillKind::None, gradient::fill_kind_of);
    let kinds = [FillKind::None, FillKind::Solid, FillKind::Linear, FillKind::Radial];
    let at = kinds.iter().position(|k| *k == kind).unwrap_or(0);
    if let Some(i) = dropdown(ui, "Fill", &["Fill: None", "Fill: Solid", "Fill: Linear", "Fill: Radial"], at, false) {
        set_fill_kind(app, kinds[i]);
    }
    if app.canvas.vector.sel.len() == 1
        && matches!(kind, FillKind::Linear | FillKind::Radial)
        && icons::button(
            ui,
            "blend",
            26.0,
            app.canvas.vector.aiming,
            "Aim the gradient: drag on the canvas from where it starts to where it ends, or drag its ends (circle = start, square = end); Shift snaps to 45°; Esc or a click to finish",
        )
        .clicked()
    {
        toggle_aim(app, now);
    }
    let gradient = app.canvas.vector.sel.len() == 1 && matches!(kind, FillKind::Linear | FillKind::Radial);
    let r = gradient.then(|| {
        onepaint_ui_kit::inline::chip(ui, "Colours…", false).on_hover_text("Gradient colours — edit the stops, midpoints and presets")
    });
    r.filter(|r| r.clicked()).map(|r| r.rect)
}

/// Pathfinder (two or more shapes) and Path ▾ (groups, clipping masks,
/// compound paths, Offset Path…, Outline Stroke).
pub fn shape_ops(app: &mut App, ui: &mut Ui) {
    use onepaint_ui_kit::inline::menu_dropdown;
    let now = ui.input(|i| i.time);
    if app.canvas.vector.sel.len() > 1 {
        let names = ["Unite", "Minus Front", "Intersect", "Exclude", "Divide", "Shape Builder (Shift+M)"];
        let shown = if app.canvas.vector.building { "Shape Builder" } else { "Pathfinder" };
        match menu_dropdown(ui, shown, &names, None) {
            Some(5) => toggle_builder(app, now),
            Some(i) => {
                let ops =
                    [PathfinderOp::Union, PathfinderOp::Subtract, PathfinderOp::Intersect, PathfinderOp::Exclude, PathfinderOp::Divide];
                if let Some(&op) = ops.get(i) {
                    app.canvas.vector.building = false;
                    run_pathfinder(app, op, now);
                }
            }
            None => {}
        }
    }
    path_menu(app, ui);
}

/// Path ▾: every path operation.
pub fn path_menu(app: &mut App, ui: &mut Ui) {
    let now = ui.input(|i| i.time);
    let labels = path_items(app);
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    if let Some(k) = onepaint_ui_kit::inline::menu_dropdown(ui, "Path", &labels, None) {
        run_path_item(app, k, now);
    }
}

/// The task bar's More: the whole Path menu, then Arrange.
pub fn more_menu(app: &mut App, ui: &mut Ui, size: f32) {
    use edit::Arrange;
    let now = ui.input(|i| i.time);
    let mut labels = path_items(app);
    let n = labels.len();
    labels.extend(["Bring to front", "Bring forward", "Send backward", "Send to back"].map(String::from));
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let tip = "More — Simplify, Offset Path, Outline Stroke, Round Corners, arrange and more";
    match onepaint_ui_kit::inline::icon_menu(ui, "ellipsis", size, "More shape actions", tip, &labels) {
        Some(k) if k >= n => {
            let dirs = [Arrange::Front, Arrange::Forward, Arrange::Backward, Arrange::Back];
            if let Some(&d) = dirs.get(k - n) {
                crate::vselect::arrange(app, d);
            }
        }
        Some(k) => run_path_item(app, k, now),
        None => {}
    }
}

/// The Path menu's rows; [`run_path_item`] runs them by index.
fn path_items(app: &App) -> Vec<String> {
    let mut items: Vec<String> = [
        "Group (Ctrl+G)",
        "Ungroup (Ctrl+Shift+G)",
        "Make Clipping Mask (Ctrl+7)",
        "Release Clipping Mask (Ctrl+Alt+7)",
        "Make Compound Path (Ctrl+8)",
        "Release Compound Path (Ctrl+Alt+Shift+8)",
        "Offset Path…",
        "Outline Stroke",
        "Simplify…",
        "Round Corners…",
        "Join (Ctrl+Alt+J)",
        "Type on Path",
    ]
    .map(String::from)
    .to_vec();
    items.push(format!("Global Swatches… ({})", app.session.global_swatches().len()));
    items.push("Recolour Artwork…".into());
    items.push("Width (Shift+W)".into());
    items.push("Appearance…".into());
    items.push("Transform Each…".into());
    items.push("Transform Again (Ctrl+D)".into());
    items.push("Make Blend (Ctrl+Alt+B)".into());
    items.push("Release Blend (Ctrl+Alt+Shift+B)".into());
    items.push("Expand Blend".into());
    items.push("Expand Puppet Warp".into());
    items.extend(["Repeat: Radial", "Repeat: Grid", "Repeat: Mirror", "Release Repeat", "Expand Repeat"].map(String::from));
    items.extend(["New Art Brush", "New Scatter Brush", "New Pattern Brush"].map(String::from));
    let same = onepaint_engine::vector::select_same::SameKind::ALL;
    items.extend(same.iter().map(|k| format!("Select Same: {}", k.short())));
    items.extend(crate::symbols_ui::menu_items(app).into_iter().map(|(l, _)| l));
    items
}

fn run_path_item(app: &mut App, k: usize, now: f64) {
    use onepaint_engine::vector::repeat::RepeatKind;
    let same = onepaint_engine::vector::select_same::SameKind::ALL;
    match k {
        0 => group(app, false, now),
        1 => group(app, true, now),
        2 => make_clip(app, now),
        3 => release_clip(app, now),
        4 => make_compound_path(app, now),
        5 => release_compound_path(app, now),
        6 => ask_offset(app),
        7 => outline_stroke(app, now),
        8 => ask_amount(app, Amount::Simplify),
        9 => ask_amount(app, Amount::Round),
        10 => join(app, now),
        11 => crate::text_shapes::type_on_path(app, now),
        12 => crate::swatches_ui::open(app),
        13 => crate::recolor_ui::begin(app, now),
        14 => crate::vwidth::toggle(app, now),
        15 => crate::appearance_ui::open(app),
        16 => crate::each_ui::begin(app, now),
        17 => {
            crate::vagain::transform_again(app, now);
        }
        18 => crate::vblend::make(app, now),
        19 => crate::vblend::act(app, crate::vblend::Act::Release, now),
        20 => crate::vblend::act(app, crate::vblend::Act::Expand, now),
        21 => {
            crate::vpuppet::act(app, crate::vpuppet::Act::Expand, now);
        }
        22 => crate::vrepeat::make(app, RepeatKind::Radial, now),
        23 => crate::vrepeat::make(app, RepeatKind::Grid, now),
        24 => crate::vrepeat::make(app, RepeatKind::Mirror, now),
        25 => crate::vrepeat::act(app, crate::vrepeat::Act::Release, now),
        26 => crate::vrepeat::act(app, crate::vrepeat::Act::Expand, now),
        k @ 27..30 => crate::vart::make(app, onepaint_stroke::art_brush::ArtKind::ALL[k - 27], now),
        k if (30..30 + same.len()).contains(&k) => crate::vagain::select_same_as(app, same[k - 30], now),
        _ => {
            if let Some((_, a)) = crate::symbols_ui::menu_items(app).into_iter().nth(k - 30 - same.len()) {
                crate::symbols_ui::run(app, a, now);
            }
        }
    }
}

// ── Drawing ─────────────────────────────────────────────────────────────

fn outline(painter: &egui::Painter, spec: &PathSpec, scale: f64, stroke: Stroke, to: &impl Fn(Pt) -> Pos2) {
    for sub in &spec.subpaths {
        let mut pts: Vec<Pos2> = flatten_subpath(sub, 1.0 / scale.max(1e-3)).into_iter().map(to).collect();
        if sub.closed
            && let Some(f) = pts.first().copied()
        {
            pts.push(f);
        }
        painter.add(egui::Shape::line(pts, stroke));
    }
}

fn colour(c: [f32; 3]) -> Color32 {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgb(b(c[0]), b(c[1]), b(c[2]))
}

/// Fill rings (even-odd) with screen-space scanline spans: egui fills only
/// convex polygons, and pieces are not.
pub(crate) fn fill_rings(painter: &egui::Painter, rings: &[Vec<Pos2>], color: Color32) {
    let ys = rings.iter().flatten().map(|p| p.y);
    let (y0, y1) = ys.fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), y| (a.min(y), b.max(y)));
    if !y0.is_finite() || y1 - y0 > 4096.0 {
        return;
    }
    let mut y = y0.floor();
    let mut xs: Vec<f32> = Vec::new();
    while y < y1 {
        let cy = y + 0.5;
        xs.clear();
        for ring in rings {
            let n = ring.len();
            for i in 0..n {
                let (a, b) = (ring[i], ring[(i + 1) % n]);
                if (a.y > cy) != (b.y > cy) {
                    xs.push(a.x + (cy - a.y) / (b.y - a.y) * (b.x - a.x));
                }
            }
        }
        xs.sort_by(f32::total_cmp);
        for pair in xs.as_chunks::<2>().0 {
            painter.rect_filled(egui::Rect::from_min_max(egui::pos2(pair[0], y), egui::pos2(pair[1], y + 1.0)), 0.0, color);
        }
        y += 1.0;
    }
}

/// The aiming gadget, or Shape Builder's pieces.
pub fn overlay(ui: &Ui, vs: &VectorState, vd: &VDrag, specs: &[PathSpec], scale: f64, to: &impl Fn(Pt) -> Pos2) {
    let painter = ui.painter();
    let t = Tokens::get(ui.ctx());
    let edge = Stroke::new(1.5, t.accent);
    if vs.aiming {
        let Some(spec) = vs.sel.first().and_then(|&i| specs.get(i)) else { return };
        outline(painter, spec, scale, Stroke::new(1.0, t.accent), to);
        let Some(g) = gradient_of(spec) else { return };
        let (a, b) = gradient::gradient_handles(g);
        let (pa, pb) = (to(a), to(b));
        painter.line_segment([pa, pb], Stroke::new(3.0, Color32::from_black_alpha(128)));
        painter.line_segment([pa, pb], Stroke::new(1.0, Color32::WHITE));
        let first = g.stops.first().map_or(Color32::BLACK, |s| colour(s.color));
        let last = g.stops.last().map_or(Color32::WHITE, |s| colour(s.color));
        painter.circle(pa, 6.0, first, edge);
        painter.rect(egui::Rect::from_center_size(pb, vec2(11.0, 11.0)), 0.0, last, edge, egui::StrokeKind::Middle);
        return;
    }
    let all = faces(vs);
    let screen = |f: &ShapeFace| -> Vec<Vec<Pos2>> { f.region.iter().flatten().map(|r| r.iter().map(|&p| to(p)).collect()).collect() };
    for f in all {
        for mut ring in screen(f) {
            if let Some(&p) = ring.first() {
                ring.push(p);
            }
            painter.add(egui::Shape::dashed_line(&ring, Stroke::new(1.0, t.accent.gamma_multiply(0.9)), 3.0, 3.0));
        }
    }
    let alt = ui.input(|i| i.modifiers.alt);
    let (lit, remove): (Vec<usize>, bool) = match vd {
        VDrag::Build { picked, remove } => (picked.clone(), *remove),
        _ => (vs.hover.and_then(|h| face_at(all, h)).into_iter().collect(), alt),
    };
    let fill = if remove { t.danger.gamma_multiply(0.55) } else { t.accent.gamma_multiply(0.5) };
    for &k in &lit {
        let Some(f) = all.get(k) else { continue };
        let rings = screen(f);
        fill_rings(painter, &rings, fill);
        for mut ring in rings {
            if let Some(&p) = ring.first() {
                ring.push(p);
            }
            painter.add(egui::Shape::line(ring.clone(), Stroke::new(3.0, Color32::from_black_alpha(128))));
            painter.add(egui::Shape::line(ring, Stroke::new(1.5, Color32::WHITE)));
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn offsets_are_finite_non_zero_and_bounded() {
        assert_eq!(super::parse_offset(" -12.5 "), Some(-12.5));
        assert_eq!(super::parse_offset("0"), None);
        assert_eq!(super::parse_offset("1001"), None);
        assert_eq!(super::parse_offset("ten"), None);
    }
}
