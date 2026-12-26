#![allow(clippy::unwrap_used)]
//! Comic panels in the session (spec 30): layout, split, reshape, style,
//! borders, clipping, undo and the `.happypaint` round trip.

use onepaint_color::Rgba;
use onepaint_doc::Node;
use onepaint_engine::*;
use onepaint_panel::{BORDER_LAYER, border_index, panel_of};

const W: u32 = 600;
const H: u32 = 400;

fn grid(s: &mut Session, rows: u32, cols: u32, gutter: f64, border: f64) {
    s.execute(Command::CreatePanelGrid { rows, cols, gutter, margin: 40.0, border }).unwrap();
}

fn px(s: &Session, x: i32, y: i32) -> [f32; 4] {
    let f = s.flatten();
    let i = ((y as u32 * W + x as u32) * 4) as usize;
    [f[i], f[i + 1], f[i + 2], f[i + 3]]
}

/// The page's shared border layer (pages made before happypaint v0.256.4).
fn border_layer(s: &Session) -> Option<&onepaint_doc::Layer> {
    s.doc().root.iter().filter_map(Node::as_layer).find(|l| l.name == BORDER_LAYER)
}

/// Panel `id`'s own border layer.
fn own_border<'a>(s: &'a Session, id: &str) -> Option<&'a onepaint_doc::Layer> {
    let g = s.doc().find(id)?.as_group()?;
    g.children[border_index(g)?].as_layer()
}

/// The widths of every border the panels draw, bottom to top.
fn border_sizes(s: &Session) -> Vec<f64> {
    let own = |id: &str| own_border(s, id).map(|l| s.paths(&l.id)).unwrap_or_default();
    s.panel_frames().iter().flat_map(|(id, _)| own(id)).map(|p| p.stroke.unwrap().size).collect()
}

/// `s`'s page as happypaint saved it before v0.256.4: one layer `name`,
/// below the panels, draws every frame.
fn shared_page(s: &Session, name: &str) -> onepaint_doc::Document {
    let mut doc = s.doc().clone();
    let mut shared: Option<onepaint_doc::Layer> = None;
    let mut subs = Vec::new();
    for g in doc.root.iter_mut().filter_map(|n| if let Node::Group(g) = n { Some(g) } else { None }) {
        let Some(i) = border_index(g) else { continue };
        let Node::Layer(mut l) = g.children.remove(i) else { continue };
        subs.append(l.extra["paths"][0]["subpaths"].as_array_mut().unwrap());
        for (k, t) in l.pixels.tiles().map(|(k, t)| (k, t.clone())).collect::<Vec<_>>() {
            if let Some(sh) = shared.as_mut() {
                // The frames don't overlap, so adding the tiles is the union.
                let sum: Vec<f32> = match sh.pixels.tile(k.0, k.1) {
                    Some(o) => o.to_f32().iter().zip(t.to_f32()).map(|(a, b)| a + b).collect(),
                    None => t.to_f32(),
                };
                sh.pixels.set_tile(k.0, k.1, Some(std::sync::Arc::new(onepaint_raster::Tile::from_f32(&sum))));
            }
        }
        shared.get_or_insert(l);
    }
    let mut l = shared.unwrap();
    l.name = name.into();
    l.extra.remove(onepaint_panel::PANEL_BORDER_KEY);
    l.extra["paths"][0]["subpaths"] = subs.into();
    let lowest = doc.root.iter().position(Node::is_group).unwrap();
    doc.root.insert(lowest, Node::Layer(l));
    doc
}

/// Paint a horizontal red bar across the whole page on the active layer.
fn paint_bar(s: &mut Session, y: f64) {
    s.execute(Command::SetColor { rgba: Rgba::new(1.0, 0.0, 0.0, 1.0) }).unwrap();
    s.execute(Command::SetBrushSize { size: 30.0 }).unwrap();
    s.stroke_begin(onepaint_stroke::StrokePoint::at(0.0, y, 1.0, 0.0));
    let pts: Vec<_> = (1..=60).map(|i| onepaint_stroke::StrokePoint::at(i as f64 * 10.0, y, 1.0, i as f64 * 8.0)).collect();
    s.stroke_extend(&pts);
    s.stroke_end();
}

