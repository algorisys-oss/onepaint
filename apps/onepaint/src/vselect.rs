//! Select Shape (spec 66 V2, happypaint `vselect`): pick, marquee, move,
//! Alt-copy, scale and rotate the shapes of a vector layer, edit one
//! shape's points, delete, duplicate, arrange, copy and paste. Also the
//! Shape tool on a vector layer, which adds an editable shape.
//!
//! The selection is UI state, as in happypaint: never saved, cleared when
//! the layer or tool changes, kept (and trimmed) across undo. Every gesture
//! is one undo step: live frames coalesce and the release seals them.

use crate::App;
use egui::{Color32, Modifiers, Pos2, Stroke, Ui, vec2};
use onepaint_engine::vector::points::{self, AnchorRef};
use onepaint_engine::vector::transform_again::{AgainStep, is_identity_map};
use onepaint_engine::vector::{edit, select, style, tree};
use onepaint_engine::{Command, Session, Tool};
use onepaint_stroke::bezier::{Affine, PathSpec, affine, flatten_subpath};
use onepaint_ui_kit::Tokens;
use std::collections::HashSet;

type Pt = [f64; 2];

/// Screen px: hit slack around an outline, handle and point grab radius,
/// the rotate knob's distance above the box, a drag's start threshold,
/// double-click distance (happypaint paint-canvas.tsx).
const SLACK: f64 = 6.0;
const GRAB: f64 = 8.0;
const KNOB: f64 = 26.0;
const DRAG_SLOP: f32 = 3.0;
const DOUBLE_PX: f32 = 8.0;
const DOUBLE_S: f64 = 0.4;
/// Duplicate and paste offset, doc px.
const STEP: f64 = 10.0;

/// Copied shapes: a cut pastes back in place first, a copy 10 px along.
#[derive(Clone, Debug, Default)]
pub struct ShapeClip {
    pub specs: Vec<PathSpec>,
    pub pastes: u32,
}

/// Working inside one group (isolation mode, happypaint v0.238.0): clicks
/// pick its own items one by one.
#[derive(Clone, Debug, PartialEq)]
pub struct Isolation {
    /// The group worked in; empty when editing a symbol copy.
    pub group: String,
    pub name: String,
    /// Editing one symbol copy: every copy updates when you leave.
    pub symbol: Option<SymbolEdit>,
}

/// A symbol copy being edited, and its parts as they were when it began.
#[derive(Clone, Debug, PartialEq)]
pub struct SymbolEdit {
    pub layer: String,
    pub id: String,
    pub instance: String,
    pub before: String,
}

impl Isolation {
    /// Is shape `index` inside (the group, or the symbol copy)?
    pub fn holds(&self, specs: &[PathSpec], tree: Option<&[tree::VectorNode]>, index: usize) -> bool {
        let Some(s) = specs.get(index) else { return false };
        match &self.symbol {
            Some(e) => s.symbol.as_ref().is_some_and(|l| l.id == e.id && l.instance == e.instance),
            None => s.id.as_deref().is_some_and(|sid| edit::in_scope(tree, sid, &self.group)),
        }
    }
}

/// The selection and the vector style.
#[derive(Default)]
pub struct VectorState {
    /// The style for new shapes and the bar (kept in settings).
    pub style: style::VectorStyle,
    layer: Option<String>,
    /// Indices into the layer's shapes, sorted.
    pub sel: Vec<usize>,
    /// Editing the one selected shape's points.
    pub nodes: bool,
    /// The points picked while editing points (happypaint v0.243.0):
    /// click, Shift+click or a box. Cleared when point editing ends.
    pub anchors: Vec<AnchorRef>,
    /// Cut mode (C): a click cuts an outline, a drag cuts shapes apart.
    pub cutting: bool,
    /// Width mode (Shift+W): a drag on a plain stroke shapes its width.
    pub widthing: bool,
    last_click: Option<(f64, Pos2, usize)>,
    pub clip: Option<ShapeClip>,
    /// The shape clipboard was written after the pixel one.
    pub shapes_last: bool,
    seen: Option<(String, Tool)>,
    /// What the Shape tool's drag on a vector layer makes.
    pub maker: Option<NewShapeStyle>,
    /// Aiming the one selected shape's gradient on the canvas.
    pub aiming: bool,
    /// Inside a group or a symbol copy (double-click one; Esc leaves).
    pub isolation: Option<Isolation>,
    /// A symbol copy just left: the app redefines the symbol from it.
    pub pending_redefine: Option<SymbolEdit>,
    /// Smart guides are on (View ▸ Smart guides).
    pub smart: bool,
    /// This drag snaps (smart guides on, Ctrl/⌘ not held).
    pub snap_on: bool,
    /// The view scale at the press (the snap distance is in screen px).
    pub snap_scale: f64,
    /// What this drag snaps to, built on its first move.
    pub targets: Option<crate::vsnap::Targets>,
    /// What the last snap lined up with, drawn while dragging.
    pub hint: onepaint_engine::vector::snap::SnapHint,
    /// Shape Builder is on for the selection.
    pub building: bool,
    /// The pointer over the canvas, doc px (Shape Builder's hover).
    pub hover: Option<Pt>,
    /// Shape Builder's pieces, keyed by the selection's geometry.
    pub(crate) faces: Option<(String, Vec<onepaint_engine::vector::pathfinder::ShapeFace>)>,
    /// Transform Again (Ctrl+D, happypaint v0.252.11): the last transform
    /// of the selection.
    pub again: Option<AgainStep>,
    /// The map the move, scale or turn under way shows now.
    drag_map: Option<Affine>,
    /// The pen's pressure at the latest pointer move (0.5 for a mouse).
    pub pen_pressure: f64,
}

impl VectorState {
    /// The layer the selection is on.
    pub fn layer(&self) -> Option<&str> {
        self.layer.as_deref()
    }

    /// Drop the selection when the layer or tool changed; trim indices
    /// past the end (after an undo).
    pub fn sync(&mut self, session: &Session) {
        let now = (session.active().to_string(), session.tool());
        if self.seen.as_ref() != Some(&now) {
            self.seen = Some(now);
            self.clear();
        }
        let n = session.paths(session.active()).len();
        if self.layer.as_deref() != Some(session.active()) {
            self.sel.clear();
        }
        self.sel.retain(|&i| i < n);
        if self.sel.len() != 1 {
            self.nodes = false;
        }
        if !self.nodes {
            self.anchors.clear();
        } else if let Some(spec) = self.sel.first().and_then(|&i| session.paths(session.active()).get(i).cloned()) {
            // An undo can take picked points away.
            self.anchors.retain(|r| spec.subpaths.get(r.sub).is_some_and(|s| r.anchor < s.anchors.len()));
        }
        if self.aiming && !crate::vops::can_aim(self, session) {
            self.aiming = false;
        }
        if self.sel.len() < 2 {
            self.building = false;
        }
        // An undo can take the isolated group away.
        if let Some(iso) = &self.isolation
            && iso.symbol.is_none()
            && edit::list_groups(session.vector_tree(session.active()).as_deref()).iter().all(|g| g.group.id != iso.group)
        {
            self.isolation = None;
        }
        crate::vops::refresh_faces(self, session);
    }

    /// The layer the selection belongs to (the debug scene sets it).
    pub fn set_layer(&mut self, id: &str) {
        self.layer = Some(id.to_string());
    }

    pub fn clear(&mut self) {
        self.sel.clear();
        self.nodes = false;
        self.anchors.clear();
        self.cutting = false;
        self.widthing = false;
        self.layer = None;
        self.aiming = false;
        self.building = false;
        self.leave_isolation();
    }

    /// Leave isolation; a symbol copy's edit goes to `pending_redefine`.
    pub fn leave_isolation(&mut self) {
        if let Some(e) = self.isolation.take().and_then(|i| i.symbol) {
            self.pending_redefine = Some(e);
        }
    }

    pub(crate) fn select(&mut self, layer: &str, mut sel: Vec<usize>) {
        sel.sort_unstable();
        sel.dedup();
        self.layer = Some(layer.to_string());
        self.sel = sel;
    }
}

