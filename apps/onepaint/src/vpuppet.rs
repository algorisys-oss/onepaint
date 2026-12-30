//! Select Shape's Puppet Warp mode (happypaint v0.263.0; Illustrator's Puppet
//! Warp): pins on the selected shapes, dragged to bend them like rubber. The
//! bend is a live effect on each shape (`onepaint_stroke::puppet`); shapes
//! warped together share one set of pins.

use crate::App;
use crate::vdistort::{edit, map_selection};
use crate::vselect::{DRAG_SLOP, GRAB, VDrag, VectorState, commit};
use crate::vtools::{Mode, ToolDrag};
use egui::{Color32, Modifiers, Pos2, Stroke, Ui};
use onepaint_engine::vector::{repeat, select};
use onepaint_engine::{Command, Session};
use onepaint_stroke::bezier::{PathSpec, Pt};
use onepaint_stroke::corners::bake_corners;
use onepaint_stroke::effects::{with_puppet, without_puppet};
use onepaint_stroke::puppet::{MAX_PINS, Puppet, puppet_of, stored_puppet};
use onepaint_ui_kit::{Tokens, inline};

/// The pin clicked last, with the layer and selection it belongs to.
pub type PickedPin = (String, Vec<usize>, usize);

/// A press on a pin, or on the shape, where it makes one.
#[derive(Debug)]
pub struct PinDrag {
    pin: usize,
    start: Pt,
    press: Pos2,
    /// Where the pin was at the press, document px.
    from: Pt,
    /// The warp at the press, with the new pin; stored once it is dragged or
    /// let go, so a press that turns into a pinch leaves nothing.
    warp: Puppet,
    /// The warp as dragged.
    now: Puppet,
    base: Vec<PathSpec>,
    added: bool,
    live: bool,
}

/// The selected shapes that are warped (a blend's steps and a repeat's copies follow).
fn picked<'a>(vs: &VectorState, specs: &'a [PathSpec]) -> Vec<&'a PathSpec> {
    vs.sel.iter().filter_map(|&i| specs.get(i)).filter(|s| !repeat::is_made(s)).collect()
}

/// The warp all the selected shapes share: the same one, or one group's.
fn shared<'a>(vs: &VectorState, specs: &'a [PathSpec]) -> Option<&'a Puppet> {
    let sel = picked(vs, specs);
    let first = stored_puppet(sel.first()?)?;
    let same = |w: &Puppet| {
        (first.group.as_ref().is_some_and(|g| !g.is_empty()) && w.group == first.group)
            || (w.frame, &w.pins, w.stretch) == (first.frame, &first.pins, first.stretch)
    };
    sel.iter().all(|s| stored_puppet(s).is_some_and(same)).then_some(first)
}

fn picked_pin(vs: &VectorState, warp: &Puppet) -> Option<usize> {
    let (layer, sel, pin) = vs.pin.as_ref()?;
    (vs.layer() == Some(layer) && *sel == vs.sel && *pin < warp.pins.len()).then_some(*pin)
}

