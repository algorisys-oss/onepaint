#![allow(clippy::unwrap_used)]
use onepaint_color::Rgba;
use onepaint_engine::path_ops::StrokePathTool;
use onepaint_engine::*;
use onepaint_selection::Mode;
use onepaint_stroke::bezier::*;

fn square(x0: f64, y0: f64, x1: f64, y1: f64, stroke: bool, fill: bool) -> PathSpec {
    PathSpec {
        subpaths: vec![Subpath {
            anchors: vec![PathAnchor::corner(x0, y0), PathAnchor::corner(x1, y0), PathAnchor::corner(x1, y1), PathAnchor::corner(x0, y1)],
            closed: true,
        }],
        stroke: stroke.then(|| PathStroke {
            brush_id: "hard-round".into(),
            size: 6.0,
            color: [1.0, 0.0, 0.0],
            opacity: 1.0,
            seed: Some(7),
            brush: None,
            ..Default::default()
        }),
        fill: fill.then_some(PathFill { color: [0.0, 0.0, 1.0], opacity: 1.0, ..Default::default() }),
        ..Default::default()
    }
}

fn px(s: &Session, id: &str, x: i32, y: i32) -> [f32; 4] {
    s.doc().layer(id).unwrap().pixels.get(x, y)
}

#[test]
fn a_path_layer_renders_and_round_trips() {
    let mut s = Session::new(120, 100, Some(Rgba::WHITE));
    s.execute(Command::CreatePathLayer { spec: Box::new(square(20.0, 20.0, 80.0, 70.0, true, true)) }).unwrap();
    let id = s.active().to_string();
    assert!(s.is_path_layer(&id));
    let edge = px(&s, &id, 50, 20);
    assert!(edge[3] > 0.9 && edge[0] > 0.9, "red stroke on the edge: {edge:?}");
    let inside = px(&s, &id, 50, 45);
    assert!(inside[3] > 0.99 && inside[2] > 0.99, "blue fill inside: {inside:?}");
    assert_eq!(px(&s, &id, 5, 5)[3], 0.0);
    let bytes = s.save_happypaint().unwrap();
    let mut t = Session::new(8, 8, None);
    t.open_happypaint(&bytes).unwrap();
    // Opening freezes a copy of the brush onto a stroke saved without one
    // (happypaint v0.241.26), so a later change to the preset can't restyle it.
    let mut back = t.paths(&id);
    let st = back[0].stroke.as_mut().unwrap();
    assert_eq!(st.brush.as_ref().and_then(|b| b.get("tipId")), Some(&serde_json::json!("round")));
    st.brush = None;
    assert_eq!(back, vec![PathSpec { id: Some("v1".into()), ..square(20.0, 20.0, 80.0, 70.0, true, true) }], "with the id it was given");
}

#[test]
fn edits_coalesce_and_removing_the_last_object_keeps_a_vector_layer() {
    let mut s = Session::new(120, 100, None);
    s.execute(Command::CreatePathLayer { spec: Box::new(square(20.0, 20.0, 80.0, 70.0, true, false)) }).unwrap();
    let id = s.active().to_string();
    let h0 = s.history_len();
    for x in [82.0, 84.0, 86.0] {
        s.execute(Command::UpdatePathObject { id: id.clone(), index: 0, spec: Some(Box::new(square(20.0, 20.0, x, 70.0, true, false))) })
            .unwrap();
    }
    assert_eq!(s.history_len(), h0 + 1, "a drag is one step");
    assert!(px(&s, &id, 86, 45)[3] > 0.5);
    s.execute(Command::Undo).unwrap();
    assert!(px(&s, &id, 86, 45)[3] < 0.01 && px(&s, &id, 80, 45)[3] > 0.5);
    s.execute(Command::AddPathObject { id: id.clone(), spec: Box::new(square(5.0, 5.0, 15.0, 15.0, true, false)) }).unwrap();
    assert_eq!(s.paths(&id).len(), 2);
    s.execute(Command::UpdatePathObject { id: id.clone(), index: 1, spec: None }).unwrap();
    s.execute(Command::UpdatePathObject { id: id.clone(), index: 0, spec: None }).unwrap();
    assert!(s.is_path_layer(&id) && s.paths(&id).is_empty(), "an empty list keeps it a vector layer");
    assert!(s.doc().layer(&id).unwrap().pixels.tile_keys().is_empty());
}

#[test]
fn painting_on_a_path_layer_rasterises_it() {
    let mut s = Session::new(120, 100, None);
    s.execute(Command::CreatePathLayer { spec: Box::new(square(20.0, 20.0, 80.0, 70.0, true, false)) }).unwrap();
    let id = s.active().to_string();
    s.stroke_begin(onepaint_stroke::StrokePoint { x: 10.0, y: 90.0, pressure: 1.0, ..Default::default() });
    s.stroke_end();
    assert!(!s.is_path_layer(&id));
    assert!(px(&s, &id, 50, 20)[3] > 0.9, "the rendering stays");
}

