//! Art, scatter and pattern brushes (happypaint v0.265.0), driven with real
//! pointer and key events.

use crate::vector_tool_tests::{H, choose_in, click, drag_doc, mode, sel, setup, square, undo};
use crate::vtools::Mode;
use egui::{Event, Modifiers, vec2};
use egui_kittest::kittest::Queryable;
use onepaint_engine::Tool;
use onepaint_engine::vector::style::StrokeStyle;
use onepaint_stroke::art_brush::{ArtKind, StrokeArt};
use onepaint_stroke::shape::ShapeKind;

fn art(h: &H<'_>, id: &str, i: usize) -> Option<StrokeArt> {
    h.state().session.paths(id)[i].stroke.as_ref()?.art.as_deref().cloned()
}

fn steps(h: &H<'_>) -> usize {
    h.state().session.history_len()
}

/// The vector layer, with plain lines next.
fn plain(specs: Vec<onepaint_stroke::bezier::PathSpec>) -> (H<'static>, String) {
    let (mut h, id) = setup(specs);
    h.set_size(vec2(2400.0, 1200.0));
    h.state_mut().settings.vector_style.stroke = StrokeStyle::Plain;
    h.state_mut().settings.vector_style.width = 20.0;
    h.state_mut().canvas.vector.style = h.state().settings.vector_style.clone();
    h.run();
    (h, id)
}

fn draw_line(h: &mut H<'_>, y: f64) {
    h.state_mut().set_tool(Tool::Shape);
    h.state_mut().canvas.options.shape_kind = ShapeKind::Line;
    h.run();
    drag_doc(h, &[[200.0, y], [500.0, y], [800.0, y]]);
    h.run();
}

#[test]
fn a_line_takes_the_brush_in_the_list() {
    let (mut h, id) = plain(Vec::new());
    h.state_mut().set_tool(Tool::Shape);
    h.run();
    choose_in(&mut h, "Brush: None", "Pattern: Chain");
    assert_eq!(h.state().settings.vector_style.art.as_deref(), Some("builtin:chain"));
    let n = steps(&h);
    draw_line(&mut h, 300.0);
    assert_eq!((art(&h, &id, 0).unwrap().name.as_str(), steps(&h)), ("Chain", n + 1));
    // Select Shape: another brush restyles it, and None makes it a line.
    mode(&mut h, Mode::Select);
    click(&mut h, [500.0, 300.0]);
    assert_eq!(sel(&h), [0]);
    choose_in(&mut h, "Pattern: Chain", "Scatter: Dots");
    assert_eq!((art(&h, &id, 0).unwrap().kind, steps(&h)), (ArtKind::Scatter, n + 2));
    choose_in(&mut h, "Scatter: Dots", "None");
    assert_eq!(art(&h, &id, 0), None);
    undo(&mut h);
    assert_eq!(art(&h, &id, 0).unwrap().name, "Dots");
}

#[test]
fn options_change_the_selected_line_in_one_step() {
    let (mut h, id) = plain(Vec::new());
    h.state_mut().settings.vector_style.art = Some("builtin:dots".into());
    h.state_mut().canvas.vector.style = h.state().settings.vector_style.clone();
    draw_line(&mut h, 300.0);
    mode(&mut h, Mode::Select);
    click(&mut h, [500.0, 300.0]);
    let tip = "Brush options: colours, flip, and a scatter brush’s spacing, scatter, size and turn";
    h.get_by_label(tip).click();
    h.run();
    let n = steps(&h);
    h.get_by_label("Flip").click();
    h.run();
    assert!(art(&h, &id, 0).unwrap().flip && steps(&h) == n + 1);
    choose_in(&mut h, "Colours: Tints", "Own: the artwork’s colours");
    assert!(art(&h, &id, 0).unwrap().colorize.is_none() && steps(&h) == n + 2);
    // A drag shows live, and is one step.
    let p = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Spacing").rect().center();
    h.event(Event::PointerMoved(p));
    h.step();
    crate::ui_tests::press(&mut h, p, true, Modifiers::NONE);
    let mut seen = Vec::new();
    for i in 1..=6 {
        h.event(Event::PointerMoved(p + vec2(12.0 * i as f32, 0.0)));
        h.step();
        seen.push(art(&h, &id, 0).unwrap().spacing.unwrap_or(1.0));
    }
    assert!(seen[5] > 1.6 && seen[2] < seen[5], "{seen:?}");
    crate::ui_tests::press(&mut h, p + vec2(72.0, 0.0), false, Modifiers::NONE);
    h.run();
    assert_eq!((art(&h, &id, 0).unwrap().spacing, steps(&h)), (Some(seen[5]), n + 3));
    assert_eq!(sel(&h), [0]);
    undo(&mut h);
    assert_eq!(art(&h, &id, 0).unwrap().spacing, Some(1.6));
    // The next line starts from the built-in brush, not from this one.
    draw_line(&mut h, 600.0);
    let next = art(&h, &id, 1).unwrap();
    assert!(!next.flip && next.colorize.is_some());
}

#[test]
fn shapes_become_a_brush_of_the_drawing() {
    let (mut h, id) = plain(vec![square(900.0, 700.0)]);
    crate::vart::make(h.state_mut(), ArtKind::Pattern, 0.0);
    assert!(h.state().toast.as_ref().is_some_and(|t| t.0.starts_with("Select the artwork")));
    mode(&mut h, Mode::Select);
    h.state_mut().canvas.vector.select(&id, vec![0]);
    h.run();
    choose_in(&mut h, "Path", "New Pattern Brush");
    let own = h.state().session.art_brushes();
    assert_eq!((own.len(), own[0].name.as_str(), own[0].w, own[0].h), (1, "Pattern Brush 1", 200.0, 200.0));
    assert!(art(&h, &id, 0).is_none(), "the shapes themselves stay");
    draw_line(&mut h, 300.0);
    assert_eq!(art(&h, &id, 1).as_ref(), own.first());
    // An option changes the line and the drawing's brush together.
    mode(&mut h, Mode::Select);
    click(&mut h, [500.0, 300.0]);
    h.get_by_label_contains("Brush options:").click();
    h.run();
    let n = steps(&h);
    h.get_by_label("Flip").click();
    h.run();
    assert!(art(&h, &id, 1).unwrap().flip && h.state().session.art_brushes()[0].flip && steps(&h) == n + 1);
    // Deleted from the list, the line keeps its copy; undo brings it back.
    h.get_by_label("Delete brush").click();
    h.run();
    assert!(h.state().session.art_brushes().is_empty() && art(&h, &id, 1).is_some());
    assert_eq!(h.state().settings.vector_style.art, None);
    h.get_by_label("Pattern: Pattern Brush 1 (this line’s)");
    // A new width keeps that brush.
    let mut st = h.state().settings.vector_style.clone();
    (st.art, st.width) = (own.first().map(|b| b.id.clone()), 30.0);
    h.state_mut().canvas.vector.style = st;
    crate::vselect::restyle(h.state_mut());
    assert!(art(&h, &id, 1).is_some_and(|a| a.flip));
    undo(&mut h);
    undo(&mut h);
    assert_eq!(h.state().session.art_brushes().len(), 1);
}
