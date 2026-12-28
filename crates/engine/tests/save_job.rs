#![allow(clippy::unwrap_used)]
//! Saving in two parts: `prepare_save` on the editing thread, `SaveJob::run`
//! anywhere, reusing the last save's chunks.
use onepaint_color::Rgba;
use onepaint_engine::*;

fn painted() -> Session {
    let mut s = Session::new(600, 400, Some(Rgba::WHITE));
    s.execute(Command::AddLayer).unwrap();
    s.execute(Command::SetColor { rgba: Rgba::new(0.9, 0.2, 0.1, 1.0) }).unwrap();
    s.execute(Command::SelectShape {
        contours: vec![onepaint_selection::rect_polygon([20.0, 20.0], [300.0, 200.0])],
        mode: onepaint_selection::Mode::Replace,
        antialias: false,
    })
    .unwrap();
    s.execute(Command::FillSelection).unwrap();
    s.execute(Command::Deselect).unwrap();
    s
}

#[test]
fn a_save_job_runs_on_another_thread_with_the_drawing_as_it_was() {
    let mut s = painted();
    let job = s.prepare_save();
    // Editing goes on while the job runs.
    s.execute(Command::SetColor { rgba: Rgba::new(0.0, 0.0, 1.0, 1.0) }).unwrap();
    s.execute(Command::FillSelection).unwrap();
    let bytes = std::thread::spawn(move || job.run()).join().unwrap().unwrap();
    let doc = onepaint_formats::read_happypaint(&bytes).unwrap();
    let layer = doc.root.last().unwrap().as_layer().unwrap();
    let p = layer.pixels.get(100, 100);
    assert!(p[0] > 0.5 && p[2] < 0.2, "the red from before the edit: {p:?}");
    assert!(onepaint_formats::read_thumbnail(&bytes).unwrap().is_some());
}

#[test]
fn repeated_saves_reuse_chunks_and_match_a_fresh_save() {
    let mut s = painted();
    let first = s.save_happypaint().unwrap();
    let again = s.save_happypaint().unwrap();
    let fresh = Session::from_document(onepaint_formats::read_happypaint(&first).unwrap()).save_happypaint().unwrap();
    let (a, b) = (onepaint_formats::read_happypaint(&again).unwrap(), onepaint_formats::read_happypaint(&fresh).unwrap());
    let (la, lb) = (a.root.last().unwrap().as_layer().unwrap(), b.root.last().unwrap().as_layer().unwrap());
    assert_eq!(la.pixels.get(100, 100), lb.pixels.get(100, 100));
}

#[test]
fn a_save_job_is_send() {
    fn send<T: Send + 'static>() {}
    send::<SaveJob>();
}

/// happypaint v0.241.28: a save carries the drawing as a full-size PNG,
/// unless the setting is off.
#[test]
fn a_save_carries_the_full_size_picture_unless_turned_off() {
    let mut s = painted();
    let bytes = s.save_happypaint().unwrap();
    let pic = onepaint_formats::read_saved_picture(&bytes).unwrap();
    assert_eq!((pic.width, pic.height), (600, 400));
    let (w, h, rgba) = onepaint_formats::decode_png_rgba8(&pic.png).unwrap();
    assert_eq!((w, h), (600, 400));
    let at = |x: usize, y: usize| &rgba[(y * 600 + x) * 4..(y * 600 + x) * 4 + 4];
    assert!(at(100, 100)[0] > 200 && at(100, 100)[2] < 60, "the red fill: {:?}", at(100, 100));
    assert_eq!(at(500, 300), &[255, 255, 255, 255], "the white background");

    s.set_preferences(Preferences { save_picture: false, ..Default::default() });
    let bytes = s.save_happypaint().unwrap();
    assert_eq!(onepaint_formats::read_saved_picture(&bytes), None);
}

/// happypaint v0.241.23: a later onepaint's file is refused, a happypaint
/// one is not.
#[test]
fn a_file_from_a_later_onepaint_is_refused() {
    let d = onepaint_doc::Document::new(8, 8, None);
    let later = onepaint_formats::write_happypaint(&d, None, "999.0.0").unwrap();
    let e = decode_happypaint(&later, &Progress::default()).err().unwrap().to_string();
    assert!(e.contains("newer version of onepaint (v999.0.0)"), "{e}");
    let same = onepaint_formats::write_happypaint(&d, None, APP_VERSION).unwrap();
    assert!(decode_happypaint(&same, &Progress::default()).is_ok());
}

