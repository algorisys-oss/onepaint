//! A layer edit redraws only the tiles it can change, and all of those.
#![allow(clippy::unwrap_used)]
use onepaint_color::Rgba;
use onepaint_compose::testdocs::{Rng, random_doc, styled_docs, with_adjustments, with_spatial_n};
use onepaint_doc::styles::{EffectKind, LayerStyles, default_effect};
use onepaint_doc::{BlendMode, Document, Group, Layer, Node};
use onepaint_engine::*;
use onepaint_raster::{TILE, Tile};
use std::collections::BTreeMap;

type Shown = BTreeMap<(i32, i32), Vec<f32>>;

fn draw(s: &Session, keys: &[(i32, i32)]) -> Shown {
    s.composite(keys).into_iter().map(|(k, t): (_, Tile)| (k, t.to_f32())).collect()
}

fn page(s: &Session) -> Vec<(i32, i32)> {
    s.doc().bounds().tiles().collect()
}

/// Run `c`, redraw what the session calls dirty, and check that the screen is
/// then what a full redraw gives. Returns how many tiles were redrawn.
fn check(s: &mut Session, shown: &mut Shown, c: Command, what: &str) -> usize {
    let label = format!("{what}: {c:?}");
    let _ = s.execute(c);
    let dirty = s.take_dirty_tiles();
    shown.extend(draw(s, &dirty));
    // What was just redrawn is right by definition; the rest must still be.
    let kept: Vec<_> = page(s).into_iter().filter(|k| !dirty.contains(k)).collect();
    let want = draw(s, &kept);
    for (k, t) in &want {
        assert!(shown[k] == *t, "{label}: tile {k:?} is stale");
    }
    dirty.len()
}

fn props(id: &str, p: LayerProps) -> Command {
    Command::SetLayerProps { id: id.into(), props: p }
}

fn all_ids(nodes: &[Node]) -> Vec<String> {
    nodes
        .iter()
        .flat_map(|n| {
            let mut v = vec![n.id().to_string()];
            if let Node::Group(g) = n {
                v.extend(all_ids(&g.children));
            }
            v
        })
        .collect()
}

fn random_edit(r: &mut Rng, s: &Session) -> Command {
    let ids = all_ids(&s.doc().root);
    let id = ids[r.below(ids.len() as u32) as usize].clone();
    let glow = |k| LayerStyles { fill_opacity: 1.0, effects: vec![default_effect(k)] }.to_json();
    match r.below(12) {
        0 => props(&id, LayerProps { opacity: Some(r.f()), ..Default::default() }),
        1 => props(&id, LayerProps { visible: Some(r.chance(0.5)), ..Default::default() }),
        2 => props(&id, LayerProps { clipped: Some(r.chance(0.5)), ..Default::default() }),
        3 => {
            let m = [BlendMode::Normal, BlendMode::Multiply, BlendMode::Screen, BlendMode::PassThrough][r.below(4) as usize];
            props(&id, LayerProps { blend_mode: Some(m), ..Default::default() })
        }
        4 => props(&id, LayerProps { name: Some("n".into()), locked: Some(r.chance(0.5)), ..Default::default() }),
        5 => props(&id, LayerProps { styles: Some(Some(glow(EffectKind::OuterGlow))), ..Default::default() }),
        6 => props(&id, LayerProps { styles: Some(None), ..Default::default() }),
        7 => Command::DuplicateLayer { id },
        8 => Command::DeleteLayer { id },
        9 => Command::MoveLayer { id, parent: None, index: r.below(s.doc().root.len() as u32) as usize },
        10 => Command::Undo,
        _ => Command::Redo,
    }
}

fn fuzz(name: &str, seeds: std::ops::Range<u64>, make: impl Fn(u64) -> Document) {
    let mut part = 0;
    for seed in seeds {
        let mut s = Session::from_document(make(seed));
        s.take_dirty_tiles();
        let mut shown = draw(&s, &page(&s));
        let mut r = Rng::new(seed ^ 0xda3a);
        for i in 0..14 {
            let c = random_edit(&mut r, &s);
            let n = check(&mut s, &mut shown, c, &format!("{name} seed {seed} step {i}"));
            part += usize::from(n < page(&s).len());
        }
    }
    assert!(part > 0, "{name}: some edits redraw less than the page");
}

#[test]
fn random_edits_leave_no_stale_tile() {
    fuzz("plain", 0..8, |seed| random_doc(seed, 700, 520, false));
}

