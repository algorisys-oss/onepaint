//! Repeat (happypaint v0.264.0), driven with real pointer and key events.

use crate::vector_tool_tests::{H, choose_in, click, drag_doc, middle, mode, near, sel, setup, square, undo};
use crate::vtools::Mode;
use egui_kittest::kittest::Queryable;
use onepaint_engine::vector::repeat::{RepeatKind, RepeatOptions, is_copy, selected_repeat};
use onepaint_engine::{Command, Tool};

fn options(h: &H<'_>, id: &str) -> Option<RepeatOptions> {
    let s = &h.state().session;
    selected_repeat(s.vector_tree(id).as_deref(), &s.paths(id), &h.state().canvas.vector.sel).map(|f| f.options)
}

/// (copies, shapes) on the layer.
fn count(h: &H<'_>, id: &str) -> (usize, usize) {
    let specs = h.state().session.paths(id);
    (specs.iter().filter(|s| is_copy(s)).count(), specs.len())
}

fn press_chip(h: &mut H<'_>, label: &str) {
    h.get_by_label(label).click();
    h.run();
}

fn grid(h: &mut H<'_>, id: &str) {
    h.state_mut().canvas.vector.select(id, vec![0]);
    h.run();
    press_chip(h, "Grid");
}

#[test]
fn the_repeat_tool_lays_out_live_copies() {
    let (mut h, id) = setup(vec![square(100.0, 100.0)]);
    mode(&mut h, Mode::Repeat);
    h.get_by_label("Repeat the selection:");
    crate::vrepeat::make(h.state_mut(), RepeatKind::Grid, 0.0);
    assert!(h.state().toast.as_ref().is_some_and(|t| t.0.starts_with("Select shapes to repeat")));
    // The tool selects like Select Shape.
    click(&mut h, [200.0, 200.0]);
    assert_eq!(sel(&h), [0]);
    let n = h.state().session.history_len();
    press_chip(&mut h, "Grid");
    assert_eq!((count(&h, &id), sel(&h).len(), h.state().session.history_len()), ((8, 9), 9, n + 1));
    // 200 px square, a gap of a quarter: 250 px apart.
    assert_eq!((middle(&h, &id, 0), middle(&h, &id, 8)), ([200.0, 200.0], [700.0, 700.0]));

    // A drag on a copy moves the whole repeat.
    drag_doc(&mut h, &[[700.0, 700.0], [760.0, 700.0]]);
    assert_eq!(count(&h, &id), (8, 9));
    near(middle(&h, &id, 0)[0], 260.0, 1.5);
    near(middle(&h, &id, 8)[0], 760.0, 1.5);
    undo(&mut h);

    // Group Select takes the source for a copy, and its copies follow it.
    mode(&mut h, Mode::Group);
    click(&mut h, [900.0, 900.0]);
    click(&mut h, [450.0, 200.0]);
    assert_eq!(sel(&h), [0]);
    let paint = onepaint_stroke::bezier::PathFill { color: [1.0, 0.0, 0.0], opacity: 1.0, ..Default::default() };
    let mut specs = h.state().session.paths(&id);
    specs[0].fill = Some(paint);
    h.state_mut().session.execute(Command::SetPathObjects { id: id.clone(), specs, tree: None, live: false }).unwrap();
    h.run();
    assert!(h.state().session.paths(&id).iter().all(|s| s.fill.as_ref().is_some_and(|f| f.color == [1.0, 0.0, 0.0])));
}

#[test]
fn repeat_options_change_the_layout_and_the_selection_follows() {
    let (mut h, id) = setup(vec![square(100.0, 100.0)]);
    mode(&mut h, Mode::Repeat);
    grid(&mut h, &id);
    choose_in(&mut h, "Repeat layout", "Mirror");
    assert_eq!((options(&h, &id).unwrap().kind, count(&h, &id), sel(&h)), (RepeatKind::Mirror, (1, 2), vec![0, 1]));
    assert_eq!(middle(&h, &id, 1), [500.0, 200.0], "50 px either side of the line");
    undo(&mut h);
    assert_eq!((count(&h, &id), sel(&h).len()), ((8, 9), 9), "all of it is still selected");
    choose_in(&mut h, "Repeat layout", "Radial");
    let o = options(&h, &id).unwrap();
    assert_eq!((o.count, o.radius, count(&h, &id)), (8, 300.0, (7, 8)));
    let at = middle(&h, &id, 4);
    near(at[0], 200.0, 1e-6);
    near(at[1], 800.0, 1e-6);
    // Another layout from the menu's command changes this one, not a repeat of it.
    crate::vrepeat::make(h.state_mut(), RepeatKind::Grid, 0.0);
    h.run();
    assert_eq!(count(&h, &id), (8, 9));
}