#[test]
fn path_ops_select_fill_mask_and_stroke_onto_the_layer_below() {
    let mut s = Session::new(120, 100, None);
    let below = s.active().to_string();
    s.execute(Command::CreatePathLayer { spec: Box::new(square(20.0, 20.0, 80.0, 70.0, false, false)) }).unwrap();
    assert_eq!(s.path_op_target().as_deref(), Some(below.as_str()));

    s.execute(Command::SelectFromPath { mode: Mode::Replace }).unwrap();
    assert!(s.selection().unwrap().coverage(50, 45) > 0.5 && s.selection().unwrap().coverage(5, 5) == 0.0);
    s.execute(Command::Deselect).unwrap();

    s.execute(Command::SetColor { rgba: Rgba::new(0.0, 1.0, 0.0, 1.0) }).unwrap();
    let h0 = s.history_len();
    s.execute(Command::FillPath).unwrap();
    assert_eq!(s.history_len(), h0 + 1);
    let p = px(&s, &below, 50, 45);
    assert!(p[1] > 0.99 && p[3] > 0.99, "{p:?}");
    assert_eq!(px(&s, &below, 5, 5)[3], 0.0);

    // Create Vector Mask: the paths become the layer's vector mask.
    s.execute(Command::MaskFromPath).unwrap();
    let v = s.doc().layer(&below).unwrap().vector_mask().unwrap();
    assert_eq!(v.paths.len(), 1);
    assert_eq!(v.paths[0].knots[2], [80.0, 70.0, 80.0, 70.0, 80.0, 70.0]);
    assert!(s.doc().layer(&below).unwrap().mask.is_none(), "no pixel mask");

    s.execute(Command::SetColor { rgba: Rgba::new(1.0, 0.0, 1.0, 1.0) }).unwrap();
    let h1 = s.history_len();
    s.execute(Command::StrokePath { tool: StrokePathTool::Brush, simulate_pressure: true }).unwrap();
    assert_eq!(s.history_len(), h1 + 1, "one transaction");
    let e = px(&s, &below, 50, 20);
    assert!(e[0] > 0.9 && e[2] > 0.9, "magenta along the path: {e:?}");
    assert!(s.is_path_layer(s.active()), "the path layer stays active");
}

#[test]
fn ops_without_a_layer_below_are_refused() {
    let mut s = Session::new(64, 64, None);
    let only = s.active().to_string();
    // Put the path at the bottom of the stack.
    s.execute(Command::CreatePathLayer { spec: Box::new(square(5.0, 5.0, 30.0, 30.0, true, false)) }).unwrap();
    let path = s.active().to_string();
    s.execute(Command::MoveLayer { id: path.clone(), parent: None, index: 0 }).unwrap();
    assert!(s.path_op_target().is_none());
    assert!(s.execute(Command::FillPath).is_err());
    let _ = only;
}

#[test]
fn sealing_separates_two_drags() {
    let mut s = Session::new(120, 100, None);
    s.execute(Command::CreatePathLayer { spec: Box::new(square(20.0, 20.0, 80.0, 70.0, true, false)) }).unwrap();
    let id = s.active().to_string();
    let h0 = s.history_len();
    s.execute(Command::UpdatePathObject { id: id.clone(), index: 0, spec: Some(Box::new(square(20.0, 20.0, 82.0, 70.0, true, false))) })
        .unwrap();
    s.execute(Command::SealHistory).unwrap();
    s.execute(Command::UpdatePathObject { id: id.clone(), index: 0, spec: Some(Box::new(square(20.0, 20.0, 84.0, 70.0, true, false))) })
        .unwrap();
    assert_eq!(s.history_len(), h0 + 2);
}

#[test]
fn fill_shape_fills_the_silhouette_with_symmetry() {
    let mut s = Session::new(100, 80, None);
    s.execute(Command::SetColor { rgba: Rgba::new(0.0, 0.0, 1.0, 1.0) }).unwrap();
    s.execute(Command::SetSymmetry { symmetry: Symmetry { mode: SymmetryMode::Vertical, ..Default::default() } }).unwrap();
    let tri = vec![[10.0, 10.0], [40.0, 10.0], [25.0, 50.0]];
    s.execute(Command::FillShape { points: tri, opacity: 0.5, erase: false, antialias: true }).unwrap();
    let id = s.active().to_string();
    let p = px(&s, &id, 25, 20);
    assert!((p[3] - 0.5).abs() < 0.02 && p[2] > 0.45, "half-opacity blue: {p:?}");
    assert!(px(&s, &id, 74, 20)[3] > 0.45, "mirrored");
    assert_eq!(px(&s, &id, 50, 70)[3], 0.0);
    s.execute(Command::Undo).unwrap();
    assert_eq!(px(&s, &id, 25, 20)[3], 0.0, "one undo step");
}

#[test]
fn free_transform_keeps_a_path_editable_and_undoes_in_one_step() {
    let mut s = Session::new(200, 160, Some(Rgba::WHITE));
    s.execute(Command::CreatePathLayer { spec: Box::new(square(20.0, 20.0, 60.0, 60.0, true, true)) }).unwrap();
    let id = s.active().to_string();
    let n = s.history_len();
    s.execute(Command::BeginTransform { ids: vec![] }).unwrap();
    // Non-uniform: paths take any affine map exactly.
    let m = transform::Affine { a: 2.0, b: 0.0, c: 0.0, d: 1.0, e: 10.0, f: 30.0 };
    s.execute(Command::SetTransform { matrix: m }).unwrap();
    s.execute(Command::CommitTransform).unwrap();
    assert_eq!(s.history_len(), n + 1);
    let p = s.paths(&id);
    assert_eq!(p.len(), 1, "still a path layer");
    let a = &p[0].subpaths[0].anchors;
    assert_eq!((a[0].x, a[0].y, a[2].x, a[2].y), (50.0, 50.0, 130.0, 90.0));
    assert!(px(&s, &id, 90, 70)[2] > 0.99, "re-rendered fill inside the new square");
    s.execute(Command::Undo).unwrap();
    assert_eq!(s.paths(&id), vec![PathSpec { id: Some("v1".into()), ..square(20.0, 20.0, 60.0, 60.0, true, true) }]);
    assert_eq!(px(&s, &id, 90, 70)[3], 0.0);
}

#[test]
fn a_distorted_path_bakes_to_pixels() {
    let mut s = Session::new(200, 160, Some(Rgba::WHITE));
    s.execute(Command::CreatePathLayer { spec: Box::new(square(20.0, 20.0, 60.0, 60.0, true, true)) }).unwrap();
    let id = s.active().to_string();
    s.execute(Command::BeginTransform { ids: vec![] }).unwrap();
    s.execute(Command::BeginDistort).unwrap();
    s.execute(Command::SetWarp { warp: transform::WarpMode::Quad([[10.0, 10.0], [70.0, 20.0], [60.0, 60.0], [20.0, 70.0]]) }).unwrap();
    s.execute(Command::CommitTransform).unwrap();
    assert!(!s.is_path_layer(&id));
    assert!(px(&s, &id, 40, 40)[3] > 0.9);
}

