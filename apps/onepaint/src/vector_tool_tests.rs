//! The vector toolbox of happypaint v0.259.1 to v0.260.0, driven with real
//! pointer and key events (`test-vector-tools.mjs`, `test-vector-props.mjs`).

use crate::layout::PanelId;
use crate::tool_flyout::{Pick, choose};
use crate::ui_tests::{click_with, drag, harness, key, on_vector_layer, press};
use crate::vtools::{Mode, pick};
use crate::{App, dock};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use onepaint_engine::vector::select::geometry_box;
use onepaint_engine::{Command, Tool};
use onepaint_stroke::bezier::{PathAnchor, PathFill, PathSpec, PathStroke, ShapeBlend, StrokeKind, Subpath};
use onepaint_stroke::envelope::{Envelope, EnvelopeMode, envelope_of};
use onepaint_stroke::shape::ShapeKind;

pub(crate) type H<'a> = Harness<'a, App>;

fn poly(pts: &[[f64; 2]], closed: bool) -> PathSpec {
    let paint = PathFill { color: [0.2, 0.5, 0.9], opacity: 1.0, ..Default::default() };
    let stroke = PathStroke { kind: Some(StrokeKind::Plain), size: 6.0, color: [0.1, 0.1, 0.1], opacity: 1.0, ..Default::default() };
    PathSpec {
        subpaths: vec![Subpath { anchors: pts.iter().map(|p| PathAnchor::corner(p[0], p[1])).collect(), closed }],
        fill: closed.then_some(paint),
        stroke: (!closed).then_some(stroke),
        ..Default::default()
    }
}

pub(crate) fn square(x: f64, y: f64) -> PathSpec {
    poly(&[[x, y], [x + 200.0, y], [x + 200.0, y + 200.0], [x, y + 200.0]], true)
}

pub(crate) fn setup(specs: Vec<PathSpec>) -> (H<'static>, String) {
    setup_in(harness(), specs)
}

fn setup_in(mut h: H<'static>, specs: Vec<PathSpec>) -> (H<'static>, String) {
    h.run();
    let id = on_vector_layer(&mut h);
    h.state_mut().session.execute(Command::SetPathObjects { id: id.clone(), specs, tree: None, live: false }).unwrap();
    h.run();
    (h, id)
}

pub(crate) fn mode(h: &mut H<'_>, m: Mode) {
    assert!(pick(h.state_mut(), m));
    h.run();
}

pub(crate) fn at(h: &H<'_>, d: [f64; 2]) -> Pos2 {
    let p = h.state().canvas.doc_to_win(d);
    pos2(p[0] as f32, p[1] as f32)
}

pub(crate) fn drag_doc(h: &mut H<'_>, pts: &[[f64; 2]]) {
    let win: Vec<Pos2> = pts.iter().map(|d| at(h, *d)).collect();
    h.event(Event::PointerMoved(win[0]));
    h.step();
    press(h, win[0], true, Modifiers::NONE);
    for w in win.windows(2) {
        for i in 1..=10 {
            h.event(Event::PointerMoved(w[0] + (w[1] - w[0]) * (i as f32 / 10.0)));
            h.step();
        }
    }
    press(h, win[win.len() - 1], false, Modifiers::NONE);
    h.step();
}

pub(crate) fn click(h: &mut H<'_>, d: [f64; 2]) {
    let p = at(h, d);
    click_with(h, p, Modifiers::NONE);
}

pub(crate) fn sel(h: &H<'_>) -> Vec<usize> {
    h.state().canvas.vector.sel.clone()
}

fn boxes(h: &H<'_>, id: &str) -> Vec<[f64; 4]> {
    h.state().session.paths(id).iter().filter_map(|s| geometry_box([s])).collect()
}

pub(crate) fn near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} is not {b}");
}

#[test]
fn v_selects_shapes_on_a_vector_layer_and_a_edits_points() {
    let (mut h, id) = setup(vec![square(500.0, 300.0)]);
    let paint = h.state().session.doc().root[0].id().to_string();
    h.state_mut().set_tool(Tool::Pen);
    key(&mut h, Key::V, Modifiers::NONE);
    assert_eq!((h.state().session.tool(), h.state().canvas.vector.mode), (Tool::SelectShape, Mode::Select));
    click(&mut h, [600.0, 400.0]);
    assert!(sel(&h) == [0] && !h.state().canvas.vector.nodes);
    // A: one click on a shape shows its points; A again goes back.
    key(&mut h, Key::A, Modifiers::NONE);
    assert_eq!(h.state().canvas.vector.mode, Mode::Direct);
    click(&mut h, [600.0, 400.0]);
    assert!(h.state().canvas.vector.nodes);
    key(&mut h, Key::A, Modifiers::NONE);
    assert_eq!(h.state().canvas.vector.mode, Mode::Select);
    // Ctrl+T transforms the layer, and so does V with several layers picked.
    key(&mut h, Key::T, Modifiers::COMMAND);
    assert_eq!(h.state().session.tool(), Tool::Move);
    h.state_mut().set_tool(Tool::Pen);
    h.state_mut().layer_picks = vec![id.clone(), paint.clone()];
    key(&mut h, Key::V, Modifiers::NONE);
    assert_eq!(h.state().session.tool(), Tool::Move);
    // On a paint layer V is Move.
    h.state_mut().layer_picks.clear();
    h.state_mut().set_tool(Tool::Brush);
    h.state_mut().session.execute(Command::SetActiveLayer { id: paint }).unwrap();
    h.run();
    key(&mut h, Key::V, Modifiers::NONE);
    assert_eq!(h.state().session.tool(), Tool::Move);
}

#[test]
fn group_select_takes_one_shape_then_its_group() {
    let (mut h, id) = setup(vec![square(300.0, 300.0), square(600.0, 300.0), square(900.0, 300.0)]);
    mode(&mut h, Mode::Select);
    h.state_mut().canvas.vector.select(&id, vec![0, 1]);
    crate::vops::group(h.state_mut(), false, 0.0);
    h.state_mut().canvas.vector.select(&id, vec![]);
    h.run();
    mode(&mut h, Mode::Group);
    click(&mut h, [400.0, 400.0]);
    assert_eq!(sel(&h), [0]);
    click(&mut h, [400.0, 400.0]);
    assert_eq!(sel(&h), [0, 1]);
}

