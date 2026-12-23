//! Outline view (Ctrl+Shift+Y, happypaint v0.252.12): the engine leaves
//! path layers out of the screen composite and the canvas draws every
//! visible shape as a thin line instead. Display only: never saved.

use egui::{Painter, Pos2, Stroke, epaint::PathShape};
use onepaint_doc::Node;
use onepaint_engine::Session;
use onepaint_stroke::bezier::{PathSpec, Pt, flatten_subpath};
use onepaint_stroke::corners::geometry_of;
use onepaint_ui_kit::Tokens;
use std::collections::HashMap;

/// Each path layer's flattened outlines, by layer id, kept while its
/// shapes are unchanged.
#[derive(Default)]
pub struct OutlineCache {
    layers: HashMap<String, (serde_json::Value, Vec<Vec<Pt>>)>,
}

/// Every subpath's polyline; a closed one ends where it starts.
fn lines_of(specs: &[PathSpec]) -> Vec<Vec<Pt>> {
    let mut out = Vec::new();
    for spec in specs.iter().filter(|s| !s.hidden) {
        for sub in geometry_of(spec).iter() {
            let mut pts = flatten_subpath(sub, 0.5);
            if sub.closed && pts.len() > 2 {
                pts.push(pts[0]);
            }
            if pts.len() >= 2 {
                out.push(pts);
            }
        }
    }
    out
}

impl OutlineCache {
    /// The outlines of the visible path layers, bottom to top.
    fn lines(&mut self, session: &Session) -> Vec<&Vec<Pt>> {
        fn walk<'a>(nodes: &'a [Node], out: &mut Vec<&'a onepaint_doc::Layer>) {
            for n in nodes {
                match n {
                    Node::Layer(l) if l.visible && l.extra.contains_key("paths") => out.push(l),
                    Node::Group(g) if g.visible => walk(&g.children, out),
                    _ => {}
                }
            }
        }
        let mut shown = Vec::new();
        walk(&session.doc().root, &mut shown);
        self.layers.retain(|id, _| shown.iter().any(|l| &l.id == id));
        for l in &shown {
            let json = &l.extra["paths"];
            let stale = self.layers.get(&l.id).is_none_or(|(was, _)| was != json);
            if stale {
                let lines = lines_of(&session.paths(&l.id));
                self.layers.insert(l.id.clone(), (json.clone(), lines));
            }
        }
        shown.iter().filter_map(|l| self.layers.get(&l.id)).flat_map(|(_, v)| v.iter()).collect()
    }

    /// Draw them: a 3 px halo under a 1 px line, on pixel centres.
    pub fn draw(&mut self, painter: &Painter, t: &Tokens, session: &Session, to_screen: impl Fn(Pt) -> Pos2) {
        if !session.outline_view() {
            self.layers.clear();
            return;
        }
        let snap = |p: Pos2| Pos2::new(p.x.round() + 0.5, p.y.round() + 0.5);
        let screen: Vec<Vec<Pos2>> = self.lines(session).into_iter().map(|pts| pts.iter().map(|&p| snap(to_screen(p))).collect()).collect();
        for (w, c) in [(3.0, t.outline_halo), (1.0, t.outline_ink)] {
            for pts in &screen {
                painter.add(PathShape::line(pts.clone(), Stroke::new(w, c)));
            }
        }
    }
}