/// happypaint v0.211.2: Stroke Path paints wet and live brushes wet, as the
/// pen does. Here the routing lives in `stroke_begin`, which Stroke Path uses.
#[test]
fn stroke_path_paints_a_live_wet_brush_wet() {
    let mut s = Session::new(120, 100, Some(Rgba::WHITE));
    s.execute(Command::AddLayer).unwrap();
    s.execute(Command::CreatePathLayer { spec: Box::new(square(20.0, 20.0, 80.0, 70.0, false, false)) }).unwrap();
    let b = onepaint_brush::preset("watercolor-live").unwrap();
    s.execute(Command::SetBrushPreset { preset: Box::new(b) }).unwrap();
    s.execute(Command::StrokePath { tool: StrokePathTool::Brush, simulate_pressure: false }).unwrap();
    assert!(s.wet_active(), "the stroke went into the live wet simulation, not down as dry stamps");
}

/// Spec 66: shapes get ids, the group tree follows the list, and one undo
/// restores the paths and the tree together.
#[test]
fn the_group_tree_follows_the_paths_through_undo() {
    let mut s = Session::new(120, 100, None);
    s.execute(Command::CreatePathLayer { spec: Box::new(square(20.0, 20.0, 40.0, 40.0, false, true)) }).unwrap();
    let id = s.active().to_string();
    s.execute(Command::AddPathObject { id: id.clone(), spec: Box::new(square(50.0, 20.0, 70.0, 40.0, false, true)) }).unwrap();
    let ids: Vec<String> = s.paths(&id).iter().map(|p| p.id.clone().unwrap()).collect();
    assert_eq!(ids.len(), 2, "every shape has an id");
    assert_ne!(ids[0], ids[1]);
    // Group both (as a file from happypaint would), then delete one shape.
    let tree = serde_json::json!([{ "kind": "group", "group": { "id": "g", "name": "Group 1" },
        "children": [{ "kind": "shape", "id": ids[0] }, { "kind": "shape", "id": ids[1] }] }]);
    s.doc_mut_meta().layer_mut(&id).unwrap().extra.insert("vectorTree".into(), tree.clone());
    s.execute(Command::UpdatePathObject { id: id.clone(), index: 0, spec: None }).unwrap();
    let kept = &s.doc().layer(&id).unwrap().extra["vectorTree"];
    assert_eq!(kept[0]["children"].as_array().unwrap().len(), 1, "the deleted shape left its group: {kept}");
    assert_eq!(kept[0]["children"][0]["id"], serde_json::json!(ids[1]));
    s.execute(Command::Undo).unwrap();
    assert_eq!(s.paths(&id).len(), 2);
    assert_eq!(s.doc().layer(&id).unwrap().extra["vectorTree"], tree, "one undo brings both back");
    // Rasterising drops the tree with the paths.
    s.execute(Command::RasterizePath { id: id.clone() }).unwrap();
    assert!(!s.doc().layer(&id).unwrap().extra.contains_key("vectorTree"));
}

/// Spec 66: a brush stroke inside a clip group is cut by the clip shape,
/// as the group's fills are.
#[test]
fn a_clip_group_clips_brush_strokes_too() {
    let mut s = Session::new(120, 100, None);
    // A brush-stroked square, then a small clip square over its left edge.
    s.execute(Command::CreatePathLayer { spec: Box::new(square(20.0, 20.0, 80.0, 70.0, true, false)) }).unwrap();
    let id = s.active().to_string();
    s.execute(Command::AddPathObject { id: id.clone(), spec: Box::new(square(10.0, 30.0, 30.0, 60.0, false, true)) }).unwrap();
    assert!(px(&s, &id, 50, 20)[3] > 0.9, "the top edge draws before clipping");
    let ids: Vec<String> = s.paths(&id).iter().map(|p| p.id.clone().unwrap()).collect();
    let tree = serde_json::json!([{ "kind": "group", "group": { "id": "g", "name": "Clip", "clip": true },
        "children": [{ "kind": "shape", "id": ids[0] }, { "kind": "shape", "id": ids[1] }] }]);
    s.doc_mut_meta().layer_mut(&id).unwrap().extra.insert("vectorTree".into(), tree);
    let spec = s.paths(&id)[0].clone();
    s.execute(Command::UpdatePathObject { id: id.clone(), index: 0, spec: Some(Box::new(spec)) }).unwrap();
    assert_eq!(px(&s, &id, 50, 20)[3], 0.0, "outside the clip: gone");
    let left = px(&s, &id, 20, 45);
    assert!(left[3] > 0.9 && left[0] > 0.9, "the stroke inside the clip stays, red: {left:?}");
    assert_eq!(px(&s, &id, 15, 45)[3], 0.0, "the clip's own fill doesn't draw, nor the stroke past it");
}