#[test]
fn the_lasso_picks_what_it_goes_round() {
    let (mut h, id) = setup(vec![square(300.0, 300.0), square(800.0, 300.0)]);
    mode(&mut h, Mode::Lasso);
    let before = boxes(&h, &id);
    drag_doc(&mut h, &[[250.0, 250.0], [550.0, 250.0], [550.0, 550.0], [250.0, 550.0], [250.0, 260.0]]);
    assert_eq!(sel(&h), [0]);
    assert_eq!(boxes(&h, &id), before, "nothing moved");
}

#[test]
fn rotate_scale_and_reflect_turn_about_the_reference_point() {
    let (mut h, id) = setup(vec![poly(&[[500.0, 300.0], [700.0, 300.0], [700.0, 400.0], [500.0, 400.0]], true)]);
    mode(&mut h, Mode::Rotate);
    // Nothing picked: a notice says what to do.
    drag_doc(&mut h, &[[800.0, 350.0], [800.0, 450.0]]);
    assert!(h.state().toast.as_ref().is_some_and(|t| t.0.starts_with("Rotate: select shapes first")));
    h.state_mut().canvas.vector.select(&id, vec![0]);
    let undo = h.state().session.history_len();
    // From the right of the centre to below it: a quarter turn.
    drag_doc(&mut h, &[[800.0, 350.0], [750.0, 480.0], [600.0, 550.0]]);
    let b = boxes(&h, &id)[0];
    near(b[2], 100.0, 2.0);
    near(b[3], 200.0, 2.0);
    near(b[0] + b[2] / 2.0, 600.0, 1.0);
    assert_eq!(h.state().session.history_len(), undo + 1, "one undo step");
    // Transform Again turns it back upright.
    key(&mut h, Key::D, Modifiers::COMMAND);
    near(boxes(&h, &id)[0][2], 200.0, 3.0);

    // A click sets the reference point; Scale is about it.
    mode(&mut h, Mode::Scale);
    let b = boxes(&h, &id)[0];
    click(&mut h, [b[0], b[1]]);
    assert_eq!(h.state().session.history_len(), undo + 2, "a click changes nothing");
    drag_doc(&mut h, &[[b[0] + 100.0, b[1] + 50.0], [b[0] + 200.0, b[1] + 100.0]]);
    let c = boxes(&h, &id)[0];
    near(c[0], b[0], 2.0);
    near(c[2], b[2] * 2.0, 6.0);

    // Reflect across an upright line right of the shape.
    mode(&mut h, Mode::Reflect);
    let x = c[0] + c[2] + 30.0;
    click(&mut h, [x, c[1]]);
    drag_doc(&mut h, &[[x, c[1] + 20.0], [x, c[1] + 150.0]]);
    near(boxes(&h, &id)[0][0], x + 30.0, 4.0);
}

#[test]
fn free_transform_shears_from_a_side() {
    let (mut h, id) = setup(vec![square(500.0, 300.0)]);
    mode(&mut h, Mode::Free);
    h.state_mut().canvas.vector.select(&id, vec![0]);
    h.run();
    // The right side dragged down slants the top and bottom edges.
    drag_doc(&mut h, &[[700.0, 400.0], [700.0, 480.0]]);
    let b = boxes(&h, &id)[0];
    near(b[2], 200.0, 2.0);
    near(b[3], 280.0, 4.0);
}

#[test]
fn the_path_brushes_smooth_erase_and_join() {
    let line = |y: f64| poly(&[[300.0, y], [900.0, y]], false);
    let (mut h, id) = setup(vec![line(300.0), line(500.0)]);
    mode(&mut h, Mode::Erase);
    drag_doc(&mut h, &[[600.0, 260.0], [600.0, 340.0]]);
    assert_eq!(h.state().session.paths(&id).len(), 3, "the line splits");
    h.state_mut().session.execute(Command::Undo).unwrap();
    assert_eq!(h.state().session.paths(&id).len(), 2, "in one step");
    // Join the two right-hand ends.
    mode(&mut h, Mode::Join);
    drag_doc(&mut h, &[[900.0, 300.0], [900.0, 500.0]]);
    let specs = h.state().session.paths(&id);
    assert!(specs.len() == 1 && !specs[0].subpaths[0].closed && specs[0].subpaths[0].anchors.len() == 4, "{specs:?}");
    // And its own two ends.
    drag_doc(&mut h, &[[300.0, 300.0], [300.0, 500.0]]);
    assert!(h.state().session.paths(&id)[0].subpaths[0].closed);
    // Smooth off the outline says how; along a zigzag it changes it.
    let zig: Vec<[f64; 2]> = (0..20).map(|i| [300.0 + 30.0 * f64::from(i), if i % 2 == 0 { 600.0 } else { 612.0 }]).collect();
    h.state_mut()
        .session
        .execute(Command::SetPathObjects { id: id.clone(), specs: vec![poly(&zig, false)], tree: None, live: false })
        .unwrap();
    mode(&mut h, Mode::Smooth);
    let before = h.state().session.paths(&id);
    drag_doc(&mut h, &[[300.0, 200.0], [500.0, 200.0]]);
    assert_eq!(h.state().session.paths(&id), before);
    assert!(h.state().toast.as_ref().is_some_and(|t| t.0.starts_with("Smooth:")));
    drag_doc(&mut h, &[[300.0, 606.0], [870.0, 606.0]]);
    let after = h.state().session.paths(&id);
    assert!(after[0].subpaths[0].anchors.len() < before[0].subpaths[0].anchors.len(), "fewer points");
}

#[test]
fn a_locked_layer_keeps_its_shapes() {
    let (mut h, id) = setup(vec![square(500.0, 300.0)]);
    let props = onepaint_engine::LayerProps { locked: Some(true), ..Default::default() };
    h.state_mut().session.execute(Command::SetLayerProps { id: id.clone(), props }).unwrap();
    h.run();
    let before = h.state().session.paths(&id);
    for m in [Mode::Rotate, Mode::Scale, Mode::Reflect, Mode::Free, Mode::Distort, Mode::Smooth, Mode::Erase, Mode::Join] {
        mode(&mut h, m);
        h.state_mut().canvas.vector.select(&id, vec![0]);
        drag_doc(&mut h, &[[480.0, 350.0], [720.0, 390.0]]);
        assert_eq!(h.state().session.paths(&id), before, "{m:?}");
    }
}

