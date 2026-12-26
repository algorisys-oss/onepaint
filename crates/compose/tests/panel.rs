#![allow(clippy::unwrap_used)]
//! Panel groups clip their composite to the frame (spec 30, compositor.ts:1540-1548).

use onepaint_compose::*;
use onepaint_doc::*;
use onepaint_panel::geometry::{Pt, rect_outline};
use onepaint_panel::{PanelSpec, set_panel};
use onepaint_raster::{Rect, Surface};

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

fn fill(s: &mut Surface, r: Rect, p: [f32; 4]) {
    for y in r.y..r.bottom() {
        for x in r.x..r.right() {
            s.set(x, y, p);
        }
    }
}

fn panel_group(a: Pt, b: Pt, gutter: f64, art: [f32; 4]) -> Group {
    let mut g = Group::new("Panel");
    set_panel(&mut g, Some(PanelSpec::new(rect_outline(a, b), gutter, 0.0)));
    let mut l = Layer::new("Art");
    fill(&mut l.pixels, Rect::new(0, 0, 600, 300), art);
    g.children.push(Node::Layer(l));
    g
}

fn doc(nodes: Vec<Node>) -> Document {
    let mut d = Document::new(600, 300, None);
    d.root = nodes;
    d
}

#[test]
fn a_panel_group_is_clipped_to_its_inset_frame() {
    // Art covers the whole page; the frame is 100..500 × 50..250 with a 20 px gutter.
    let g = panel_group(Pt::new(100.0, 50.0), Pt::new(500.0, 250.0), 20.0, RED);
    let d = doc(vec![Node::Group(g)]);
    assert_eq!(composite_px(&d, 300, 150), RED);
    assert_eq!(composite_px(&d, 50, 150), [0.0; 4], "outside the frame");
    assert_eq!(composite_px(&d, 105, 150), [0.0; 4], "in the half gutter");
    assert_eq!(composite_px(&d, 115, 150), RED, "past the half gutter");
    // The tile past x = 512 is entirely outside: the fast path skips it.
    assert_eq!(composite_px(&d, 550, 150), [0.0; 4]);
}

#[test]
fn the_edge_is_antialiased() {
    let g = panel_group(Pt::new(100.5, 50.0), Pt::new(500.0, 250.0), 0.0, RED);
    let d = doc(vec![Node::Group(g)]);
    let edge = composite_px(&d, 100, 150);
    assert!((edge[3] - 128.0 / 255.0).abs() < 1e-3, "{edge:?}");
}

#[test]
fn riders_go_on_top_of_the_clipped_group() {
    // A layer clipped to the panel group rides the framed composite.
    let g = panel_group(Pt::new(100.0, 50.0), Pt::new(500.0, 250.0), 0.0, RED);
    let mut rider = Layer::new("tone");
    fill(&mut rider.pixels, Rect::new(0, 0, 600, 300), GREEN);
    rider.clipped = true;
    let d = doc(vec![Node::Group(g), Node::Layer(rider)]);
    assert_eq!(composite_px(&d, 300, 150), GREEN);
    assert_eq!(composite_px(&d, 50, 150), [0.0; 4]);
}

#[test]
fn a_plain_group_is_not_clipped() {
    let mut g = panel_group(Pt::new(100.0, 50.0), Pt::new(500.0, 250.0), 0.0, RED);
    set_panel(&mut g, None);
    let d = doc(vec![Node::Group(g)]);
    assert_eq!(composite_px(&d, 50, 150), RED);
}

#[test]
fn a_panel_with_no_interior_does_not_clip() {
    let g = panel_group(Pt::new(100.0, 50.0), Pt::new(500.0, 70.0), 80.0, RED);
    let d = doc(vec![Node::Group(g)]);
    assert_eq!(composite_px(&d, 50, 150), RED);
}

#[test]
fn nested_panel_groups_clip_too() {
    let inner = panel_group(Pt::new(100.0, 50.0), Pt::new(500.0, 250.0), 0.0, RED);
    let mut outer = Group::new("Page");
    outer.children.push(Node::Group(inner));
    let d = doc(vec![Node::Group(outer)]);
    assert_eq!(composite_px(&d, 50, 150), [0.0; 4]);
    assert_eq!(composite_px(&d, 300, 150), RED);
}