/// A Select Shape (or vector Shape tool) drag in progress.
#[derive(Debug, Default)]
pub enum VDrag {
    #[default]
    Idle,
    Marquee {
        start: Pt,
        end: Pt,
        before: Vec<usize>,
        shift: bool,
    },
    Move {
        grab: Pt,
        base: Vec<PathSpec>,
        press: Pos2,
        live: bool,
        copy: bool,
        hit: usize,
    },
    Scale {
        handle: select::Handle,
        base: Vec<PathSpec>,
        bx: select::Box2,
    },
    Rotate {
        start: Pt,
        base: Vec<PathSpec>,
        bx: select::Box2,
        /// The angle swept so far, radians.
        angle: f64,
    },
    Node {
        hit: select::NodeHit,
        index: usize,
        base: Vec<PathSpec>,
        /// Several picked points moving together.
        refs: Option<Vec<AnchorRef>>,
        moved: bool,
    },
    /// A box dragged round points while editing them.
    AnchorBox {
        index: usize,
        from: Pt,
        to: Pt,
        base: Vec<AnchorRef>,
        shift: bool,
        moved: bool,
    },
    /// Cut mode: a click is Scissors, a drag the Knife (Alt: straight).
    Cut {
        pts: Vec<Pt>,
        down: Pos2,
        far: bool,
        straight: bool,
    },
    /// Aiming a gradient: one end follows the pointer, `fixed` stays.
    Aim {
        index: usize,
        base: Vec<PathSpec>,
        /// Which end moves; `None` for a new aim from the press point.
        end: Option<crate::vops::AimEnd>,
        fixed: Pt,
        press: Pos2,
        live: bool,
    },
    /// Shape Builder: the pieces dragged across so far.
    Build {
        picked: Vec<usize>,
        remove: bool,
    },
    /// Width mode: one width point of shape `index`, at `t` along it;
    /// `on` is where it sits on the path.
    Width {
        index: usize,
        base: Box<PathSpec>,
        t: f64,
        on: Pt,
        live: bool,
    },
    /// Nothing to drag: release shows this notice.
    Say(String),
    /// The Shape tool's Pencil on a vector layer: the raw stroke shows while
    /// drawing; release fits it (`smooth` screen px at `scale`).
    Pencil {
        pts: Vec<Pt>,
        /// Pen pressure at each of `pts` (0.5 for a mouse).
        press: Vec<f64>,
        /// The Pressure toggle.
        pressure: bool,
        /// The Blob Brush: what it paints.
        blob: Option<onepaint_engine::vector::blob_brush::BlobPaint>,
        base: Vec<PathSpec>,
        scale: f64,
        smooth: f64,
        live: bool,
    },
    /// The Shape tool's Connector.
    Connector(Box<crate::connector_ui::Draft>),
    /// The Shape tool on a vector layer: the shape follows the drag.
    NewShape {
        start: Pt,
        base: Vec<PathSpec>,
        /// A live edit was made; `has` a shape is showing now.
        live: bool,
        has: bool,
    },
}

/// Shapes the canvas may pick: hidden ones, locked ones and those in a
/// locked or hidden group are emptied, so a click falls through them.
pub(crate) fn pickable(specs: &[PathSpec], t: Option<&[tree::VectorNode]>) -> Vec<PathSpec> {
    let locked = edit::locked_shape_ids(t);
    let hidden = tree::clip_info(t).map(|c| c.hidden_ids).unwrap_or_default();
    specs
        .iter()
        .map(|s| {
            let id = s.id.as_deref().unwrap_or("");
            if s.hidden || s.locked || locked.contains(id) || hidden.contains(id) {
                PathSpec { subpaths: Vec::new(), ..s.clone() }
            } else {
                s.clone()
            }
        })
        .collect()
}

pub(crate) fn commit(session: &mut Session, id: &str, specs: Vec<PathSpec>, live: bool) {
    let _ = session.execute(Command::SetPathObjects { id: id.to_string(), specs, tree: None, live });
}

/// Give new shapes their ids before they go in, so they can be found again
/// after the layer re-sorts its list into tree order.
pub(crate) fn with_ids(mut specs: Vec<PathSpec>) -> Vec<PathSpec> {
    tree::ensure_shape_ids(&mut specs);
    specs
}

pub(crate) fn indices_of(session: &Session, id: &str, ids: &HashSet<String>) -> Vec<usize> {
    session.paths(id).iter().enumerate().filter(|(_, p)| p.id.as_ref().is_some_and(|i| ids.contains(i))).map(|(i, _)| i).collect()
}

/// `specs` with the selected ones mapped by `m`.
fn map_selected(specs: &[PathSpec], sel: &[usize], m: &Affine) -> Vec<PathSpec> {
    specs.iter().enumerate().map(|(i, s)| if sel.contains(&i) { affine(s, m) } else { s.clone() }).collect()
}

fn translate(dx: f64, dy: f64) -> Affine {
    Affine { e: dx, f: dy, ..Default::default() }
}

/// Does Alt at `d` mean something to Select Shape (so the Alt eyedropper
/// must leave it alone)? On a handle it scales from the centre, on a shape
/// it duplicates; while editing points it converts and adds them; in Cut
/// mode it cuts straight, in Width mode it removes a point, in Shape
/// Builder it removes a piece (happypaint paint-canvas.tsx's Alt-pick test).
pub fn alt_is_ours(vs: &VectorState, session: &Session, d: Pt, scale: f64) -> bool {
    let id = session.active();
    if !session.is_path_layer(id) {
        return false;
    }
    let on_layer = vs.layer.as_deref() == Some(id);
    if on_layer && (vs.widthing || vs.cutting || vs.nodes || vs.aiming || vs.building) {
        return true;
    }
    let specs = session.paths(id);
    let scale = scale.max(1e-6);
    if on_layer
        && let Some(bx) = select::geometry_box(vs.sel.iter().filter_map(|&i| specs.get(i)))
        && select::handle_at(bx, d, GRAB / scale, KNOB / scale).is_some()
    {
        return true;
    }
    let t = session.vector_tree(id);
    select::hit_test(&pickable(&specs, t.as_deref()), d, SLACK / scale).is_some()
}

