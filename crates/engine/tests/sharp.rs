//! Sharp zoom (spec 66 V8): zoomed in, the visible region is composited at
//! screen resolution with vector layers redrawn at that scale.

use onepaint_color::Rgba;
use onepaint_engine::{Command, Session};
use onepaint_stroke::bezier::{PathFill, PathSpec};
use onepaint_stroke::shape::{Shape, shape_to_subpath};

fn session_with_square() -> Session {
    let mut s = Session::new(200, 100, Some(Rgba::WHITE));
    s.execute(Command::CreateVectorLayer { name: None }).expect("vector layer");
    let v = s.active().to_string();
    let square = PathSpec {
        subpaths: vec![shape_to_subpath(&Shape::Rect { cx: 100.3, cy: 50.0, hw: 50.0, hh: 25.0, rot: 0.0 })],
        fill: Some(PathFill { color: [0.0, 0.0, 0.0], opacity: 1.0, ..Default::default() }),
        ..Default::default()
    };
    s.execute(Command::SetPathObjects { id: v, specs: vec![square], tree: None, live: false }).expect("shapes");
    s
}

/// Pixels across row `y` of `px` (width `w`) between `x0` and `x1` that are
/// neither the paper nor the ink.
fn soft(px: &[f32], w: usize, y: usize, x0: usize, x1: usize) -> usize {
    (x0..x1).filter(|&x| (0.02..0.98).contains(&px[(y * w + x) * 4])).count()
}

#[test]
fn a_zoomed_vector_edge_is_redrawn_sharp() {
    let s = session_with_square();
    assert!(s.sharp_job([0.0, 0.0, 200.0, 100.0], 1.0, u64::MAX).is_none(), "not zoomed in");
    let job = s.sharp_job([0.0, 0.0, 200.0, 100.0], 8.0, u64::MAX).expect("a stage");
    let st = job.run();
    assert_eq!((st.width, st.height), (1600, 800));
    let w = st.width as usize;
    // The left edge sits at x = 50.3 doc px: 402.4 stage px.
    assert!(st.pixels[(400 * w + 398) * 4] > 0.98, "paper left of the edge");
    assert!(st.pixels[(400 * w + 406) * 4] < 0.02, "ink right of it");
    // One stage pixel of anti-aliasing, where enlarging the document pixels
    // would smear the edge over about eight.
    assert!(soft(&st.pixels, w, 400, 380, 420) <= 1, "{}", soft(&st.pixels, w, 400, 380, 420));
    // The paper below (the backdrop) is enlarged as it was.
    assert!((st.pixels[(10 * w + 10) * 4 + 3] - 1.0).abs() < 1e-3);
}

#[test]
fn a_region_too_big_or_unenlargeable_gets_no_stage() {
    let mut s = session_with_square();
    assert!(s.sharp_job([0.0, 0.0, 200.0, 100.0], 8.0, 1000).is_none(), "over the pixel budget");
    // A blur below the shapes is part of the backdrop: still fine.
    let v = s.active().to_string();
    let params = onepaint_filters::Params { radius: Some(4.0), ..Default::default() };
    let bottom = s.doc().root[0].id().to_string();
    s.execute(Command::SetActiveLayer { id: bottom }).unwrap();
    s.execute(Command::AddAdjustmentLayer { kind: "gaussian-blur".into(), params: params.clone() }).unwrap();
    assert!(s.sharp_job([0.0, 0.0, 200.0, 100.0], 8.0, u64::MAX).is_some());
    // Above them, it reads neighbouring pixels: no stage.
    s.execute(Command::SetActiveLayer { id: v }).unwrap();
    s.execute(Command::AddAdjustmentLayer { kind: "gaussian-blur".into(), params }).unwrap();
    assert!(s.sharp_job([0.0, 0.0, 200.0, 100.0], 8.0, u64::MAX).is_none());
}

/// The stage at `scale`, sampled at the centre of document pixel (x, y),
/// against the document's own composite there: the mean difference over the
/// document pixels a stage covers, skipping `skip` px around the square's
/// edge (where the stage is meant to differ: it is sharper).
fn stage_vs_doc(s: &Session, view: [f64; 4], scale: f64) -> f32 {
    let st = s.sharp_job(view, scale, u64::MAX).expect("a stage").run();
    let doc = onepaint_compose::flatten(s.doc(), None);
    let dw = s.doc().width as usize;
    let (mut sum, mut n) = (0.0, 0);
    for y in view[1] as usize..(view[1] + view[3]) as usize {
        for x in view[0] as usize..(view[0] + view[2]) as usize {
            let near_edge = (x as f64 - 50.3).abs() < 2.0
                || (x as f64 - 150.3).abs() < 2.0
                || (y as f64 - 25.0).abs() < 2.0
                || (y as f64 - 75.0).abs() < 2.0;
            if near_edge {
                continue;
            }
            let i = ((x as f64 + 0.5 - st.x) * scale) as usize;
            let j = ((y as f64 + 0.5 - st.y) * scale) as usize;
            for c in 0..4 {
                sum += (st.pixels[(j * st.width as usize + i) * 4 + c] - doc[(y * dw + x) * 4 + c]).abs();
                n += 1;
            }
        }
    }
    sum / n as f32
}

#[test]
fn styles_and_paper_are_staged_at_scale() {
    let mut s = session_with_square();
    let v = s.active().to_string();
    let styles = serde_json::json!({"fillOpacity": 1.0, "effects": [
        {"kind": "drop-shadow", "enabled": true, "opacity": 0.8, "color": "#ff0000", "angle": 120.0, "distance": 12.0, "size": 4.0, "spread": 0.0},
        {"kind": "stroke", "enabled": true, "opacity": 1.0, "color": "#0000ff", "size": 3.0, "position": "outside"}
    ]});
    let props = onepaint_engine::LayerProps { styles: Some(Some(styles)), ..Default::default() };
    s.execute(Command::SetLayerProps { id: v, props }).expect("styles");
    // The whole document, and a corner of it whose shadow comes from
    // outside the view (the stage reaches past it).
    for view in [[0.0, 0.0, 200.0, 100.0], [140.0, 60.0, 40.0, 30.0]] {
        let d = stage_vs_doc(&s, view, 4.0);
        assert!(d < 0.01, "{view:?}: mean difference {d}");
    }
    // Overlays tied to document positions stay enlarged.
    let v = s.active().to_string();
    let over = serde_json::json!({"fillOpacity": 1.0, "effects": [{"kind": "pattern-overlay", "enabled": true, "opacity": 1.0}]});
    let props = onepaint_engine::LayerProps { styles: Some(Some(over)), ..Default::default() };
    s.execute(Command::SetLayerProps { id: v.clone(), props }).expect("styles");
    assert!(s.sharp_job([0.0, 0.0, 200.0, 100.0], 4.0, u64::MAX).is_none());
    s.execute(Command::SetLayerProps { id: v, props: onepaint_engine::LayerProps { styles: Some(None), ..Default::default() } }).unwrap();

    // Paper: the tooth shades the stage where it shades the document.
    let paper = onepaint_doc::Paper { grain_id: "rough-tooth".into(), scale: None, strength: 0.85 };
    s.execute(Command::SetPaper { paper: Some(paper) }).expect("paper");
    let d = stage_vs_doc(&s, [0.0, 0.0, 200.0, 100.0], 4.0);
    assert!(d < 0.01, "paper: mean difference {d}");
}
