//! Create Outlines and type on a path (spec 66 V7).

use onepaint_color::Rgba;
use onepaint_engine::{Command, Session};
use onepaint_stroke::bezier::{PathAnchor, PathSpec, PathStroke, StrokeKind, Subpath};
use onepaint_stroke::envelope::{Envelope, EnvelopeMode, box_frame};
use onepaint_text::TextSpec;
use onepaint_text::on_path::{PathSource, TextPath, to_text_path};

fn text(t: &str, x: f64) -> TextSpec {
    TextSpec { text: t.into(), font_size_px: 40.0, x, y: 40.0, ..Default::default() }
}

#[test]
fn outlines_replace_a_text_layer_in_one_step() {
    let mut s = Session::new(400, 200, Some(Rgba::WHITE));
    s.execute(Command::AddText { spec: text("Hi", 20.0) }).unwrap();
    let id = s.active().to_string();
    let props = onepaint_engine::LayerProps { opacity: Some(0.5), ..Default::default() };
    s.execute(Command::SetLayerProps { id: id.clone(), props }).unwrap();
    let name = s.doc().layer(&id).unwrap().name.clone();
    let layers = s.doc().root.len();
    s.execute(Command::CreateOutlines { id: id.clone(), indices: None }).unwrap();
    assert_eq!(s.doc().root.len(), layers, "the text layer is replaced");
    assert!(s.doc().layer(&id).is_none());
    let v = s.active().to_string();
    let l = s.doc().layer(&v).unwrap();
    assert_eq!((l.name.as_str(), l.opacity), (name.as_str(), 0.5));
    let paths = s.paths(&v);
    assert_eq!(paths.len(), 2, "one shape per glyph");
    // Two glyphs: one group named after the text.
    let tree = s.vector_tree(&v).unwrap();
    assert!(matches!(&tree[0], onepaint_vector::tree::VectorNode::Group { group, .. } if group.name == "Hi"));
    s.execute(Command::Undo).unwrap();
    assert!(s.is_text_layer(&id));

    // Some objects: a layer above, and the rest stays text.
    s.execute(Command::AddText { spec: text("Yo", 200.0) }).unwrap();
    assert_eq!(s.texts(&id).len(), 2);
    s.execute(Command::CreateOutlines { id: id.clone(), indices: Some(vec![1]) }).unwrap();
    assert_eq!(s.texts(&id).len(), 1);
    assert_eq!(s.doc().layer(s.active()).unwrap().name, "Yo outlines");
}

#[test]
fn a_path_text_follows_its_shape() {
    let mut s = Session::new(400, 200, Some(Rgba::WHITE));
    s.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let v = s.active().to_string();
    let line = |y: f64| PathSpec {
        subpaths: vec![Subpath { anchors: vec![PathAnchor::corner(20.0, y), PathAnchor::corner(380.0, y)], closed: false }],
        stroke: Some(PathStroke { kind: Some(StrokeKind::Plain), size: 1.0, opacity: 1.0, ..Default::default() }),
        ..Default::default()
    };
    s.execute(Command::SetPathObjects { id: v.clone(), specs: vec![line(100.0)], tree: None, live: false }).unwrap();
    let shape = s.paths(&v)[0].clone();
    let sid = shape.id.clone().unwrap();
    let mut t = text("Along", 20.0);
    t.y = 100.0;
    t.on_path = Some(TextPath {
        path: to_text_path(&shape.subpaths[0], [20.0, 100.0], 0.0, 40.0),
        start: None,
        end: None,
        flip: false,
        valign: None,
        source: Some(PathSource { layer: v.clone(), shape: sid }),
        extra: Default::default(),
    });
    s.execute(Command::AddText { spec: t }).unwrap();
    let tl = s.active().to_string();
    // Ink sits on the line.
    let quad = onepaint_text::Renderer::new().quad(&s.texts(&tl)[0]).unwrap();
    assert!(quad[2][1] > 95.0 && quad[0][1] < 100.0, "{quad:?}");
    // The shape moves down 50: the text follows, in the same undo step.
    s.execute(Command::SetPathObjects {
        id: v.clone(),
        specs: vec![PathSpec { id: shape.id.clone(), ..line(150.0) }],
        tree: None,
        live: false,
    })
    .unwrap();
    let p = s.texts(&tl)[0].on_path.clone().unwrap().path;
    assert!((p.anchors[0].y * 40.0 - 50.0).abs() < 1e-9, "{p:?}");
    s.execute(Command::Undo).unwrap();
    assert_eq!(s.texts(&tl)[0].on_path.as_ref().unwrap().path.anchors[0].y, 0.0);
    // A distorted shape: the text follows the outline as drawn.
    let mut env = Envelope::flat(box_frame([20.0, 100.0, 360.0, 10.0]), EnvelopeMode::Free, 1, 1);
    env.pts[0][1] = 60.0;
    let bent = onepaint_stroke::effects::with_envelope(&shape, &env);
    s.execute(Command::SetPathObjects { id: v.clone(), specs: vec![bent], tree: None, live: false }).unwrap();
    let p = s.texts(&tl)[0].on_path.clone().unwrap().path;
    assert!((p.anchors[0].y * 40.0 + 40.0).abs() < 1e-9, "{p:?}");
    s.execute(Command::Undo).unwrap();
    // Moving the text carries the shape.
    let mut moved = s.texts(&tl)[0].clone();
    moved.x += 10.0;
    s.execute(Command::UpdateText { id: tl.clone(), index: 0, spec: moved }).unwrap();
    assert_eq!(s.paths(&v)[0].subpaths[0].anchors[0].x, 30.0);
    // Outlines of path text are vector shapes too.
    s.execute(Command::CreateOutlines { id: tl.clone(), indices: None }).unwrap();
    assert_eq!(s.paths(s.active()).len(), 5);
}