/// A press on a pin drags it (Alt takes it away); on a selected shape it puts
/// a pin there; anywhere else it selects as Select Shape does.
#[allow(clippy::too_many_arguments)]
pub fn press(
    vs: &mut VectorState,
    session: &mut Session,
    specs: &[PathSpec],
    pick: &[PathSpec],
    d: Pt,
    p: Pos2,
    m: Modifiers,
    scale: f64,
) -> Option<VDrag> {
    if vs.mode != Mode::Puppet || vs.nodes {
        return None;
    }
    let say = |s: String| Some(VDrag::Say(s));
    let slack = 6.0 / scale;
    let on_selection = || {
        vs.sel
            .iter()
            .filter_map(|&i| pick.get(i))
            .filter(|s| !repeat::is_copy(s))
            .any(|s| select::hit_test(std::slice::from_ref(s), d, slack).is_some())
    };
    if picked(vs, specs).is_empty() {
        let nothing = select::hit_test(pick, d, slack).is_none();
        return nothing.then(|| VDrag::Say("Puppet Warp: select shapes first, then click on them to add pins".into()));
    }
    let id = session.active().to_string();
    if !session.is_editable_vector_layer(&id) {
        return if on_selection() { say(crate::vtools::LOCKED.into()) } else { None };
    }
    let held = shared(vs, specs).cloned().unwrap_or_default();
    let reach = GRAB * if vs.touch { 2.0 } else { 1.25 } / scale;
    let far = held.at().into_iter().map(|q| (q[0] - d[0]).hypot(q[1] - d[1]));
    let near = far.enumerate().filter(|(_, r)| *r <= reach).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(k, _)| k);
    if let Some(k) = near.filter(|_| m.alt) {
        vs.pin = None;
        let less = held.without_pin(k);
        commit(session, &id, map_selection(vs, specs, |s| with_puppet(s, &less)), false);
        return Some(VDrag::Idle);
    }
    let (pin, mut warp) = match near {
        Some(k) => (k, held),
        None if !on_selection() => return None,
        None => match held.with_pin(d) {
            Some(more) => (more.pins.len() - 1, more),
            None => return say(format!("Puppet Warp: {MAX_PINS} pins at most")),
        },
    };
    if vs.sel.len() > 1 && warp.group.is_none() {
        warp.group = Some(onepaint_doc::new_id());
    }
    vs.pin = Some((id, vs.sel.clone(), pin));
    let from = warp.at()[pin];
    let (now, base) = (warp.clone(), specs.to_vec());
    Some(VDrag::Tool(ToolDrag::Puppet(Box::new(PinDrag {
        pin,
        start: d,
        press: p,
        from,
        warp,
        now,
        base,
        added: near.is_none(),
        live: false,
    }))))
}

pub fn drag(q: &mut PinDrag, vs: &VectorState, session: &mut Session, d: Pt, p: Pos2) {
    if !q.live && p.distance(q.press) < DRAG_SLOP {
        return;
    }
    q.live = true;
    q.now = q.warp.with_pin_at(q.pin, [q.from[0] + d[0] - q.start[0], q.from[1] + d[1] - q.start[1]]);
    let id = session.active().to_string();
    commit(session, &id, map_selection(vs, &q.base, |s| with_puppet(s, &q.now)), true);
}

/// A new pin stays even if it was not dragged; one undo step either way.
pub fn release(q: &PinDrag, vs: &VectorState, session: &mut Session) {
    if q.live {
        let _ = session.execute(Command::SealHistory);
    } else if q.added {
        let id = session.active().to_string();
        commit(session, &id, map_selection(vs, &q.base, |s| with_puppet(s, &q.warp)), false);
    }
}

/// A faint grid bent as the warp bends the shapes, and the pins, the picked
/// one filled. False when there are none, so the selection's box is drawn.
pub fn overlay(ui: &Ui, vs: &VectorState, vd: &VDrag, specs: &[PathSpec], to: &impl Fn(Pt) -> Pos2) -> bool {
    if vs.mode != Mode::Puppet || vs.nodes || !crate::tool_flyout::plain(vs) {
        return false;
    }
    let warp = match vd {
        VDrag::Tool(ToolDrag::Puppet(q)) => Some(&q.now),
        _ => shared(vs, specs),
    };
    let Some(warp) = warp.filter(|w| !w.pins.is_empty()) else { return false };
    let accent = Tokens::get(ui.ctx()).accent;
    let painter = ui.painter();
    let plain: Vec<PathSpec> = picked(vs, specs).into_iter().map(without_puppet).collect();
    for l in select::geometry_box(&plain).map(|b| warp.lines(b)).unwrap_or_default() {
        painter.add(egui::Shape::line(l.into_iter().map(to).collect(), Stroke::new(1.0, accent.gamma_multiply(0.35))));
    }
    let radius = if vs.touch { 7.0 } else { 5.0 };
    let on = picked_pin(vs, warp);
    for (k, p) in warp.at().into_iter().enumerate() {
        // The picked pin has a white ring too, so it shows on an accent-coloured fill.
        let (fill, ring, dot) = if on == Some(k) { (accent, Color32::WHITE, Color32::WHITE) } else { (Color32::WHITE, accent, accent) };
        if on == Some(k) {
            painter.circle_filled(to(p), radius + 2.0, accent);
        }
        painter.circle(to(p), radius, fill, Stroke::new(1.5, ring));
        painter.circle_filled(to(p), 1.5, dot);
    }
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Stretch,
    RemovePin,
    Reset,
    Remove,
    Expand,
}