/// Spec 66 V2: an empty vector layer; whole-list edits are one undo step,
/// a live drag coalesces until sealed; a locked layer refuses.
#[test]
fn vector_layers_take_whole_list_edits() {
    let mut s = Session::new(120, 100, None);
    s.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = s.active().to_string();
    assert!(s.is_path_layer(&id) && s.paths(&id).is_empty());
    assert_eq!(s.doc().layer(&id).unwrap().name, "Vector");
    let two = vec![square(10.0, 10.0, 30.0, 30.0, false, true), square(50.0, 10.0, 70.0, 30.0, false, true)];
    let h0 = s.history_len();
    s.execute(Command::SetPathObjects { id: id.clone(), specs: two.clone(), tree: None, live: false }).unwrap();
    assert_eq!(s.paths(&id).len(), 2);
    assert!(px(&s, &id, 60, 20)[3] > 0.99);
    // A drag: three live frames, one step.
    for dx in [2.0, 4.0, 6.0] {
        let base = two.iter().map(|p| affine(p, &Affine { e: dx, ..Default::default() })).collect();
        s.execute(Command::SetPathObjects { id: id.clone(), specs: base, tree: None, live: true }).unwrap();
    }
    s.execute(Command::SealHistory).unwrap();
    assert_eq!(s.history_len(), h0 + 2);
    assert!(px(&s, &id, 74, 20)[3] > 0.99 && px(&s, &id, 52, 20)[3] < 0.01, "moved 6 px");
    s.execute(Command::Undo).unwrap();
    assert!(px(&s, &id, 52, 20)[3] > 0.99, "one undo puts it back");
    assert_eq!(s.history_labels().0.last().copied(), Some("Edit shapes"));
    // A tree given with the list is kept, reconciled.
    let ids: Vec<String> = s.paths(&id).iter().map(|p| p.id.clone().unwrap()).collect();
    let tree: Vec<vector::tree::VectorNode> = serde_json::from_value(serde_json::json!([
        { "kind": "group", "group": { "id": "g", "name": "Group 1" }, "children": [{ "kind": "shape", "id": ids[0] }, { "kind": "shape", "id": ids[1] }] }
    ]))
    .unwrap();
    s.execute(Command::SetPathObjects { id: id.clone(), specs: s.paths(&id), tree: Some(tree.clone()), live: false }).unwrap();
    assert_eq!(s.vector_tree(&id), Some(tree));
    // Locked: refused.
    s.execute(Command::SetLayerProps { id: id.clone(), props: LayerProps { locked: Some(true), ..Default::default() } }).unwrap();
    assert!(s.execute(Command::SetPathObjects { id: id.clone(), specs: vec![], tree: None, live: false }).is_err());
}

/// happypaint v0.245–v0.251 path fields (global swatches, live corners,
/// widths, Appearance, live effects) survive open and save, even where
/// onepaint doesn't draw them yet.
#[test]
fn newer_path_fields_round_trip() {
    let spec: PathSpec = serde_json::from_value(serde_json::json!({
        "subpaths": [{ "anchors": [
            { "x": 10.0, "y": 10.0, "kind": "corner", "radius": 6.0 },
            { "x": 60.0, "y": 10.0, "kind": "corner" },
            { "x": 60.0, "y": 50.0, "kind": "corner", "radius": 4.5 }
        ], "closed": true }],
        "fill": { "color": [0.0, 0.0, 1.0], "opacity": 1.0, "swatch": "sw1" },
        "stroke": { "kind": "plain", "brushId": "", "size": 3.0, "color": [1.0, 0.0, 0.0], "opacity": 1.0,
                    "swatch": "sw2", "widths": [{ "t": 0.0, "w": 1.0 }, { "t": 0.5, "w": 2.5 }] },
        "appearance": [{ "kind": "base" }, { "kind": "stroke", "hidden": true,
                        "stroke": { "kind": "plain", "brushId": "", "size": 9.0, "color": [0.0, 1.0, 0.0], "opacity": 0.5 } }],
        "effects": [{ "kind": "roughen", "size": 5.0, "detail": 10.0, "seed": 42 },
                    { "kind": "shadow", "dx": 7.0, "dy": 7.0, "blur": 5.0, "color": [0.0, 0.0, 0.0], "opacity": 0.75 }]
    }))
    .unwrap();
    let mut s = Session::new(100, 80, None);
    s.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = s.active().to_string();
    s.execute(Command::SetPathObjects { id: id.clone(), specs: vec![spec.clone()], tree: None, live: false }).unwrap();
    let mut t = Session::new(8, 8, None);
    t.open_happypaint(&s.save_happypaint().unwrap()).unwrap();
    let back = serde_json::to_value(&t.paths(&id)[0]).unwrap();
    let want = serde_json::to_value(&spec).unwrap();
    for key in ["appearance", "effects"] {
        assert_eq!(back[key], want[key], "{key}");
    }
    assert_eq!(back["subpaths"][0]["anchors"][0]["radius"], 6.0);
    assert_eq!(back["subpaths"][0]["anchors"][2]["radius"], 4.5);
    assert!(back["subpaths"][0]["anchors"][1].get("radius").is_none());
    assert_eq!(back["fill"]["swatch"], "sw1");
    assert_eq!(back["stroke"]["swatch"], "sw2");
    assert_eq!(back["stroke"]["widths"], want["stroke"]["widths"]);
}

/// happypaint v0.247.0: a live corner draws rounded and hit-tests rounded;
/// its stored point stays sharp.
#[test]
fn a_live_corner_draws_and_hits_rounded() {
    let mut sq = square(20.0, 20.0, 80.0, 80.0, false, true);
    sq.subpaths[0].anchors[0].radius = Some(30.0);
    let mut s = Session::new(100, 100, None);
    s.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = s.active().to_string();
    s.execute(Command::SetPathObjects { id: id.clone(), specs: vec![sq.clone()], tree: None, live: false }).unwrap();
    assert_eq!(px(&s, &id, 22, 22)[3], 0.0, "the rounded corner is cut away");
    assert!(px(&s, &id, 77, 22)[3] > 0.99, "a sharp corner stays filled");
    assert!(px(&s, &id, 50, 50)[3] > 0.99);
    assert!(!onepaint_vector::select::spec_hit(&sq, [22.0, 22.0], 0.0));
    assert!(onepaint_vector::select::spec_hit(&sq, [77.0, 22.0], 0.0));
    assert_eq!(s.paths(&id)[0].subpaths[0].anchors.len(), 4);
}

