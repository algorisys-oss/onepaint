//! Comic panels (spec 30, paint-engine.ts:6606-6895).
//!
//! A panel is a group with a `panel` spec; the compositor clips its composite
//! to the frame. Every operation is one undo step and redraws the frames in
//! the same step. Each panel holds its own locked "Border" path layer
//! (happypaint v0.256.4). Pages made before that keep all frames on one
//! "Panel borders" layer below the panels, when giving each panel its own
//! would change how the page looks ([`Session::convert_shared_borders`]).

use super::*;
use onepaint_panel::geometry::{
    Pt, grid_outlines, panel_border_outline, point_in_polygon, polygon_area, rect_outline, ring_clears_polygon, split_polygon_by_line,
};
use onepaint_panel::{
    BORDER_BRUSH, BORDER_LAYER, PANEL_BORDER_CHILD, PANEL_BORDER_KEY, PanelSpec, border_index, hex_rgb, panel_of, set_panel,
};
use onepaint_stroke::bezier::{PathAnchor, PathSpec, PathStroke, Subpath};

/// A drag smaller than this (doc px²) is a tap, not a frame (PE:6749).
const MIN_AREA: f64 = 4.0;

fn pt(p: [f64; 2]) -> Pt {
    Pt::new(p[0], p[1])
}

/// The border path objects for `panels`: one closed subpath per bordered
/// panel, one object per distinct width and colour (PE:6705-6740).
fn border_specs(panels: &[PanelSpec]) -> Vec<PathSpec> {
    let mut out: Vec<PathSpec> = Vec::new();
    for p in panels {
        let size = p.border();
        if size <= 0.0 {
            continue;
        }
        let Some(ring) = panel_border_outline(&p.outline, p.gutter()) else { continue };
        let sub = Subpath { anchors: ring.iter().map(|q| PathAnchor::corner(q.x, q.y)).collect(), closed: true };
        let color = hex_rgb(p.border_color());
        let same = |s: &&mut PathSpec| s.stroke.as_ref().is_some_and(|st| st.size == size && st.color == color);
        match out.iter_mut().find(same) {
            Some(spec) => spec.subpaths.push(sub),
            None => out.push(PathSpec {
                subpaths: vec![sub],
                stroke: Some(PathStroke {
                    brush_id: BORDER_BRUSH.into(),
                    size,
                    color,
                    opacity: 1.0,
                    seed: None,
                    brush: onepaint_brush::preset(BORDER_BRUSH).map(|b| crate::path_brush::snapshot(&b)),
                    ..Default::default()
                }),
                fill: None,
                ..Default::default()
            }),
        }
    }
    out
}

/// Every panel group under `nodes`, at any depth, bottom to top.
fn panel_groups(nodes: &[Node]) -> Vec<(&Group, PanelSpec)> {
    let mut out = Vec::new();
    for g in nodes.iter().filter_map(Node::as_group) {
        out.extend(panel_of(g).map(|p| (g, p)));
        out.extend(panel_groups(&g.children));
    }
    out
}

/// The frames a stroked border draws: each ring with its width and colour.
type Frames = Vec<(Vec<Pt>, f64, [f32; 3])>;

fn frames_of(paths: &[PathSpec]) -> Option<Frames> {
    let mut out = Vec::new();
    for spec in paths {
        let st = spec.stroke.as_ref().filter(|st| st.brush_id == BORDER_BRUSH && st.opacity >= 1.0)?;
        if spec.fill.is_some() {
            return None;
        }
        for sub in spec.subpaths.iter() {
            if !sub.closed {
                return None;
            }
            out.push((sub.anchors.iter().map(|a| Pt::new(a.x, a.y)).collect(), st.size, st.color));
        }
    }
    Some(out)
}

fn same_ring(a: &[Pt], b: &[Pt]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(p, q)| (p.x - q.x).abs() < 1e-6 && (p.y - q.y).abs() < 1e-6)
}

/// Whether two borders draw the same frames, in any order.
fn same_frames(a: &Frames, b: &Frames) -> bool {
    let has = |list: &Frames, f: &(Vec<Pt>, f64, [f32; 3])| {
        list.iter().any(|g| same_ring(&f.0, &g.0) && (f.1 - g.1).abs() < 1e-6 && f.2.iter().zip(&g.2).all(|(x, y)| (x - y).abs() < 1e-3))
    };
    a.len() == b.len() && a.iter().all(|f| has(b, f)) && b.iter().all(|f| has(a, f))
}

