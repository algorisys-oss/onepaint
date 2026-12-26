//! Lasso Fill and Lasso Erase (happypaint v0.258.0), Close gaps (v0.253.12).
#![allow(clippy::unwrap_used)]
use onepaint_color::Rgba;
use onepaint_engine::*;
use onepaint_selection::{Mode, rect_polygon};

const RED: Rgba = Rgba { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };

fn session() -> Session {
    let mut s = Session::new(100, 80, None);
    s.execute(Command::SetColor { rgba: RED }).unwrap();
    s
}

fn px(s: &Session, x: i32, y: i32) -> [f32; 4] {
    s.doc().layer(s.active()).unwrap().pixels.get(x, y)
}

fn near(a: [f32; 4], b: [f32; 4]) -> bool {
    (0..4).all(|i| (a[i] - b[i]).abs() <= 1.0 / 255.0)
}

fn lasso(s: &mut Session, points: Vec<[f64; 2]>, opacity: f32, erase: bool, antialias: bool) {
    s.execute(Command::FillShape { points, opacity, erase, antialias }).unwrap();
}

/// (10, 10) to (40.5, 40): its right edge covers half of column 40.
fn square() -> Vec<[f64; 2]> {
    rect_polygon([10.0, 10.0], [40.5, 40.0])
}

#[test]
fn the_edge_is_soft_or_a_hard_pixel_edge() {
    let mut s = session();
    lasso(&mut s, square(), 1.0, false, true);
    assert!(near(px(&s, 20, 20), [1.0, 0.0, 0.0, 1.0]));
    assert!((px(&s, 40, 20)[3] - 0.5).abs() < 0.02, "{:?}", px(&s, 40, 20));
    let mut s = session();
    lasso(&mut s, vec![[10.0, 10.0], [70.0, 25.0], [30.0, 60.0]], 1.0, false, false);
    let l = s.doc().layer(s.active()).unwrap();
    let soft = (0..80).flat_map(|y| (0..100).map(move |x| (x, y))).filter(|(x, y)| !matches!(l.pixels.get(*x, *y)[3], 0.0 | 1.0));
    assert_eq!(soft.count(), 0);
    assert!(px(&s, 35, 30)[3] == 1.0);
}

#[test]
fn translucent_fills_build_up() {
    let mut s = session();
    lasso(&mut s, square(), 0.5, false, true);
    lasso(&mut s, square(), 0.5, false, true);
    assert!((px(&s, 20, 20)[3] - 0.75).abs() < 0.01);
}

#[test]
fn erasing_scales_every_channel_and_undoes_in_one_step() {
    let mut s = session();
    lasso(&mut s, square(), 1.0, false, true);
    let n = s.history_len();
    lasso(&mut s, rect_polygon([10.0, 10.0], [25.0, 40.0]), 0.5, true, true);
    assert!(near(px(&s, 20, 20), [0.5, 0.0, 0.0, 0.5]), "{:?}", px(&s, 20, 20));
    assert!(near(px(&s, 30, 20), [1.0, 0.0, 0.0, 1.0]), "outside the shape");
    assert_eq!(s.history_len(), n + 1);
    s.execute(Command::Undo).unwrap();
    assert!(near(px(&s, 20, 20), [1.0, 0.0, 0.0, 1.0]));
    lasso(&mut s, square(), 1.0, true, true);
    assert_eq!(px(&s, 20, 20), [0.0; 4]);
}

#[test]
fn it_stays_in_the_selection_and_follows_symmetry() {
    use onepaint_brush::symmetry::{Symmetry, SymmetryMode};
    let mut s = session();
    s.execute(Command::SetSymmetry { symmetry: Symmetry { mode: SymmetryMode::Vertical, ..Default::default() } }).unwrap();
    lasso(&mut s, square(), 1.0, false, true);
    assert!(px(&s, 20, 20)[3] > 0.99 && px(&s, 79, 20)[3] > 0.99);
    let contours = vec![rect_polygon([0.0, 0.0], [50.0, 25.0])];
    s.execute(Command::SelectShape { contours, mode: Mode::Replace, antialias: false }).unwrap();
    lasso(&mut s, square(), 1.0, true, true);
    assert_eq!([px(&s, 20, 20)[3], px(&s, 20, 30)[3], px(&s, 79, 20)[3]], [0.0, 1.0, 1.0]);
}