#[test]
fn outline_view_leaves_path_layers_out_of_the_screen_only() {
    // happypaint v0.252.12: Ctrl+Shift+Y shows vector shapes as lines; the
    // composite on screen drops them, exports keep them.
    let mut s = Session::new(120, 100, Some(Rgba::WHITE));
    s.execute(Command::CreatePathLayer { spec: Box::new(square(20.0, 20.0, 80.0, 70.0, false, true)) }).unwrap();
    let blue = |t: &onepaint_raster::Tile| t.get(50, 45);
    let shown = |s: &Session| s.composite(&[(0, 0)]).remove(0).1;
    assert!(blue(&shown(&s))[2] > 0.99 && blue(&shown(&s))[0] < 0.01, "the fill shows");
    s.take_dirty_tiles();
    s.set_outline_view(true);
    assert!(s.outline_view());
    assert!(!s.take_dirty_tiles().is_empty(), "the canvas redraws");
    let p = blue(&shown(&s));
    assert!(p[0] > 0.99 && p[2] > 0.99, "only the white paper is left: {p:?}");
    let f = s.flatten();
    let i = ((45 * 120 + 50) * 4) as usize;
    assert!(f[i + 2] > 0.99 && f[i] < 0.01, "an export still has the shape");
    assert!(s.doc().layer(s.active()).unwrap().visible, "the layer itself stays visible");
    s.set_outline_view(false);
    assert!(blue(&shown(&s))[2] > 0.99 && blue(&shown(&s))[0] < 0.01);
}

// ── Merge Down (happypaint v0.255.2) ──

fn two_vector_layers() -> Session {
    let mut s = Session::new(120, 100, Some(Rgba::WHITE));
    s.execute(Command::CreatePathLayer { spec: Box::new(square(10.0, 10.0, 40.0, 40.0, false, true)) }).unwrap();
    s.execute(Command::CreatePathLayer { spec: Box::new(square(60.0, 60.0, 90.0, 90.0, false, true)) }).unwrap();
    s
}

#[test]
fn merging_two_vector_layers_keeps_every_shape() {
    let mut s = two_vector_layers();
    let (before, up) = (s.flatten(), s.active().to_string());
    assert_eq!(s.merge_note(&up), Some("Merged: the shapes stay editable"));
    s.execute(Command::MergeDown { id: up }).unwrap();
    let id = s.active().to_string();
    assert_eq!(s.paths(&id).len(), 2);
    assert_eq!(s.flatten(), before, "the page looks the same");
    // Editing one shape keeps the other (it used to vanish).
    let spec = s.paths(&id)[0].clone();
    s.execute(Command::UpdatePathObject { id: id.clone(), index: 0, spec: Some(Box::new(spec)) }).unwrap();
    assert!(px(&s, &id, 75, 75)[2] > 0.9);
    s.execute(Command::Undo).unwrap();
    s.execute(Command::Undo).unwrap();
    assert_eq!(s.flatten(), before);
    assert_eq!(s.paths(s.active()).len(), 1);
}

#[test]
fn any_other_merge_onto_a_vector_layer_makes_pixels() {
    let mut s = two_vector_layers();
    let up = s.active().to_string();
    let half = LayerProps { opacity: Some(0.5), ..Default::default() };
    s.execute(Command::SetLayerProps { id: up.clone(), props: half }).unwrap();
    assert_eq!(s.merge_note(&up), Some("Vector layer rasterized on merge"));
    s.execute(Command::MergeDown { id: up }).unwrap();
    let id = s.active().to_string();
    assert!(!s.is_path_layer(&id), "no shapes left to redraw it without the merged art");
    assert!(px(&s, &id, 75, 75)[3] > 0.4 && px(&s, &id, 20, 20)[3] > 0.9);
}

mod connectors {
    use super::*;
    use onepaint_stroke::connector::*;

    fn end(id: &str, seg: usize) -> Option<ConnectorEnd> {
        Some(ConnectorEnd { id: id.into(), sub: 0, seg, t: 0.5 })
    }

    fn named(id: &str, x: f64) -> PathSpec {
        PathSpec { id: Some(id.into()), ..square(x, 20.0, x + 40.0, 60.0, false, true) }
    }

    /// Two squares joined by a straight line, on a vector layer.
    fn joined() -> (Session, String) {
        let mut s = Session::new(300, 200, None);
        s.execute(Command::CreateVectorLayer { name: None }).unwrap();
        let id = s.active().to_string();
        let k = PathSpec {
            id: Some("k".into()),
            subpaths: vec![Subpath { closed: false, anchors: vec![PathAnchor::corner(50.0, 40.0), PathAnchor::corner(200.0, 40.0)] }],
            stroke: Some(PathStroke { kind: Some(StrokeKind::Plain), size: 2.0, opacity: 1.0, ..Default::default() }),
            connector: Some(ConnectorSpec { route: ConnectorRoute::Straight, from: end("a", 1), to: end("b", 3), ..Default::default() }),
            ..Default::default()
        };
        set(&mut s, &id, vec![named("a", 10.0), named("b", 200.0), k], false);
        (s, id)
    }

    fn set(s: &mut Session, id: &str, specs: Vec<PathSpec>, live: bool) {
        s.execute(Command::SetPathObjects { id: id.into(), specs, tree: None, live }).unwrap();
    }

    fn tip(s: &Session, id: &str) -> [f64; 2] {
        let a = *s.paths(id)[2].subpaths[0].anchors.last().unwrap();
        [a.x, a.y]
    }

    fn down(p: &PathSpec, dy: f64) -> PathSpec {
        affine(p, &Affine { f: dy, ..Default::default() })
    }