#[test]
fn type_on_a_path_starts_with_a_click_on_an_outline() {
    let (mut h, _) = setup(vec![square(500.0, 300.0)]);
    mode(&mut h, Mode::TypePath);
    click(&mut h, [200.0, 200.0]);
    assert_eq!(h.state().session.tool(), Tool::SelectShape);
    click(&mut h, [600.0, 300.0]);
    assert_eq!(h.state().session.tool(), Tool::Text);
    let app = h.state();
    assert!(app.session.texts(app.session.active())[0].on_path.is_some());
}

#[test]
fn arc_spiral_and_grid_are_unfilled_shapes_on_a_vector_layer() {
    let (mut h, id) = setup(Vec::new());
    h.state_mut().canvas.options.shape_fill = true;
    for (n, kind) in [ShapeKind::Arc, ShapeKind::Spiral, ShapeKind::Grid].into_iter().enumerate() {
        choose(h.state_mut(), Pick::Shape(kind), 0.0);
        h.run();
        drag_doc(&mut h, &[[400.0, 300.0], [700.0, 500.0]]);
        let specs = h.state().session.paths(&id);
        assert_eq!(specs.len(), n + 1, "{kind:?}: one object");
        assert!(specs[n].fill.is_none() && specs[n].stroke.is_some(), "{kind:?}");
    }
    // On a paint layer nothing is drawn; the notice makes a vector layer.
    let paint = h.state().session.doc().root[0].id().to_string();
    h.state_mut().session.execute(Command::SetActiveLayer { id: paint }).unwrap();
    h.run();
    choose(h.state_mut(), Pick::Shape(ShapeKind::Spiral), 0.0);
    h.step();
    let (n, layers) = (h.state().session.history_len(), h.state().session.doc().root.len());
    drag_doc(&mut h, &[[400.0, 300.0], [700.0, 500.0]]);
    assert_eq!(h.state().session.history_len(), n);
    h.get_by_label("New vector layer above").click();
    h.run();
    let app = h.state();
    assert_eq!(app.session.doc().root.len(), layers + 1);
    assert!(app.session.is_path_layer(app.session.active()) && app.session.tool() == Tool::Shape);
}

#[test]
fn the_zoom_tool_clicks_and_drags() {
    let mut h = harness();
    h.run();
    h.state_mut().set_tool(Tool::Zoom);
    h.run();
    let c = h.state().canvas.screen_rect.center();
    let scale = |h: &H<'_>| h.state().canvas.view.scale;
    let under = |h: &H<'_>| {
        let app = h.state();
        app.canvas.view.screen_to_doc([f64::from(c.x - app.canvas.stage.left()), f64::from(c.y - app.canvas.stage.top())])
    };
    let (s0, d0) = (scale(&h), under(&h));
    click_with(&mut h, c, Modifiers::NONE);
    near(scale(&h), s0 * 2.0, 1e-6);
    near(under(&h)[0], d0[0], 0.01);
    click_with(&mut h, c, Modifiers::ALT);
    near(scale(&h), s0, 1e-6);
    drag(&mut h, c, c + egui::vec2(200.0, 0.0));
    near(scale(&h), s0 * 2.0, 1e-3);
    near(under(&h)[0], d0[0], 0.01);
    assert_eq!(h.state().session.history_len(), 0, "nothing painted");
}

#[test]
fn the_vector_toolbar_can_be_customised() {
    let (mut h, _) = setup(Vec::new());
    h.get_by_label("Vector tools").click();
    h.run();
    assert!(h.state().customise_dock);
    // A pointer moves before it clicks; the dialog's height settles on that frame.
    h.event(Event::PointerMoved(pos2(600.0, 400.0)));
    h.run();
    for tool in [
        "Scissors and Knife",
        "Width",
        "Shape Builder",
        "Free Transform",
        "Rotate",
        "Reflect",
        "Scale",
        "Distort",
        "Blend",
        "Puppet Warp",
        "Repeat",
        "Rectangle",
        "Connector",
    ] {
        let name = h.query_all_by_label(tool).last().unwrap_or_else(|| panic!("{tool}"));
        name.click();
        h.run();
    }
    h.get_by_label("Done").click();
    h.run();
    assert_eq!(h.state().layout.hidden_tools.len(), 13, "{:?}", h.state().layout.hidden_tools);
    assert!(h.query_all_by_label_contains("(Modify tools)").count() == 0, "an empty group leaves");
    assert!(h.query_by_label("Ellipse (Shapes tools)").is_some(), "the next tool takes the button");
    h.state_mut().customise_dock = true;
    h.run();
    h.get_by_label("Reset").click();
    h.run();
    h.get_by_label("Done").click();
    h.run();
    assert!(h.state().layout.hidden_tools.is_empty() && !h.state().customise_dock);
    assert!(h.query_by_label("Scissors and Knife (Modify tools)").is_some());
}

#[test]
fn properties_follow_the_selected_shapes() {
    let (mut h, id) = setup(vec![square(500.0, 300.0), PathSpec { blend: Some(ShapeBlend::Screen), ..square(800.0, 300.0) }]);
    mode(&mut h, Mode::Select);
    dock::set_panel_open(h.state_mut(), PanelId::Properties, true);
    h.run();
    assert!(h.query_by_label("No shapes selected").is_some());
    h.state_mut().canvas.vector.select(&id, vec![0]);
    h.run();
    assert!(h.query_by_label("1 shape selected").is_some());
    let undo = h.state().session.history_len();
    crate::vprops::set_look(h.state_mut(), None, Some(0.5), Some(ShapeBlend::Multiply));
    h.run();
    let s = &h.state().session.paths(&id)[0];
    assert_eq!((s.opacity, s.blend), (Some(0.5), Some(ShapeBlend::Multiply)));
    assert_eq!(h.state().session.history_len(), undo + 1);
    // Full opacity and Normal leave nothing in the file.
    crate::vprops::set_look(h.state_mut(), None, Some(1.0), Some(ShapeBlend::Normal));
    let s = h.state().session.paths(&id)[0].clone();
    assert_eq!((s.opacity, s.blend), (None, None));

    // Two shapes that differ read mixed.
    h.state_mut().canvas.vector.select(&id, vec![0, 1]);
    h.run();
    assert!(h.query_by_label("2 shapes selected").is_some());
    crate::vprops::set_look(h.state_mut(), None, None, Some(ShapeBlend::Darken));
    h.run();
    assert!(h.state().session.paths(&id).iter().all(|s| s.blend == Some(ShapeBlend::Darken)), "one choice sets both");

    // Shapes that differ in opacity: the field reads mixed, and typing the
    // value it would fall back to still sets it.
    let look = [PathSpec { opacity: Some(0.3), ..square(500.0, 300.0) }, square(800.0, 300.0)];
    h.state_mut().session.execute(Command::SetPathObjects { id: id.clone(), specs: look.to_vec(), tree: None, live: false }).unwrap();
    h.state_mut().canvas.vector.select(&id, vec![0, 1]);
    h.run();
    let field = h
        .get_all_by_role_and_label(egui::accesskit::Role::SpinButton, "Opacity")
        .find(|n| n.value().as_deref() == Some("mixed"))
        .expect("the shape's opacity reads mixed")
        .rect();
    click_with(&mut h, field.center(), Modifiers::NONE);
    key(&mut h, Key::A, Modifiers::COMMAND);
    h.event(Event::Text("100".into()));
    h.step();
    key(&mut h, Key::Enter, Modifiers::NONE);
    assert!(h.state().session.paths(&id).iter().all(|s| s.opacity.is_none()));

    // A typed width, with arithmetic, about the reference point.
    h.state_mut().canvas.vector.select(&id, vec![0]);
    h.state_mut().settings.transform_ref = onepaint_engine::transform_numeric::RefPoint::TOP_LEFT;
    h.run();
    let w = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "W").rect().center();
    click_with(&mut h, w, Modifiers::NONE);
    key(&mut h, Key::A, Modifiers::COMMAND);
    h.event(Event::Text("*2".into()));
    h.step();
    key(&mut h, Key::Enter, Modifiers::NONE);
    let b = boxes(&h, &id)[0];
    near(b[0], 500.0, 0.01);
    near(b[2], 400.0, 0.01);
}

