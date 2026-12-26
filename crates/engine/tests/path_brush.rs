#![allow(clippy::unwrap_used)]
//! happypaint v0.241.26 (`path-brush.test.ts`, `brush-assets.test.ts`): a
//! brush path keeps the brush it was drawn with, and the drawing carries
//! the custom tips and grains those brushes use.
use onepaint_engine::path_brush::{assets_for_save, brush_for, freeze, snapshot};
use onepaint_stroke::bezier::{PathAnchor, PathSpec, PathStroke, Subpath};

fn stroke(id: &str, brush: Option<serde_json::Value>) -> PathStroke {
    PathStroke { brush_id: id.into(), size: 8.0, color: [0.0; 3], opacity: 1.0, seed: None, brush, ..Default::default() }
}

fn path_doc(st: PathStroke) -> onepaint_doc::Document {
    let mut d = onepaint_doc::Document::new(64, 64, None);
    let spec = PathSpec {
        subpaths: vec![Subpath { anchors: vec![PathAnchor::corner(4.0, 4.0), PathAnchor::corner(60.0, 60.0)], closed: false }],
        stroke: Some(st),
        fill: None,
        ..Default::default()
    };
    let mut l = onepaint_doc::Layer::new("Path");
    l.extra.insert("paths".into(), serde_json::to_value(vec![spec]).unwrap());
    d.root.push(onepaint_doc::Node::Layer(l));
    d
}

fn strokes(d: &onepaint_doc::Document) -> Vec<PathStroke> {
    let l = d.root.last().unwrap().as_layer().unwrap();
    serde_json::from_value::<Vec<PathSpec>>(l.extra["paths"].clone()).unwrap().into_iter().filter_map(|s| s.stroke).collect()
}

#[test]
fn a_stroke_draws_with_its_own_copy() {
    let mut b = onepaint_brush::preset("hard-round").unwrap();
    b.hardness = 0.11;
    let copy = snapshot(&b);
    assert!(copy.get("id").is_none() && copy.get("category").is_none());
    assert_eq!(brush_for(&stroke("hard-round", Some(copy))).hardness, 0.11, "whatever the id resolves to now");
    let lib = onepaint_brush::preset("hard-round").unwrap();
    assert_eq!(brush_for(&stroke("hard-round", None)).hardness, lib.hardness, "no copy: the library brush");
    let first = onepaint_brush::presets().remove(0);
    assert_eq!(brush_for(&stroke("no-such-brush", None)).id, first.id);
}

#[test]
fn open_freezes_strokes_without_a_copy() {
    let mut d = path_doc(stroke("hard-round", None));
    freeze(&mut d);
    let st = &strokes(&d)[0];
    let lib = onepaint_brush::preset("hard-round").unwrap();
    assert_eq!(st.brush.as_ref().unwrap()["hardness"], serde_json::json!(lib.hardness));
    // An id that names nothing is left alone; so is a stroke with a copy.
    let mut d = path_doc(stroke("no-such-brush", None));
    freeze(&mut d);
    assert!(strokes(&d)[0].brush.is_none());
    let mut d = path_doc(stroke("hard-round", Some(serde_json::json!({"hardness": 0.3}))));
    freeze(&mut d);
    assert_eq!(strokes(&d)[0].brush, Some(serde_json::json!({"hardness": 0.3})));
}

#[test]
fn custom_tips_and_grains_travel_with_the_drawing() {
    let tip_id = "custom:path-brush-test";
    let grain_id = "customgrain:path-brush-test";
    let tip: Vec<u8> = (0..16 * 16).map(|i| (i % 251) as u8).collect();
    let grain: Vec<u8> = (0..8 * 8).map(|i| (i * 3) as u8).collect();
    assert!(onepaint_brush::register_drawing_asset(false, tip_id, None, &tip));
    assert!(onepaint_brush::register_drawing_asset(true, grain_id, Some("Test grain"), &grain));
    assert!(!onepaint_brush::register_drawing_asset(false, tip_id, None, &tip), "an installed id is not replaced");
    assert!(!onepaint_brush::register_drawing_asset(false, "custom:odd", None, &[0; 30]), "not a square");

    let mut b = onepaint_brush::preset("hard-round").unwrap();
    b.tip_id = tip_id.into();
    b.grain = Some(onepaint_brush::Grain { id: grain_id.into(), ..Default::default() });
    let d = path_doc(stroke("hard-round", Some(snapshot(&b))));
    let assets = assets_for_save(&d);
    let ids: Vec<(&str, &str)> = assets.iter().map(|a| (a.kind.as_str(), a.id.as_str())).collect();
    assert_eq!(ids, vec![("tip", tip_id), ("grain", grain_id)]);
    assert_eq!(&*assets[0].bytes, &tip[..]);
    assert_eq!(assets[1].name.as_deref(), Some("Test grain"));
    // A plain stroke (no copy) names no assets.
    assert!(assets_for_save(&path_doc(stroke("hard-round", None))).is_empty());

    // Saved and read back, the assets are listed with their bytes.
    let mut s = onepaint_engine::Session::from_document(d);
    let bytes = s.save_happypaint().unwrap();
    let back = onepaint_formats::read_happypaint(&bytes).unwrap();
    let got = onepaint_formats::assets_of(&back);
    assert_eq!(got.len(), 2);
    assert_eq!(&*got[0].bytes, &tip[..]);
    assert!(onepaint_brush::user_asset(tip_id).is_some());
}