#[test]
fn a_grid_makes_panel_groups_each_with_its_border_and_art() {
    let mut s = Session::new(W, H, None);
    grid(&mut s, 2, 2, 24.0, 4.0);
    let frames = s.panel_frames();
    assert_eq!(frames.len(), 4);
    let names: Vec<_> = s.doc().root.iter().filter(|n| n.is_group()).map(|n| n.name().to_string()).collect();
    assert_eq!(names, ["Panel 1", "Panel 2", "Panel 3", "Panel 4"]);
    // Each panel holds its Border under an empty Art layer (happypaint
    // v0.256.4), and the first Art is active.
    for (id, _) in &frames {
        let g = s.doc().find(id).unwrap().as_group().unwrap();
        assert_eq!(g.children.iter().map(Node::name).collect::<Vec<_>>(), ["Border", "Art"]);
        let b = own_border(&s, id).unwrap();
        assert!(b.locked, "derived from the frame, so the Move tool can't shift it");
        let paths = s.paths(&b.id);
        assert_eq!((paths.len(), paths[0].subpaths.len()), (1, 1));
        assert_eq!(paths[0].stroke.as_ref().unwrap().brush_id, "manga-millipen");
    }
    let first = s.doc().root.iter().find_map(Node::as_group).unwrap();
    assert_eq!(s.active(), first.children[1].id());
    assert!(border_layer(&s).is_none(), "no shared border layer");
    // One undo removes the whole layout.
    s.execute(Command::Undo).unwrap();
    assert!(s.panel_frames().is_empty());
}

#[test]
fn art_is_clipped_to_its_panel_and_the_border_sits_on_the_inset_ring() {
    let mut s = Session::new(W, H, None);
    // 1×2 on 600×400 with a 40 margin: cells 40..300 and 300..560, inset by 12.
    grid(&mut s, 1, 2, 24.0, 4.0);
    paint_bar(&mut s, 200.0);
    let inside = px(&s, 150, 200);
    assert!(inside[0] > 0.99 && inside[3] > 0.99, "art inside the frame: {inside:?}");
    assert_eq!(px(&s, 20, 200)[3], 0.0, "outside the page margin");
    // The gutter between the panels is 288..312; the art only lives in panel 1,
    // whose clip ends at 288, and the border ink is 4 px around it.
    assert_eq!(px(&s, 300, 200)[3], 0.0, "middle of the gutter");
    assert_eq!(px(&s, 400, 200)[3], 0.0, "panel 2 has no art");
    let ink = px(&s, 288, 100);
    assert!(ink[3] > 0.9 && ink[0] < 0.1, "black border on the clip edge: {ink:?}");
}

#[test]
fn splitting_keeps_the_art_and_adds_an_empty_panel_above() {
    let mut s = Session::new(W, H, None);
    grid(&mut s, 1, 1, 20.0, 4.0);
    let id = s.panel_frames()[0].0.clone();
    paint_bar(&mut s, 200.0);
    s.execute(Command::SplitPanel { id: id.clone(), a: [300.0, -10.0], b: [300.0, 500.0] }).unwrap();
    let frames = s.panel_frames();
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[0].0, id, "the original keeps its slot");
    let xs = |o: &[onepaint_panel::geometry::Pt]| o.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
    assert!((xs(&frames[0].1) - 300.0).abs() < 1e-9);
    let other = s.doc().find(&frames[1].0).unwrap().as_group().unwrap();
    assert_eq!(other.name, "Panel 2");
    assert_eq!(other.children.len(), 2);
    // The art still spans both halves, but now stops at the gutter.
    assert!(px(&s, 200, 200)[0] > 0.99);
    assert_eq!(px(&s, 300, 200)[3], 0.0);
    assert_eq!(px(&s, 400, 200)[0], 0.0, "panel 2 shows no art");
    let right = |s: &Session, id: &str| {
        let p = s.paths(&own_border(s, id).unwrap().id);
        p[0].subpaths[0].anchors.iter().map(|a| a.x).fold(0.0, f64::max)
    };
    assert_eq!(right(&s, &id), 290.0, "the border follows the split");
    s.execute(Command::Undo).unwrap();
    assert_eq!(s.panel_frames().len(), 1);
    assert_eq!(right(&s, &id), 550.0, "undo brings back the whole frame");
}