/// A command on the selection's warp. False when it has none.
pub fn act(app: &mut App, what: Act, now: f64) -> bool {
    let vs = &app.canvas.vector;
    let id = app.session.active();
    let specs = if vs.layer() == Some(id) { app.session.paths(id) } else { Vec::new() };
    let Some(warp) = shared(vs, &specs).cloned() else {
        app.notify("Select a shape with a Puppet Warp first", now);
        return false;
    };
    let next = match what {
        Act::Stretch => Puppet { stretch: !warp.stretch, ..warp },
        Act::RemovePin => match picked_pin(vs, &warp) {
            Some(k) => warp.without_pin(k),
            None => return false,
        },
        Act::Reset => warp.reset(),
        Act::Remove => {
            edit(app, now, without_puppet);
            return true;
        }
        Act::Expand => {
            edit(app, now, |s| if puppet_of(s).is_some() { bake_corners(s).into_owned() } else { without_puppet(s) });
            return true;
        }
    };
    if what == Act::RemovePin {
        app.canvas.vector.pin = None;
    }
    edit(app, now, |s| with_puppet(s, &next));
    true
}

/// Delete with a pin picked takes the pin away, not the shapes.
pub fn delete(app: &mut App, now: f64) -> bool {
    let vs = &app.canvas.vector;
    let on = vs.mode == Mode::Puppet && !vs.nodes && crate::tool_flyout::plain(vs) && {
        let specs = app.session.paths(app.session.active());
        shared(vs, &specs).is_some_and(|w| picked_pin(vs, w).is_some())
    };
    on && act(app, Act::RemovePin, now)
}

/// Puppet Warp's options: the pin count, Stretch and the commands.
pub fn bar(app: &mut App, ui: &mut Ui) {
    let vs = &app.canvas.vector;
    let id = app.session.active();
    if vs.mode != Mode::Puppet || !crate::tool_flyout::plain(vs) || !app.session.is_path_layer(id) {
        return;
    }
    let specs = if vs.layer() == Some(id) { app.session.paths(id) } else { Vec::new() };
    let Some(warp) = shared(vs, &specs).filter(|w| !w.pins.is_empty()) else {
        ui.label("Puppet Warp: select shapes, then click on them to add pins");
        return;
    };
    let (n, stretch, pin) = (warp.pins.len(), warp.stretch, picked_pin(vs, warp).is_some());
    let now = ui.input(|i| i.time);
    ui.label(format!("{n} pin{}", if n == 1 { "" } else { "s" }));
    let chips = [
        ("Stretch", Act::Stretch, "Pins pulled apart stretch the shape. Off: it bends and keeps its size"),
        ("Remove pin", Act::RemovePin, "Take the picked pin away (Delete does too, or Alt+click any pin)"),
        ("Reset", Act::Reset, "Every pin back where it was put: the shape unbent, the pins kept"),
        ("Remove", Act::Remove, "Take the warp and its pins off the selected shapes"),
        ("Expand", Act::Expand, "Make the warped outline the shape's own points (no longer editable as a warp)"),
    ];
    for (label, what, tip) in chips {
        ui.add_enabled_ui(what != Act::RemovePin || pin, |ui| {
            if inline::chip(ui, label, what == Act::Stretch && stretch).on_hover_text(tip).clicked() {
                act(app, what, now);
            }
        });
    }
}