pub fn press(vs: &mut VectorState, session: &mut Session, d: Pt, p: Pos2, m: Modifiers, scale: f64) -> VDrag {
    let id = session.active().to_string();
    if !session.is_path_layer(&id) {
        vs.clear();
        return VDrag::Idle;
    }
    if vs.layer.as_deref() != Some(id.as_str()) {
        vs.clear();
        vs.layer = Some(id.clone());
    }
    vs.snap_on = vs.smart && !m.command;
    vs.snap_scale = scale;
    vs.targets = None;
    vs.hint = Default::default();
    let specs = session.paths(&id);
    let t = session.vector_tree(&id);
    let editable = session.is_editable_vector_layer(&id);
    let r = GRAB / scale;
    if editable && let Some(vd) = crate::vops::press(vs, session, &specs, d, p, m, r) {
        return vd;
    }
    if vs.widthing {
        return crate::vwidth::press(vs, session, &specs, d, m.alt, r);
    }
    if vs.cutting {
        return if editable { VDrag::Cut { pts: vec![d], down: p, far: false, straight: m.alt } } else { VDrag::Idle };
    }
    // Point editing: the one selected shape's points and outline.
    if vs.nodes
        && editable
        && let Some(&index) = vs.sel.first()
        && let Some(spec) = specs.get(index)
    {
        if let Some(hit) = select::node_at(spec, d, r) {
            let anchor = hit.target == select::NodeTarget::Anchor;
            let me = AnchorRef { sub: hit.sub, anchor: hit.anchor };
            if m.command && anchor {
                if let Some(next) = select::delete_node(spec, hit.sub, hit.anchor) {
                    let mut all = specs.clone();
                    all[index] = next;
                    commit(session, &id, all, false);
                    vs.anchors.clear(); // the indexes moved
                }
                return VDrag::Idle;
            }
            // Shift+click adds or drops a point.
            if anchor && m.shift {
                vs.anchors = points::next_anchor_selection(&vs.anchors, &[me], true);
                return VDrag::Idle;
            }
            if m.alt && anchor {
                let mut all = specs.clone();
                all[index] = select::convert_node(spec, hit.sub, hit.anchor);
                commit(session, &id, all, false);
                return VDrag::Idle;
            }
            // A press on an unpicked point picks just it; dragging a
            // picked one moves every picked point.
            let mut refs = None;
            if anchor {
                if !vs.anchors.contains(&me) {
                    vs.anchors = vec![me];
                } else if vs.anchors.len() > 1 {
                    refs = Some(vs.anchors.clone());
                }
            }
            return VDrag::Node { hit, index, base: specs, refs, moved: false };
        }
        if m.alt
            && let Some(next) = select::insert_node(spec, d, r)
        {
            let mut all = specs.clone();
            all[index] = next;
            commit(session, &id, all, false);
            vs.anchors.clear();
            return VDrag::Idle;
        }
        // Off every shape: a drag boxes points; a click ends point editing.
        let pick = pickable(&specs, t.as_deref());
        if select::hit_test(&pick, d, SLACK / scale).is_none() {
            return VDrag::AnchorBox { index, from: d, to: d, base: vs.anchors.clone(), shift: m.shift, moved: false };
        }
    }
    // The selection's handles.
    if !vs.nodes
        && editable
        && let Some(bx) = select::geometry_box(vs.sel.iter().filter_map(|&i| specs.get(i)))
        && let Some(handle) = select::handle_at(bx, d, r, KNOB / scale)
    {
        return match handle {
            select::Handle::Rot => VDrag::Rotate { start: d, base: specs, bx, angle: 0.0 },
            _ => VDrag::Scale { handle, base: specs, bx },
        };
    }
    let pick = pickable(&specs, t.as_deref());
    let hit = select::hit_test(&pick, d, SLACK / scale);
    if vs.nodes && hit != vs.sel.first().copied() {
        vs.nodes = false;
    }
    // A click on a shape outside the isolated group (or symbol copy)
    // leaves it.
    if let (Some(iso), Some(h)) = (&vs.isolation, hit)
        && !iso.holds(&specs, t.as_deref(), h)
    {
        vs.leave_isolation();
        vs.sel.clear();
    }
    let in_copy = vs.isolation.as_ref().is_some_and(|i| i.symbol.is_some());
    let sc = crate::vops::scope(vs);
    let Some(hit) = hit else {
        if !m.shift {
            vs.sel.clear();
        }
        return VDrag::Marquee { start: d, end: d, before: vs.sel.clone(), shift: m.shift };
    };
    // A symbol copy picks whole, except while editing it.
    let unit = if in_copy {
        vec![hit]
    } else {
        crate::symbols_ui::whole_copies(&specs, edit::expand_to_units(t.as_deref(), &specs, &[hit], sc.as_deref()))
    };
    if m.shift {
        let next = if unit.iter().all(|i| vs.sel.contains(i)) {
            vs.sel.iter().copied().filter(|i| !unit.contains(i)).collect()
        } else {
            [vs.sel.clone(), unit].concat()
        };
        vs.select(&id, next);
    } else if !vs.sel.contains(&hit) {
        vs.select(&id, unit);
    }
    if !vs.sel.contains(&hit) || !editable {
        return VDrag::Idle;
    }
    VDrag::Move { grab: d, base: specs, press: p, live: false, copy: m.alt, hit }
}

pub fn drag(
    vd: &mut VDrag,
    vs: &mut VectorState,
    session: &mut Session,
    d: Pt,
    p: Pos2,
    m: Modifiers,
    new_shape: impl Fn(Pt, Pt) -> Option<PathSpec>,
) {
    let id = session.active().to_string();
    match vd {
        VDrag::Idle => {}
        VDrag::Marquee { start, end, before, shift } => {
            *end = d;
            let specs = session.paths(&id);
            let t = session.vector_tree(&id);
            let pick = pickable(&specs, t.as_deref());
            let inside: Vec<usize> =
                select::objects_in_rect(&pick, *start, *end).into_iter().filter(|&i| !pick[i].subpaths.is_empty()).collect();
            let inside = edit::expand_to_units(t.as_deref(), &specs, &inside, crate::vops::scope(vs).as_deref());
            let inside = if vs.isolation.as_ref().is_some_and(|i| i.symbol.is_some()) {
                inside
            } else {
                crate::symbols_ui::whole_copies(&specs, inside)
            };
            let next = if *shift { [before.clone(), inside].concat() } else { inside };
            vs.select(&id, next);
        }
        VDrag::Move { grab, base, press, live, copy, .. } => {
            if !*live && p.distance(*press) < DRAG_SLOP {
                return;
            }
            *live = true;
            let (dx, dy) = crate::vsnap::snap_move(vs, session, base, d[0] - grab[0], d[1] - grab[1]);
            let m = translate(dx, dy);
            vs.drag_map = Some(m);
            let specs = if *copy {
                let copies: Vec<PathSpec> = vs.sel.iter().filter_map(|&i| base.get(i)).map(|s| affine(s, &m)).collect();
                // Each copied symbol copy becomes a new copy.
                let copies = onepaint_engine::vector::symbols::reinstance(&copies, &mut crate::symbols_ui::fresh_id);
                base.iter().cloned().chain(copies).collect()
            } else {
                map_selected(base, &vs.sel, &m)
            };
            commit(session, &id, specs, true);
        }
        VDrag::Scale { handle, base, bx } => {
            let sel = vs.sel.clone();
            let d = crate::vsnap::snap_point(vs, session, d, crate::vsnap::handle_sides(*handle), &sel);
            let m = select::scale_map(*bx, *handle, d, m.alt, m.shift);
            vs.drag_map = Some(m);
            commit(session, &id, map_selected(base, &vs.sel, &m), true);
        }
        VDrag::Rotate { start, base, bx, angle } => {
            let (mut map, mut a) = select::rotate_map(*bx, *start, d, m.shift);
            // Shift's 15° steps win over lining up with an edge.
            if !m.shift
                && let Some(snapped) = crate::vsnap::snap_turn(vs, session, base, a)
            {
                a = snapped;
                map = select::rotate_about(*bx, a);
            } else {
                vs.hint = Default::default();
            }
            *angle = a;
            vs.drag_map = Some(map);
            commit(session, &id, map_selected(base, &vs.sel, &map), true);
        }
        VDrag::Node { hit, index, base, refs, moved } => {
            let Some(spec) = base.get(*index) else { return };
            *moved = true;
            let d = if m.shift { d } else { crate::vsnap::snap_point(vs, session, d, (true, true), &[*index]) };
            let mut all = base.clone();
            all[*index] = match refs {
                // The grabbed point's move, applied to every picked one.
                Some(refs) => {
                    let Some(a0) = spec.subpaths.get(hit.sub).and_then(|s| s.anchors.get(hit.anchor)) else { return };
                    let (mut dx, mut dy) = (d[0] - a0.x, d[1] - a0.y);
                    if m.shift {
                        [dx, dy] = onepaint_stroke::bezier::constrain_handle(dx, dy);
                    }
                    points::move_anchors(spec, refs, dx, dy)
                }
                None => select::drag_node(spec, *hit, d, m.shift, m.alt),
            };
            commit(session, &id, all, true);
        }
        VDrag::AnchorBox { index, from, to, base, shift, moved } => {
            *to = d;
            if !*moved && (to[0] - from[0]).hypot(to[1] - from[1]) * vs.snap_scale > f64::from(DRAG_SLOP) {
                *moved = true;
            }
            if *moved && let Some(spec) = session.paths(&id).get(*index) {
                let inside = points::anchors_in_rect(spec, *from, *to);
                vs.anchors = if *shift {
                    let fresh: Vec<AnchorRef> = inside.into_iter().filter(|r| !base.contains(r)).collect();
                    points::next_anchor_selection(base, &fresh, true)
                } else {
                    inside
                };
            }
        }
        VDrag::Cut { pts, down, far, straight } => {
            if !*far && p.distance(*down) > 4.0 {
                *far = true;
            }
            *straight |= m.alt;
            // Half a screen pixel between kept points keeps the drag light.
            if let Some(last) = pts.last()
                && (d[0] - last[0]).hypot(d[1] - last[1]) * vs.snap_scale >= 0.5
            {
                pts.push(d);
            }
        }
        VDrag::Aim { .. } | VDrag::Build { .. } => crate::vops::drag(vd, vs, session, d, p, m),
        VDrag::Width { index, base, t, on, live } => crate::vwidth::drag(session, *index, base, *t, *on, d, live),
        VDrag::Say(_) => {}
        VDrag::Connector(c) => crate::connector_ui::drag(c, vs, session, d),
        VDrag::Pencil { pts, press, blob, base, scale, live, .. } => {
            // Half a screen pixel between kept points.
            if pts.last().is_some_and(|q| (d[0] - q[0]).hypot(d[1] - q[1]) * *scale < 0.5) {
                return;
            }
            pts.push(d);
            press.push(vs.pen_pressure);
            let Some(mk) = vs.maker.as_ref() else { return };
            let raw = onepaint_stroke::bezier::Subpath {
                anchors: pts.iter().map(|p| onepaint_stroke::bezier::PathAnchor::corner(p[0], p[1])).collect(),
                closed: false,
            };
            *live = true;
            let mut spec = mk.path_spec(raw, false);
            // The Blob Brush previews its fill colour at its width, unfilled.
            if let (Some(bp), Some(st)) = (blob.as_ref(), spec.stroke.as_mut()) {
                use onepaint_stroke::bezier::{LineCap, LineJoin, StrokeKind};
                st.kind = Some(StrokeKind::Plain);
                (st.size, st.color, st.opacity) = (bp.size, bp.color, bp.opacity);
                (st.cap, st.join) = (Some(LineCap::Round), Some(LineJoin::Round));
                spec.fill = None;
            }
            commit(session, &id, base.iter().cloned().chain([spec]).collect(), true);
        }
        VDrag::NewShape { start, base, live, has } => {
            match new_shape(*start, crate::vsnap::snap_point(vs, session, d, (true, true), &[])) {
                Some(spec) => {
                    (*live, *has) = (true, true);
                    commit(session, &id, base.iter().cloned().chain([spec]).collect(), true);
                }
                None if *has => {
                    *has = false;
                    commit(session, &id, base.clone(), true);
                }
                None => {}
            }
        }
    }
}