#[test]
fn a_cut_that_misses_or_a_tap_is_rejected() {
    let mut s = Session::new(W, H, None);
    grid(&mut s, 1, 1, 20.0, 4.0);
    let id = s.panel_frames()[0].0.clone();
    let n = s.history_len();
    assert!(s.execute(Command::SplitPanel { id, a: [590.0, 0.0], b: [590.0, 10.0] }).is_err());
    assert!(s.execute(Command::CreatePanel { a: [10.0, 10.0], b: [11.0, 11.0], gutter: 24.0, border: 4.0 }).is_err());
    assert_eq!(s.history_len(), n);
}

#[test]
fn creating_a_panel_from_a_drag() {
    let mut s = Session::new(W, H, None);
    s.execute(Command::CreatePanel { a: [300.0, 300.0], b: [100.0, 50.0], gutter: 24.0, border: 4.0 }).unwrap();
    let (id, outline) = s.panel_frames().remove(0);
    assert_eq!(outline[0], onepaint_panel::geometry::Pt::new(100.0, 50.0));
    assert_eq!(s.panel_at([150.0, 100.0]), Some(id));
    assert_eq!(s.panel_at([500.0, 100.0]), None);
    let g = s.doc().root.iter().find_map(Node::as_group).unwrap();
    assert_eq!(s.active(), g.children[1].id(), "ready to draw in");
}

#[test]
fn outline_drags_coalesce_into_one_undo_step() {
    let mut s = Session::new(W, H, None);
    grid(&mut s, 1, 1, 0.0, 4.0);
    let (id, before) = s.panel_frames().remove(0);
    let n = s.history_len();
    for dx in [10.0, 20.0, 30.0] {
        let moved: Vec<[f64; 2]> = before.iter().map(|p| [p.x + dx, p.y]).collect();
        s.execute(Command::SetPanelOutline { id: id.clone(), outline: moved }).unwrap();
    }
    s.execute(Command::SealHistory).unwrap();
    assert_eq!(s.history_len(), n + 1);
    assert_eq!(s.panel_frames()[0].1[0].x, before[0].x + 30.0);
    // Degenerate outlines are ignored rather than collapsing the frame.
    s.execute(Command::SetPanelOutline { id: id.clone(), outline: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]] }).unwrap();
    assert_eq!(s.panel_frames()[0].1[0].x, before[0].x + 30.0);
    s.execute(Command::Undo).unwrap();
    assert_eq!(s.panel_frames()[0].1, before);
}

#[test]
fn style_edits_apply_to_every_panel_and_a_zero_border_draws_nothing() {
    let mut s = Session::new(W, H, None);
    grid(&mut s, 2, 2, 24.0, 4.0);
    s.execute(Command::SetPanelStyle { id: None, gutter: Some(40.0), border: None }).unwrap();
    s.execute(Command::SetPanelStyle { id: None, gutter: Some(48.0), border: Some(6.0) }).unwrap();
    s.execute(Command::SealHistory).unwrap();
    for (id, _) in s.panel_frames() {
        let p = s.panel(&id).unwrap();
        assert_eq!((p.gutter, p.border), (Some(48.0), Some(6.0)));
    }
    assert_eq!(border_sizes(&s), [6.0; 4]);
    s.execute(Command::SetPanelStyle { id: None, gutter: None, border: Some(0.0) }).unwrap();
    assert!(border_sizes(&s).is_empty(), "a zero border draws nothing");
    s.execute(Command::Undo).unwrap();
    assert_eq!(border_sizes(&s), [6.0; 4]);
    s.execute(Command::Undo).unwrap();
    let id = s.panel_frames()[0].0.clone();
    assert_eq!(s.panel(&id).unwrap().gutter, Some(24.0), "the coalesced drag undoes in one step");
}

