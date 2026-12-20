#![allow(clippy::unwrap_used)]
//! Image Trace's engine side (happypaint v0.249.0).

use onepaint_color::Rgba;
use onepaint_engine::vector::image_trace::{TRACE_MAX_PIXELS, TraceMode, TraceOptions, trace_image};
use onepaint_engine::*;
use onepaint_selection::Mode;

fn session() -> Session {
    Session::new(200, 120, None)
}

/// A new paint layer with a black square at 40..80 × 30..70.
fn square(s: &mut Session) -> String {
    s.execute(Command::AddLayer).unwrap();
    s.execute(Command::SetColor { rgba: Rgba { r: 0.0, g: 0.0, b: 0.0, a: 1.0 } }).unwrap();
    let c = vec![[40.0, 30.0], [80.0, 30.0], [80.0, 70.0], [40.0, 70.0]];
    s.execute(Command::SelectShape { contours: vec![c], mode: Mode::Replace, antialias: false }).unwrap();
    s.execute(Command::FillSelection).unwrap();
    s.execute(Command::Deselect).unwrap();
    s.active().to_string()
}

#[test]
fn a_paint_layer_reads_as_straight_srgb_bytes() {
    let mut s = session();
    let id = square(&mut s);
    let (px, w, h) = s.layer_straight_srgb8(&id).unwrap();
    assert_eq!((w, h, px.len()), (200, 120, 200 * 120 * 4));
    let at = |x: usize, y: usize| &px[(y * w + x) * 4..(y * w + x) * 4 + 4];
    assert_eq!(at(60, 50), [0, 0, 0, 255]);
    assert_eq!(at(10, 10)[3], 0);
    s.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let v = s.active().to_string();
    assert!(s.layer_straight_srgb8(&v).is_none(), "a vector layer is not traced");
}

#[test]
fn traced_shapes_land_on_a_new_layer_above_in_one_step() {
    let mut s = session();
    let id = square(&mut s);
    s.execute(Command::SetLayerProps { id: id.clone(), props: LayerProps { name: Some("Ink".into()), ..Default::default() } }).unwrap();
    let (px, w, h) = s.layer_straight_srgb8(&id).unwrap();
    let before = s.layer_straight_srgb8(&id).unwrap().0;
    let r = trace_image(&px, w, h, &TraceOptions { mode: TraceMode::Bw, ..Default::default() }, TRACE_MAX_PIXELS);
    assert_eq!(r.specs.len(), 1);
    let n = s.history_len();
    s.execute(Command::TraceToLayer { source: id.clone(), specs: r.specs }).unwrap();
    let t = s.active().to_string();
    assert_ne!(t, id);
    assert_eq!(s.doc().layer(&t).unwrap().name, "Ink (traced)");
    assert!(s.is_path_layer(&t));
    assert_eq!(s.paths(&t).len(), 1);
    let ids = s.doc().layer_ids();
    let (pi, ti) = (ids.iter().position(|i| *i == id).unwrap(), ids.iter().position(|i| *i == t).unwrap());
    assert_eq!(ti, pi + 1, "just above the source: {ids:?}");
    assert!(s.layer_straight_srgb8(&id).unwrap().0 == before, "the paint layer is unchanged");
    assert_eq!(s.history_len(), n + 1, "one step");
    s.execute(Command::Undo).unwrap();
    assert!(s.doc().layer(&t).is_none());
    assert!(s.execute(Command::TraceToLayer { source: id, specs: vec![] }).is_err(), "nothing to place");
}
