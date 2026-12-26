//! The Shape tool's Connector (happypaint v0.254.0, v0.255.0): a drag from
//! one shape to another joins them with a line that follows both. Also
//! Alt-click glue points, and the selected connectors' controls.

use egui::{Color32, Stroke, Ui, vec2};
use onepaint_engine::path_ops::{LABEL_SIZE, LABEL_SIZE_MAX, LABEL_SIZE_MIN};
use onepaint_engine::vector::{connectors as cn, select};
use onepaint_engine::{Command, Session};
use onepaint_stroke::bezier::{PathAnchor, PathSpec, Subpath};
use onepaint_stroke::connector::{ConnectorEnd, ConnectorRoute, ConnectorSpec};
use onepaint_ui_kit::Tokens;
use onepaint_ui_kit::inline::{chip, dropdown, inline_number};

use crate::App;
use crate::vselect::{VDrag, VectorState, commit, pickable, with_ids};

type Pt = [f64; 2];

/// Screen px: how near an attach point an end snaps, the slack around a
/// shape's outline, and how near one an Alt-click adds a glue point.
const REACH: f64 = 12.0;
const SLACK: f64 = 6.0;
const GLUE: f64 = 8.0;
pub const RADIUS_MAX: f64 = 200.0;
pub const NEEDS_VECTOR: &str = "Connectors join shapes on a vector layer — pick one or add one (Layers ▸ New vector layer)";

/// What a new connector is made with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kind {
    pub route: ConnectorRoute,
    /// Elbow corners, document px (0 = square).
    pub radius: f64,
}

impl Default for Kind {
    fn default() -> Self {
        Self { route: ConnectorRoute::Elbow, radius: 0.0 }
    }
}

/// The shape a connector's end is over, and the attach point it is on
/// (`None`: the end is picked by where the other one is).
#[derive(Clone, Debug)]
pub struct Hit {
    index: usize,
    precise: Option<ConnectorEnd>,
}

/// A connector being dragged out.
#[derive(Debug)]
pub struct Draft {
    origin: Pt,
    from: Option<Hit>,
    to: Option<Hit>,
    /// The attach points in use, for the overlay.
    used: [Option<ConnectorEnd>; 2],
    base: Vec<PathSpec>,
    /// The shapes an end can join; the others are emptied.
    targets: Vec<PathSpec>,
    kind: Kind,
    scale: f64,
    /// A live edit was made; `has` a connector is showing now.
    live: bool,
    has: bool,
}

/// The layer's shapes with those no end can join emptied.
fn targets(session: &Session, id: &str, specs: &[PathSpec]) -> Vec<PathSpec> {
    let mut out = pickable(specs, session.vector_tree(id).as_deref());
    out.iter_mut().filter(|s| !cn::joinable(s)).for_each(|s| s.subpaths.clear());
    out
}

fn hit(targets: &[PathSpec], p: Pt, scale: f64, not: Option<usize>) -> Option<Hit> {
    // An attach point within reach wins: it is what the pointer aims at.
    let mut best = None;
    let mut reach = REACH / scale;
    for (i, s) in targets.iter().enumerate().filter(|(i, _)| Some(*i) != not) {
        if let Some(a) = cn::nearest_attach(s, p, reach) {
            reach = (a.p[0] - p[0]).hypot(a.p[1] - p[1]);
            best = Some(Hit { index: i, precise: Some(a.end(s.id.as_deref()?)) });
        }
    }
    best.or_else(|| {
        let i = select::hit_test(targets, p, SLACK / scale).filter(|i| Some(*i) != not)?;
        Some(Hit { index: i, precise: None })
    })
}

/// The topmost shape whose outline is under `p`, with a glue point there
/// added or taken away, and whether it was added.
fn glue_at(session: &Session, p: Pt, scale: f64) -> Option<(Vec<PathSpec>, bool)> {
    let id = session.active();
    let mut specs = session.paths(id);
    let targets = targets(session, id, &specs);
    let (i, next) = targets.iter().enumerate().rev().find_map(|(i, s)| Some((i, cn::toggle_glue(s, p, GLUE / scale)?)))?;
    let count = |s: &PathSpec| s.glue.as_ref().map_or(0, Vec::len);
    let added = count(&next) > count(&specs[i]);
    specs[i].glue = next.glue;
    Some((specs, added))
}

/// Does Alt at `p` toggle a glue point (so it must not pick a colour)?
pub fn alt_is_ours(session: &Session, p: Pt, scale: f64) -> bool {
    session.is_editable_vector_layer(session.active()) && glue_at(session, p, scale).is_some()
}