#[test]
fn each_panel_draws_its_own_border_width() {
    let mut s = Session::new(W, H, None);
    grid(&mut s, 1, 2, 24.0, 4.0);
    let id = s.panel_frames()[1].0.clone();
    s.execute(Command::SetPanelStyle { id: Some(id), gutter: None, border: Some(9.0) }).unwrap();
    assert_eq!(border_sizes(&s), [4.0, 9.0]);
}

#[test]
fn turning_a_border_on_gives_the_panel_a_border_layer() {
    let mut s = Session::new(W, H, None);
    grid(&mut s, 1, 1, 24.0, 0.0);
    let id = s.panel_frames()[0].0.clone();
    assert!(own_border(&s, &id).is_none());
    s.execute(Command::SetPanelStyle { id: Some(id.clone()), gutter: None, border: Some(5.0) }).unwrap();
    assert_eq!(border_sizes(&s), [5.0]);
    s.execute(Command::Undo).unwrap();
    assert!(own_border(&s, &id).is_none());
}

#[test]
fn panels_round_trip_through_happypaint() {
    let mut s = Session::new(W, H, Some(Rgba::WHITE));
    grid(&mut s, 3, 2, 24.0, 4.0);
    let id = s.panel_frames()[2].0.clone();
    s.execute(Command::SplitPanel { id, a: [0.0, 0.0], b: [600.0, 400.0] }).unwrap();
    let before: Vec<_> = s.panel_frames().into_iter().map(|(id, _)| s.panel(&id).unwrap()).collect();
    let bytes = s.save_happypaint().unwrap();
    let mut t = Session::new(10, 10, None);
    t.open_happypaint(&bytes).unwrap();
    let after: Vec<_> = t.panel_frames().into_iter().map(|(id, _)| t.panel(&id).unwrap()).collect();
    assert_eq!(before, after);
    assert_eq!(border_sizes(&t), [4.0; 7]);
    let (a, b) = (s.flatten(), t.flatten());
    assert!(a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1.0 / 255.0), "the page looks the same");
}

#[test]
fn a_panel_that_is_also_an_animation_track_keeps_both() {
    let mut doc = onepaint_doc::Document::new(W, H, None);
    let mut g = onepaint_doc::Group::new("Panel 1");
    g.extra.insert("animTrack".into(), serde_json::json!(true));
    onepaint_panel::set_panel(
        &mut g,
        Some(onepaint_panel::PanelSpec::new(onepaint_panel::geometry::rect_outline([10.0, 10.0].into(), [200.0, 100.0].into()), 24.0, 4.0)),
    );
    g.children.push(Node::Layer(onepaint_doc::Layer::new("Art")));
    doc.root.push(Node::Group(g));
    let mut s = Session::from_document(doc);
    let bytes = s.save_happypaint().unwrap();
    let back = onepaint_formats::read_happypaint(&bytes).unwrap();
    let g = back.root.iter().find_map(Node::as_group).unwrap();
    assert!(panel_of(g).is_some());
    assert_eq!(g.extra.get("animTrack"), Some(&serde_json::json!(true)));
}

#[test]
fn a_document_with_no_panels_writes_no_panel_key() {
    let mut s = Session::new(64, 64, None);
    s.execute(Command::AddGroup).unwrap();
    let bytes = s.save_happypaint().unwrap();
    // Generation 12: a 20-byte header, the manifest length at 12..16.
    let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let manifest = onepaint_formats::inflate_raw(&bytes[20..20 + len]).unwrap();
    let text = String::from_utf8(manifest).unwrap();
    assert!(text.contains("\"nodes\""), "the scan is not vacuous");
    assert!(!text.contains("\"panel\""));
}