/// A page with a slanted panel, a nested one, a rider and random art (spec 44).
fn panel_page(seed: u64) -> Document {
    use onepaint_compose::testdocs::random_doc;
    let mut art = random_doc(seed, 600, 300, false);
    let mut g = Group::new("Panel");
    let outline = vec![Pt::new(40.5, 30.0), Pt::new(560.0, 12.25), Pt::new(530.0, 280.0), Pt::new(60.0, 270.5)];
    set_panel(&mut g, Some(PanelSpec::new(outline, 12.0, 0.0)));
    let mut inner = panel_group(Pt::new(300.0, 100.0), Pt::new(450.5, 230.0), 6.0, GREEN);
    inner.opacity = 0.7;
    g.children = std::mem::take(&mut art.root);
    g.children.push(Node::Group(inner));
    let mut rider = Layer::new("tone");
    fill(&mut rider.pixels, Rect::new(0, 0, 600, 300), [0.1, 0.2, 0.3, 0.5]);
    rider.clipped = true;
    doc(vec![Node::Group(g), Node::Layer(rider)])
}

#[test]
fn partial_panel_clips_plan_and_match_the_tree_compositor() {
    use onepaint_compose::program::{Op, PlanCache, plan_tile, plan_tiles_cached, run};
    for seed in 0..12 {
        let d = panel_page(seed);
        let keys: Vec<_> = d.bounds().tiles().collect();
        for &(tx, ty) in &keys {
            let prog = plan_tile(&d, tx, ty, None).unwrap();
            assert_eq!(run(&prog), composite_tile(&d, tx, ty, None), "seed {seed} tile {tx},{ty}");
        }
        assert!(keys.iter().any(|&(tx, ty)| plan_tile(&d, tx, ty, None).unwrap().ops.iter().any(|op| matches!(op, Op::Coverage(_)))));
        // With a cache, the next plan reuses the coverage tiles themselves.
        let cache = PlanCache::default();
        let tiles = |progs: &[onepaint_compose::program::TileProgram]| -> Vec<usize> {
            progs
                .iter()
                .flat_map(|p| p.ops.iter())
                .filter_map(|op| match op {
                    Op::Coverage(c) => Some(std::sync::Arc::as_ptr(&c.tile) as usize),
                    _ => None,
                })
                .collect()
        };
        let (a, cpu) = plan_tiles_cached(&d, &keys, None, None, Some(&cache));
        assert!(cpu.is_empty());
        let (b, _) = plan_tiles_cached(&d, &keys, None, None, Some(&cache));
        assert!(!cache.is_empty());
        assert_eq!(tiles(&a), tiles(&b));
        for (p, q) in a.iter().zip(&b) {
            assert_eq!(run(p), run(q));
        }
    }
}

/// A panel with its own border (happypaint v0.256.4): a black bar across the
/// frame line at x = 100, flagged `panelBorder`, below half-covering red art.
fn bordered(at_top: bool) -> Group {
    let mut g = panel_group(Pt::new(100.0, 50.0), Pt::new(500.0, 250.0), 0.0, [0.6, 0.0, 0.0, 0.6]);
    let mut b = Layer::new("Border");
    fill(&mut b.pixels, Rect::new(96, 50, 8, 200), [0.0, 0.0, 0.0, 1.0]);
    b.extra.insert(onepaint_panel::PANEL_BORDER_KEY.into(), true.into());
    b.locked = true;
    let i = if at_top { 1 } else { 0 };
    g.children.insert(i, Node::Layer(b));
    g
}

#[test]
fn a_panels_own_border_is_under_the_art_and_outside_the_clip() {
    for at_top in [false, true] {
        let d = doc(vec![Node::Group(bordered(at_top))]);
        assert_eq!(composite_px(&d, 97, 150), [0.0, 0.0, 0.0, 1.0], "the outer half is not cut away");
        let inner = composite_px(&d, 102, 150);
        // The worked pixel in happypaint's docs/graphics/01: red over the line.
        assert!((inner[0] - 0.6).abs() < 1e-3 && (inner[3] - 1.0).abs() < 1e-3, "{inner:?}");
        assert_eq!(composite_px(&d, 90, 150), [0.0; 4]);
        assert!((composite_px(&d, 300, 150)[3] - 0.6).abs() < 1e-3, "art alone inside");
    }
}

#[test]
fn a_border_shows_where_the_frame_leaves_nothing() {
    // The line reaches a tile the frame does not touch.
    let mut g = panel_group(Pt::new(256.0, 0.0), Pt::new(500.0, 250.0), 0.0, RED);
    let mut b = Layer::new("Border");
    fill(&mut b.pixels, Rect::new(250, 0, 12, 250), GREEN);
    b.extra.insert(onepaint_panel::PANEL_BORDER_KEY.into(), true.into());
    g.children.insert(0, Node::Layer(b));
    let mut d = doc(vec![Node::Group(g)]);
    assert_eq!(composite_px(&d, 252, 100), GREEN);
    if let Node::Group(g) = &mut d.root[0] {
        g.children[0].set_visible(false);
    }
    assert_eq!(composite_px(&d, 252, 100), [0.0; 4], "a hidden border draws nothing");
}
