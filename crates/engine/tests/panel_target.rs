#![allow(clippy::unwrap_used)]
//! happypaint `engine/panel/panel-target.test.ts` (v0.267.2).

use onepaint_doc::{Document, Group, Layer, Node};
use onepaint_engine::*;
use onepaint_panel::geometry::{Pt, rect_outline};
use onepaint_panel::{PANEL_BORDER_KEY, PanelSpec, set_panel};
use std::collections::HashMap;

fn layer(id: &str) -> Layer {
    Layer { id: id.into(), ..Layer::new(id) }
}

fn border(id: &str) -> Node {
    let mut l = Layer { locked: true, ..layer(id) };
    l.extra.insert(PANEL_BORDER_KEY.into(), true.into());
    Node::Layer(l)
}

fn group(id: &str, children: Vec<Node>) -> Group {
    Group { id: id.into(), children, ..Group::new(id) }
}

/// A 100 px panel at `x`, its gutter 10 px wide.
fn panel(id: &str, x: f64, children: Vec<Node>) -> Node {
    let mut g = group(id, children);
    set_panel(&mut g, Some(PanelSpec::new(rect_outline(Pt::new(x, 0.0), Pt::new(x + 100.0, 100.0)), 10.0, 0.0)));
    Node::Group(g)
}

fn plain(id: &str) -> Node {
    Node::Layer(layer(id))
}

/// Two panels side by side (x 0-100 and 200-300), a page layer on top.
fn page() -> Vec<Node> {
    vec![
        plain("paper"),
        panel("p1", 0.0, vec![plain("a1"), plain("ink1"), border("b1")]),
        panel("p2", 200.0, vec![plain("a2"), plain("ink2"), border("b2")]),
        plain("speed"),
    ]
}

fn second(page: &mut [Node]) -> &mut Group {
    match &mut page[2] {
        Node::Group(g) => g,
        Node::Layer(_) => unreachable!(),
    }
}

fn session(root: Vec<Node>, active: &str) -> Session {
    let mut doc = Document::new(400, 200, None);
    doc.root = root;
    let mut s = Session::from_document(doc);
    s.execute(Command::SetActiveLayer { id: active.into() }).unwrap();
    s
}

fn target(root: Vec<Node>, active: &str, p: [f64; 2], last: &[(&str, &str)]) -> Option<String> {
    let last: HashMap<String, String> = last.iter().map(|(p, l)| (p.to_string(), l.to_string())).collect();
    session(root, active).panel_stroke_target(p, &last).map(|(_, l)| l)
}

const IN_2: [f64; 2] = [250.0, 50.0];
const IN_1: [f64; 2] = [50.0, 50.0];

#[test]
fn a_stroke_in_another_panel_goes_to_its_last_used_or_top_paint_layer() {
    assert_eq!(target(page(), "ink1", IN_2, &[]).as_deref(), Some("ink2"));
    assert_eq!(target(page(), "ink1", IN_2, &[("p2", "a2")]).as_deref(), Some("a2"));
    // A remembered layer that is gone or locked is skipped.
    assert_eq!(target(page(), "ink1", IN_2, &[("p2", "gone")]).as_deref(), Some("ink2"));
    let mut p = page();
    second(&mut p).children[0] = Node::Layer(Layer { locked: true, ..layer("a2") });
    assert_eq!(target(p, "ink1", IN_2, &[("p2", "a2")]).as_deref(), Some("ink2"));
}

#[test]
fn the_same_panel_keeps_the_picked_layer_but_its_border_hands_over() {
    assert_eq!(target(page(), "a1", IN_1, &[("p1", "ink1")]), None);
    assert_eq!(target(page(), "b1", IN_1, &[]).as_deref(), Some("ink1"));
}

#[test]
fn gutters_and_page_layers_keep_the_picked_layer() {
    assert_eq!(target(page(), "ink1", [150.0, 50.0], &[]), None);
    // In the frame, but in its half of the gutter.
    assert_eq!(target(page(), "ink1", [202.0, 50.0], &[]), None);
    assert_eq!(target(page(), "ink1", [210.0, 50.0], &[]).as_deref(), Some("ink2"));
    assert_eq!(target(page(), "speed", IN_2, &[]), None);
    assert_eq!(target(page(), "paper", IN_1, &[]), None);
}

#[test]
fn a_picked_panel_counts_as_being_in_it() {
    assert_eq!(target(page(), "p1", IN_2, &[]).as_deref(), Some("ink2"));
    assert_eq!(target(page(), "p1", IN_1, &[]).as_deref(), Some("ink1"));
}

#[test]
fn hidden_locked_and_empty_panels_are_left_alone() {
    let mut p = page();
    second(&mut p).visible = false;
    assert_eq!(target(p, "ink1", IN_2, &[]), None);
    let mut p = page();
    second(&mut p).extra.insert("locked".into(), true.into());
    assert_eq!(target(p, "ink1", IN_2, &[]), None);
    let (mut text, mut vector) = (layer("t"), layer("v"));
    text.extra.insert("texts".into(), serde_json::json!([{}]));
    vector.extra.insert("paths".into(), serde_json::json!([]));
    let mut p = page();
    second(&mut p).children = vec![Node::Layer(text), Node::Layer(vector), border("b2")];
    assert_eq!(target(p, "ink1", IN_2, &[]), None);
}

#[test]
fn layers_in_a_sub_group_count_unless_it_is_hidden() {
    let sub = |visible| {
        let mut p = page();
        second(&mut p).children = vec![plain("a2"), Node::Group(Group { visible, ..group("g", vec![plain("deep")]) })];
        p
    };
    assert_eq!(target(sub(true), "ink1", IN_2, &[]).as_deref(), Some("deep"));
    assert_eq!(target(sub(false), "ink1", IN_2, &[]).as_deref(), Some("a2"));
}

#[test]
fn the_topmost_of_overlapping_panels_wins_and_a_layer_knows_its_panel() {
    let two = || vec![panel("under", 0.0, vec![plain("u")]), panel("over", 50.0, vec![plain("o")])];
    assert_eq!(target(two(), "u", [75.0, 50.0], &[]).as_deref(), Some("o"));
    assert_eq!(target(two(), "o", [20.0, 50.0], &[]).as_deref(), Some("u"));
    assert_eq!(session(two(), "o").active_panel().as_deref(), Some("over"));
    assert_eq!(session(page(), "speed").active_panel(), None);
    assert_eq!(session(page(), "p1").active_panel(), None);
}