#[test]
fn deleting_a_panel_takes_only_its_border() {
    let mut s = Session::new(W, H, None);
    grid(&mut s, 1, 2, 24.0, 4.0);
    let (panel, _) = s.panel_frames().remove(0);
    s.execute(Command::DeleteLayer { id: panel }).unwrap();
    assert_eq!(border_sizes(&s).len(), 1);
    s.execute(Command::Undo).unwrap();
    assert_eq!(border_sizes(&s).len(), 2);
    // A new panel's number is one past the highest, not the count.
    let (panel, _) = s.panel_frames().remove(0);
    s.execute(Command::DeleteLayer { id: panel }).unwrap();
    let id = s.panel_frames()[0].0.clone();
    s.execute(Command::SplitPanel { id, a: [430.0, 0.0], b: [430.0, 400.0] }).unwrap();
    assert_eq!(s.doc().root.iter().filter(|n| n.is_group()).map(Node::name).collect::<Vec<_>>(), ["Panel 2", "Panel 3"]);
}

#[test]
fn a_panel_inside_a_group_keeps_its_frame_and_splits_there() {
    let mut s = Session::new(W, H, None);
    grid(&mut s, 1, 2, 24.0, 4.0);
    let id = s.panel_frames()[0].0.clone();
    s.execute(Command::GroupLayer { id: id.clone() }).unwrap();
    assert_eq!(s.panel_frames().len(), 2, "grouping doesn't hide it from the Panel tool");
    s.execute(Command::SplitPanel { id: id.clone(), a: [170.0, 0.0], b: [170.0, 400.0] }).unwrap();
    assert_eq!((s.panel_frames().len(), border_sizes(&s).len()), (3, 3));
    let parent = s.doc().parent_of(&id).flatten().unwrap();
    assert_eq!(s.doc().find(&parent).unwrap().as_group().unwrap().children.len(), 2, "both halves in the group");
}

#[test]
fn moving_a_panel_carries_its_frame_border_and_art() {
    let shift = |s: &mut Session, ids: Vec<String>| {
        s.execute(Command::BeginTransform { ids }).unwrap();
        s.execute(Command::SetTransform { matrix: transform::Affine::translate(10.0, 20.0) }).unwrap();
    };
    let mut s = Session::new(W, H, None);
    grid(&mut s, 1, 2, 24.0, 4.0);
    paint_bar(&mut s, 200.0);
    let frames = s.panel_frames();
    let id = frames[0].0.clone();
    let before = s.flatten();
    shift(&mut s, vec![id.clone()]);
    assert_eq!(s.panel_frames()[0].1[0].x, frames[0].1[0].x + 10.0, "the frame follows live");
    // Cancel puts all of it back.
    s.execute(Command::CancelTransform).unwrap();
    assert_eq!(s.panel_frames(), frames);
    assert_eq!(s.flatten(), before);
    let n = s.history_len();
    shift(&mut s, vec![id.clone()]);
    s.execute(Command::CommitTransform).unwrap();
    assert_eq!(s.history_len(), n + 1, "one undo step");
    assert_eq!(s.panel_frames()[1], frames[1], "the other panel stays");
    assert!(px(&s, 150, 220)[0] > 0.99, "the art moved");
    assert_eq!(px(&s, 150, 190)[3], 0.0, "and left where it was");
    let ink = px(&s, 298, 120);
    assert!(ink[3] > 0.9 && ink[0] < 0.1, "the border moved: {ink:?}");
    let moved = s.flatten();
    s.execute(Command::Undo).unwrap();
    assert_eq!(s.panel_frames(), frames);
    assert_eq!(s.flatten(), before);
    s.execute(Command::Redo).unwrap();
    assert_eq!(s.flatten(), moved);
    s.execute(Command::Undo).unwrap();
    // The Border alone moves the frame and leaves the art.
    let border = own_border(&s, &id).unwrap().id.clone();
    let art = s.active().to_string();
    let pixels = s.doc().layer(&art).unwrap().pixels.content_bounds();
    shift(&mut s, vec![border]);
    s.execute(Command::CommitTransform).unwrap();
    assert_eq!(s.panel_frames()[0].1[0].y, frames[0].1[0].y + 20.0);
    assert_eq!(s.doc().layer(&art).unwrap().pixels.content_bounds(), pixels);
}

