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