    /// Every frame of a live drag is settled against its start, so a
    /// connector stays joined and the drag is one undo step.
    #[test]
    fn a_live_drag_keeps_the_link() {
        let (mut s, id) = joined();
        assert_eq!(tip(&s, &id), [200.0, 40.0]);
        let base = s.paths(&id);
        let n = s.history_len();
        for dy in [5.0, 20.0, 60.0] {
            let mut specs = base.clone();
            specs[1] = down(&base[1], dy);
            set(&mut s, &id, specs, true);
            assert_eq!(tip(&s, &id), [200.0, 40.0 + dy]);
        }
        s.execute(Command::SealHistory).unwrap();
        assert_eq!(s.history_len(), n + 1);
        let c = s.paths(&id)[2].connector.clone().unwrap();
        assert!(c.from.is_some() && c.to.is_some());
        s.execute(Command::Undo).unwrap();
        assert_eq!(s.paths(&id), base);
        // One shape changed on its own takes the connector along too.
        s.execute(Command::UpdatePathObject { id: id.clone(), index: 1, spec: Some(Box::new(down(&base[1], 30.0))) }).unwrap();
        assert_eq!(tip(&s, &id), [200.0, 70.0]);
        // Dragged away on its own, live: it lets go, and stays where it is put.
        s.execute(Command::SealHistory).unwrap();
        let base = s.paths(&id);
        for dy in [10.0, 50.0] {
            let mut specs = base.clone();
            specs[2] = down(&base[2], dy);
            set(&mut s, &id, specs, true);
        }
        assert_eq!(tip(&s, &id), [200.0, 120.0]);
        let c = s.paths(&id)[2].connector.clone().unwrap();
        assert!(c.from.is_none() && c.to.is_none());
    }

    #[test]
    fn a_label_is_one_step_and_saves() {
        let (mut s, id) = joined();
        let n = s.history_len();
        let label = |s: &mut Session, text: &str, size: f64| {
            s.execute(Command::SetConnectorLabel { id: id.clone(), connector: "k".into(), text: text.into(), size }).unwrap();
        };
        label(&mut s, "  Yes \n please ", 14.0);
        let p = s.paths(&id);
        assert_eq!((p.len(), s.history_len()), (4, n + 1));
        assert_eq!(p[2].connector.as_ref().unwrap().label.as_ref().unwrap().text, "Yes please");
        assert_eq!(p[3].label_for.as_deref(), Some("k"));
        let mid = |p: &PathSpec| {
            let b = onepaint_engine::vector::connectors::shape_box(p).unwrap();
            (b[0] + b[2] / 2.0, b[1] + b[3])
        };
        let (x, bottom) = mid(&p[3]);
        assert!((x - 125.0).abs() < 1e-6 && bottom < 40.0, "centred above the line: {x} {bottom}");
        let mut t = Session::new(8, 8, None);
        t.open_happypaint(&s.save_happypaint().unwrap()).unwrap();
        assert_eq!(t.paths(&id)[2].connector, p[2].connector);
        label(&mut s, "", 14.0);
        assert!(s.paths(&id).len() == 3 && s.paths(&id)[2].connector.as_ref().unwrap().label.is_none());
        assert!(s.execute(Command::SetConnectorLabel { id: id.clone(), connector: "a".into(), text: "x".into(), size: 9.0 }).is_err());
    }

    /// A jump is drawn: the line leaves the crossing, and the file keeps two points.
    #[test]
    fn jumps_are_drawn_not_stored() {
        let (mut s, id) = joined();
        let mut specs = s.paths(&id);
        let mut v = specs[2].clone();
        v.id = Some("v".into());
        v.subpaths[0].anchors = vec![PathAnchor::corner(120.0, 0.0), PathAnchor::corner(120.0, 90.0)];
        v.connector = Some(ConnectorSpec { route: ConnectorRoute::Straight, jumps: true, ..Default::default() });
        specs.push(v);
        set(&mut s, &id, specs, false);
        assert_eq!(s.paths(&id)[3].subpaths[0].anchors.len(), 2);
        assert!(px(&s, &id, 120, 20)[3] > 0.5, "the line itself");
        assert_eq!(px(&s, &id, 120, 36)[3], 0.0, "it bulges left of the crossing");
        assert!((112..118).any(|x| px(&s, &id, x, 40)[3] > 0.3));
        let svg = s.export_svg().unwrap();
        assert!(svg.contains('C'), "the export has the arc: {svg}");
    }
}

/// A brush-stroked shape fades as one image too, and blends with the shapes
/// below it (happypaint v0.260.0's opacity and blend).
#[test]
fn a_brushed_shape_has_its_own_opacity_and_blend() {
    let draw = |look: PathSpec| {
        let mut s = Session::new(120, 100, None);
        s.execute(Command::CreatePathLayer { spec: Box::new(square(0.0, 0.0, 50.0, 100.0, false, true)) }).unwrap();
        let id = s.active().to_string();
        let mut specs = s.paths(&id);
        let mut top = PathSpec { opacity: look.opacity, blend: look.blend, ..square(30.0, 20.0, 100.0, 80.0, true, true) };
        top.fill.as_mut().unwrap().color = [1.0, 0.0, 0.0];
        specs.push(top);
        s.execute(Command::SetPathObjects { id: id.clone(), specs, tree: None, live: false }).unwrap();
        (px(&s, &id, 80, 50), px(&s, &id, 80, 20), px(&s, &id, 40, 50))
    };
    let (fill, edge, _) = draw(PathSpec { opacity: Some(0.5), ..Default::default() });
    assert!((fill[3] - 0.5).abs() < 0.01 && (edge[3] - 0.5).abs() < 0.03, "{fill:?} {edge:?}");
    // Red multiplied with the blue shape below is black; alone it is red.
    let (alone, _, over) = draw(PathSpec { blend: Some(ShapeBlend::Multiply), ..Default::default() });
    assert!(alone[0] > 0.98 && alone[2] < 0.02, "{alone:?}");
    assert!(over[3] > 0.98 && over[..3].iter().all(|v| *v < 0.02), "{over:?}");
}