fn border_rect(outline: &[Pt], border: f64) -> Rect {
    let fold = |f: fn(f64, f64) -> f64, i: f64, get: fn(&Pt) -> f64| outline.iter().map(get).fold(i, f);
    let (x0, y0) = (fold(f64::min, f64::INFINITY, |p| p.x), fold(f64::min, f64::INFINITY, |p| p.y));
    let (x1, y1) = (fold(f64::max, f64::NEG_INFINITY, |p| p.x), fold(f64::max, f64::NEG_INFINITY, |p| p.y));
    if x1 < x0 {
        return Rect::default();
    }
    Rect::covering(x0 as f32, y0 as f32, x1 as f32, y1 as f32).inflate(border.ceil() as i32 + 2)
}

impl Session {
    /// Every panel's id and frame, at any depth, bottom to top (PE:6880-6886;
    /// inside other groups since happypaint v0.256.4).
    pub fn panel_frames(&self) -> Vec<(NodeId, Vec<Pt>)> {
        panel_groups(&self.doc.root).into_iter().map(|(g, p)| (g.id.clone(), p.outline)).collect()
    }

    /// The topmost panel whose frame contains `p` (PE:6888-6895).
    pub fn panel_at(&self, p: [f64; 2]) -> Option<NodeId> {
        self.panel_frames().into_iter().rev().find(|(_, o)| point_in_polygon(pt(p), o)).map(|(id, _)| id)
    }

    /// The panel spec of group `id`, if it is a panel.
    pub fn panel(&self, id: &str) -> Option<PanelSpec> {
        self.doc.find(id)?.as_group().and_then(panel_of)
    }

    /// The number for a new panel's name: one past the highest in use, so a
    /// split after a delete doesn't repeat one.
    fn next_panel_number(&self) -> usize {
        let used = |g: &Group| g.name.strip_prefix("Panel ").and_then(|n| n.parse::<usize>().ok());
        panel_groups(&self.doc.root).iter().filter_map(|(g, _)| used(g)).max().unwrap_or(0) + 1
    }

    /// The page's shared border layer, on pages made before each panel had
    /// its own.
    fn shared_border(&self) -> Option<usize> {
        self.doc.root.iter().position(|n| n.as_layer().is_some_and(|l| l.name == BORDER_LAYER && l.extra.contains_key("paths")))
    }

    /// Layers a new panel brings: its art, and its border when it draws one
    /// (on a page with the shared layer the frame goes there).
    pub(crate) fn layers_per_panel(&self, border: f64) -> usize {
        1 + usize::from(border > 0.0 && self.shared_border().is_none())
    }

    /// A panel's own Border layer: locked, so the Move tool can't shift it
    /// off its frame. `None` when the panel draws no border.
    fn new_border(&self, spec: &PanelSpec) -> Option<Layer> {
        let specs = border_specs(std::slice::from_ref(spec));
        if specs.is_empty() {
            return None;
        }
        let mut l = Layer::new(PANEL_BORDER_CHILD);
        l.locked = true;
        l.extra.insert(PANEL_BORDER_KEY.into(), true.into());
        path_ops::write_paths(&mut l, &specs, self.doc.width, self.doc.height, path_ops::Mix::of(&self.doc));
        Some(l)
    }

    /// A panel group holding an empty "Art" layer, over its Border unless
    /// the page has the shared border layer; returns it and the art id.
    fn new_panel(&self, n: usize, spec: PanelSpec) -> (Group, NodeId) {
        let mut g = Group::new(&format!("Panel {n}"));
        if self.shared_border().is_none() {
            g.children.extend(self.new_border(&spec).map(Node::Layer));
        }
        set_panel(&mut g, Some(spec));
        let art = Layer::new("Art");
        let art_id = art.id.clone();
        g.children.push(Node::Layer(art));
        (g, art_id)
    }

    /// Redraw the frames from the panels that exist now: the shared layer on
    /// a page that has one, else each panel's own Border. Called inside a
    /// tree edit, so it shares that undo step.
    pub(crate) fn rebuild_panel_borders(&mut self) {
        let Some(i) = self.shared_border() else { return self.refresh_own_borders() };
        let panels: Vec<PanelSpec> = panel_groups(&self.doc.root).into_iter().map(|(_, p)| p).collect();
        let specs = border_specs(&panels);
        if specs.is_empty() {
            let id = self.doc.root.remove(i).id().to_string();
            if self.active == id {
                self.active = self.doc.layer_ids().last().cloned().unwrap_or_default();
            }
            return;
        }
        let (w, h) = (self.doc.width, self.doc.height);
        let mix = crate::path_ops::Mix::of(&self.doc);
        if let Some(Node::Layer(l)) = self.doc.root.get_mut(i) {
            path_ops::write_paths(l, &specs, w, h, mix);
        }
    }