/// Ends a drag; returns a notice to show (entering a group).
pub fn release(vd: VDrag, vs: &mut VectorState, session: &mut Session, p: Pos2, time: f64) -> Option<String> {
    let id = session.active().to_string();
    vs.targets = None;
    vs.hint = Default::default();
    // A move, Alt-drag copy, scale or turn that changed something is what
    // Transform Again repeats next.
    let map = vs.drag_map.take();
    if let (Some(map), VDrag::Move { live: true, base, .. } | VDrag::Scale { base, .. } | VDrag::Rotate { base, .. }) = (map, &vd) {
        let copy = matches!(vd, VDrag::Move { copy: true, .. });
        let bx = select::geometry_box(vs.sel.iter().filter_map(|&i| base.get(i)));
        if let Some(bx) = bx.filter(|_| !is_identity_map(&map)) {
            vs.again = Some(AgainStep::Map { map, bx, copy });
        }
    }
    match vd {
        VDrag::Move { live: true, copy: true, base, .. } => {
            // Select the copies: give them ids now, then find them.
            let mut specs = session.paths(&id);
            let fresh: Vec<usize> = (base.len()..specs.len()).collect();
            if fresh.is_empty() {
                let _ = session.execute(Command::SealHistory);
                return None;
            }
            specs = with_ids(specs);
            let ids: HashSet<String> = fresh.iter().filter_map(|&i| specs[i].id.clone()).collect();
            commit(session, &id, specs, true);
            let _ = session.execute(Command::SealHistory);
            let sel = indices_of(session, &id, &ids);
            vs.select(&id, sel);
        }
        VDrag::Move { live: false, hit, .. } => {
            // A click: a second one on the same shape edits its points
            // (a grouped shape's group is for isolation, V4).
            let double = vs.last_click.is_some_and(|(t, q, h)| h == hit && time - t <= DOUBLE_S && q.distance(p) <= DOUBLE_PX);
            vs.last_click = Some((time, p, hit));
            if double {
                vs.last_click = None;
                // A grouped shape: work inside its group (isolation); a
                // shape of the scope's own: edit its points.
                let specs = session.paths(&id);
                let t = session.vector_tree(&id);
                let sc = crate::vops::scope(vs);
                let group =
                    specs.get(hit).and_then(|s| s.id.as_deref()).and_then(|sid| edit::unit_group_of(t.as_deref(), sid, sc.as_deref()));
                if let Some(g) = group {
                    let sel = edit::expand_to_units(t.as_deref(), &specs, &[hit], Some(&g.id));
                    vs.leave_isolation();
                    vs.isolation = Some(Isolation { group: g.id, name: g.name.clone(), symbol: None });
                    vs.nodes = false;
                    vs.select(&id, sel);
                    return Some(format!("Inside {} — Esc to leave", g.name));
                }
                // A symbol copy's part: edit the copy (every copy updates
                // when you leave).
                let editing = vs.isolation.as_ref().is_some_and(|i| i.symbol.is_some());
                if !editing && let Some(link) = specs.get(hit).and_then(|s| s.symbol.clone()) {
                    let parts = onepaint_engine::vector::symbols::instance_parts(&specs, hit);
                    let before = crate::symbols_ui::parts_json(&specs, &parts);
                    vs.leave_isolation();
                    let edit = SymbolEdit { layer: id.clone(), id: link.id.clone(), instance: link.instance.clone(), before };
                    vs.isolation = Some(Isolation { group: String::new(), name: link.name.clone(), symbol: Some(edit) });
                    vs.nodes = false;
                    vs.select(&id, vec![hit]);
                    return Some(format!("Editing {} — every copy updates when you leave (Esc)", link.name));
                }
                vs.select(&id, vec![hit]);
                vs.nodes = true;
            }
        }
        VDrag::Pencil { pts, press, pressure, blob, base, scale, smooth, live } => {
            use onepaint_engine::vector::blob_brush::{blob_merge, blob_shape, brush_pressure, pressure_mul, pressure_profile};
            use onepaint_stroke::bezier::{StrokeKind, WidthPoint};
            // Fit to within the smoothing (screen px → doc); ends within 10
            // screen px close it. A blob is a swept line: it never closes.
            let close = if blob.is_some() { 0.0 } else { 10.0 / scale };
            let fitted = onepaint_engine::vector::pencil::fit_freehand(&pts, smooth / scale, close);
            // Pen pressure → a profile; none when it was flat (a mouse).
            let prof = fitted.as_ref().filter(|_| pressure).and_then(|sp| pressure_profile(&pts, &press, sp));
            let widths: Option<Vec<WidthPoint>> =
                prof.as_ref().map(|p| p.iter().map(|q| WidthPoint { t: q.t, w: (pressure_mul(q.p) * 1000.0).round() / 1000.0 }).collect());
            let blob_specs = match (&fitted, &blob) {
                (Some(sp), Some(bp)) => blob_shape(sp, bp, widths.clone()).map(|shape| {
                    // Merged with the same-colour shapes it overlaps, at the
                    // topmost one's place; else added on top.
                    let tree = session.vector_tree(&id);
                    match blob_merge(&base, tree.as_deref(), &shape) {
                        Some(m) => select::replace_objects(&base, &m.indices, &[m.spec], true),
                        None => {
                            let n = base.len();
                            (base.iter().cloned().chain([shape]).collect(), vec![n])
                        }
                    }
                }),
                _ => None,
            };
            if blob.is_some() {
                match blob_specs {
                    Some((specs, added)) => {
                        commit(session, &id, specs, true);
                        let _ = session.execute(Command::SealHistory);
                        vs.select(&id, added);
                    }
                    None if live => {
                        let _ = session.execute(Command::Undo);
                    }
                    None => {}
                }
                return None;
            }
            match (fitted, vs.maker.as_ref()) {
                (Some(sp), Some(mk)) => {
                    let closed = sp.closed;
                    let mut spec = mk.path_spec(sp, closed);
                    // A Plain stroke gets a width profile; a Brush stroke
                    // keeps the pressure itself (happypaint v0.253.0).
                    if let Some(st) = spec.stroke.as_mut() {
                        if st.kind == Some(StrokeKind::Plain) {
                            st.widths = widths.or(st.widths.take());
                        } else if let Some(p) = &prof {
                            st.pressure = Some(brush_pressure(p));
                        }
                    }
                    commit(session, &id, base.into_iter().chain([spec]).collect(), true);
                    let _ = session.execute(Command::SealHistory);
                    let n = session.paths(&id).len();
                    if n > 0 {
                        vs.select(&id, vec![n - 1]);
                    }
                }
                // A tap: take the raw stroke back.
                _ if live => {
                    let _ = session.execute(Command::Undo);
                }
                _ => {}
            }
        }
        VDrag::NewShape { live, has, .. } => {
            if live && !has {
                // The drag ended as a tap: take the half-made shape back.
                let _ = session.execute(Command::Undo);
            } else if live {
                let _ = session.execute(Command::SealHistory);
                let n = session.paths(&id).len();
                if n > 0 {
                    vs.select(&id, vec![n - 1]);
                }
            }
        }
        VDrag::Node { moved: false, refs: Some(_), hit, .. } => {
            // A click on one of several picked points picks just it.
            vs.anchors = vec![AnchorRef { sub: hit.sub, anchor: hit.anchor }];
        }
        VDrag::Node { moved: false, .. } => {}
        VDrag::AnchorBox { moved: false, shift, .. } => {
            // A click on nothing ends point editing, and drops the
            // selection unless Shift is held.
            vs.nodes = false;
            vs.anchors.clear();
            if !shift {
                vs.sel.clear();
            }
        }
        VDrag::AnchorBox { .. } => {}
        VDrag::Cut { pts, far, straight, .. } => return crate::vcut::end_cut(vs, session, &pts, far, straight),
        VDrag::Width { live, .. } => {
            if live {
                let _ = session.execute(Command::SealHistory);
            }
        }
        VDrag::Say(msg) => return Some(msg),
        VDrag::Connector(c) => crate::connector_ui::release(&c, vs, session),
        VDrag::Move { .. } | VDrag::Scale { .. } | VDrag::Rotate { .. } | VDrag::Node { .. } => {
            let _ = session.execute(Command::SealHistory);
        }
        VDrag::Aim { .. } | VDrag::Build { .. } => crate::vops::release(vd, vs, session),
        VDrag::Marquee { .. } | VDrag::Idle => {}
    }
    None
}