/// Effects from happypaint v0.261 to v0.264, drawn here (Distort, Puppet
/// Warp) or not (Repeat): editing the layer and saving keeps them, on the edited shape
/// and on the others.
#[test]
fn effects_from_a_newer_happypaint_survive_an_edit_and_a_save() {
    let mut s = Session::new(120, 100, None);
    s.execute(Command::CreatePathLayer { spec: Box::new(square(20.0, 20.0, 40.0, 40.0, false, true)) }).unwrap();
    let id = s.active().to_string();
    s.execute(Command::AddPathObject { id: id.clone(), spec: Box::new(square(50.0, 20.0, 70.0, 40.0, false, true)) }).unwrap();
    let frame = serde_json::json!({ "a": 1.0, "b": 0.0, "c": 0.0, "d": 1.0, "e": 0.0, "f": 0.0 });
    let effects = serde_json::json!([
        { "kind": "envelope", "mode": "free", "frame": frame, "rows": 1, "cols": 1,
          "pts": [{ "x": 0.0, "y": 0.0 }, { "x": 1.0, "y": 0.0 }, { "x": 0.0, "y": 1.0 }, { "x": 1.5, "y": 1.0 }] },
        { "kind": "puppet", "frame": frame, "pins": [{ "x": 1.0, "y": 2.0, "tx": 3.0, "ty": 4.0 }] },
        { "kind": "repeat", "frame": frame }
    ]);
    let l = s.doc_mut_meta().layer_mut(&id).unwrap();
    for i in 0..2 {
        l.extra["paths"][i]["effects"] = effects.clone();
    }
    let mut t = Session::new(8, 8, None);
    t.open_happypaint(&s.save_happypaint().unwrap()).unwrap();
    let moved = affine(&t.paths(&id)[0], &Affine { e: 5.0, ..Default::default() });
    t.execute(Command::UpdatePathObject { id: id.clone(), index: 0, spec: Some(Box::new(moved)) }).unwrap();
    let mut back = Session::new(8, 8, None);
    back.open_happypaint(&t.save_happypaint().unwrap()).unwrap();
    let paths = &back.doc().layer(&id).unwrap().extra["paths"];
    assert_eq!(paths[1]["effects"], effects, "the shape that wasn't touched");
    let fx = &paths[0]["effects"];
    assert_eq!(fx.as_array().unwrap().len(), 3);
    assert_eq!(fx[0]["pts"][3], serde_json::json!({ "x": 6.5, "y": 1.0 }), "the lattice moved with the shape");
    for i in 0..3 {
        assert_eq!(fx[i]["frame"]["e"], 5.0, "{}", fx[i]);
    }
}

/// Blend (happypaint v0.262.0): its steps are made again with every edit, in
/// the same undo step.
mod blends {
    use super::*;
    use onepaint_vector::blend::{BlendOp, is_step, run, selected_blend};
    use serde_json::json;

    fn blended(options: serde_json::Value) -> (Session, String) {
        let mut s = Session::new(600, 200, None);
        s.execute(Command::CreateVectorLayer { name: None }).unwrap();
        let id = s.active().to_string();
        let sq = |id: &str, x: f64| PathSpec { id: Some(id.into()), ..square(x, 20.0, x + 40.0, 60.0, false, true) };
        set(&mut s, &id, vec![sq("a", 10.0), sq("b", 210.0)], None, false);
        let op: BlendOp = serde_json::from_value(json!({"kind": "make", "indices": [0, 1], "options": options})).unwrap();
        let b = run(None, &s.paths(&id), &op).unwrap();
        set(&mut s, &id, b.paths, Some(b.tree), false);
        (s, id)
    }

    fn set(s: &mut Session, id: &str, specs: Vec<PathSpec>, tree: Option<Vec<onepaint_vector::tree::VectorNode>>, live: bool) {
        s.execute(Command::SetPathObjects { id: id.into(), specs, tree, live }).unwrap();
    }

    fn steps(s: &Session, id: &str) -> usize {
        s.paths(id).iter().filter(|p| is_step(p)).count()
    }

    #[test]
    fn a_drag_keeps_the_count_and_its_end_settles_it_in_one_undo_step() {
        let (mut s, id) = blended(json!({"spacing": "distance", "distance": 50}));
        assert_eq!((steps(&s, &id), s.paths(&id).len()), (3, 5));
        assert!(px(&s, &id, 130, 40)[3] > 0.99, "the middle step is drawn");
        let (base, n) = (s.paths(&id), s.history_len());
        for dx in [40.0, 100.0, 200.0] {
            let mut specs = base.clone();
            specs[4] = affine(&base[4], &Affine { e: dx, ..Default::default() });
            set(&mut s, &id, specs, None, true);
            assert_eq!(steps(&s, &id), 3);
        }
        s.execute(Command::SealHistory).unwrap();
        assert_eq!((steps(&s, &id), s.history_len()), (7, n + 1));
        assert!(selected_blend(s.vector_tree(&id).as_deref(), &s.paths(&id), &[0]).is_some_and(|b| b.ends.len() == 2));
        s.execute(Command::Undo).unwrap();
        assert_eq!(s.paths(&id), base);
        s.execute(Command::Redo).unwrap();
        assert_eq!(steps(&s, &id), 7);
    }

    #[test]
    fn one_shape_edits_a_lost_end_and_ungrouping_settle_too() {
        let (mut s, id) = blended(json!({"steps": 1}));
        let b = affine(&s.paths(&id)[2], &Affine { f: 100.0, ..Default::default() });
        s.execute(Command::UpdatePathObject { id: id.clone(), index: 2, spec: Some(Box::new(b)) }).unwrap();
        s.execute(Command::SealHistory).unwrap();
        assert_eq!(s.paths(&id)[1].subpaths[0].anchors[0].y, 70.0);
        s.execute(Command::UpdatePathObject { id: id.clone(), index: 2, spec: None }).unwrap();
        assert_eq!(s.paths(&id).len(), 1);
        s.execute(Command::Undo).unwrap();
        let ids = s.paths(&id).into_iter().filter_map(|p| p.id).map(|id| onepaint_vector::tree::VectorNode::Shape { id }).collect();
        let specs = s.paths(&id);
        set(&mut s, &id, specs, Some(ids), false);
        assert_eq!((s.paths(&id).len(), steps(&s, &id)), (3, 0), "ungrouped: plain shapes");
    }
}

