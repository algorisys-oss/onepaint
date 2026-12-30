#![allow(clippy::unwrap_used)]
//! Replaying happypaint recordings (spec 62).
use onepaint_engine::recording::Replay;
use serde_json::json;

fn rec(commands: serde_json::Value) -> Vec<u8> {
    let manifest = json!({
        "version": 1, "durationMs": 1000,
        "doc": {"width": 200, "height": 120, "activeLayerId": "a"},
        "nodes": [{"id": "a", "name": "Paper", "visible": true, "opacity": 1, "blendMode": "normal"}],
        "commands": commands,
    });
    onepaint_formats::happy_rec::write_happypaint_rec(&manifest, &[])
}

fn pt(x: f64, y: f64) -> serde_json::Value {
    json!({"x": x, "y": y, "pressure": 0.8})
}

#[test]
fn a_happypaint_session_replays() {
    let brush = serde_json::to_value(onepaint_brush::preset("hard-round").unwrap()).unwrap();
    let line: Vec<_> = (0..40).map(|i| pt(20.0 + i as f64 * 4.0, 60.0)).collect();
    let bytes = rec(json!([
        {"t": 0, "op": "addLayer", "args": {"id": "b"}},
        {"t": 10, "op": "beginStroke", "args": {"first": pt(20.0, 60.0), "brush": brush, "color": [1, 0, 0], "erase": false, "seed": 7}},
        {"t": 20, "op": "continueStroke", "args": {"points": line}},
        {"t": 30, "op": "endStroke", "args": {}},
        {"t": 40, "op": "setLayerProps", "args": {"id": "b", "props": {"name": "Ink", "opacity": 0.5}}},
        {"t": 50, "op": "setActiveLayer", "args": {"id": "a"}},
        {"t": 60, "op": "floodFill", "args": {"point": {"x": 5, "y": 5}, "color": [0, 0, 1], "tolerance": 0.1, "grow": 0}},
        {"t": 70, "op": "undo", "args": {}},
        {"t": 80, "op": "redo", "args": {}},
        {"t": 90, "op": "createPanel", "args": {}},
    ]));
    let (mut r, skipped) = Replay::from_happypaint(&bytes).unwrap();
    assert_eq!(skipped, ["createPanel"]);
    r.step(r.len());
    let d = r.session.doc();
    let ink =
        d.root.iter().filter_map(|n| n.as_layer()).find(|l| l.name == "Ink").expect("the new layer, renamed through its happypaint id");
    assert_eq!(ink.opacity, 0.5);
    let p = ink.pixels.get(100, 60);
    assert!(p[3] > 0.9 && p[0] > 0.9 && p[2] < 0.05, "a red stroke: {p:?}");
    let paper = d.layer("a").unwrap().pixels.get(5, 5);
    assert!(paper[2] > 0.9 && paper[3] > 0.99, "the fill, redone: {paper:?}");
}

/// Old recordings: a gradient's {color, color2} (before v0.188.0).
#[test]
fn old_gradients_replay() {
    let bytes = rec(json!([
        {"t": 0, "op": "gradient", "args": {"opacity": 1, "a": {"x": 0, "y": 0}, "b": {"x": 200, "y": 0}, "color": [0, 1, 0], "color2": null}},
    ]));
    let (mut r, skipped) = Replay::from_happypaint(&bytes).unwrap();
    assert!(skipped.is_empty());
    r.step(r.len());
    let l = r.session.doc().layer("a").unwrap();
    let (left, right) = (l.pixels.get(2, 10), l.pixels.get(197, 10));
    assert!(left[3] > 0.95 && left[1] > 0.9, "{left:?}");
    assert!(right[3] < 0.05, "fades to clear: {right:?}");
}

/// Live watercolour: the stroke, then the recorded sim steps dry it in.
#[test]
fn wet_strokes_replay_through_their_ticks() {
    let line: Vec<_> = (0..30).map(|i| pt(40.0 + i as f64 * 4.0, 60.0)).collect();
    let mut cmds = vec![
        json!({"t": 0, "op": "beginWet", "args": {"first": pt(40.0, 60.0), "size": 30, "fluid": {"water": 0.05, "pigment": 0.7}, "color": [0.1, 0.3, 0.8], "impasto": 0}}),
        json!({"t": 10, "op": "continueWet", "args": {"points": line}}),
        json!({"t": 20, "op": "endWet", "args": {}}),
    ];
    cmds.extend((0..400).map(|i| json!({"t": 30 + i, "op": "wetTick", "args": {"steps": 4}})));
    let (mut r, skipped) = Replay::from_happypaint(&rec(serde_json::Value::Array(cmds))).unwrap();
    assert!(skipped.is_empty());
    r.step(r.len());
    assert!(!r.session.wet_active(), "dried by the recorded steps");
    let p = r.session.doc().layer("a").unwrap().pixels.get(100, 60);
    assert!(p[3] > 0.2 && p[2] > p[0], "blue paint settled: {p:?}");
}