#[test]
fn alpha_lock_recolours_and_blocks_erasing() {
    let mut s = session();
    lasso(&mut s, square(), 1.0, false, true);
    let id = s.active().to_string();
    s.execute(Command::SetLayerProps { id, props: LayerProps { alpha_lock: Some(true), ..Default::default() } }).unwrap();
    let n = s.history_len();
    lasso(&mut s, square(), 1.0, true, true);
    assert_eq!((s.history_len(), px(&s, 20, 20)[3]), (n, 1.0));
    s.execute(Command::SetColor { rgba: Rgba::new(0.0, 0.0, 1.0, 1.0) }).unwrap();
    lasso(&mut s, rect_polygon([0.0, 0.0], [90.0, 70.0]), 1.0, false, true);
    assert!(near(px(&s, 20, 20), [0.0, 0.0, 1.0, 1.0]) && px(&s, 60, 60)[3] == 0.0);
}

/// Shapes off the canvas, or far bigger than it, are clipped to it.
#[test]
fn a_shape_past_the_canvas_is_clipped() {
    let mut s = session();
    lasso(&mut s, rect_polygon([200.0, 200.0], [300.0, 300.0]), 1.0, false, true);
    assert_eq!(s.history_len(), 0);
    lasso(&mut s, rect_polygon([-1e12, -1e12], [1e12, 1e12]), 1.0, false, true);
    assert!(px(&s, 0, 0)[3] == 1.0 && px(&s, 99, 79)[3] == 1.0);
}

