//! Which layer a stroke lands on when it starts inside a comic panel
//! (happypaint `engine/panel/panel-target.ts`, v0.267.2). A panel clips its
//! layers, so a stroke in panel 3 on a layer of panel 1 would leave no mark:
//! it goes on panel 3's layer last drawn on, else its top paint layer.
//!
//! It only moves between panels: a stroke in a gutter, or while the picked
//! layer is outside every panel, stays on the picked layer.

use super::*;
use onepaint_panel::geometry::{Pt, inset_polygon, point_in_polygon};
use onepaint_panel::{is_border, panel_of};
use std::collections::HashMap;

/// A plain paint layer a brush can draw on.
fn paintable(l: &Layer) -> bool {
    let has_texts = l.extra.get("texts").and_then(serde_json::Value::as_array).is_some_and(|t| !t.is_empty());
    l.visible
        && !l.locked
        && l.adjustment.is_none()
        && !is_border(l)
        && !has_texts
        && !l.extra.contains_key("paths")
        && !l.extra.contains_key("vectorTree")
}

/// Groups have no lock here; one locked in happypaint keeps the flag.
fn open(g: &Group) -> bool {
    g.visible && g.extra.get("locked").and_then(serde_json::Value::as_bool) != Some(true)
}

/// The innermost open panel whose drawn area (its frame less half the
/// gutter) holds `p`; the topmost where panels overlap.
fn panel_under(nodes: &[Node], p: Pt) -> Option<&Group> {
    let mut hit = None;
    for g in nodes.iter().filter_map(Node::as_group).filter(|g| open(g)) {
        if let Some(spec) = panel_of(g).filter(|s| s.outline.len() >= 3) {
            let inside = match spec.gutter() {
                w if w > 0.0 => point_in_polygon(p, &inset_polygon(&spec.outline, w / 2.0)),
                _ => point_in_polygon(p, &spec.outline),
            };
            if inside {
                hit = Some(g);
            }
        }
        hit = panel_under(&g.children, p).or(hit);
    }
    hit
}

/// The innermost panel holding `id` (a panel is in itself): `None` when `id`
/// isn't here, `Some(None)` when no panel holds it.
fn holder<'a>(nodes: &'a [Node], id: &str, panel: Option<&'a Group>) -> Option<Option<&'a Group>> {
    nodes.iter().find_map(|n| {
        let here = n.as_group().filter(|g| panel_of(g).is_some()).or(panel);
        if n.id() == id {
            return Some(here);
        }
        holder(&n.as_group()?.children, id, here)
    })
}

/// Every layer in `g`, bottom first, less those in closed sub-groups.
fn layers_in<'a>(g: &'a Group, out: &mut Vec<&'a Layer>) {
    for n in &g.children {
        match n {
            Node::Layer(l) => out.push(l),
            Node::Group(g) if open(g) => layers_in(g, out),
            Node::Group(_) => {}
        }
    }
}

impl Session {
    /// The panel holding the active layer, for remembering where it was last
    /// drawn on; `None` outside every panel or when a panel itself is picked.
    pub fn active_panel(&self) -> Option<NodeId> {
        let id = &holder(&self.doc.root, &self.active, None)??.id;
        (*id != self.active).then(|| id.clone())
    }

    /// The panel and layer a stroke starting at `p` should draw on, or `None`
    /// to keep the active layer. `last_used` maps a panel to the layer last
    /// picked in it.
    pub fn panel_stroke_target(&self, p: [f64; 2], last_used: &HashMap<NodeId, NodeId>) -> Option<(NodeId, NodeId)> {
        let target = panel_under(&self.doc.root, Pt::new(p[0], p[1]))?;
        holder(&self.doc.root, &self.active, None)??;
        let mut inside = Vec::new();
        layers_in(target, &mut inside);
        inside.retain(|l| paintable(l));
        if inside.iter().any(|l| l.id == self.active) {
            return None;
        }
        let last = last_used.get(&target.id).and_then(|id| inside.iter().find(|l| l.id == *id));
        let layer = last.or(inside.last())?;
        Some((target.id.clone(), layer.id.clone()))
    }
}