/// Text and path objects: created under happypaint's ids, then edited
/// through them.
#[test]
fn text_and_paths_replay() {
    let text = json!({"text": "Hello", "x": 20, "y": 30, "fontSizePx": 24, "color": "#112233"});
    let path = serde_json::to_value(onepaint_stroke::bezier::PathSpec::default()).unwrap();
    let bytes = rec(json!([
        {"t": 0, "op": "createTextLayer", "args": {"id": "t1", "spec": text}},
        {"t": 5, "op": "moveTextObject", "args": {"id": "t1", "index": 0, "dx": 10, "dy": -5}},
        {"t": 10, "op": "createPathLayer", "args": {"id": "p1", "name": "Outline", "spec": path}},
    ]));
    let (mut r, skipped) = Replay::from_happypaint(&bytes).unwrap();
    assert!(skipped.is_empty(), "{skipped:?}");
    r.step(r.len());
    let s = &r.session;
    let t = s.doc().root.iter().filter_map(|n| n.as_layer()).find(|l| s.is_text_layer(&l.id)).expect("a text layer");
    let spec = &s.texts(&t.id)[0];
    assert_eq!((spec.text.as_str(), spec.x, spec.y), ("Hello", 30.0, 25.0));
    assert!(s.doc().root.iter().any(|n| n.name() == "Outline" && s.is_path_layer(n.id())));
}

/// v0.209.0 records `antialias` on selectShape; older recordings have none
/// and replay hard-edged.
#[test]
fn select_shape_replays_its_anti_alias() {
    let tri = json!([{"x": 10.5, "y": 10}, {"x": 150, "y": 30.3}, {"x": 60.2, "y": 110}]);
    let soft = |args: serde_json::Value| {
        let (mut r, _) = Replay::from_happypaint(&rec(json!([{"t": 0, "op": "selectShape", "args": args}]))).unwrap();
        r.step(r.len());
        r.session.selection().unwrap().data().iter().filter(|&&v| v != 0 && v != 255).count()
    };
    assert_eq!(soft(json!({"points": tri, "mode": "replace"})), 0);
    assert!(soft(json!({"points": tri, "mode": "replace", "antialias": true})) > 50);
}

/// Grouping picked layers replays, and the new group answers to its happypaint id.
#[test]
fn group_layers_replays() {
    let bytes = rec(json!([
        {"t": 0, "op": "addLayer", "args": {"id": "b"}},
        {"t": 10, "op": "addLayer", "args": {"id": "c"}},
        {"t": 20, "op": "groupLayers", "args": {"ids": ["b", "c"], "groupId": "g"}},
        {"t": 30, "op": "setLayerProps", "args": {"id": "g", "props": {"name": "Inks"}}},
    ]));
    let (mut r, skipped) = Replay::from_happypaint(&bytes).unwrap();
    assert!(skipped.is_empty(), "{skipped:?}");
    r.step(r.len());
    let d = r.session.doc();
    let g = d.root.iter().find(|n| n.name() == "Inks").expect("the group, renamed through its happypaint id");
    assert_eq!(g.as_group().unwrap().children.len(), 2);
}

/// happypaint v0.258.0 records a Lasso Erase as a `fillShape` with `erase`;
/// before it every shape filled, anti-aliased. `gap` is Close gaps (v0.253.12).
#[test]
fn lasso_fill_erase_and_close_gaps_replay() {
    let shape = |x1: f64, y1: f64| json!([{"x": 10, "y": 10}, {"x": x1, "y": 10}, {"x": x1, "y": y1}, {"x": 10, "y": y1}]);
    let run = |ops: serde_json::Value| {
        let (mut r, _) = Replay::from_happypaint(&rec(ops)).unwrap();
        r.step(r.len());
        r
    };
    let px = |r: &Replay, x, y| r.session.doc().layer(r.session.active()).unwrap().pixels.get(x, y)[3];
    let fill = json!({"t": 0, "op": "fillShape", "args": {"points": shape(60.5, 60.0), "color": [1, 0, 0]}});
    let erase = json!({"t": 1, "op": "fillShape", "args": {"points": shape(30.0, 60.0), "color": [1, 0, 0], "opacity": 1, "erase": true}});
    let r = run(json!([{"t": 0, "op": "addLayer", "args": {"id": "a"}}, fill, erase]));
    assert_eq!((px(&r, 20, 30), px(&r, 45, 30)), (0.0, 1.0));
    assert!((px(&r, 60, 30) - 0.5).abs() < 0.02, "smooth: {}", px(&r, 60, 30));
}