#[test]
fn a_repeat_is_released_expanded_copied_and_deleted() {
    let (mut h, id) = setup(vec![square(100.0, 100.0)]);
    mode(&mut h, Mode::Repeat);
    crate::vrepeat::act(h.state_mut(), crate::vrepeat::Act::Release, 0.0);
    assert!(h.state().toast.as_ref().is_some_and(|t| t.0.starts_with("Select a repeat first")));
    grid(&mut h, &id);
    press_chip(&mut h, "Release");
    assert_eq!((count(&h, &id), sel(&h)), ((0, 1), vec![0]));
    undo(&mut h);
    h.state_mut().canvas.vector.select(&id, vec![0]);
    h.run();
    press_chip(&mut h, "Expand");
    assert_eq!((count(&h, &id), sel(&h).len()), ((0, 9), 9));
    undo(&mut h);
    h.state_mut().canvas.vector.select(&id, (0..9).collect());
    assert!(crate::vselect::duplicate(h.state_mut()));
    h.run();
    assert_eq!((count(&h, &id), sel(&h).len()), ((16, 18), 9), "a second repeat, not more sources");
    undo(&mut h);
    // Uniting it all leaves one plain shape, not nine of it.
    h.state_mut().canvas.vector.select(&id, (0..9).collect());
    crate::vops::run_pathfinder(h.state_mut(), onepaint_engine::vector::pathfinder::PathfinderOp::Union, 0.0);
    h.run();
    assert_eq!(count(&h, &id), (0, 1));
    undo(&mut h);
    h.state_mut().canvas.vector.select(&id, (0..9).collect());
    crate::vops::make_compound_path(h.state_mut(), 0.0);
    h.run();
    assert_eq!((count(&h, &id), h.state().session.paths(&id)[0].subpaths.len()), ((0, 1), 9));
    undo(&mut h);
    // Deleting the source takes the copies.
    let specs = h.state().session.paths(&id)[1..].to_vec();
    h.state_mut().session.execute(Command::SetPathObjects { id: id.clone(), specs, tree: None, live: false }).unwrap();
    h.run();
    assert_eq!(count(&h, &id), (0, 0));
    undo(&mut h);
    let props = onepaint_engine::LayerProps { locked: Some(true), ..Default::default() };
    h.state_mut().session.execute(Command::SetLayerProps { id: id.clone(), props }).unwrap();
    h.state_mut().canvas.vector.select(&id, vec![0]);
    crate::vrepeat::act(h.state_mut(), crate::vrepeat::Act::Release, 0.0);
    assert_eq!((count(&h, &id), h.state().session.tool()), ((8, 9), Tool::SelectShape));
}

/// Distort and Puppet Warp bend the source, not the box round every copy.
#[test]
fn bending_a_repeat_bends_every_copy_alike() {
    let (mut h, id) = setup(vec![square(100.0, 100.0)]);
    mode(&mut h, Mode::Repeat);
    grid(&mut h, &id);
    mode(&mut h, Mode::Distort);
    drag_doc(&mut h, &[[300.0, 300.0], [330.0, 340.0]]);
    let corner = |h: &H<'_>, i: usize| {
        let s = h.state().session.paths(&id)[i].clone();
        let a = &onepaint_stroke::corners::geometry_of(&s)[0].anchors[2];
        [a.x, a.y]
    };
    let c = corner(&h, 0);
    near(c[0], 330.0, 1.5);
    near(c[1], 340.0, 1.5);
    assert_eq!(count(&h, &id), (8, 9));
    let step = |i: usize| [corner(&h, i)[0] - c[0], corner(&h, i)[1] - c[1]];
    let (a, b) = (step(1), step(8));
    // The box grew with the bend, so the copies stand farther apart.
    assert!(a[0] > 250.0 && a[1].abs() < 1e-6 && (b[0] - 2.0 * a[0]).abs() < 1e-6, "{a:?} {b:?}");
}
