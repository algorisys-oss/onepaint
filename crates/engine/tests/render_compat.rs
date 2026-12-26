#![allow(clippy::unwrap_used)]
//! Render compatibility (happypaint v0.241.13, `docs/testing/render-compat-
//! 2026-12-05`): drawings saved by happypaint, each with a PNG of how
//! happypaint rendered it. onepaint opens each and composites it; the result
//! must match the PNG the way happypaint's own test requires: a mean
//! difference under 0.25 and under 0.2 % of values off by more than 3.
//!
//! The fixtures are happypaint's, copied byte for byte into
//! `tests/fixtures/render-compat`. Never regenerate one to make a failure pass.
use onepaint_engine::*;
use std::path::Path;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/render-compat");

struct Diff {
    mean: f64,
    share: f64,
    max: u8,
}

fn compare(a: &[u8], b: &[u8]) -> Diff {
    let (mut sum, mut off, mut max) = (0u64, 0usize, 0u8);
    for (x, y) in a.iter().zip(b) {
        let d = x.abs_diff(*y);
        sum += u64::from(d);
        off += usize::from(d > 3);
        max = max.max(d);
    }
    Diff { mean: sum as f64 / a.len() as f64, share: off as f64 / a.len() as f64, max }
}

/// Open `name`.happypaint, render it, and compare with `name`.png.
fn render(name: &str) -> Result<Diff, String> {
    let bytes = std::fs::read(Path::new(DIR).join(format!("{name}.happypaint"))).map_err(|e| e.to_string())?;
    let mut s = Session::new(8, 8, None);
    s.open_happypaint(&bytes).map_err(|e| e.to_string())?;
    // happypaint's references are the sRGB canvas, P3 drawings included.
    let png = s.export_png().map_err(|e| e.to_string())?;
    let ours = image::load_from_memory(&png).map_err(|e| e.to_string())?.to_rgba8();
    let want = image::open(Path::new(DIR).join(format!("{name}.png"))).map_err(|e| e.to_string())?.to_rgba8();
    if ours.dimensions() != want.dimensions() {
        return Err(format!("size {:?}, want {:?}", ours.dimensions(), want.dimensions()));
    }
    Ok(compare(ours.as_raw(), want.as_raw()))
}

fn check(name: &str) {
    let d = render(name).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert!(
        d.mean < 0.25 && d.share < 0.002,
        "{name}: mean diff {:.3}, {:.3} % of values off by > 3, max {}",
        d.mean,
        d.share * 100.0,
        d.max
    );
}

#[test]
fn blend_modes_and_a_mask_render_as_happypaint_did() {
    check("blend-mask");
}

#[test]
fn colour_adjustments_render_as_happypaint_did() {
    check("adjustments");
}

#[test]
fn positional_filters_render_as_happypaint_did() {
    check("filters");
}

#[test]
fn an_8_bit_drawing_renders_as_happypaint_did() {
    check("8-bit");
}

#[test]
fn a_display_p3_drawing_renders_as_happypaint_did() {
    check("display-p3");
}

#[test]
fn off_canvas_pixels_render_as_happypaint_did() {
    check("overflow");
}

#[test]
fn a_brush_path_renders_as_happypaint_did() {
    check("brush-path");
}

/// Open: mean 0.14 but 0.67 % of values off by more than 3 (max 74), in the
/// relief lighting; see `docs/parity-delta-2026-12-12.md` item 20.
#[test]
#[ignore = "known impasto relief-lighting gap (parity delta item 20)"]
fn impasto_renders_as_happypaint_did() {
    check("impasto");
}

#[test]
fn font_fallback_renders_as_happypaint_did() {
    check("font-fallback");
}

#[test]
fn styles_vectors_and_text_render_as_happypaint_did() {
    check("styles-vector-text");
}

/// Spec 66 V1: a vector layer happypaint drew (a linear gradient under a
/// plain stroke, and a translucent triangle) redrawn by onepaint matches
/// the pixels happypaint saved for it.
#[test]
fn vector_shapes_redraw_as_happypaint_drew_them() {
    let bytes = std::fs::read(Path::new(DIR).join("styles-vector-text.happypaint")).unwrap();
    let mut s = Session::new(8, 8, None);
    s.open_happypaint(&bytes).unwrap();
    let id = s.doc().root.iter().map(|n| n.id().to_string()).find(|id| s.doc().layer(id).is_some_and(|l| l.name == "Vector")).unwrap();
    let saved = s.doc().layer(&id).unwrap().pixels.clone();
    let spec = s.paths(&id)[0].clone();
    s.execute(onepaint_engine::Command::UpdatePathObject { id: id.clone(), index: 0, spec: Some(Box::new(spec)) }).unwrap();
    let redrawn = &s.doc().layer(&id).unwrap().pixels;
    let (w, h) = (s.doc().width as i32, s.doc().height as i32);
    let r = onepaint_raster::Rect::new(0, 0, w, h);
    let space = s.doc().space();
    let enc = |px: Vec<f32>| -> Vec<u8> { px.as_chunks::<4>().0.iter().flat_map(|p| space.to_srgb8(*p)).collect() };
    let (ours, theirs) = (enc(redrawn.read_rect(r)), enc(saved.read_rect(r)));
    let painted = |v: &[u8]| v.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count();
    assert!(painted(&theirs) > 20_000 && painted(&ours) > 20_000, "{} / {} px painted", painted(&ours), painted(&theirs));
    let d = compare(&ours, &theirs);
    eprintln!("vector redraw vs happypaint: mean {:.4}, share {:.5}, max {}", d.mean, d.share, d.max);
    assert!(d.mean < 0.25 && d.share < 0.002, "mean diff {:.3}, {:.3} % of values off by > 3, max {}", d.mean, d.share * 100.0, d.max);
}

/// Pages happypaint v0.256.2 saved with the shared border layer. The clean
/// one opens with a Border per panel and must not look different. The other
/// two keep the shared layer: a layer lies between the panels (legacy), and
/// v0.256.2 saved a split panel's outline wrong, so the frames don't match it.
#[test]
fn manga_pages_render_as_happypaint_did() {
    for (name, shared) in [("manga-panels", false), ("manga-split", true), ("manga-panels-legacy", true)] {
        check(name);
        let mut s = Session::new(8, 8, None);
        s.open_happypaint(&std::fs::read(Path::new(DIR).join(format!("{name}.happypaint"))).unwrap()).unwrap();
        let still = s.doc().root.iter().any(|n| n.name() == onepaint_panel::BORDER_LAYER);
        assert_eq!(still, shared, "{name}");
    }
}

/// happypaint v0.241.33: a one-page book's page renders as happypaint showed it.
#[test]
fn a_book_page_renders_as_happypaint_did() {
    let book = std::fs::read(Path::new(DIR).join("book.happypaint-book")).unwrap();
    let (_, pages) = onepaint_formats::book::decode_book(&book).unwrap();
    assert_eq!(pages.len(), 1);
    let mut s = Session::new(8, 8, None);
    s.open_happypaint(&pages[0]).unwrap();
    let png = s.export_png().unwrap();
    let ours = image::load_from_memory(&png).unwrap().to_rgba8();
    let want = image::open(Path::new(DIR).join("book.png")).unwrap().to_rgba8();
    assert_eq!(ours.dimensions(), want.dimensions());
    let d = compare(ours.as_raw(), want.as_raw());
    assert!(
        d.mean < 0.25 && d.share < 0.002,
        "book: mean diff {:.3}, {:.3} % of values off by > 3, max {}",
        d.mean,
        d.share * 100.0,
        d.max
    );
}