/// happypaint's Tone fill replays as its parts: the mask it adds is then
/// filled from the selection, which it uses up.
#[test]
fn a_tone_fill_replays_from_its_parts() {
    let sq = json!([{"x": 10, "y": 10}, {"x": 60, "y": 10}, {"x": 60, "y": 60}, {"x": 10, "y": 60}]);
    let ops = json!([
        {"t": 0, "op": "selectShape", "args": {"points": sq, "mode": "replace"}},
        {"t": 1, "op": "createAdjustmentLayer", "args": {"kind": "tone", "id": "t1", "params": {"lpi": 60}}},
        {"t": 2, "op": "addMask", "args": {"id": "t1"}},
        {"t": 3, "op": "maskFromSelection", "args": {"id": "t1"}},
    ]);
    let (mut r, _) = Replay::from_happypaint(&rec(ops)).unwrap();
    r.step(r.len());
    let l = r.session.doc().layer(r.session.active()).unwrap();
    let m = l.mask.as_ref().unwrap();
    assert_eq!((m.get(30, 30)[0], m.get(80, 80)[0]), (1.0, 0.0));
    assert!(r.session.selection().is_none());
}

/// Repeat's own command (happypaint v0.264.0).
#[test]
fn a_repeat_replays() {
    let at = [[10, 10], [30, 10], [30, 30], [10, 30]].map(|[x, y]| json!({"x": x, "y": y, "kind": "corner"}));
    let sq = json!({"subpaths": [{"anchors": at, "closed": true}], "fill": {"color": [1, 0, 0], "opacity": 1}});
    let op = |t: i32, op: serde_json::Value| json!({"t": t, "op": "repeatOp", "args": {"id": "v", "op": op}});
    let bytes = rec(json!([
        {"t": 0, "op": "createVectorLayer", "args": {"id": "v", "name": "Vector"}},
        {"t": 10, "op": "addPathObjects", "args": {"id": "v", "specs": [sq]}},
        op(20, json!({"kind": "make", "indices": [0], "scope": null, "options": {"kind": "grid", "cols": 2, "rows": 3}})),
        op(30, json!({"kind": "options", "group": "nope", "patch": {"rows": 1}})),
    ]));
    let (mut r, skipped) = Replay::from_happypaint(&bytes).unwrap();
    assert!(skipped.is_empty(), "{skipped:?}");
    r.step(r.len());
    let id = r.session.active().to_string();
    assert_eq!(r.session.paths(&id).len(), 6);
}

/// The drawing's vector brushes (happypaint v0.265.0), and their undo.
#[test]
fn vector_brushes_replay() {
    let at = [[0, -5], [20, -5], [20, 5]].map(|[x, y]| json!({"x": x, "y": y, "kind": "corner"}));
    let shape = json!({"subpaths": [{"anchors": at, "closed": true}], "fill": {"color": [0, 0, 0], "opacity": 1}});
    let lib = |n: &str| json!([{"id": "b1", "name": n, "kind": "pattern", "shapes": [shape], "w": 20, "h": 10}]);
    let bytes = rec(json!([
        {"t": 0, "op": "setArtBrushes", "args": {"lib": lib("Fence")}},
        {"t": 10, "op": "setArtBrushes", "args": {"lib": lib("Hedge")}},
        {"t": 20, "op": "undo", "args": {}},
    ]));
    let (mut r, skipped) = Replay::from_happypaint(&bytes).unwrap();
    assert!(skipped.is_empty(), "{skipped:?}");
    r.step(2);
    assert_eq!(r.session.art_brush("b1").unwrap().name, "Hedge");
    r.step(r.len());
    let b = r.session.art_brushes();
    assert_eq!((b.len(), b[0].name.as_str(), b[0].w), (1, "Fence", 20.0));
    assert!(r.session.art_brush("builtin:chain").is_some());
}

/// Blend's own command (happypaint v0.262.0).
#[test]
fn a_blend_replays() {
    let sq = |x: i32| {
        let at = [[x, 10], [x + 20, 10], [x + 20, 30], [x, 30]].map(|[x, y]| json!({"x": x, "y": y, "kind": "corner"}));
        json!({"subpaths": [{"anchors": at, "closed": true}], "fill": {"color": [1, 0, 0], "opacity": 1}})
    };
    let op = |t: i32, op: serde_json::Value| json!({"t": t, "op": "blendOp", "args": {"id": "v", "op": op}});
    let bytes = rec(json!([
        {"t": 0, "op": "createVectorLayer", "args": {"id": "v", "name": "Vector"}},
        {"t": 10, "op": "addPathObjects", "args": {"id": "v", "specs": [sq(0), sq(160)]}},
        op(20, json!({"kind": "make", "indices": [0, 1], "scope": null})),
        op(30, json!({"kind": "options", "group": "nope", "patch": {"steps": 3}})),
    ]));
    let (mut r, skipped) = Replay::from_happypaint(&bytes).unwrap();
    assert!(skipped.is_empty(), "{skipped:?}");
    r.step(r.len());
    let id = r.session.active().to_string();
    assert_eq!(r.session.paths(&id).len(), 7);
}
