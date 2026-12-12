#![allow(clippy::unwrap_used)]
//! A closed outline has no ends to taper (happypaint v0.217.1): a G-pen
//! circle drawn by the Shape tool used to thin to a notch where it starts.
use onepaint_color::Rgba;
use onepaint_engine::*;
use onepaint_stroke::StrokePoint;

fn ring(closed: bool) -> Session {
    let mut s = Session::new(200, 200, Some(Rgba::WHITE));
    s.execute(Command::AddLayer).unwrap();
    s.execute(Command::SetColor { rgba: Rgba::new(0.0, 0.0, 0.0, 1.0) }).unwrap();
    s.execute(Command::SetBrush { preset_id: "manga-g-pen".into() }).unwrap();
    s.execute(Command::SetBrushSize { size: 12.0 }).unwrap();
    // A circle of radius 60 about (100, 100), starting and ending at (160, 100).
    let pts: Vec<StrokePoint> = (0..=190)
        .map(|i| {
            let a = i as f64 / 190.0 * std::f64::consts::TAU;
            StrokePoint::at(100.0 + 60.0 * a.cos(), 100.0 + 60.0 * a.sin(), 1.0, i as f64 * 4.0)
        })
        .collect();
    if closed {
        s.stroke_begin_closed(pts[0]);
    } else {
        s.stroke_begin(pts[0]);
    }
    s.stroke_extend(&pts[1..]);
    s.stroke_end();
    s
}

/// Inked pixels across the ring where it starts (row 100, right side) and
/// half way round (column 100, bottom): both cross the ring square on.
fn widths(s: &Session) -> (usize, usize) {
    let l = s.doc().layer(s.active()).unwrap();
    let start = (130..200).filter(|x| l.pixels.get(*x, 100)[3] > 0.5).count();
    let half = (130..200).filter(|y| l.pixels.get(100, *y)[3] > 0.5).count();
    (start, half)
}

#[test]
fn a_closed_outline_keeps_its_width_where_it_starts() {
    let (start, half) = widths(&ring(false));
    assert!(start + 3 < half, "the open stroke tapers where it starts (the notch): {start} vs {half}");
    let (start, half) = widths(&ring(true));
    assert!(start + 2 >= half && start > 4, "no notch: {start} px at the start vs {half} px");
}