    /// Bring each panel's own Border up to date with its outline
    /// (`refreshOwnBorders`). Only borders that changed are redrawn, and no
    /// layer is made or removed.
    fn refresh_own_borders(&mut self) {
        let (w, h) = (self.doc.width, self.doc.height);
        let mix = crate::path_ops::Mix::of(&self.doc);
        fn walk(nodes: &mut [Node], f: &mut impl FnMut(&PanelSpec, &mut Layer)) {
            for n in nodes {
                let Node::Group(g) = n else { continue };
                if let (Some(i), Some(spec)) = (border_index(g), panel_of(g))
                    && let Some(Node::Layer(l)) = g.children.get_mut(i)
                {
                    f(&spec, l);
                }
                walk(&mut g.children, f);
            }
        }
        walk(&mut self.doc.root, &mut |spec, l| {
            l.locked = true;
            let want = border_specs(std::slice::from_ref(spec));
            let now = path_ops::read_paths(l);
            let same = matches!((frames_of(&now), frames_of(&want)), (Some(a), Some(b)) if same_frames(&a, &b));
            if !same {
                path_ops::write_paths(l, &want, w, h, mix);
            }
        });
    }

    /// A page saved before happypaint v0.256.4 drew every frame on one
    /// shared layer below the panels. On open, give each panel its own
    /// Border, but only where the page can't look different
    /// (`convertSharedBorders`): the shared layer is plain and draws exactly
    /// the current frames; every panel is above it at the top level, shown,
    /// opaque, unstyled, with nothing clipped to it; only panels lie between
    /// it and the topmost panel; and no frame's ink reaches into another
    /// panel. Any other page keeps the shared layer. Outside history.
    pub(crate) fn convert_shared_borders(&mut self) {
        let Some(at) = self.shared_border() else { return };
        let root = &self.doc.root;
        let Some(shared) = root[at].as_layer() else { return };
        let panels = panel_groups(root);
        let plain = shared.visible
            && shared.opacity >= 1.0
            && shared.blend_mode == BlendMode::Normal
            && !shared.clipped
            && shared.mask.is_none()
            && shared.vector_mask().is_none()
            && shared.styles().is_none();
        if panels.is_empty() || !plain {
            return;
        }
        let specs: Vec<PanelSpec> = panels.iter().map(|(_, p)| p.clone()).collect();
        let (Some(now), Some(want)) = (frames_of(&path_ops::read_paths(shared)), frames_of(&border_specs(&specs))) else { return };
        if want.is_empty() || !same_frames(&now, &want) {
            return;
        }
        let mut highest = at;
        for (g, _) in &panels {
            let Some(i) = root.iter().position(|n| n.id() == g.id).filter(|i| *i > at) else { return };
            let normal = matches!(g.blend_mode, BlendMode::Normal | BlendMode::PassThrough);
            let ridden = root.get(i + 1).and_then(Node::as_layer).is_some_and(|l| l.clipped);
            if !g.visible || g.opacity < 1.0 || !normal || border_index(g).is_some() || g.styles().is_some_and(|s| s.is_active()) || ridden
            {
                return;
            }
            highest = highest.max(i);
        }
        if root[at + 1..=highest].iter().any(|n| !n.as_group().is_some_and(|g| panel_of(g).is_some())) {
            return;
        }
        let ring = |p: &PanelSpec| panel_border_outline(&p.outline, p.gutter());
        for (i, p) in specs.iter().enumerate().filter(|(_, p)| p.border() > 0.0) {
            let Some(line) = ring(p) else { continue };
            let clear = |o: &PanelSpec| ring(o).is_none_or(|area| ring_clears_polygon(&line, &area, p.border() / 2.0 + 1.5));
            if specs.iter().enumerate().any(|(j, o)| j != i && !clear(o)) {
                return;
            }
        }
        for n in at + 1..=highest {
            let border = self.doc.root[n].as_group().and_then(panel_of).and_then(|p| self.new_border(&p));
            if let (Some(b), Some(Node::Group(g))) = (border, self.doc.root.get_mut(n)) {
                g.children.insert(0, Node::Layer(b));
            }
        }
        self.doc.root.remove(at);
    }