pub fn press(session: &mut Session, p: Pt, alt: bool, scale: f64, kind: Kind) -> VDrag {
    let id = session.active().to_string();
    if alt && let Some((specs, added)) = glue_at(session, p, scale) {
        commit(session, &id, specs, false);
        let msg = if added { "Glue point added — connector ends can attach there" } else { "Glue point removed" };
        return VDrag::Say(msg.into());
    }
    let base = with_ids(session.paths(&id));
    let targets = targets(session, &id, &base);
    let from = hit(&targets, p, scale, None);
    VDrag::Connector(Box::new(Draft { origin: p, from, to: None, used: [None, None], base, targets, kind, scale, live: false, has: false }))
}

impl Draft {
    /// The connector to `last`: each end on the attach point it is on, else
    /// on the closest pair of side middles, else free where the pointer is.
    fn spec(&mut self, last: Pt, vs: &VectorState) -> Option<PathSpec> {
        let far = (last[0] - self.origin[0]).hypot(last[1] - self.origin[1]) * self.scale >= 4.0;
        if self.from.is_none() && self.to.is_none() && !far {
            return None;
        }
        let shape = |h: &Option<Hit>| h.as_ref().map(|h| (&self.targets[h.index], self.targets[h.index].id.as_deref().unwrap_or("")));
        let (a, b) = (shape(&self.from), shape(&self.to));
        let mut from = self.from.as_ref().and_then(|h| h.precise.clone());
        let mut to = self.to.as_ref().and_then(|h| h.precise.clone());
        if let (Some(a), Some(b), None, None) = (a, b, &from, &to)
            && let Some([x, y]) = cn::closest_pair(a.0, a.1, b.0, b.1)
        {
            (from, to) = (Some(x), Some(y));
        }
        let at = |s: Option<(&PathSpec, &str)>, e: &Option<ConnectorEnd>, free: Pt| {
            s.zip(e.as_ref()).and_then(|(s, e)| cn::end_point(s.0, e.sub, e.seg, e.t)).map_or(free, |p| p.0)
        };
        if let (Some(a), None) = (a, &from) {
            from = cn::nearest_to(a.0, a.1, at(b, &to, last));
        }
        if let (Some(b), None) = (b, &to) {
            to = cn::nearest_to(b.0, b.1, at(a, &from, self.origin));
        }
        self.used = [from.clone(), to.clone()];
        let line = [self.origin, last].map(|p| PathAnchor::corner(p[0], p[1])).to_vec();
        let mut spec = vs.maker.as_ref()?.path_spec(Subpath { closed: false, anchors: line }, false);
        let Kind { route, radius } = self.kind;
        let radius = (route == ConnectorRoute::Elbow && radius > 0.0).then_some(radius);
        spec.connector = Some(ConnectorSpec { route, from, to, radius, ..Default::default() });
        Some(cn::route_connector(&spec, &self.base, self.base.len()).unwrap_or(spec))
    }
}

pub fn drag(d: &mut Draft, vs: &VectorState, session: &mut Session, p: Pt) {
    let id = session.active().to_string();
    d.to = hit(&d.targets, p, d.scale, d.from.as_ref().map(|f| f.index));
    match d.spec(p, vs) {
        Some(spec) => {
            (d.live, d.has) = (true, true);
            commit(session, &id, d.base.iter().cloned().chain([spec]).collect(), true);
        }
        None if d.has => {
            d.has = false;
            commit(session, &id, d.base.clone(), true);
        }
        None => {}
    }
}

pub fn release(d: &Draft, vs: &mut VectorState, session: &mut Session) {
    if d.live && !d.has {
        let _ = session.execute(Command::Undo);
    } else if d.live {
        let _ = session.execute(Command::SealHistory);
        let id = session.active().to_string();
        if let Some(i) = session.paths(&id).len().checked_sub(1) {
            vs.select(&id, vec![i]);
        }
    }
}

/// The attach points of the shapes the ends are over: diamonds, the one in
/// use filled, the user's own glue points amber.
pub fn overlay(ui: &Ui, d: &Draft, to: &impl Fn(Pt) -> egui::Pos2) {
    let t = Tokens::get(ui.ctx());
    for (h, used) in [&d.from, &d.to].into_iter().zip(&d.used) {
        let Some(h) = h else { continue };
        for a in cn::attach_points(&d.targets[h.index]) {
            let on = used.as_ref().is_some_and(|e| (e.sub, e.seg, e.t) == (a.at.sub, a.at.seg, a.at.t));
            let (c, r) = (to(a.p), if on { 6.0 } else { 4.5 });
            let fill = if on {
                t.accent
            } else if a.glue {
                t.warning
            } else {
                Color32::WHITE
            };
            let pts = vec![c - vec2(0.0, r), c + vec2(r, 0.0), c + vec2(0.0, r), c - vec2(r, 0.0)];
            ui.painter().add(egui::Shape::convex_polygon(pts, fill, Stroke::new(1.25, t.accent)));
        }
    }
}