#[test]
fn art_above_the_panels_covers_the_frames() {
    // happypaint v0.253.4 (manga-borders-2026-12-21): the frames sit under
    // the panels, so a layer added on top of them is not crossed by a frame.
    let mut s = Session::new(W, H, None);
    grid(&mut s, 1, 2, 24.0, 4.0);
    let mut doc = s.doc().clone();
    let art = onepaint_doc::Layer::new("Character");
    let art_id = art.id.clone();
    doc.root.push(Node::Layer(art));
    let mut s = Session::from_document(doc);
    s.execute(Command::SetActiveLayer { id: art_id }).unwrap();
    paint_bar(&mut s, 100.0);
    let over = px(&s, 288, 100);
    assert!(over[0] > 0.99 && over[3] > 0.99, "red art over the border ring: {over:?}");
    // A panel edit redraws its border in place; it stays under the art.
    let id = s.panel_frames()[1].0.clone();
    s.execute(Command::SetPanelStyle { id: Some(id), gutter: None, border: Some(6.0) }).unwrap();
    assert!(px(&s, 288, 100)[0] > 0.99);
}

#[test]
fn a_shared_border_page_converts_when_it_looks_the_same() {
    let mut s = Session::new(W, H, None);
    grid(&mut s, 2, 2, 24.0, 4.0);
    paint_bar(&mut s, 100.0);
    // Grid pages saved before happypaint v0.253.4 called the layer "Path".
    for name in [BORDER_LAYER, "Path"] {
        let t = Session::from_document(shared_page(&s, name));
        assert!(!t.doc().root.iter().any(|n| n.name() == name), "{name}: the shared layer is gone");
        assert_eq!(border_sizes(&t), [4.0; 4]);
        let (a, b) = (s.flatten(), t.flatten());
        assert!(a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 2.0 / 255.0), "{name}: the page looks the same");
    }
}

#[test]
fn a_page_that_would_change_keeps_the_shared_borders() {
    let mut s = Session::new(W, H, None);
    grid(&mut s, 1, 2, 24.0, 4.0);
    // A layer between the panels covers the frames below it.
    let mut doc = shared_page(&s, "Path");
    let first = doc.root.iter().position(Node::is_group).unwrap();
    doc.root.insert(first + 1, Node::Layer(onepaint_doc::Layer::new("Between")));
    let mut t = Session::from_document(doc);
    let b = border_layer(&t).expect("adopted, not converted");
    assert!(b.locked);
    let id = b.id.clone();
    // Edits redraw it, and a new panel's frame goes there too.
    let panel = t.panel_frames()[0].0.clone();
    t.execute(Command::SplitPanel { id: panel, a: [170.0, 0.0], b: [170.0, 400.0] }).unwrap();
    assert_eq!(t.paths(&id)[0].subpaths.len(), 3);
    assert!(t.panel_frames().iter().all(|(p, _)| own_border(&t, p).is_none()));
    // Frames whose ink reaches into another panel stack differently.
    let mut o = Session::new(W, H, None);
    o.execute(Command::CreatePanel { a: [50.0, 50.0], b: [300.0, 300.0], gutter: 0.0, border: 4.0 }).unwrap();
    o.execute(Command::CreatePanel { a: [200.0, 100.0], b: [500.0, 350.0], gutter: 0.0, border: 4.0 }).unwrap();
    assert!(border_layer(&Session::from_document(shared_page(&o, BORDER_LAYER))).is_some());
}

#[test]
fn a_path_layer_that_is_not_the_frames_is_left_alone() {
    let mut s = Session::new(W, H, None);
    grid(&mut s, 2, 2, 24.0, 4.0);
    let mut doc = shared_page(&s, "Path");
    for n in doc.root.iter_mut() {
        if let Node::Layer(l) = n
            && let Some(paths) = l.extra.get_mut("paths")
        {
            let x = &mut paths[0]["subpaths"][0]["anchors"][0]["x"];
            *x = (x.as_f64().unwrap() + 5.0).into();
        }
    }
    let u = Session::from_document(doc);
    assert!(border_layer(&u).is_none());
    assert_eq!(u.doc().root.iter().filter(|n| n.name() == "Path").count(), 1);
}