#[test]
fn an_old_pencil_path_freezes_to_the_pencil_it_was_drawn_with() {
    // happypaint v0.253.9 `getPresetAsBefore`: Pencil moved to Pencil Tooth,
    // but a path saved with no brush copy was drawn with the paper grain.
    let mut d = path_doc(stroke("pencil", None));
    freeze(&mut d);
    let b = brush_for(&strokes(&d)[0]);
    let g = b.grain.unwrap();
    assert_eq!((g.id.as_str(), g.scale, g.fill), ("paper", 60.0, None));
    let now = onepaint_brush::preset("pencil").unwrap().grain.unwrap();
    assert_eq!((now.id.as_str(), now.scale, now.fill), ("pencil-tooth", 240.0, Some(0.35)));
}

/// Painted coverage across the diagonal at `t` (0..1 along it).
fn width_at(px: &onepaint_raster::Surface, t: f64) -> usize {
    let c = 4.0 + 56.0 * t;
    (-12..=12).filter(|k| px.get((c + f64::from(*k)) as i32, (c - f64::from(*k)) as i32)[3] > 0.5).count()
}

#[test]
fn a_brush_path_draws_with_its_recorded_pressure() {
    // happypaint v0.253.0: `stroke.pressure` feeds the brush engine; a path
    // without it draws at full pressure, as before.
    use onepaint_stroke::bezier::PressurePoint;
    let mut b = onepaint_brush::preset("hard-round").unwrap();
    b.size_pressure = 1.0;
    let mut st = stroke("hard-round", Some(snapshot(&b)));
    st.size = 12.0;
    let draw = |st: PathStroke| {
        let spec = PathSpec {
            subpaths: vec![Subpath { anchors: vec![PathAnchor::corner(4.0, 4.0), PathAnchor::corner(60.0, 60.0)], closed: false }],
            stroke: Some(st),
            ..Default::default()
        };
        onepaint_engine::path_ops::render_paths(
            &[spec],
            None,
            64,
            64,
            onepaint_engine::path_ops::Mix { space: onepaint_color::Space::Linear, pigment: Default::default() },
        )
    };
    let even = draw(st.clone());
    st.pressure = Some(vec![PressurePoint { t: 0.0, p: 0.2 }, PressurePoint { t: 1.0, p: 1.0 }]);
    let ramp = draw(st.clone());
    assert!(width_at(&ramp, 0.2) < width_at(&ramp, 0.8), "thin where light: {} vs {}", width_at(&ramp, 0.2), width_at(&ramp, 0.8));
    assert!(width_at(&ramp, 0.2) < width_at(&even, 0.2));
    // It survives a save as a real field.
    let json = serde_json::to_value(&st).unwrap();
    assert_eq!(json["pressure"][1]["p"], serde_json::json!(1.0));
    let back: PathStroke = serde_json::from_value(json).unwrap();
    assert_eq!(back.pressure, st.pressure);
    // Bad entries are dropped, not fatal.
    let odd: PathStroke = serde_json::from_value(
        serde_json::json!({"brushId": "x", "size": 1, "color": [0, 0, 0], "opacity": 1, "pressure": [{"t": 0.5}, {"t": 0.2, "p": 0.4}]}),
    )
    .unwrap();
    assert_eq!(odd.pressure, Some(vec![PressurePoint { t: 0.2, p: 0.4 }]));
}