    /// Panels whose frame a Move gesture carries (`panelMoveIds`,
    /// v0.256.4): a picked panel group, whose art moves with it, and the
    /// panel of a picked Border, whose frame then moves alone. Hidden
    /// panels stay put.
    pub fn panel_move_ids(&self, picked: &[NodeId]) -> Vec<NodeId> {
        fn walk(nodes: &[Node], picked: &[NodeId], inside: bool, out: &mut Vec<NodeId>) {
            for g in nodes.iter().filter_map(Node::as_group).filter(|g| g.visible) {
                let inside = inside || picked.contains(&g.id);
                if panel_of(g).is_some() && (inside || border_index(g).is_some_and(|i| picked.iter().any(|p| p == g.children[i].id()))) {
                    out.push(g.id.clone());
                }
                walk(&g.children, picked, inside, out);
            }
        }
        let mut out = Vec::new();
        walk(&self.doc.root, picked, false, &mut out);
        out
    }

    /// Set panels' outlines and redraw their borders, with no undo step of
    /// its own (a live Move). Returns the area that changed.
    pub(crate) fn place_panels(&mut self, frames: &[(NodeId, Vec<Pt>)]) -> Rect {
        let mut dirty = Rect::default();
        for (id, outline) in frames {
            if let Some(Node::Group(g)) = self.doc.find_mut(id)
                && let Some(p) = panel_of(g)
            {
                dirty = dirty.union(&border_rect(&p.outline, p.border())).union(&border_rect(outline, p.border()));
                set_panel(g, Some(PanelSpec { outline: outline.clone(), ..p }));
            }
        }
        self.rebuild_panel_borders();
        dirty
    }

    /// happypaint grid pages saved before v0.253.4 named the border layer
    /// "Path" (`adoptLegacyBorderLayer`). When a top-level "Path" layer
    /// draws exactly the current frames with the border pen, rename it and
    /// lock it, so the first panel edit redraws it instead of adding a
    /// second border layer. One that no longer matches is the user's own
    /// path and is left alone. Run on load, outside history.
    pub(crate) fn adopt_legacy_border_layer(&mut self) {
        let root = &self.doc.root;
        if root.iter().any(|n| n.as_layer().is_some_and(|l| l.name == BORDER_LAYER)) {
            return;
        }
        let panels: Vec<PanelSpec> = root.iter().filter_map(|n| n.as_group().and_then(panel_of)).collect();
        let want: Vec<Vec<Pt>> =
            panels.iter().filter(|p| p.border() > 0.0).filter_map(|p| panel_border_outline(&p.outline, p.gutter())).collect();
        if want.is_empty() {
            return;
        }
        let matches = |l: &Layer| {
            let paths = path_ops::read_paths(l);
            let [spec] = paths.as_slice() else { return false };
            spec.stroke.as_ref().is_some_and(|st| st.brush_id == BORDER_BRUSH)
                && spec.subpaths.len() == want.len()
                && spec.subpaths.iter().zip(&want).all(|(sub, ring)| {
                    sub.closed
                        && sub.anchors.len() == ring.len()
                        && sub.anchors.iter().zip(ring).all(|(a, q)| (a.x - q.x).abs() < 1e-6 && (a.y - q.y).abs() < 1e-6)
                })
        };
        let found = root.iter().position(|n| n.as_layer().is_some_and(|l| l.name == "Path" && matches(l)));
        if let Some(Node::Layer(l)) = found.and_then(|i| self.doc.root.get_mut(i)) {
            l.name = BORDER_LAYER.to_string();
            l.locked = true;
        }
    }

    /// Lay out a `rows × cols` page of panels (PE:6621-6685).
    pub(crate) fn create_panel_grid(&mut self, rows: u32, cols: u32, gutter: f64, margin: f64, border: f64) -> Result<(), EngineError> {
        let cells = grid_outlines(self.doc.width as f64, self.doc.height as f64, rows, cols, margin.max(0.0));
        if cells.is_empty() {
            return Err(EngineError::Invalid("the margin leaves no room for panels".into()));
        }
        let (gutter, border) = (gutter.max(0.0), border.max(0.0));
        self.tree_edit(None, |s| {
            let first = s.next_panel_number();
            let mut active = None;
            for (i, outline) in cells.into_iter().enumerate() {
                let (g, art) = s.new_panel(first + i, PanelSpec::new(outline, gutter, border));
                active.get_or_insert(art);
                s.doc.root.push(Node::Group(g));
            }
            s.rebuild_panel_borders();
            if let Some(a) = active {
                s.active = a;
            }
            Ok(())
        })
    }