/// Repeat (happypaint v0.264.0): its copies are made again with every edit, in
/// the same undo step.
mod repeats {
    use super::*;
    use onepaint_vector::repeat::{RepeatOp, is_copy, run};
    use serde_json::json;

    fn grid() -> (Session, String) {
        let mut s = Session::new(400, 200, None);
        s.execute(Command::CreateVectorLayer { name: None }).unwrap();
        let id = s.active().to_string();
        s.execute(Command::AddPathObject { id: id.clone(), spec: Box::new(square(10.0, 10.0, 50.0, 50.0, false, true)) }).unwrap();
        let options = json!({"kind": "grid", "cols": 2, "rows": 1, "gapX": 60});
        let op: RepeatOp = serde_json::from_value(json!({"kind": "make", "indices": [0], "options": options})).unwrap();
        let r = run(None, &s.paths(&id), &op).unwrap();
        s.execute(Command::SetPathObjects { id: id.clone(), specs: r.paths, tree: Some(r.tree), live: false }).unwrap();
        (s, id)
    }

    fn copies(s: &Session, id: &str) -> usize {
        s.paths(id).iter().filter(|p| is_copy(p)).count()
    }

    #[test]
    fn copies_are_drawn_follow_a_drag_and_survive_a_save() {
        let (mut s, id) = grid();
        assert_eq!((copies(&s, &id), s.paths(&id).len()), (1, 2));
        assert!(px(&s, &id, 130, 30)[3] > 0.99, "the copy is drawn");
        let (base, n) = (s.paths(&id), s.history_len());
        for dy in [40.0, 100.0] {
            let mut specs = base.clone();
            specs[0] = affine(&base[0], &Affine { f: dy, ..Default::default() });
            s.execute(Command::SetPathObjects { id: id.clone(), specs, tree: None, live: true }).unwrap();
        }
        s.execute(Command::SealHistory).unwrap();
        assert_eq!(s.history_len(), n + 1);
        assert!(px(&s, &id, 130, 130)[3] > 0.99 && px(&s, &id, 130, 30)[3] == 0.0, "the copy went along");
        let mut t = Session::new(8, 8, None);
        t.open_happypaint(&s.save_happypaint().unwrap()).unwrap();
        assert_eq!(t.paths(&id), s.paths(&id));
        s.execute(Command::Undo).unwrap();
        assert_eq!(s.paths(&id), base);
    }

    #[test]
    fn a_shape_drawn_after_a_repeat_is_not_repeated() {
        let (mut s, id) = grid();
        s.execute(Command::AddPathObject { id: id.clone(), spec: Box::new(square(300.0, 10.0, 320.0, 30.0, false, true)) }).unwrap();
        assert_eq!((copies(&s, &id), s.paths(&id).len()), (1, 3));
    }
}

mod symmetry {
    use super::*;

    fn with(sym: Symmetry) -> Session {
        let mut s = Session::new(200, 100, None);
        s.execute(Command::SetSymmetry { symmetry: sym }).unwrap();
        s
    }

    fn corner(p: &PathSpec) -> [f64; 2] {
        let a = &p.subpaths[0].anchors[0];
        [(a.x * 1e6).round() / 1e6, (a.y * 1e6).round() / 1e6]
    }

    #[test]
    fn a_shape_gets_the_copies_of_each_mode() {
        let sq = || square(10.0, 20.0, 30.0, 40.0, false, true);
        let corners = |mode, angle| {
            let s = with(Symmetry { mode, radial_count: 4, angle, ..Default::default() });
            s.with_symmetry(sq()).iter().map(corner).collect::<Vec<_>>()
        };
        assert_eq!(corners(SymmetryMode::Off, 0.0), [[10.0, 20.0]]);
        assert_eq!(corners(SymmetryMode::Vertical, 0.0), [[10.0, 20.0], [190.0, 20.0]]);
        assert_eq!(corners(SymmetryMode::Horizontal, 0.0), [[10.0, 20.0], [10.0, 80.0]]);
        assert_eq!(corners(SymmetryMode::Both, 0.0), [[10.0, 20.0], [10.0, 80.0], [190.0, 20.0], [190.0, 80.0]]);
        // Tilted, a brush's first copy is turned; the drawn shape is not.
        for tilt in [0.0, 0.4] {
            assert_eq!(corners(SymmetryMode::Radial, tilt), [[10.0, 20.0], [130.0, -40.0], [190.0, 80.0], [70.0, 140.0]]);
        }
    }

    #[test]
    fn a_pen_path_and_its_copies_are_one_step() {
        let mut s = with(Symmetry { mode: SymmetryMode::Vertical, ..Default::default() });
        let (layers, n) = (s.doc().root.len(), s.history_len());
        let draw = |s: &mut Session, y: f64| s.execute(Command::DrawPath { spec: Box::new(square(10.0, y, 30.0, y + 20.0, false, true)) });
        draw(&mut s, 10.0).unwrap();
        let id = s.active().to_string();
        assert_eq!((s.doc().root.len(), s.paths(&id).len(), s.history_len()), (layers + 1, 2, n + 1));
        assert!(px(&s, &id, 20, 20)[3] > 0.99 && px(&s, &id, 180, 20)[3] > 0.99);
        // On a vector layer it joins the others.
        draw(&mut s, 60.0).unwrap();
        assert_eq!((s.doc().root.len(), s.paths(&id).len(), s.history_len()), (layers + 1, 4, n + 2));
        s.execute(Command::Undo).unwrap();
        assert_eq!(s.paths(&id).len(), 2);
        s.execute(Command::Undo).unwrap();
        assert_eq!(s.doc().root.len(), layers);
        // A layer limit counts the layer it would make.
        s.set_layer_limit(Some(layers));
        assert!(draw(&mut s, 10.0).is_err());
    }
}