/// A onepaint recording from before the options replays hard-edged.
#[test]
fn an_older_command_fills_with_a_hard_edge() {
    let c: Command = serde_json::from_str(r#"{"type":"FillShape","points":[[0,0],[1,0],[1,1]],"opacity":1}"#).unwrap();
    assert!(matches!(c, Command::FillShape { erase: false, antialias: false, .. }), "as it was drawn");
}

/// A box outline from (20, 20) to (60, 60), 2 px thick, open for 5 px on the right.
fn open_box() -> Session {
    let mut s = session();
    s.execute(Command::SetColor { rgba: Rgba::BLACK }).unwrap();
    for (a, b) in [
        ([20.0, 20.0], [60.0, 22.0]),
        ([20.0, 58.0], [60.0, 60.0]),
        ([20.0, 20.0], [22.0, 60.0]),
        ([58.0, 20.0], [60.0, 38.0]),
        ([58.0, 43.0], [60.0, 60.0]),
    ] {
        lasso(&mut s, rect_polygon(a, b), 1.0, false, false);
    }
    s.execute(Command::SetColor { rgba: RED }).unwrap();
    s
}

#[test]
fn close_gaps_keeps_the_fill_the_wand_and_color_drop_inside() {
    let (inside, out) = ((40, 40), (80, 40));
    for (gap, leaks) in [(0, true), (8, false)] {
        let mut s = open_box();
        s.execute(Command::Fill { x: 40, y: 40, tolerance: 0.1, grow: 0, gap }).unwrap();
        assert!(near(px(&s, inside.0, inside.1), [1.0, 0.0, 0.0, 1.0]));
        assert_eq!(px(&s, out.0, out.1)[3] > 0.0, leaks, "fill, gap {gap}");

        let mut s = open_box();
        assert!(s.begin_color_drop(40.0, 40.0, RED, 0.1, 0, gap));
        assert_eq!(px(&s, out.0, out.1)[3] > 0.0, leaks, "ColorDrop, gap {gap}");
        s.commit_color_drop();

        let mut s = open_box();
        let mode = Mode::Replace;
        s.execute(Command::SelectByColor { x: 40, y: 40, tolerance: 0.1, mode, contiguous: true, sample_all: false, gap }).unwrap();
        let m = s.selection().unwrap();
        assert_eq!((m.get(40, 40), m.get(80, 40) > 0), (255, leaks), "wand, gap {gap}");
    }
}

#[test]
fn a_wash_does_not_run_out_through_a_closed_gap() {
    for (gap, leaks) in [(0, true), (8, false)] {
        let mut s = open_box();
        let options = WashFillOptions {
            tolerance: 0.1,
            grow: 0,
            gap,
            sample_all: false,
            water: 0.6,
            pigment: 0.9,
            grade: 0.0,
            soft: 0.0,
            speed: 50.0,
        };
        s.execute(Command::WashFill { x: 40, y: 40, options }).unwrap();
        for i in 1..4000 {
            s.wet_tick(f64::from(i) * 1000.0 / 60.0);
        }
        assert!(px(&s, 40, 40)[3] > 0.1, "washed");
        assert_eq!(px(&s, 85, 40)[3] > 0.02, leaks, "gap {gap}: {:?}", px(&s, 85, 40));
    }
}

/// happypaint `toneBucket`: one step; the selection is used up; the mask is
/// ready to scrape; the next tone takes the next print angle.
#[test]
fn a_tone_fill_makes_a_masked_tone_layer() {
    let mut s = open_box();
    let (ink, n) = (s.active().to_string(), s.history_len());
    let tone = |s: &mut Session| s.execute(Command::ToneFill { x: 40, y: 40, tolerance: 0.15, grow: 1, gap: 8 }).unwrap();
    tone(&mut s);
    let l = s.doc().layer(s.active()).unwrap();
    let a = l.adjustment.as_ref().unwrap();
    assert_eq!((a.kind.as_str(), a.params.angle), ("tone", Some(45.0)));
    let m = |x, y| l.mask.as_ref().unwrap().get(x, y)[0];
    assert_eq!([m(40, 40), m(22, 40), m(21, 40), m(80, 40)], [1.0, 1.0, 1.0, 0.0], "tucked 1 px under the line");
    assert_eq!(m(20, 40), 0.0);
    assert!(s.selection().is_none() && s.mask_target());
    assert_eq!(s.history_len(), n + 1);
    s.execute(Command::Undo).unwrap();
    assert!(s.active() == ink && s.selection().is_none() && s.doc().root.len() == 1);
    s.execute(Command::Redo).unwrap();
    s.execute(Command::SetActiveLayer { id: ink }).unwrap();
    tone(&mut s);
    assert_eq!(s.doc().layer(s.active()).unwrap().adjustment.as_ref().unwrap().params.angle, Some(15.0));
}

#[test]
fn a_brush_stroke_uses_the_nibs_ink_and_a_cancelled_one_gives_it_back() {
    use onepaint_brush::dip_ink::DipInk;
    let mut s = Session::new(400, 100, None);
    s.execute(Command::SetBrush { preset_id: "crowquill".into() }).unwrap();
    let ink = Some(DipInk { per_dip: 1.0, level: 0.5 });
    s.execute(Command::SetDipInk { ink }).unwrap();
    let stroke = |s: &mut Session| {
        s.stroke_begin(onepaint_stroke::StrokePoint::at(10.0, 50.0, 1.0, 0.0));
        s.stroke_extend(&[onepaint_stroke::StrokePoint::at(390.0, 50.0, 1.0, 100.0)]);
    };
    stroke(&mut s);
    assert!(s.ink_left().unwrap() < 0.5, "shown while drawing");
    s.stroke_cancel();
    assert_eq!(s.dip_ink(), ink);
    stroke(&mut s);
    s.stroke_end();
    let left = s.dip_ink().unwrap().level;
    assert!(left > 0.0 && left < 0.45, "{left}");
    s.execute(Command::SetTool { tool: Tool::Eraser }).unwrap();
    stroke(&mut s);
    s.stroke_end();
    assert_eq!(s.ink_left(), Some(left), "the eraser uses none");
}