/// What a new shape is made with: the style, the current brush and the
/// two swatches, taken when the drag starts.
#[derive(Clone, Debug)]
pub struct NewShapeStyle {
    pub style: style::VectorStyle,
    pub brush: style::BrushRef,
    pub fg: [f32; 3],
    pub bg: [f32; 3],
    pub fill: bool,
}

impl NewShapeStyle {
    pub fn of(session: &Session, style: style::VectorStyle, fill: bool, bg: onepaint_color::Rgba, seed: u32) -> Self {
        let (c, b) = (session.color(), session.current_brush());
        let brush = style::BrushRef {
            id: b.id.clone(),
            size: b.size,
            opacity: 1.0,
            seed,
            snapshot: Some(onepaint_engine::path_brush::snapshot(b)),
        };
        Self { style, brush, fg: [c.r, c.g, c.b], bg: [bg.r, bg.g, bg.b], fill }
    }

    /// A Shape-tool shape as a styled path (`vectorShapeSpec`); a line
    /// never fills.
    pub fn spec(&self, shape: &onepaint_stroke::shape::Shape) -> PathSpec {
        let line = matches!(shape, onepaint_stroke::shape::Shape::Line { .. });
        self.path_spec(onepaint_stroke::shape::shape_to_subpath(shape), !line)
    }

    /// One subpath in the style (`vectorPathSpec`); `fillable` says whether
    /// the Fill toggle applies (not to a line or an open pencil stroke).
    pub fn path_spec(&self, subpath: onepaint_stroke::bezier::Subpath, fillable: bool) -> PathSpec {
        PathSpec {
            subpaths: vec![subpath],
            stroke: Some(style::stroke_for_new_path(&self.style, &self.brush, self.fg)),
            fill: style::fill_for_new_path(&self.style, self.fill && fillable, self.fg, self.bg, 1.0),
            ..Default::default()
        }
    }
}

// ── Commands ────────────────────────────────────────────────────────────

pub(crate) fn active_editable(app: &App) -> Option<String> {
    let id = app.session.active().to_string();
    app.session.is_editable_vector_layer(&id).then_some(id)
}

pub fn delete(app: &mut App) -> bool {
    let Some(id) = active_editable(app) else { return false };
    if app.canvas.vector.sel.is_empty() {
        return false;
    }
    let sel = app.canvas.vector.sel.clone();
    let specs = app.session.paths(&id).into_iter().enumerate().filter(|(i, _)| !sel.contains(i)).map(|(_, s)| s).collect();
    commit(&mut app.session, &id, specs, false);
    app.canvas.vector.clear();
    true
}

/// Add `added` on top of the layer and select them.
pub(crate) fn add_and_select(app: &mut App, id: &str, added: Vec<PathSpec>) {
    let have = app.session.paths(id);
    let n = have.len();
    // Copies of symbol copies are new copies (`reinstance`, which drops ids).
    let added = onepaint_engine::vector::symbols::reinstance(&added, &mut crate::symbols_ui::fresh_id);
    let all = with_ids(have.into_iter().chain(added).collect());
    let ids: HashSet<String> = all[n..].iter().filter_map(|s| s.id.clone()).collect();
    commit(&mut app.session, id, all, false);
    let sel = indices_of(&app.session, id, &ids);
    app.canvas.vector.select(id, sel);
    app.canvas.vector.nodes = false;
}

/// Ctrl/⌘+J: copies 10 px along, selected.
pub fn duplicate(app: &mut App) -> bool {
    let Some(id) = active_editable(app) else { return false };
    let specs = app.session.paths(&id);
    let copies: Vec<PathSpec> =
        app.canvas.vector.sel.iter().filter_map(|&i| specs.get(i)).map(|s| affine(s, &translate(STEP, STEP))).collect();
    if copies.is_empty() {
        return false;
    }
    add_and_select(app, &id, copies);
    true
}

pub fn copy(app: &mut App, cut: bool) -> bool {
    if app.session.tool() != Tool::SelectShape {
        return false;
    }
    let id = app.session.active().to_string();
    let specs = app.session.paths(&id);
    let picked: Vec<PathSpec> = app.canvas.vector.sel.iter().filter_map(|&i| specs.get(i).cloned()).collect();
    if picked.is_empty() {
        return false;
    }
    app.canvas.vector.clip = Some(ShapeClip { specs: picked, pastes: if cut { 0 } else { 1 } });
    app.canvas.vector.shapes_last = true;
    if cut {
        delete(app);
    }
    true
}

/// Paste shapes into the active vector layer, or a new one.
pub fn paste(app: &mut App) -> bool {
    if !app.canvas.vector.shapes_last {
        return false;
    }
    let Some(clip) = app.canvas.vector.clip.as_mut() else { return false };
    let off = STEP * f64::from(clip.pastes);
    clip.pastes += 1;
    let specs: Vec<PathSpec> = clip.specs.iter().map(|s| affine(s, &translate(off, off))).collect();
    let id = match active_editable(app) {
        Some(id) => id,
        None => {
            if !app.require(onepaint_licence::features::Feature::VectorLayers) {
                return false;
            }
            let _ = app.session.execute(Command::CreateVectorLayer { name: None });
            app.session.active().to_string()
        }
    };
    app.set_tool(Tool::SelectShape);
    app.canvas.vector.sync(&app.session);
    add_and_select(app, &id, specs);
    true
}