/// The page's pictures are kept between saves and only what changed is
/// redrawn; they must be what a save with nothing kept writes.
#[test]
fn a_kept_picture_is_what_a_fresh_save_makes() {
    use onepaint_compose::testdocs::*;
    let mut docs: Vec<(String, onepaint_doc::Document)> = Vec::new();
    for seed in 0..2 {
        let base = || random_doc(seed, 520, 400, false);
        docs.push((format!("random {seed}"), base()));
        docs.push((format!("adjusted {seed}"), with_adjustments(base(), seed)));
        docs.push((format!("spatial {seed}"), with_spatial_n(base(), seed, 1)));
        docs.push((format!("relief {seed}"), with_relief(base(), seed)));
    }
    docs.extend(styled_docs().into_iter().chain(styled_through_docs()).enumerate().map(|(i, d)| (format!("styled {i}"), d)));
    let pictures = |b: &[u8]| (onepaint_formats::read_saved_picture(b).unwrap().png, onepaint_formats::read_thumbnail(b).unwrap());
    for (at, (name, doc)) in docs.into_iter().enumerate() {
        let mut r = Rng::new(at as u64 * 101 + 7);
        let mut s = Session::from_document(doc);
        let ids = layer_ids(&s.doc().root);
        s.save_happypaint().unwrap();
        for step in 0..3 {
            let id = ids[r.below(ids.len() as u32) as usize].clone();
            let what = match r.below(4) {
                0 => Command::SetLayerProps { id, props: LayerProps { opacity: Some(r.f()), ..Default::default() } },
                1 => Command::SetLayerProps { id, props: LayerProps { visible: Some(r.chance(0.5)), ..Default::default() } },
                2 => Command::Undo,
                _ => Command::SetActiveLayer { id },
            };
            let label = format!("{name}, step {step}, {what:?}");
            let _ = s.execute(what);
            // A dab on whichever layer is active (some refuse it).
            let (x, y) = (r.below(s.doc().width) as f64, r.below(s.doc().height) as f64);
            s.stroke_begin(onepaint_stroke::StrokePoint::at(x, y, 0.8, 0.0));
            s.stroke_extend(&[onepaint_stroke::StrokePoint::at(x + 9.0, y + 4.0, 0.8, 16.0)]);
            s.stroke_end();
            let kept = s.save_happypaint().unwrap();
            let fresh = Session::from_document(s.doc().clone()).save_happypaint().unwrap();
            assert!(pictures(&kept) == pictures(&fresh), "{label}");
        }
    }
}

/// Paint on a styled layer shows as far as the style draws, past the tiles
/// painted: a glow beside a tile's edge lands on the next tile.
#[test]
fn a_kept_picture_has_the_glow_round_new_paint() {
    use onepaint_doc::styles::{EffectKind, LayerStyles, default_effect};
    use onepaint_stroke::StrokePoint;
    let mut s = Session::new(768, 256, Some(Rgba::WHITE));
    s.execute(Command::AddLayer).unwrap();
    let mut glow = default_effect(EffectKind::OuterGlow);
    (glow.size, glow.opacity, glow.color, glow.blend_mode) = (40.0, 1.0, [0.0; 3], onepaint_doc::BlendMode::Normal);
    let styles = LayerStyles { fill_opacity: 1.0, effects: vec![glow] }.to_json();
    let id = s.active().to_string();
    s.execute(Command::SetLayerProps { id, props: LayerProps { styles: Some(Some(styles)), ..Default::default() } }).unwrap();
    s.save_happypaint().unwrap();
    // Ends 6 px or so short of the second tile.
    s.stroke_begin(StrokePoint::at(200.0, 128.0, 1.0, 0.0));
    s.stroke_extend(&[StrokePoint::at(238.0, 128.0, 1.0, 16.0)]);
    s.stroke_end();
    let picture = |b: Vec<u8>| onepaint_formats::decode_png_rgba8(&onepaint_formats::read_saved_picture(&b).unwrap().png).unwrap().2;
    let kept = picture(s.save_happypaint().unwrap());
    let painted = s.doc().root.last().unwrap().as_layer().unwrap().pixels.tile_keys();
    assert_eq!(painted, [(0, 0)], "the paint stays on the first tile");
    assert_ne!(kept[(128 * 768 + 257) * 4..][..4], [255; 4], "the glow reaches the second");
    assert!(kept == picture(Session::from_document(s.doc().clone()).save_happypaint().unwrap()));
}