/// A clipping group: a big square under a small one that clips it, at the top
/// of the layer.
fn clip_group(h: &mut H<'_>, id: &str) {
    use onepaint_engine::vector::tree::{Group, VectorNode};
    let named = |id: &str, s: PathSpec| PathSpec { id: Some(id.into()), ..s };
    let mask = poly(&[[320.0, 120.0], [380.0, 120.0], [380.0, 180.0], [320.0, 180.0]], true);
    let specs = vec![named("loose", square(20.0, 400.0)), named("art", square(300.0, 100.0)), named("mask", mask)];
    let shape = |id: &str| VectorNode::Shape { id: id.into() };
    let group = Group { id: "g".into(), name: "Clip".into(), clip: true, ..Default::default() };
    let tree = Some(vec![shape("loose"), VectorNode::Group { group, children: vec![shape("art"), shape("mask")] }]);
    h.state_mut().session.execute(Command::SetPathObjects { id: id.into(), specs, tree, live: false }).unwrap();
    h.state_mut().set_tool(Tool::SelectShape);
    h.run();
}

/// The groups on a layer: name, clips, and how many shapes.
fn groups(h: &H<'_>, id: &str) -> Vec<(String, bool, usize)> {
    use onepaint_engine::vector::tree::{VectorNode, flatten_ids};
    let nodes = h.state().session.vector_tree(id).unwrap_or_default();
    nodes
        .iter()
        .filter_map(|n| match n {
            VectorNode::Group { group, children } => Some((group.name.clone(), group.clip, flatten_ids(children).len())),
            VectorNode::Shape { .. } => None,
        })
        .collect()
}

fn alpha(h: &H<'_>, id: &str, x: i32, y: i32) -> f32 {
    h.state().session.doc().layer(id).unwrap().pixels.get(x, y)[3]
}

#[test]
fn a_duplicated_clipping_group_is_a_second_group_and_the_first_still_shows() {
    let (mut h, id) = setup(vec![]);
    clip_group(&mut h, &id);
    let clip = ("Clip".to_string(), true, 2);
    assert_eq!(alpha(&h, &id, 330, 125), 1.0);
    click(&mut h, [350.0, 150.0]);
    assert_eq!(h.state().canvas.vector.sel, [1, 2]);
    assert!(crate::vselect::duplicate(h.state_mut()));
    assert_eq!(groups(&h, &id), [clip.clone(), clip.clone()]);
    assert_eq!(h.state().canvas.vector.sel, [3, 4]);
    assert_eq!(alpha(&h, &id, 322, 122), 1.0, "outside the copy's mask, inside the original's");
    assert_eq!(alpha(&h, &id, 388, 188), 1.0, "the copy shows too");

    // One shape of the group alone goes in at the top, as a plain shape.
    h.state_mut().session.execute(Command::Undo).unwrap();
    let layer = id.clone();
    h.state_mut().canvas.vector.select(&layer, vec![1]);
    assert!(crate::vselect::duplicate(h.state_mut()));
    assert_eq!(groups(&h, &id), std::slice::from_ref(&clip));
    assert_eq!(h.state().canvas.vector.sel, [3]);
    assert_eq!(alpha(&h, &id, 322, 122), 1.0);
    assert_eq!(alpha(&h, &id, 480, 280), 1.0, "not clipped by the group it came from");
}

#[test]
fn alt_drag_copies_a_clipping_group_as_a_group_of_its_own() {
    let (mut h, id) = setup(vec![]);
    clip_group(&mut h, &id);
    let steps = h.state().session.history_len();
    let (a, b) = (at(&h, [350.0, 150.0]), at(&h, [350.0, 450.0]));
    h.event(Event::PointerMoved(a));
    h.step();
    press(&mut h, a, true, Modifiers::ALT);
    for i in 1..=10 {
        h.event_modifiers(Event::PointerMoved(a + (b - a) * (i as f32 / 10.0)), Modifiers::ALT);
        h.step();
    }
    press(&mut h, b, false, Modifiers::ALT);
    h.run();
    assert_eq!(h.state().session.paths(&id).len(), 5, "one copy, however many frames the drag had");
    assert_eq!(groups(&h, &id).len(), 2);
    assert_eq!(h.state().canvas.vector.sel, [3, 4]);
    assert_eq!(h.state().session.history_len(), steps + 1);
    assert_eq!((alpha(&h, &id, 350, 150), alpha(&h, &id, 350, 450)), (1.0, 1.0));
    h.state_mut().session.execute(Command::Undo).unwrap();
    assert_eq!((h.state().session.paths(&id).len(), groups(&h, &id).len()), (3, 1));
}

