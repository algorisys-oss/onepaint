//! Symmetry on vector layers (happypaint v0.264.0), driven with real pointer
//! and key events.

use crate::vector_tool_tests::{H, at, drag_doc, middle, near, sel, setup, undo};
use egui::{Event, PointerButton, Pos2};
use onepaint_engine::vector::style::StrokeStyle;
use onepaint_engine::{Command, Symmetry, SymmetryMode, Tool};
use onepaint_stroke::bezier::StrokeKind;
use onepaint_stroke::shape::ShapeKind;

fn draw_with(h: &mut H<'_>, kind: ShapeKind, mode: SymmetryMode) {
    h.state_mut().session.execute(Command::SetSymmetry { symmetry: Symmetry { mode, ..Default::default() } }).unwrap();
    h.state_mut().set_tool(Tool::Shape);
    h.state_mut().canvas.options.shape_kind = kind;
    h.run();
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() }
}

fn state(h: &H<'_>, id: &str) -> (usize, usize) {
    let s = &h.state().session;
    (s.paths(id).len(), s.history_len())
}

fn line(a: [f64; 2], b: [f64; 2]) -> Vec<[f64; 2]> {
    (0..=20).map(|i| f64::from(i) / 20.0).map(|t| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]).collect()
}

#[test]
fn a_shape_and_a_pencil_stroke_get_copies() {
    let (mut h, id) = setup(Vec::new());
    let doc = h.state().session.doc();
    let (w, t) = (f64::from(doc.width), f64::from(doc.height));
    let n = h.state().session.history_len();
    draw_with(&mut h, ShapeKind::Rect, SymmetryMode::Both);
    drag_doc(&mut h, &[[100.0, 100.0], [200.0, 150.0], [300.0, 200.0]]);
    h.run();
    assert_eq!(state(&h, &id), (4, n + 1));
    assert_eq!(sel(&h), [0], "the drawn one is picked");
    for (i, want) in [[200.0, 150.0], [200.0, t - 150.0], [w - 200.0, 150.0], [w - 200.0, t - 150.0]].into_iter().enumerate() {
        let m = middle(&h, &id, i);
        near(m[0], want[0], 2.0);
        near(m[1], want[1], 2.0);
    }
    // Each copy ends up painted as the drawn one is.
    let look = |i: usize| h.state().session.paths(&id)[i].stroke.as_ref().map(|s| (s.kind, s.size));
    assert!(look(0).is_some() && (1..4).all(|i| look(i) == look(0)));
    draw_with(&mut h, ShapeKind::Pencil, SymmetryMode::Radial);
    drag_doc(&mut h, &line([300.0, 400.0], [500.0, 420.0]));
    h.run();
    assert_eq!((state(&h, &id), sel(&h)), ((10, n + 2), vec![4]));
    undo(&mut h);
    undo(&mut h);
    assert_eq!(state(&h, &id).0, 0);
}

/// A brush stroke's copies are plain lines during the drag only.
#[test]
fn a_brushed_shape_previews_its_copies_plainly() {
    let (mut h, id) = setup(Vec::new());
    draw_with(&mut h, ShapeKind::Rect, SymmetryMode::Vertical);
    h.state_mut().canvas.vector.style.stroke = StrokeStyle::Brush;
    h.run();
    let kinds = |h: &H<'_>| h.state().session.paths(&id).iter().map(|s| s.stroke.as_ref().unwrap().kind).collect::<Vec<_>>();
    let n = h.state().session.history_len();
    let [a, b] = [[100.0, 100.0], [300.0, 200.0]].map(|d| at(&h, d));
    h.event(Event::PointerMoved(a));
    h.step();
    h.event(button(a, true));
    h.step();
    for t in [0.5, 1.0] {
        h.event(Event::PointerMoved(a + (b - a) * t));
        h.step();
    }
    let live = kinds(&h);
    assert!(live.len() == 2 && live[0] != live[1] && live[1] == Some(StrokeKind::Plain), "{live:?}");
    h.event(button(b, false));
    h.run();
    let done = kinds(&h);
    assert!(done.len() == 2 && done[0] == live[0] && done[1] == live[0], "{done:?}");
    assert_eq!(h.state().session.history_len(), n + 1);
}

#[test]
fn a_blob_merges_with_its_own_copy_across_the_axis() {
    let (mut h, id) = setup(Vec::new());
    let mid = f64::from(h.state().session.doc().width) / 2.0;
    draw_with(&mut h, ShapeKind::Blob, SymmetryMode::Vertical);
    let n = h.state().session.history_len();
    // Clear of the axis: two shapes. Across it: one.
    drag_doc(&mut h, &line([mid - 500.0, 300.0], [mid - 300.0, 300.0]));
    h.run();
    assert_eq!((state(&h, &id), sel(&h)), ((2, n + 1), vec![0]));
    drag_doc(&mut h, &line([mid - 200.0, 700.0], [mid + 20.0, 700.0]));
    h.run();
    assert_eq!((state(&h, &id), sel(&h)), ((3, n + 2), vec![2]));
    near(middle(&h, &id, 2)[0], mid, 2.0);
    // Each copy also merges with what it meets.
    drag_doc(&mut h, &line([mid - 400.0, 200.0], [mid - 400.0, 400.0]));
    h.run();
    assert_eq!(state(&h, &id), (3, n + 3));
    undo(&mut h);
    undo(&mut h);
    assert_eq!(state(&h, &id).0, 2);
}
