#![allow(clippy::unwrap_used)]
//! Undo History (happypaint v0.217.0): named steps, and going to one.
use onepaint_color::Rgba;
use onepaint_engine::*;
use onepaint_stroke::StrokePoint;

fn pt(x: f64, y: f64) -> StrokePoint {
    StrokePoint { x, y, pressure: 1.0, ..Default::default() }
}

#[test]
fn steps_are_named_and_a_click_goes_to_one() {
    let mut s = Session::new(64, 64, Some(Rgba::WHITE));
    s.execute(Command::AddLayer).unwrap();
    s.stroke_begin(pt(10.0, 10.0));
    s.stroke_extend(&[pt(40.0, 40.0)]);
    s.stroke_end();
    s.execute(Command::SetTool { tool: Tool::Eraser }).unwrap();
    s.stroke_begin(pt(10.0, 40.0));
    s.stroke_extend(&[pt(40.0, 10.0)]);
    s.stroke_end();
    s.execute(Command::SelectAll).unwrap();
    s.execute(Command::FillSelection).unwrap();
    let (done, _) = s.history_labels();
    let tail: Vec<&str> = done.iter().rev().take(4).rev().copied().collect();
    assert_eq!(tail, ["Brush stroke", "Eraser", "Select all", "Fill"]);
    assert!(done.contains(&"New layer"), "{done:?}");
    let n = done.len();
    // Back to Start, then forward to the stroke.
    s.go_to_history_step(0).unwrap();
    assert_eq!(s.history_labels().0.len(), 0);
    assert_eq!(s.history_labels().1.len(), n);
    s.go_to_history_step(2).unwrap();
    assert_eq!(s.history_labels().0.len(), 2);
    // Ctrl+Z walks the same list.
    s.execute(Command::Undo).unwrap();
    assert_eq!(s.history_labels().0.len(), 1);
}

/// The Navigator's picture keeps the aspect, never upscales, and a thin line
/// survives the shrink (the box filter averages every pixel).
#[test]
fn navigator_picture_fits_and_keeps_thin_lines() {
    let mut s = Session::new(400, 200, Some(Rgba::WHITE));
    let small = s.navigator_job().run([1000, 1000]);
    assert_eq!(small.size, [400, 200], "never upscaled");
    s.execute(Command::SetBrushSize { size: 2.0 }).unwrap();
    s.execute(Command::SetColor { rgba: Rgba::BLACK }).unwrap();
    s.stroke_begin(pt(200.0, 10.0));
    s.stroke_extend(&[pt(200.0, 100.0), pt(200.0, 190.0)]);
    s.stroke_end();
    let p = s.navigator_job().run([40, 40]);
    assert_eq!(p.size, [40, 20]);
    assert_eq!(p.rgba.len(), 40 * 20 * 4);
    let px = |x: usize, y: usize| p.rgba[(y * 40 + x) * 4];
    assert!(px(20, 10).min(px(19, 10)) < 250, "the line still shows: {} {}", px(19, 10), px(20, 10));
    assert_eq!(px(5, 10), 255, "paper stays white");
}