#[test]
fn a_cut_or_copied_group_pastes_as_a_group_on_any_layer() {
    let (mut h, id) = setup(vec![]);
    clip_group(&mut h, &id);
    click(&mut h, [350.0, 150.0]);
    assert!(crate::vselect::copy(h.state_mut(), true));
    assert!(groups(&h, &id).is_empty());
    assert!(crate::vselect::paste(h.state_mut()));
    assert_eq!(groups(&h, &id), [("Clip".to_string(), true, 2)]);
    assert_eq!((alpha(&h, &id, 350, 150), alpha(&h, &id, 450, 250)), (1.0, 0.0), "back in place, still clipped");

    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let other = h.state().session.active().to_string();
    assert!(crate::vselect::paste(h.state_mut()));
    assert_eq!(groups(&h, &other), [("Clip".to_string(), true, 2)]);
    assert_eq!(alpha(&h, &other, 450, 250), 0.0);
}

fn envelope(h: &H<'_>, id: &str, i: usize) -> Option<Envelope> {
    envelope_of(&h.state().session.paths(id)[i]).cloned()
}

fn corner_at(h: &H<'_>, id: &str, i: usize, want: [f64; 2]) {
    let g = onepaint_stroke::corners::geometry_of(&h.state().session.paths(id)[i]).into_owned();
    let d = g[0].anchors.iter().map(|a| (a.x - want[0]).hypot(a.y - want[1])).fold(f64::INFINITY, f64::min);
    assert!(d < 1.5, "no corner within 1.5 px of {want:?}: {d}");
}

/// happypaint `vector-distort-2026-12-27`: Free distort.
#[test]
fn distort_bends_the_selected_shape_and_stays_editable() {
    let (mut h, id) = setup(vec![square(500.0, 300.0)]);
    mode(&mut h, Mode::Distort);
    // Nothing selected: a press beside the shapes says what to do.
    drag_doc(&mut h, &[[200.0, 200.0], [220.0, 200.0]]);
    assert!(h.state().toast.as_ref().is_some_and(|t| t.0.starts_with("Distort: select shapes first")));
    click(&mut h, [600.0, 400.0]);
    assert_eq!(sel(&h), [0]);
    let flat = h.state().session.paths(&id);
    let steps = h.state().session.history_len();
    // A click on a point changes nothing.
    click(&mut h, [700.0, 300.0]);
    assert_eq!((h.state().session.paths(&id), h.state().session.history_len()), (flat.clone(), steps));
    // The top right point: the corner follows it, the stored points don't.
    drag_doc(&mut h, &[[700.0, 300.0], [760.0, 260.0]]);
    let env = envelope(&h, &id, 0).unwrap();
    assert_eq!((env.mode, env.pts.len(), env.group), (EnvelopeMode::Free, 4, None));
    corner_at(&h, &id, 0, [760.0, 260.0]);
    assert_eq!(h.state().session.paths(&id)[0].subpaths, flat[0].subpaths);
    assert_eq!(h.state().session.history_len(), steps + 1, "one undo step");
    // The selection's box is the bent outline's.
    assert!(boxes(&h, &id)[0][2] > 255.0);
    // The same point again, from where it is now.
    drag_doc(&mut h, &[[760.0, 260.0], [740.0, 280.0]]);
    corner_at(&h, &id, 0, [740.0, 280.0]);
    // Moving the shape takes the bend along.
    drag_doc(&mut h, &[[600.0, 400.0], [650.0, 450.0]]);
    let to = envelope(&h, &id, 0).unwrap().pts[1];
    assert!((to[0] - 790.0).abs() < 8.0 && (to[1] - 330.0).abs() < 8.0, "{to:?}");
    corner_at(&h, &id, 0, to);
    for _ in 0..3 {
        h.state_mut().session.execute(Command::Undo).unwrap();
    }
    assert_eq!(h.state().session.paths(&id), flat);
}

#[test]
fn distort_options_change_the_grid_reset_and_expand_it() {
    let (mut h, id) = setup(vec![square(500.0, 300.0)]);
    mode(&mut h, Mode::Distort);
    h.state_mut().canvas.vector.distort.mode = EnvelopeMode::Perspective;
    click(&mut h, [600.0, 400.0]);
    // Perspective: straight sides stay single segments.
    drag_doc(&mut h, &[[500.0, 300.0], [550.0, 300.0]]);
    let g = onepaint_stroke::corners::geometry_of(&h.state().session.paths(&id)[0]).into_owned();
    assert!(g[0].anchors.len() == 4 && g[0].anchors.iter().all(|a| !a.has_in() && !a.has_out()));
    // A mesh in its place keeps the look, and its middle point bends it.
    h.get_by_label("Distort kind").click();
    h.run();
    h.get_by_label("Mesh").click();
    h.run();
    let env = envelope(&h, &id, 0).unwrap();
    assert_eq!((env.mode, env.rows, env.cols, env.pts.len()), (EnvelopeMode::Mesh, 2, 2, 9));
    corner_at(&h, &id, 0, [550.0, 300.0]);
    let top = env.pts[1];
    drag_doc(&mut h, &[top, [top[0], top[1] - 40.0]]);
    let bent = envelope(&h, &id, 0).unwrap();
    near(bent.pts[1][1], top[1] - 40.0, 1.5);
    assert!(onepaint_stroke::corners::geometry_of(&h.state().session.paths(&id)[0])[0].anchors.iter().any(|a| a.has_out()));
    // Reset takes it off; undo brings it back; Expand makes it real.
    h.get_by_label("Reset").click();
    h.run();
    assert_eq!(h.state().session.paths(&id)[0].effects, None);
    h.state_mut().session.execute(Command::Undo).unwrap();
    h.run();
    assert_eq!(envelope(&h, &id, 0), Some(bent));
    let drawn = onepaint_stroke::corners::geometry_of(&h.state().session.paths(&id)[0]).into_owned();
    h.get_by_label("Expand").click();
    h.run();
    let spec = h.state().session.paths(&id)[0].clone();
    assert_eq!((spec.effects, spec.subpaths), (None, drawn));
}