#[test]
fn random_edits_under_adjustments_leave_no_stale_tile() {
    fuzz("adjusted", 0..4, |seed| with_adjustments(random_doc(seed, 520, 520, false), seed));
}

#[test]
fn random_edits_under_blurs_leave_no_stale_tile() {
    fuzz("blurred", 0..4, |seed| with_spatial_n(random_doc(seed, 520, 520, false), seed, 2));
}

#[test]
fn random_edits_of_styled_layers_leave_no_stale_tile() {
    let docs = styled_docs();
    fuzz("styled", 0..docs.len() as u64, |seed| docs[seed as usize].clone());
}

/// 4 × 4 tiles, white, and one layer painted on tile (1, 1) only.
fn small_layer() -> (Session, String) {
    let mut d = Document::new(4 * TILE as u32, 4 * TILE as u32, Some(Rgba::WHITE));
    let mut l = Layer::new("small");
    for y in 0..40 {
        for x in 0..40 {
            l.pixels.set(TILE + 100 + x, TILE + 100 + y, [0.5, 0.0, 0.0, 1.0]);
        }
    }
    let id = l.id.clone();
    d.root.push(Node::Layer(l));
    let mut s = Session::from_document(d);
    s.take_dirty_tiles();
    (s, id)
}

fn dirty_after(s: &mut Session, c: Command) -> Vec<(i32, i32)> {
    s.execute(c).unwrap();
    s.take_dirty_tiles()
}

#[test]
fn a_small_layers_edits_redraw_its_tiles_only() {
    let (mut s, id) = small_layer();
    let own = vec![(1, 1)];
    assert_eq!(dirty_after(&mut s, props(&id, LayerProps { opacity: Some(0.5), ..Default::default() })), own);
    assert_eq!(dirty_after(&mut s, Command::Undo), own);
    assert_eq!(dirty_after(&mut s, props(&id, LayerProps { visible: Some(false), ..Default::default() })), own);
    // Hidden, its opacity shows nowhere.
    assert!(dirty_after(&mut s, props(&id, LayerProps { opacity: Some(0.2), ..Default::default() })).is_empty());
}

#[test]
fn names_and_locks_redraw_nothing() {
    let (mut s, id) = small_layer();
    for p in [
        LayerProps { name: Some("other".into()), ..Default::default() },
        LayerProps { locked: Some(true), ..Default::default() },
        LayerProps { alpha_lock: Some(true), ..Default::default() },
    ] {
        assert!(dirty_after(&mut s, props(&id, p)).is_empty());
    }
}

#[test]
fn a_style_redraws_as_far_as_it_reaches() {
    let (mut s, id) = small_layer();
    let mut e = default_effect(EffectKind::OuterGlow);
    e.size = 120.0;
    let st = LayerStyles { fill_opacity: 1.0, effects: vec![e] }.to_json();
    let grown = dirty_after(&mut s, props(&id, LayerProps { styles: Some(Some(st)), ..Default::default() }));
    assert_eq!(grown.len(), 9, "{grown:?}");
    // Taking it off redraws where it was.
    assert_eq!(dirty_after(&mut s, props(&id, LayerProps { styles: Some(None), ..Default::default() })), grown);
}

#[test]
fn a_change_under_a_blur_spreads_as_far_as_the_blur() {
    let (mut s, id) = small_layer();
    let mut blur = Layer::new("blur");
    let params = serde_json::from_value(serde_json::json!({ "radius": 20 })).unwrap();
    blur.adjustment = Some(Box::new(onepaint_doc::Adjustment { kind: "gaussian-blur".into(), params }));
    let mut d = s.doc().clone();
    d.root.push(Node::Layer(blur));
    s = Session::from_document(d);
    s.take_dirty_tiles();
    assert_eq!(dirty_after(&mut s, props(&id, LayerProps { opacity: Some(0.5), ..Default::default() })).len(), 9);
}

#[test]
fn a_group_redraws_what_its_children_cover() {
    let (s, id) = small_layer();
    let mut d = s.doc().clone();
    let small = d.root.pop().unwrap();
    let mut g = Group::new("g");
    g.blend_mode = BlendMode::PassThrough;
    g.children = vec![small];
    let gid = g.id.clone();
    d.root.push(Node::Group(g));
    let mut s = Session::from_document(d);
    s.take_dirty_tiles();
    assert_eq!(dirty_after(&mut s, props(&gid, LayerProps { opacity: Some(0.5), ..Default::default() })), [(1, 1)]);
    assert_eq!(dirty_after(&mut s, props(&id, LayerProps { opacity: Some(0.5), ..Default::default() })), [(1, 1)]);
}