pub fn arrange(app: &mut App, dir: edit::Arrange) {
    let Some(id) = active_editable(app) else { return };
    let specs = app.session.paths(&id);
    let t = app.session.vector_tree(&id);
    let sel = app.canvas.vector.sel.clone();
    let ids: HashSet<String> = sel.iter().filter_map(|&i| specs.get(i).and_then(|s| s.id.clone())).collect();
    if tree::has_groups(t.as_deref()) {
        let sc = crate::vops::scope(&app.canvas.vector);
        let Some(next) = t.as_deref().and_then(|t| edit::map_scope(t, sc.as_deref(), |items| edit::arrange_items(items, &ids, dir))) else {
            return;
        };
        let _ = app.session.execute(Command::SetPathObjects { id: id.clone(), specs, tree: Some(next), live: false });
    } else {
        let (next, _) = select::arrange_objects(&specs, &sel, dir);
        if next == specs {
            return;
        }
        commit(&mut app.session, &id, next, false);
    }
    let sel = indices_of(&app.session, &id, &ids);
    app.canvas.vector.select(&id, sel);
}

/// The style bar changed: restyle the selection (one undo step).
pub fn restyle(app: &mut App) {
    let Some(id) = active_editable(app) else { return };
    let sel = app.canvas.vector.sel.clone();
    if sel.is_empty() {
        return;
    }
    let st = app.canvas.vector.style;
    let specs: Vec<PathSpec> = app
        .session
        .paths(&id)
        .iter()
        .enumerate()
        .map(|(i, s)| if sel.contains(&i) { style::restyle_spec(s, &st, 1) } else { s.clone() })
        .collect();
    commit(&mut app.session, &id, specs, false);
}

/// Recolour the selection: the stroke from the foreground, the fill from
/// the foreground or background swatch.
pub fn recolor(app: &mut App) {
    let Some(id) = active_editable(app) else { return };
    let sel = app.canvas.vector.sel.clone();
    let (c, b) = (app.session.color(), app.canvas.options.background);
    let fill = if app.canvas.vector.style.fill_from == style::FillFrom::Bg { [b.r, b.g, b.b] } else { [c.r, c.g, c.b] };
    let specs: Vec<PathSpec> = app
        .session
        .paths(&id)
        .iter()
        .enumerate()
        .map(|(i, s)| {
            if !sel.contains(&i) {
                return s.clone();
            }
            // A gradient keeps its aim, recoloured foreground → background.
            if s.fill.as_ref().is_some_and(|f| f.gradient.is_some()) {
                let stroked = style::recolor_spec(s, Some([c.r, c.g, c.b]), style::FillChange::Keep);
                return onepaint_engine::vector::gradient::recolor_gradient(&stroked, [c.r, c.g, c.b], [b.r, b.g, b.b]);
            }
            let f = if s.fill.is_some() { style::FillChange::Set(fill) } else { style::FillChange::Keep };
            style::recolor_spec(s, Some([c.r, c.g, c.b]), f)
        })
        .collect();
    commit(&mut app.session, &id, specs, false);
}

/// Fill on/off: fills every selected shape if any has none, else removes
/// every fill.
pub fn toggle_fill(app: &mut App) {
    let Some(id) = active_editable(app) else { return };
    let sel = app.canvas.vector.sel.clone();
    let specs = app.session.paths(&id);
    let any_bare = sel.iter().any(|&i| specs.get(i).is_some_and(|s| s.fill.is_none()));
    let (c, b) = (app.session.color(), app.canvas.options.background);
    let colour = if app.canvas.vector.style.fill_from == style::FillFrom::Bg { [b.r, b.g, b.b] } else { [c.r, c.g, c.b] };
    let next: Vec<PathSpec> = specs
        .iter()
        .enumerate()
        .map(|(i, s)| match (sel.contains(&i), any_bare) {
            (false, _) => s.clone(),
            (true, true) if s.fill.is_none() => style::recolor_spec(s, None, style::FillChange::Set(colour)),
            (true, true) => s.clone(),
            (true, false) => style::recolor_spec(s, None, style::FillChange::Remove),
        })
        .collect();
    commit(&mut app.session, &id, next, false);
}

/// Keys while Select Shape is on: Delete, Enter (edit points), Escape
/// (step out), Ctrl/⌘+J, Ctrl/⌘+G, Ctrl/⌘+Shift+G. Taken before the
/// app's own bindings for the same keys.
pub fn keys(app: &mut App, ctx: &egui::Context) {
    if app.session.tool() != Tool::SelectShape {
        return;
    }
    let sc = |m: Modifiers, k: egui::Key| ctx.input_mut(|i| i.consume_shortcut(&egui::KeyboardShortcut::new(m, k)));
    let has = !app.canvas.vector.sel.is_empty();
    if app.canvas.vector.cutting && sc(Modifiers::NONE, egui::Key::Escape) {
        app.canvas.vector.cutting = false;
    }
    if app.canvas.vector.widthing && sc(Modifiers::NONE, egui::Key::Escape) {
        app.canvas.vector.widthing = false;
    }
    let picked_points = app.canvas.vector.nodes && !app.canvas.vector.anchors.is_empty();
    if (sc(Modifiers::NONE, egui::Key::Delete) || sc(Modifiers::NONE, egui::Key::Backspace)) && (has || picked_points) {
        if picked_points {
            crate::vcut::delete_points(app);
        } else {
            delete(app);
        }
    }
    if app.canvas.vector.sel.len() == 1 && !app.canvas.vector.nodes && sc(Modifiers::NONE, egui::Key::Enter) {
        app.canvas.vector.nodes = true;
    }
    let (aiming, building) = (app.canvas.vector.aiming, app.canvas.vector.building);
    let isolated = app.canvas.vector.isolation.is_some();
    if (aiming || building || isolated || app.canvas.vector.nodes || has) && sc(Modifiers::NONE, egui::Key::Escape) {
        if aiming || building {
            (app.canvas.vector.aiming, app.canvas.vector.building) = (false, false);
        } else if app.canvas.vector.nodes {
            app.canvas.vector.nodes = false;
        } else if app.canvas.vector.isolation.is_some() {
            app.canvas.vector.leave_isolation();
            app.canvas.vector.sel.clear();
        } else {
            app.canvas.vector.sel.clear();
        }
    }
    if has && sc(Modifiers::COMMAND | Modifiers::SHIFT, egui::Key::G) {
        crate::vops::group(app, true, ctx.input(|i| i.time));
    }
    if has && sc(Modifiers::COMMAND, egui::Key::G) {
        crate::vops::group(app, false, ctx.input(|i| i.time));
    }
    if has && sc(Modifiers::COMMAND, egui::Key::J) {
        duplicate(app);
    }
}

// ── Drawing ─────────────────────────────────────────────────────────────

fn rect_pts(b: select::Box2, to: &impl Fn(Pt) -> Pos2) -> [Pos2; 5] {
    let (x1, y1) = (b[0] + b[2], b[1] + b[3]);
    let c = [[b[0], b[1]], [x1, b[1]], [x1, y1], [b[0], y1], [b[0], b[1]]];
    c.map(to)
}