#[test]
fn shapes_distorted_together_share_one_grid() {
    let (mut h, id) = setup(vec![square(300.0, 300.0), square(700.0, 300.0)]);
    mode(&mut h, Mode::Distort);
    h.state_mut().canvas.vector.select(&id, vec![0, 1]);
    h.run();
    drag_doc(&mut h, &[[900.0, 500.0], [960.0, 560.0]]);
    let (a, b) = (envelope(&h, &id, 0).unwrap(), envelope(&h, &id, 1).unwrap());
    assert!(a == b && a.group.is_some());
    corner_at(&h, &id, 1, [960.0, 560.0]);
    // Appearance lists it and can hide it and take it off.
    h.state_mut().canvas.vector.select(&id, vec![0]);
    dock::set_panel_open(h.state_mut(), PanelId::Appearance, true);
    h.run();
    h.get_by_label("Free distort");
    crate::appearance_ui::change_effect(h.state_mut(), crate::appearance_ui::Fx::Distort, false, 0.0, |_| false);
    assert!(envelope(&h, &id, 0).is_none() && envelope(&h, &id, 1).is_some());
}

fn colour(s: &PathSpec) -> [f32; 3] {
    s.fill.as_ref().map(|f| f.color).unwrap_or_default()
}

/// (blends, steps, shapes) on the layer.
fn blends(h: &H<'_>, id: &str) -> (usize, usize, usize) {
    use onepaint_engine::vector::{blend, edit};
    let (s, specs) = (&h.state().session, h.state().session.paths(id));
    let all = edit::list_groups(s.vector_tree(id).as_deref());
    let n = all.iter().filter(|g| blend::blend_of(&g.group).is_some()).count();
    (n, specs.iter().filter(|s| blend::is_step(s)).count(), specs.len())
}

pub(crate) fn middle(h: &H<'_>, id: &str, i: usize) -> [f64; 2] {
    let b = boxes(h, id)[i];
    [b[0] + b[2] / 2.0, b[1] + b[3] / 2.0]
}

pub(crate) fn undo(h: &mut H<'_>) {
    h.state_mut().session.execute(Command::Undo).unwrap();
    h.run();
}

pub(crate) fn choose_in(h: &mut H<'_>, list: &str, item: &str) {
    h.get_by_label(list).click();
    h.run();
    h.get_by_label(item).click();
    h.run();
}

/// A click at `d` shows `notice` (read before it times out).
fn says(h: &mut H<'_>, d: [f64; 2], notice: &str) {
    drag_doc(h, &[d, d]);
    let got = h.state().toast.as_ref().map(|t| t.0.clone());
    assert!(got.as_ref().is_some_and(|t| t.starts_with(notice)), "{got:?}");
}

/// A red square at the left and a blue one at the right, centres 600 px apart.
fn two_ends() -> Vec<PathSpec> {
    let mut a = square(200.0, 300.0);
    let mut b = square(800.0, 300.0);
    for (s, c) in [(&mut a, [1.0, 0.0, 0.0]), (&mut b, [0.0, 0.0, 1.0])] {
        s.fill.as_mut().unwrap().color = c;
    }
    vec![a, b]
}

/// happypaint `vector-blend-2026-12-28`, checks 1 to 5.
#[test]
fn the_blend_tool_blends_two_clicked_shapes_and_stays_live() {
    let (mut h, id) = setup(two_ends());
    mode(&mut h, Mode::Blend);
    h.get_by_label("Blend: click one shape, then the shape to blend it to");
    let n = h.state().session.history_len();
    says(&mut h, [100.0, 100.0], "Blend: click one shape");
    // The same shape twice still waits for another one.
    click(&mut h, [300.0, 400.0]);
    click(&mut h, [300.0, 400.0]);
    assert_eq!((blends(&h, &id), sel(&h)), ((0, 0, 2), vec![0]));
    click(&mut h, [900.0, 400.0]);
    h.run();
    assert_eq!((blends(&h, &id), sel(&h)), ((1, 5, 7), (0..7).collect()));
    assert_eq!(h.state().session.history_len(), n + 1);
    assert_eq!((middle(&h, &id, 3), colour(&h.state().session.paths(&id)[3])), ([600.0, 400.0], [0.5, 0.0, 0.5]));

    // Moving an end takes the steps along; moving it all keeps the blend.
    mode(&mut h, Mode::Group);
    click(&mut h, [100.0, 100.0]);
    drag_doc(&mut h, &[[950.0, 450.0], [950.0, 550.0]]);
    assert_eq!((blends(&h, &id), sel(&h)), ((1, 5, 7), vec![6]));
    near(middle(&h, &id, 6)[1], 500.0, 1.5);
    near(middle(&h, &id, 3)[1], 450.0, 1.5);
    mode(&mut h, Mode::Select);
    click(&mut h, [100.0, 100.0]);
    drag_doc(&mut h, &[[250.0, 350.0], [250.0, 300.0]]);
    assert_eq!((blends(&h, &id), sel(&h).len()), ((1, 5, 7), 7));
    near(middle(&h, &id, 0)[1], 350.0, 1.5);
    near(middle(&h, &id, 6)[1], 450.0, 1.5);
}

/// Checks 3 and 5: the options bar, and the selection when the steps' number
/// changes.
#[test]
fn blend_options_change_the_steps_and_the_selection_follows() {
    let (mut h, id) = setup(two_ends());
    h.state_mut().canvas.vector.select(&id, vec![0, 1]);
    key(&mut h, Key::B, Modifiers::COMMAND | Modifiers::ALT);
    h.run();
    assert_eq!(blends(&h, &id), (1, 5, 7));
    choose_in(&mut h, "Blend spacing", "Specified distance");
    assert_eq!((blends(&h, &id).1, sel(&h).len()), (29, 31), "every 20 px of 600");
    undo(&mut h);
    assert_eq!((blends(&h, &id).1, sel(&h).len()), (5, 7), "the whole blend is still selected");
    choose_in(&mut h, "Blend spacing", "Specified distance");
    // A distance: an end dragged away keeps the count until it is let go.
    mode(&mut h, Mode::Group);
    click(&mut h, [100.0, 100.0]);
    drag_doc(&mut h, &[[950.0, 450.0], [750.0, 450.0]]);
    h.run();
    let after = blends(&h, &id);
    assert_eq!((after.0, after.1), (1, 19), "every 20 px of 400");
    assert_eq!(sel(&h), [after.2 - 1], "the dragged end is still the one selected");
    near(middle(&h, &id, after.2 - 1)[0], 700.0, 1.5);
    undo(&mut h);
    assert_eq!((blends(&h, &id).1, sel(&h)), (29, vec![30]));
}