const ROUTE_TIP: &str = "How the connector runs. Straight: one line. Elbow: across and down, square out of each shape and around the shapes in the way. Curved: one curve";

/// Route and corner radius; true when changed.
fn route_fields(ui: &mut Ui, kind: &mut Kind) -> bool {
    let was = *kind;
    let names = ConnectorRoute::ALL.map(ConnectorRoute::label);
    let at = ConnectorRoute::ALL.iter().position(|r| *r == kind.route).unwrap_or(1);
    let r = ui.scope(|ui| {
        if let Some(i) = dropdown(ui, "Route", &names, at, true) {
            kind.route = ConnectorRoute::ALL[i];
        }
    });
    r.response.on_hover_text(ROUTE_TIP);
    if kind.route == ConnectorRoute::Elbow {
        inline_number(ui, "Radius", &mut kind.radius, 0.0..=RADIUS_MAX, "px", 0)
            .on_hover_text("Corner radius of an elbow connector (0 = square corners)");
    }
    *kind != was
}

/// The Shape tool's options for new connectors.
pub fn options(ui: &mut Ui, kind: &mut Kind) {
    route_fields(ui, kind);
}

/// Change the selected connectors, as one undo step.
fn edit(app: &mut App, f: impl Fn(&mut ConnectorSpec)) {
    let Some(id) = crate::vselect::active_editable(app) else { return };
    let mut specs = app.session.paths(&id);
    for &i in &app.canvas.vector.sel {
        if let Some(c) = specs.get_mut(i).and_then(|s| s.connector.as_mut()) {
            f(c);
        }
    }
    commit(&mut app.session, &id, specs, false);
}

/// Select Shape's controls for the selected connectors: route, radius,
/// jumps, and the first one's label.
pub fn bar(app: &mut App, ui: &mut Ui) {
    let Some(id) = crate::vselect::active_editable(app) else { return };
    let specs = app.session.paths(&id);
    let first = app.canvas.vector.sel.iter().filter_map(|&i| specs.get(i)).find(|s| s.connector.is_some());
    let Some((cid, c)) = first.and_then(|s| Some((s.id.clone()?, s.connector.clone()?))) else { return };
    let mut kind = Kind { route: c.route, radius: c.radius.unwrap_or(0.0) };
    if route_fields(ui, &mut kind) {
        let radius = (kind.radius != c.radius.unwrap_or(0.0)).then_some(kind.radius);
        edit(app, |c| {
            c.route = kind.route;
            if let Some(r) = radius {
                c.radius = (r > 0.0).then_some(r);
            }
        });
    }
    if kind.route != ConnectorRoute::Curved
        && chip(ui, "Jumps", c.jumps)
            .on_hover_text("Line jumps: a small arc where the selected connectors cross a connector below them")
            .clicked()
    {
        edit(app, |x| x.jumps = !c.jumps);
    }
    label_fields(app, ui, &id, &cid, &c);
}

fn label_fields(app: &mut App, ui: &mut Ui, id: &str, cid: &str, c: &ConnectorSpec) {
    let set = |app: &mut App, text: String, size: f64| {
        let cmd = Command::SetConnectorLabel { id: id.into(), connector: cid.into(), text, size };
        if let Err(e) = app.session.execute(cmd) {
            app.canvas.notice = Some(e.to_string());
        }
        // The label's shape came or went: the connector may have moved in the list.
        let at = app.session.paths(id).iter().position(|s| s.id.as_deref() == Some(cid));
        app.canvas.vector.select(id, at.into_iter().collect());
    };
    let now = c.label.as_ref().map_or("", |l| l.text.as_str());
    let key = egui::Id::new(("connector-label", cid));
    let mut text = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_else(|| now.to_string());
    let name = ui.label(egui::RichText::new("Label").font(onepaint_ui_kit::theme::medium(12.0)));
    let r = ui
        .add(egui::TextEdit::singleline(&mut text).desired_width(110.0).char_limit(200).font(onepaint_ui_kit::theme::medium(12.0)))
        .labelled_by(name.id)
        .on_hover_text("The connector's label: Enter to set it, empty to remove it. Drag the label to slide it along the line");
    if r.changed() {
        ui.data_mut(|d| d.insert_temp(key, text.clone()));
    }
    if r.lost_focus() {
        ui.data_mut(|d| d.remove_temp::<String>(key));
        if text.trim() != now && !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            set(app, text, c.label.as_ref().map_or(LABEL_SIZE, |l| l.size));
            return;
        }
    }
    if let Some(l) = &c.label {
        let mut size = l.size;
        let r = inline_number(ui, "Size", &mut size, LABEL_SIZE_MIN..=LABEL_SIZE_MAX, "px", 0);
        if r.on_hover_text("Label size").changed() && size != l.size {
            set(app, l.text.clone(), size);
        }
    }
}