/// The isolated group's frame: a dashed box round its shapes with a
/// "name — Esc to leave" tab (`drawIsolation`).
fn isolation_frame(
    painter: &egui::Painter,
    t: &Tokens,
    iso: &Isolation,
    session: &Session,
    specs: &[PathSpec],
    scale: f64,
    to: &impl Fn(Pt) -> Pos2,
) {
    let tr = session.vector_tree(session.active());
    let inside: Vec<usize> = (0..specs.len()).filter(|&i| iso.holds(specs, tr.as_deref(), i)).collect();
    let Some(b) = select::geometry_box(inside.iter().map(|&i| &specs[i])) else { return };
    let pad = 6.0 / scale.max(1e-6);
    let b = [b[0] - pad, b[1] - pad, b[2] + 2.0 * pad, b[3] + 2.0 * pad];
    painter.add(egui::Shape::dashed_line(&rect_pts(b, to), Stroke::new(1.5, t.warning), 6.0, 4.0));
    let corner = to([b[0], b[1]]);
    let galley = painter.layout_no_wrap(
        if iso.symbol.is_some() {
            format!("Symbol: {} — Esc to leave, every copy updates", iso.name)
        } else {
            format!("{} — Esc to leave", iso.name)
        },
        onepaint_ui_kit::theme::medium(12.0),
        Color32::from_gray(26),
    );
    let tab = egui::Rect::from_min_size(corner - vec2(0.0, 18.0), vec2(galley.size().x + 10.0, 17.0));
    painter.rect_filled(tab, 0.0, t.warning);
    painter.galley(tab.min + vec2(5.0, (17.0 - galley.size().y) / 2.0), galley, Color32::from_gray(26));
}

/// The selection's boxes and handles, the marquee, or one shape's points.
pub fn overlay(ui: &Ui, vs: &VectorState, vd: &VDrag, session: &Session, scale: f64, to: impl Fn(Pt) -> Pos2) {
    if vs.widthing {
        crate::vwidth::overlay(ui, vs, vd, session, scale, &to);
        return;
    }
    let painter = ui.painter();
    let t = Tokens::get(ui.ctx());
    let line = Stroke::new(1.0, t.accent);
    let id = session.active().to_string();
    let specs = session.paths(&id);
    if let VDrag::Marquee { start, end, .. } = vd {
        let r = egui::Rect::from_two_pos(to(*start), to(*end));
        painter.rect_filled(r, 0.0, t.accent.gamma_multiply(0.08));
        painter.add(egui::Shape::dashed_line(
            &[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()],
            line,
            5.0,
            4.0,
        ));
    }
    match vd {
        VDrag::Connector(c) => crate::connector_ui::overlay(ui, c, &to),
        VDrag::Cut { pts, far: true, straight, .. } => {
            // The cut so far, in red (straight with Alt).
            let line: Vec<Pos2> = match (straight, pts.first(), pts.last()) {
                (true, Some(a), Some(b)) => vec![to(*a), to(*b)],
                _ => pts.iter().map(|q| to(*q)).collect(),
            };
            painter.add(egui::Shape::line(line, Stroke::new(1.5, t.danger)));
        }
        VDrag::AnchorBox { from, to: end, moved: true, .. } => {
            let r = egui::Rect::from_two_pos(to(*from), to(*end));
            painter.rect_filled(r, 0.0, t.accent.gamma_multiply(0.08));
            painter.add(egui::Shape::dashed_line(
                &[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()],
                line,
                5.0,
                4.0,
            ));
        }
        _ => {}
    }
    if let Some(iso) = vs.isolation.as_ref().filter(|_| vs.layer.as_deref() == Some(id.as_str())) {
        isolation_frame(painter, &t, iso, session, &specs, scale, &to);
    }
    if !matches!(vd, VDrag::Idle) && !vs.hint.is_empty() {
        let doc = [f64::from(session.doc().width), f64::from(session.doc().height)];
        crate::vsnap::overlay(painter, &t, &vs.hint, doc, &to);
    }
    if vs.layer.as_deref() != Some(id.as_str()) || vs.sel.is_empty() {
        return;
    }
    if vs.aiming || vs.building {
        crate::vops::overlay(ui, vs, vd, &specs, scale, &to);
        return;
    }
    let picked: Vec<&PathSpec> = vs.sel.iter().filter_map(|&i| specs.get(i)).collect();
    if vs.nodes {
        let Some(spec) = picked.first() else { return };
        for sub in &spec.subpaths {
            let mut pts: Vec<Pos2> = flatten_subpath(sub, 1.0 / scale.max(1e-3)).into_iter().map(&to).collect();
            if sub.closed
                && let Some(f) = pts.first().copied()
            {
                pts.push(f);
            }
            painter.add(egui::Shape::line(pts, line));
            let si = spec.subpaths.iter().position(|s| std::ptr::eq(s, sub)).unwrap_or(0);
            for (ai, a) in sub.anchors.iter().enumerate() {
                let at = to([a.x, a.y]);
                let on = vs.anchors.contains(&AnchorRef { sub: si, anchor: ai });
                for (has, h) in [(a.has_in(), a.in_handle()), (a.has_out(), a.out_handle())] {
                    if has {
                        let tip = to([a.x + h[0], a.y + h[1]]);
                        painter.line_segment([at, tip], Stroke::new(1.0, t.accent.gamma_multiply(0.6)));
                        painter.circle(tip, 3.0, t.accent, Stroke::NONE);
                    }
                }
                let fill = if a.kind == onepaint_stroke::bezier::AnchorKind::Smooth { t.accent } else { Color32::WHITE };
                // Picked points are larger, ringed in the warning colour.
                let (size, ring) =
                    if on { (9.0, Stroke::new(2.0, t.warning)) } else { (7.0, Stroke::new(1.0, Color32::from_black_alpha(140))) };
                painter.rect(egui::Rect::from_center_size(at, vec2(size, size)), 0.0, fill, ring, egui::StrokeKind::Middle);
            }
        }
        return;
    }
    for s in &picked {
        if let Some(b) = select::geometry_box([*s]) {
            painter.add(egui::Shape::dashed_line(&rect_pts(b, &to), line, 4.0, 3.0));
        }
    }
    let Some(b) = select::geometry_box(picked.iter().copied()) else { return };
    // What the drag is doing, below the box (paint-canvas.tsx:6040).
    let base_box = |base: &[PathSpec]| select::geometry_box(vs.sel.iter().filter_map(|&i| base.get(i)));
    let label = match vd {
        VDrag::Move { live: true, copy: false, base, .. } => {
            base_box(base).map(|o| format!("Δx {:.0}  Δy {:.0}", b[0] - o[0], b[1] - o[1]))
        }
        VDrag::Scale { .. } => Some(format!("{:.0} × {:.0}", b[2], b[3])),
        VDrag::Rotate { angle, .. } => Some(format!("{:.1}°", angle.to_degrees())),
        _ => None,
    };
    if let Some(text) = label {
        let at = to([b[0] + b[2] / 2.0, b[1] + b[3]]) + vec2(0.0, 18.0);
        let galley = painter.layout_no_wrap(text, onepaint_ui_kit::theme::medium(11.5), t.fg);
        let r = egui::Rect::from_center_size(at, galley.size() + vec2(12.0, 6.0));
        painter.rect_filled(r, 4.0, t.bg_elevated);
        painter.galley(r.min + vec2(6.0, 3.0), galley, t.fg);
    }
    let editable = session.is_editable_vector_layer(&id);
    painter.add(egui::Shape::line(rect_pts(b, &to).to_vec(), line));
    // In Cut mode a press cuts rather than scales: no handles.
    if !editable || vs.cutting {
        return;
    }
    let top = to(select::handle_point(b, select::Handle::N, 0.0));
    let knob = to(select::handle_point(b, select::Handle::Rot, KNOB / scale));
    painter.line_segment([top, knob], line);
    painter.circle(knob, 5.0, Color32::WHITE, line);
    for h in select::Handle::SCALE {
        let at = to(select::handle_point(b, h, 0.0));
        painter.rect(egui::Rect::from_center_size(at, vec2(8.0, 8.0)), 0.0, Color32::WHITE, line, egui::StrokeKind::Middle);
    }
}