    /// One frame from a drag rectangle (PE:6746-6770).
    pub(crate) fn create_panel(&mut self, a: [f64; 2], b: [f64; 2], gutter: f64, border: f64) -> Result<(), EngineError> {
        let outline = rect_outline(pt(a), pt(b));
        if polygon_area(&outline).abs() < MIN_AREA {
            return Err(EngineError::Invalid("a panel needs an area".into()));
        }
        self.tree_edit(None, |s| {
            let (g, art) = s.new_panel(s.next_panel_number(), PanelSpec::new(outline, gutter.max(0.0), border.max(0.0)));
            s.doc.root.push(Node::Group(g));
            s.rebuild_panel_borders();
            s.active = art;
            Ok(())
        })
    }

    /// Cut panel `id` along the line a→b. The group keeps its art and the left
    /// half; a new empty panel above it takes the right (PE:6780-6820).
    pub(crate) fn split_panel(&mut self, id: &str, a: [f64; 2], b: [f64; 2]) -> Result<(), EngineError> {
        let base = self.panel(id).ok_or_else(|| EngineError::NoSuchLayer(id.into()))?;
        let (left, right) = split_polygon_by_line(&base.outline, pt(a), pt(b));
        if left.len() < 3 || right.len() < 3 {
            return Err(EngineError::Invalid("the cut misses the panel".into()));
        }
        // A panel inside a group splits there.
        let index = self.doc.path_of(id).and_then(|p| p.last().copied()).ok_or_else(|| EngineError::NoSuchLayer(id.into()))?;
        let parent = self.doc.parent_of(id).flatten();
        self.tree_edit(None, |s| {
            if let Some(Node::Group(g)) = s.doc.find_mut(id) {
                set_panel(g, Some(PanelSpec { outline: left, ..base.clone() }));
            }
            let (other, _) = s.new_panel(s.next_panel_number(), PanelSpec { outline: right, ..base });
            s.doc.insert(parent.as_deref(), index + 1, Node::Group(other));
            s.rebuild_panel_borders();
            Ok(())
        })
    }

    /// Replace one panel's outline. Live edits coalesce into one undo step
    /// until `SealHistory` (PE:6835-6880). The art never moves.
    pub(crate) fn set_panel_outline(&mut self, id: &str, outline: Vec<[f64; 2]>) -> Result<(), EngineError> {
        let base = self.panel(id).ok_or_else(|| EngineError::NoSuchLayer(id.into()))?;
        let outline: Vec<Pt> = outline.into_iter().map(pt).collect();
        if outline.len() < 3 || polygon_area(&outline).abs() < MIN_AREA {
            return Ok(());
        }
        let id = id.to_string();
        self.tree_edit(Some(format!("panel:{id}")), |s| {
            if let Some(Node::Group(g)) = s.doc.find_mut(&id) {
                set_panel(g, Some(PanelSpec { outline, ..base }));
            }
            s.rebuild_panel_borders();
            Ok(())
        })
    }

    /// Change the gutter and/or border width of one panel, or of every panel
    /// with `id = None`. Live edits coalesce until `SealHistory`.
    pub(crate) fn set_panel_style(&mut self, id: Option<&str>, gutter: Option<f64>, border: Option<f64>) -> Result<(), EngineError> {
        let ids: Vec<NodeId> = match id {
            Some(i) => {
                self.panel(i).ok_or_else(|| EngineError::NoSuchLayer(i.into()))?;
                vec![i.to_string()]
            }
            None => self.panel_frames().into_iter().map(|(i, _)| i).collect(),
        };
        if ids.is_empty() {
            return Ok(());
        }
        let key = format!("panel-style:{}", id.unwrap_or("*"));
        self.tree_edit(Some(key), |s| {
            for i in &ids {
                if let Some(Node::Group(g)) = s.doc.find_mut(i)
                    && let Some(mut p) = panel_of(g)
                {
                    if let Some(v) = gutter {
                        p.gutter = Some(v.max(0.0));
                    }
                    if let Some(v) = border {
                        p.border = Some(v.max(0.0));
                    }
                    set_panel(g, Some(p));
                }
            }
            // A border turned on needs a layer to draw it.
            if border.is_some_and(|v| v > 0.0) && s.shared_border().is_none() {
                for i in &ids {
                    let missing = s.doc.find(i).and_then(Node::as_group).filter(|g| border_index(g).is_none()).and_then(panel_of);
                    let made = missing.and_then(|p| s.new_border(&p));
                    if let (Some(b), Some(Node::Group(g))) = (made, s.doc.find_mut(i)) {
                        g.children.insert(0, Node::Layer(b));
                    }
                }
            }
            s.rebuild_panel_borders();
            Ok(())
        })
    }
}