/// Checks 6 to 8: a spine and back, Reverse, Release, Expand.
#[test]
fn a_blend_follows_a_spine_and_can_be_released_or_expanded() {
    let bend = poly(&[[300.0, 400.0], [600.0, 100.0], [900.0, 400.0]], false);
    let (mut h, id) = setup([two_ends(), vec![bend]].concat());
    h.state_mut().canvas.vector.select(&id, vec![0, 1]);
    crate::vblend::make(h.state_mut(), 0.0);
    h.run();
    crate::vblend::act(h.state_mut(), crate::vblend::Act::Spine, 0.0);
    assert!(h.state().toast.as_ref().is_some_and(|t| t.0.starts_with("Replace Spine: select")));
    h.state_mut().canvas.vector.select(&id, (0..8).collect());
    h.run();
    h.get_by_label("Spine").click();
    h.run();
    assert_eq!(blends(&h, &id), (1, 5, 8));
    near(middle(&h, &id, 3)[1], 100.0, 3.0);
    assert!(h.state().session.paths(&id)[7].stroke.is_none(), "the spine lost its paint");
    h.get_by_label("Straight").click();
    h.run();
    assert_eq!(blends(&h, &id), (1, 5, 7), "the spine went with it");
    near(middle(&h, &id, 3)[1], 400.0, 0.1);
    h.get_by_label("Reverse").click();
    h.run();
    assert_eq!(colour(&h.state().session.paths(&id)[0]), [0.0, 0.0, 1.0]);
    h.get_by_label("Release").click();
    h.run();
    assert_eq!((blends(&h, &id), sel(&h)), ((0, 0, 2), vec![0, 1]));
    undo(&mut h);
    assert_eq!(blends(&h, &id), (1, 5, 7));
    h.state_mut().canvas.vector.select(&id, vec![0]);
    h.run();
    h.get_by_label("Expand").click();
    h.run();
    assert_eq!((blends(&h, &id), sel(&h).len()), ((0, 0, 7), 7));
}

/// Check 4c, and what can't be blended.
#[test]
fn a_copied_blend_is_another_blend_and_a_locked_layer_refuses() {
    let (mut h, id) = setup(two_ends());
    crate::vblend::make(h.state_mut(), 0.0);
    assert!(h.state().toast.as_ref().is_some_and(|t| t.0.starts_with("Select two or more shapes")));
    h.state_mut().canvas.vector.select(&id, vec![0, 1]);
    crate::vblend::make(h.state_mut(), 0.0);
    h.run();
    crate::vblend::make(h.state_mut(), 0.0);
    assert!(h.state().toast.as_ref().is_some_and(|t| t.0.starts_with("Blend needs two or more single shapes")));
    assert!(crate::vselect::duplicate(h.state_mut()));
    h.run();
    assert_eq!((blends(&h, &id), sel(&h)), ((2, 10, 14), (7..14).collect()));
    undo(&mut h);
    // Alt+drag.
    h.state_mut().canvas.vector.select(&id, (0..7).collect());
    let (a, b) = (at(&h, [250.0, 350.0]), at(&h, [250.0, 600.0]));
    h.event_modifiers(Event::PointerMoved(a), Modifiers::ALT);
    h.step();
    press(&mut h, a, true, Modifiers::ALT);
    for i in 1..=10 {
        h.event_modifiers(Event::PointerMoved(a + (b - a) * (i as f32 / 10.0)), Modifiers::ALT);
        h.step();
    }
    press(&mut h, b, false, Modifiers::ALT);
    h.run();
    assert_eq!((blends(&h, &id), sel(&h)), ((2, 10, 14), (7..14).collect()));
    undo(&mut h);
    let props = onepaint_engine::LayerProps { locked: Some(true), ..Default::default() };
    h.state_mut().session.execute(Command::SetLayerProps { id: id.clone(), props }).unwrap();
    crate::vblend::act(h.state_mut(), crate::vblend::Act::Release, 0.0);
    assert_eq!(blends(&h, &id), (1, 5, 7));
    mode(&mut h, Mode::Blend);
    says(&mut h, [300.0, 400.0], "Layer is locked");
}

fn puppet(h: &H<'_>, id: &str, i: usize) -> Option<onepaint_stroke::puppet::Puppet> {
    onepaint_stroke::puppet::stored_puppet(&h.state().session.paths(id)[i]).cloned()
}

fn pins(h: &H<'_>, id: &str) -> usize {
    puppet(h, id, 0).map_or(0, |w| w.pins.len())
}

fn alt_click(h: &mut H<'_>, d: [f64; 2]) {
    let p = at(h, d);
    h.event_modifiers(Event::PointerMoved(p), Modifiers::ALT);
    h.step();
    press(h, p, true, Modifiers::ALT);
    press(h, p, false, Modifiers::ALT);
    h.run();
}

/// happypaint `vector-puppet-2026-12-28`, checks 1 to 6 and 8.
#[test]
fn puppet_pins_bend_the_selected_shape_and_stay_editable() {
    let (mut h, id) = setup(vec![square(400.0, 400.0)]);
    mode(&mut h, Mode::Puppet);
    h.get_by_label("Puppet Warp: select shapes, then click on them to add pins");
    says(&mut h, [200.0, 200.0], "Puppet Warp: select shapes first");
    click(&mut h, [500.0, 500.0]);
    assert_eq!((sel(&h), pins(&h, &id)), (vec![0], 0), "the first click selects");
    let (flat, steps) = (h.state().session.paths(&id)[0].subpaths.clone(), h.state().session.history_len());
    // Clicks put pins and don't move the shape.
    for (k, c) in [[400.0, 400.0], [600.0, 400.0], [400.0, 600.0]].into_iter().enumerate() {
        click(&mut h, c);
        assert_eq!((pins(&h, &id), h.state().session.history_len()), (k + 1, steps + k + 1));
    }
    for c in [[400.0, 400.0], [600.0, 600.0]] {
        corner_at(&h, &id, 0, c);
    }
    h.get_by_label("3 pins");
    // A press with no pin under it puts one and drags it: one undo step.
    drag_doc(&mut h, &[[600.0, 600.0], [660.0, 660.0]]);
    assert_eq!((pins(&h, &id), h.state().session.history_len()), (4, steps + 4));
    for c in [[660.0, 660.0], [400.0, 400.0], [600.0, 400.0], [400.0, 600.0]] {
        corner_at(&h, &id, 0, c);
    }
    assert_eq!(h.state().session.paths(&id)[0].subpaths, flat, "its own points stay");
    assert!(alpha(&h, &id, 640, 640) > 0.9, "the pixels follow");
    undo(&mut h);
    assert_eq!(pins(&h, &id), 3);
    corner_at(&h, &id, 0, [600.0, 600.0]);
    h.state_mut().session.execute(Command::Redo).unwrap();
    h.run();
    // The same pin again: moved, not another.
    drag_doc(&mut h, &[[660.0, 660.0], [700.0, 620.0]]);
    assert_eq!(pins(&h, &id), 4);
    corner_at(&h, &id, 0, [700.0, 620.0]);
    // Alt+click takes a pin away; Delete the picked one, not the shape.
    alt_click(&mut h, [400.0, 600.0]);
    assert_eq!(pins(&h, &id), 3);
    drag_doc(&mut h, &[[600.0, 400.0], [610.0, 390.0]]);
    key(&mut h, Key::Delete, Modifiers::NONE);
    h.run();
    assert_eq!((h.state().session.paths(&id).len(), pins(&h, &id)), (1, 2));
    // Moving the shape takes the bend along exactly.
    let before = onepaint_stroke::corners::geometry_of(&h.state().session.paths(&id)[0]).into_owned();
    mode(&mut h, Mode::Select);
    drag_doc(&mut h, &[[500.0, 500.0], [600.0, 500.0]]);
    let s = h.state().session.paths(&id)[0].clone();
    let (dx, dy) = (s.subpaths[0].anchors[0].x - 400.0, s.subpaths[0].anchors[0].y - 400.0);
    let after = onepaint_stroke::corners::geometry_of(&s).into_owned();
    assert!(dx > 90.0 && before[0].anchors.len() == after[0].anchors.len());
    for (a, b) in before[0].anchors.iter().zip(&after[0].anchors) {
        near(b.x - a.x, dx, 1e-6);
        near(b.y - a.y, dy, 1e-6);
    }
}