/// The arrowhead controls, folded behind Arrows ▾ (the bar is one full
/// row): each end's kind, swap, the size of both, and ⋯
/// for each end's own size, offset and flip.
fn heads(ui: &mut Ui, next: &mut style::VectorStyle) {
    use onepaint_stroke::arrowheads::{ArrowHeadKind, HEAD_OFFSET_MAX};
    use onepaint_ui_kit::inline::{chip, dropdown_shown, inline_number};
    use style::{HEAD_PCT_MAX, HEAD_PCT_MIN};
    let id = ui.id().with("heads");
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if onepaint_ui_kit::inline::menu_chip(ui, "Arrows", open).on_hover_text("Arrowheads at the line's start and end").clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    if !open {
        return;
    }
    let names: Vec<&str> = std::iter::once("None").chain(ArrowHeadKind::ALL.iter().map(|k| k.label())).collect();
    let pick = |ui: &mut Ui, label: &str, kind: &mut Option<ArrowHeadKind>| {
        let at = kind.and_then(|k| ArrowHeadKind::ALL.iter().position(|x| *x == k)).map_or(0, |i| i + 1);
        if let Some(i) = dropdown_shown(ui, label, names[at], &names, Some(at), true) {
            *kind = i.checked_sub(1).map(|i| ArrowHeadKind::ALL[i]);
        }
    };
    pick(ui, "Start", &mut next.start.kind);
    ui.add_enabled_ui(next.start != next.end, |ui| {
        if onepaint_ui_kit::icons::button(ui, "arrow-left-right", 24.0, false, "Swap the start and end arrowheads").clicked() {
            std::mem::swap(&mut next.start, &mut next.end);
        }
    });
    pick(ui, "End", &mut next.end.kind);
    if next.start.kind.is_none() && next.end.kind.is_none() {
        return;
    }
    let mut pct = next.head_scale();
    if inline_number(ui, "Head", &mut pct, HEAD_PCT_MIN..=HEAD_PCT_MAX, "%", 0)
        .on_hover_text("Arrowhead size: 100% is 4 × the line width long")
        .changed()
    {
        (next.start.scale, next.end.scale) = (pct, pct);
    }
    let id = ui.id().with("head-options");
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if onepaint_ui_kit::icons::button(ui, "ellipsis", 24.0, open, "Arrowhead options: each end's size, offset along the line, and flip")
        .clicked()
    {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    if !open {
        return;
    }
    for (name, h) in [("Start", &mut next.start), ("End", &mut next.end)] {
        let Some(kind) = h.kind else { continue };
        inline_number(ui, &format!("{name} size"), &mut h.scale, HEAD_PCT_MIN..=HEAD_PCT_MAX, "%", 0);
        inline_number(ui, &format!("{name} offset"), &mut h.offset, -HEAD_OFFSET_MAX..=HEAD_OFFSET_MAX, "px", 0)
            .on_hover_text("Move the head along the line: + out past the end, − back over the line");
        ui.add_enabled_ui(kind.flips(), |ui| {
            if chip(ui, &format!("Flip {}", name.to_lowercase()), h.flip).on_hover_text("Point the head back into the line").clicked() {
                h.flip = !h.flip;
            }
        });
    }
}

/// The bar went from `shown` to `next`: that is now the style for new
/// shapes, and Select Shape restyles its selection.
fn apply_style(app: &mut App, shown: style::VectorStyle, next: style::VectorStyle) {
    if next != shown {
        let restyles = next.stroke != shown.stroke
            || next.width != shown.width
            || next.cap != shown.cap
            || next.join != shown.join
            || next.dash != shown.dash
            || next.start != shown.start
            || next.end != shown.end;
        app.settings.vector_style = next.sane();
        app.settings.save();
        app.canvas.vector.style = next.sane();
        if app.session.tool() == Tool::SelectShape && restyles {
            restyle(app);
        }
    }
}

// ── The style bar ───────────────────────────────────────────────────────

/// The vector style controls (Pen, Shape and Select Shape), and Select
/// Shape's Fill, Recolour, Edit points, Arrange, Pathfinder and Path. With a selection the
/// bar shows the first selected shape's style; an edit becomes the style
/// for new shapes and restyles the selection (one undo step).
pub fn style_bar(app: &mut App, ui: &mut Ui) -> Option<egui::Rect> {
    use onepaint_stroke::bezier::{LineCap, LineJoin};
    use onepaint_ui_kit::inline::{chip, dropdown, inline_number};
    use style::{DashPreset, FillFrom, StrokeStyle};
    let selecting = app.session.tool() == Tool::SelectShape;
    let saved = app.settings.vector_style.sane();
    let first =
        selecting.then(|| app.canvas.vector.sel.first().and_then(|&i| app.session.paths(app.session.active()).get(i).cloned())).flatten();
    let shown = first.as_ref().and_then(|s| style::style_from_spec(s, &saved)).unwrap_or(saved);
    let mut next = shown;
    let kinds = ["Brush", "Plain"];
    let cur = usize::from(shown.stroke == StrokeStyle::Plain);
    if let Some(i) = crate::chrome::segmented(ui, &kinds, cur) {
        next.stroke = if i == 1 { StrokeStyle::Plain } else { StrokeStyle::Brush };
    }
    if next.stroke == StrokeStyle::Plain {
        let mut w = next.width;
        if inline_number(ui, "W", &mut w, style::WIDTH_MIN..=style::WIDTH_MAX, "px", 1).changed() {
            next.width = w;
        }
        let caps = [LineCap::Butt, LineCap::Round, LineCap::Square];
        let at = caps.iter().position(|c| *c == next.cap).unwrap_or(1);
        if let Some(i) = dropdown(ui, "Ends", &["Butt", "Round", "Square"], at, true) {
            next.cap = caps[i];
        }
        let joins = [LineJoin::Miter, LineJoin::Round, LineJoin::Bevel];
        let at = joins.iter().position(|j| *j == next.join).unwrap_or(1);
        if let Some(i) = dropdown(ui, "Corners", &["Miter", "Round", "Bevel"], at, true) {
            next.join = joins[i];
        }
        let dashes = [DashPreset::Solid, DashPreset::Dash, DashPreset::Dot];
        let at = dashes.iter().position(|d| *d == next.dash).unwrap_or(0);
        if let Some(i) = dropdown(ui, "Line", &["Solid", "Dashed", "Dotted"], at, true) {
            next.dash = dashes[i];
        }
    }
    let at = usize::from(next.fill_from == FillFrom::Bg);
    let from_label = if at == 1 { "Fill BG" } else { "Fill FG" };
    if let Some(i) = onepaint_ui_kit::inline::menu_dropdown(ui, from_label, &["Fill from foreground", "Fill from background"], Some(at)) {
        next.fill_from = if i == 1 { FillFrom::Bg } else { FillFrom::Fg };
    }
    apply_style(app, shown, next);
    // Arrowheads come after the older controls, so those keep their places.
    let arrows = |app: &mut App, ui: &mut Ui| {
        let mut with = next;
        if next.stroke == StrokeStyle::Plain {
            heads(ui, &mut with);
        }
        apply_style(app, next, with);
    };
    if !selecting {
        arrows(app, ui);
        return None;
    }
    crate::vcut::bar(app, ui);
    crate::vwidth::bar(app, ui);
    let has = !app.canvas.vector.sel.is_empty();
    if !has {
        arrows(app, ui);
        return None;
    }
    crate::connector_ui::bar(app, ui);
    let colours = crate::vops::fill_picker(app, ui);
    arrows(app, ui);
    if onepaint_ui_kit::icons::button(
        ui,
        "palette",
        26.0,
        false,
        "Recolour: stroke in the foreground colour; fills from the chosen swatch (a gradient runs foreground → background)",
    )
    .clicked()
    {
        recolor(app);
    }
    if app.canvas.vector.sel.len() == 1
        && chip(ui, "Edit points", app.canvas.vector.nodes).on_hover_text("Edit points (Enter, or double-click)").clicked()
    {
        app.canvas.vector.nodes = !app.canvas.vector.nodes;
    }
    crate::vcut::average_menu(app, ui);
    let dirs = [edit::Arrange::Front, edit::Arrange::Forward, edit::Arrange::Backward, edit::Arrange::Back];
    let names = ["Bring to front", "Bring forward", "Send backward", "Send to back"];
    if let Some(i) = onepaint_ui_kit::inline::menu_dropdown(ui, "Arrange", &names, None) {
        arrange(app, dirs[i]);
    }
    crate::vops::shape_ops(app, ui);
    colours
}
