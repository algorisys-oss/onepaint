#![allow(clippy::unwrap_used)]
//! A drawing's pigment model (happypaint v0.257.0): it picks how Pigment
//! Glaze, the mixer brushes and live wet paint mix, and travels with the
//! file and with recordings.
use onepaint_color::Rgba;
use onepaint_color::pigment::PigmentModel;
use onepaint_doc::BlendMode;
use onepaint_engine::recording::Replay;
use onepaint_engine::*;
use onepaint_stroke::StrokePoint;

const YELLOW: Rgba = Rgba::new(1.0, 0.83, 0.0, 1.0);
const BLUE: Rgba = Rgba::new(0.12, 0.25, 0.75, 1.0);

fn session(model: PigmentModel) -> Session {
    let mut s = Session::new(160, 80, Some(BLUE));
    s.execute(Command::SetPigmentModel { model }).unwrap();
    let bottom = s.doc().layer_ids()[0].clone();
    s.execute(Command::SetActiveLayer { id: bottom }).unwrap();
    s.execute(Command::SetColor { rgba: YELLOW }).unwrap();
    s
}

fn stroke(s: &mut Session) {
    let pt = |x: f64| StrokePoint { x, y: 40.0, pressure: 1.0, ..Default::default() };
    s.stroke_begin(pt(30.0));
    s.stroke_extend(&(1..=50).map(|i| pt(30.0 + 2.0 * i as f64)).collect::<Vec<_>>());
    s.stroke_end();
}

fn paint(s: &mut Session, preset: &str) {
    s.execute(Command::SetBrushPreset { preset: Box::new(onepaint_brush::preset(preset).unwrap()) }).unwrap();
    s.execute(Command::SetBrushSize { size: 30.0 }).unwrap();
    stroke(s);
}

fn active(s: &Session) -> Vec<f32> {
    s.doc().layer(s.active()).unwrap().pixels.read_rect(s.doc().bounds())
}

fn differ(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
}

#[test]
fn every_mixing_brush_uses_the_drawings_model() {
    // The mixer path and the live wet simulation.
    for preset in ["acrylic", "watercolor-live"] {
        let run = |m| {
            // Yellow into blue that is still wet.
            let mut s = session(m);
            s.execute(Command::SetColor { rgba: BLUE }).unwrap();
            paint(&mut s, preset);
            s.execute(Command::SetColor { rgba: YELLOW }).unwrap();
            stroke(&mut s);
            s.execute(Command::DryWet).unwrap();
            active(&s)
        };
        let d = differ(&run(PigmentModel::Classic), &run(PigmentModel::Spectral));
        assert!(d > 0.01, "{preset}: the models mix differently, {d}");
    }
}

#[test]
fn a_pigment_glaze_stroke_mixes_by_the_model() {
    for model in [PigmentModel::Classic, PigmentModel::Spectral] {
        let mut s = session(model);
        let mut b = onepaint_brush::preset("hard-round").unwrap();
        b.extra.insert("blendMode".into(), "pigment".into());
        assert_eq!(b.blend_mode(), BlendMode::Pigment);
        s.execute(Command::SetBrushPreset { preset: Box::new(b) }).unwrap();
        s.execute(Command::SetBrushSize { size: 30.0 }).unwrap();
        stroke(&mut s);
        let px = s.doc().layer(s.active()).unwrap().pixels.get(80, 40);
        // Half and half on sRGB values; the float document holds linear light.
        let mix = |m: PigmentModel| {
            let c = m.mix([BLUE.r, BLUE.g, BLUE.b], [YELLOW.r, YELLOW.g, YELLOW.b], 0.5);
            onepaint_color::Space::Linear.pixel(Rgba::new(c[0], c[1], c[2], 1.0))
        };
        let want = mix(model);
        assert!((0..3).all(|i| (px[i] - want[i]).abs() < 0.01), "{model:?}: {px:?}, want {want:?}");
    }
}

#[test]
fn a_glaze_layer_changes_with_the_switch_but_its_pixels_do_not() {
    let mut s = session(PigmentModel::Classic);
    s.execute(Command::AddLayer).unwrap();
    let id = s.active().to_string();
    s.execute(Command::FillLayerSolid { id: id.clone(), rgba: YELLOW }).unwrap();
    s.execute(Command::SetLayerProps { id, props: LayerProps { blend_mode: Some(BlendMode::Pigment), ..Default::default() } }).unwrap();
    let steps = s.history_len();
    let (pixels, shown) = (active(&s), s.flatten());
    s.execute(Command::SetPigmentModel { model: PigmentModel::Spectral }).unwrap();
    assert_eq!(active(&s), pixels);
    assert!(differ(&s.flatten(), &shown) > 0.01, "the glaze mixes by the new model");
    assert_eq!(s.history_len(), steps, "no undo step");
}

#[test]
fn the_model_is_saved_and_classic_is_no_key() {
    let mut s = session(PigmentModel::Spectral);
    let back = |s: &mut Session| {
        let mut o = Session::new(8, 8, None);
        o.open_happypaint(&s.save_happypaint().unwrap()).unwrap();
        (o.doc().pigment_model(), o.doc().extra.get("pigmentModel").cloned())
    };
    assert_eq!(back(&mut s), (PigmentModel::Spectral, Some(serde_json::json!(2))));
    s.execute(Command::SetPigmentModel { model: PigmentModel::Classic }).unwrap();
    assert_eq!(back(&mut s), (PigmentModel::Classic, None));
}

#[test]
fn a_replay_switches_at_the_same_point() {
    let mut s = session(PigmentModel::Classic);
    s.start_recording().unwrap();
    paint(&mut s, "acrylic");
    s.execute(Command::SetPigmentModel { model: PigmentModel::Spectral }).unwrap();
    paint(&mut s, "acrylic");
    let rec = s.stop_recording().unwrap();
    let mut r = Replay::new(&rec).unwrap();
    r.step(r.len());
    let (played, _) = r.into_parts();
    assert_eq!(played.doc().pigment_model(), PigmentModel::Spectral);
    assert_eq!(active(&played), active(&s));
}