/// Checks 7, 9 and 11.
#[test]
fn puppet_options_and_shapes_that_share_pins() {
    let (mut h, id) = setup(vec![square(300.0, 300.0), square(700.0, 300.0)]);
    mode(&mut h, Mode::Puppet);
    h.state_mut().canvas.vector.select(&id, vec![0, 1]);
    h.run();
    click(&mut h, [310.0, 310.0]);
    drag_doc(&mut h, &[[900.0, 500.0], [960.0, 560.0]]);
    let (a, b) = (puppet(&h, &id, 0).unwrap(), puppet(&h, &id, 1).unwrap());
    assert!(a == b && a.group.is_some() && a.pins.len() == 2);
    corner_at(&h, &id, 1, [960.0, 560.0]);
    h.get_by_label("Stretch").click();
    h.run();
    assert!(puppet(&h, &id, 0).unwrap().stretch && puppet(&h, &id, 1).unwrap().stretch);
    undo(&mut h);
    h.get_by_label("Reset").click();
    h.run();
    assert_eq!(pins(&h, &id), 2);
    corner_at(&h, &id, 1, [900.0, 500.0]);
    undo(&mut h);
    h.get_by_label("Expand").click();
    h.run();
    let s = h.state().session.paths(&id)[1].clone();
    assert_eq!(s.effects, None);
    assert!(s.subpaths[0].anchors.iter().any(|a| (a.x - 960.0).hypot(a.y - 560.0) < 1.5), "{:?}", s.subpaths);
    undo(&mut h);
    // Appearance lists it, and hides it.
    h.state_mut().canvas.vector.select(&id, vec![0]);
    dock::set_panel_open(h.state_mut(), PanelId::Appearance, true);
    h.run();
    h.get_by_label("Puppet warp, 2 pins");
    dock::set_panel_open(h.state_mut(), PanelId::Appearance, false);
    h.run();
    h.get_by_label("Remove").click();
    h.run();
    assert!(puppet(&h, &id, 0).is_none() && puppet(&h, &id, 1).is_some());
}

/// Check 12: a finger lands a little off, and a second finger is a pinch,
/// which leaves no pin.
#[test]
fn puppet_pins_by_touch() {
    use egui::{TouchDeviceId, TouchId, TouchPhase};
    // Frames short enough that a tap isn't a touch-and-hold.
    let frames = Harness::builder().with_size(vec2(1200.0, 800.0)).with_step_dt(1.0 / 60.0).with_max_steps(400);
    let (mut h, id) = setup_in(frames.build_eframe(|cc| App::new(cc, None)), vec![square(400.0, 400.0)]);
    mode(&mut h, Mode::Puppet);
    h.state_mut().canvas.vector.select(&id, vec![0]);
    h.run();
    let finger = |h: &mut H<'_>, n: u64, phase, pos: Pos2| {
        h.event(Event::Touch { device_id: TouchDeviceId(1), id: TouchId(n), phase, pos, force: None });
        if n == 1 {
            h.event(Event::PointerMoved(pos));
            if phase != TouchPhase::Move {
                let pressed = phase == TouchPhase::Start;
                h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() });
            }
        }
        h.step();
    };
    let p = at(&h, [400.0, 400.0]);
    finger(&mut h, 1, TouchPhase::Start, p);
    finger(&mut h, 1, TouchPhase::End, p);
    h.run();
    assert_eq!(pins(&h, &id), 1);
    let (a, b) = (at(&h, [600.0, 600.0]) - vec2(2.0, 2.0), at(&h, [680.0, 640.0]) - vec2(2.0, 2.0));
    finger(&mut h, 1, TouchPhase::Start, a);
    for k in 1..=10 {
        finger(&mut h, 1, TouchPhase::Move, a + (b - a) * (k as f32 / 10.0));
    }
    finger(&mut h, 1, TouchPhase::End, b);
    h.run();
    assert_eq!(pins(&h, &id), 2);
    let far = boxes(&h, &id)[0];
    assert!(far[0] + far[2] > 660.0, "{far:?}");
    corner_at(&h, &id, 0, [400.0, 400.0]);
    // Two fingers moving apart (still, they would be the undo tap).
    let (one, two) = (at(&h, [500.0, 450.0]), at(&h, [450.0, 550.0]));
    finger(&mut h, 1, TouchPhase::Start, one);
    finger(&mut h, 2, TouchPhase::Start, two);
    for k in 1..=5 {
        finger(&mut h, 2, TouchPhase::Move, two + vec2(-8.0, 8.0) * k as f32);
    }
    finger(&mut h, 2, TouchPhase::End, two + vec2(-40.0, 40.0));
    finger(&mut h, 1, TouchPhase::End, one);
    h.run();
    assert_eq!(pins(&h, &id), 2, "a pinch puts no pin");
}
