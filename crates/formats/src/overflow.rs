//! Off-canvas pixels (happypaint `engine/layer-overflow.ts`): paint a layer
//! holds past the canvas edge, kept so a later canvas resize or move brings
//! it back.
//!
//! Written as 256² tiles at signed grid positions (happypaint v0.241.29,
//! feature `overflow-tiles`): `overflow: {rect, tiles: [{x, y, chunk}], fmt?}`.
//! Tile (x, y) covers document pixels `[x·256, x·256+256) × [y·256, y·256+256)`;
//! pixels on the canvas, or outside `rect`, are transparent. Fully
//! transparent tiles are left out. Up to v0.241.28 the whole `rect` was one
//! image in `chunk`; both are read.

use crate::{FloatFormat, FormatError, Progress, chunk, corrupt, decode_png_rgba8, encode_png_rgba8, float_fmt, tile_float};
use onepaint_color::Space;
use onepaint_raster::{Rect, Surface, TILE};
use serde_json::Value;

/// The largest grid index read, either sign (`MAX_OVERFLOW_TILE_INDEX`).
pub const MAX_TILE_INDEX: i64 = 4096;

/// The bounds of the layer's pixels outside the canvas, or `None` when
/// everything is on the canvas.
pub(crate) fn bounds(s: &Surface, doc: Rect) -> Option<Rect> {
    // Only tiles reaching past the canvas can hold overflow; on most drawings
    // there are none, and no pixel is read (a full content scan cost ~40 ms
    // a layer at 2048², on every save).
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for ((tx, ty), t) in s.tiles() {
        let tr = Rect::from_tile(tx, ty);
        if tr.x >= doc.x && tr.y >= doc.y && tr.right() <= doc.right() && tr.bottom() <= doc.bottom() {
            continue;
        }
        for ly in 0..TILE {
            for lx in 0..TILE {
                let (x, y) = (tr.x + lx, tr.y + ly);
                if !doc.contains(x, y) && t.get(lx as usize, ly as usize)[3] > 0.0 {
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                }
            }
        }
    }
    (x1 >= x0).then(|| Rect::new(x0, y0, x1 - x0 + 1, y1 - y0 + 1))
}

/// One encoded overflow tile: its grid position and bytes.
pub(crate) struct OverflowTile {
    pub x: i32,
    pub y: i32,
    pub bytes: Vec<u8>,
}

/// The layer's off-canvas pixels as encoded tiles, ty-major then tx, each
/// zero on the canvas; transparent tiles skipped. 8-bit straight sRGB PNGs,
/// or exact float tiles when `float` is set.
pub(crate) fn encode_tiles(
    s: &Surface,
    doc: Rect,
    rect: Rect,
    space: Space,
    float: Option<FloatFormat>,
) -> Result<Vec<OverflowTile>, FormatError> {
    use rayon::prelude::*;
    let keys: Vec<(i32, i32)> = rect.tiles().filter(|&(tx, ty)| s.tile(tx, ty).is_some_and(|t| !t.is_empty())).collect();
    let tiles: Vec<Option<OverflowTile>> = keys
        .par_iter()
        .map(|&(tx, ty)| {
            let tr = Rect::from_tile(tx, ty);
            let mut px = s.read_rect(tr);
            let mut any = false;
            for (i, p) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (x, y) = (tr.x + i as i32 % TILE, tr.y + i as i32 / TILE);
                if doc.contains(x, y) || !rect.contains(x, y) {
                    p.fill(0.0);
                }
                any |= p[3] > 0.0;
            }
            if !any {
                return Ok(None);
            }
            let bytes = match float {
                Some(fmt) => tile_float::encode(&px, TILE as u32, TILE as u32, fmt)?,
                None => {
                    let rgba: Vec<u8> = px.as_chunks::<4>().0.iter().flat_map(|p| space.to_srgb8([p[0], p[1], p[2], p[3]])).collect();
                    encode_png_rgba8(TILE as u32, TILE as u32, &rgba)?
                }
            };
            Ok(Some(OverflowTile { x: tx, y: ty, bytes }))
        })
        .collect::<Result<_, FormatError>>()?;
    Ok(tiles.into_iter().flatten().collect())
}

/// Paste decoded pixels at (x0, y0), `w` wide, keeping only those off the
/// canvas: a hand-edited file can't put paint on the canvas through here.
fn paste_off_canvas(l: &mut Surface, x0: i32, y0: i32, w: i32, px: impl Iterator<Item = [f32; 4]>, doc: Rect) {
    for (i, p) in px.enumerate() {
        let (x, y) = (x0 + i as i32 % w, y0 + i as i32 / w);
        if !doc.contains(x, y) && p[3] > 0.0 {
            l.set(x, y, p);
        }
    }
}

/// Decoded pixels of one image (PNG or float tile) and its width; `None`
/// when it is damaged or not `want` in size (float images always state one).
fn decode(bytes: &[u8], float: bool, want: Option<(u32, u32)>, space: Space) -> Option<(u32, Vec<[f32; 4]>)> {
    if float {
        let f = tile_float::decode(bytes).ok().filter(|f| Some((f.width, f.height)) == want)?;
        return Some((f.width, f.pixels.as_chunks::<4>().0.iter().map(|p| [p[0], p[1], p[2], p[3]]).collect()));
    }
    let (w, h, rgba) = decode_png_rgba8(bytes).ok()?;
    if want.is_some_and(|s| s != (w, h)) {
        return None;
    }
    Some((w, rgba.as_chunks::<4>().0.iter().map(|p| space.from_srgb8([p[0], p[1], p[2], p[3]])).collect()))
}

/// Read a node's `overflow` into `pixels`. A damaged tile loses only its own
/// area, and the layer is noted on `progress`.
pub(crate) fn read(
    ov: &Value,
    chunks: &[u8],
    pixels: &mut Surface,
    doc: Rect,
    space: Space,
    progress: &Progress,
    layer: &str,
) -> Result<(), FormatError> {
    let float = float_fmt(ov)?.is_some();
    if let Some(tiles) = ov.get("tiles") {
        let tiles = tiles.as_array().ok_or_else(|| corrupt("a layer's pixels point outside the file"))?;
        for t in tiles {
            let idx =
                |k: &str| t.get(k).and_then(Value::as_i64).filter(|v| v.abs() <= MAX_TILE_INDEX && t.get(k).is_some_and(Value::is_i64));
            let (Some(tx), Some(ty)) = (idx("x"), idx("y")) else { continue };
            let c = chunk(chunks, t.get("chunk").ok_or_else(|| corrupt("a layer's pixels point outside the file"))?)?;
            let (tx, ty) = (tx as i32, ty as i32);
            match decode(c, float, Some((TILE as u32, TILE as u32)), space) {
                Some((_, px)) => paste_off_canvas(pixels, tx * TILE, ty * TILE, TILE, px.into_iter(), doc),
                None => progress.damaged(layer),
            }
        }
        return Ok(());
    }
    let Some(c) = ov.get("chunk") else { return Ok(()) };
    let r = ov.get("rect").cloned().unwrap_or(Value::Null);
    let n = |k: &str| r.get(k).and_then(Value::as_i64).unwrap_or(0) as i32;
    let (x0, y0, w, h) = (n("x"), n("y"), n("width"), n("height"));
    let bytes = chunk(chunks, c)?;
    // A PNG carries its own size; a float image must match the rect.
    let want = float.then_some((w.max(0) as u32, h.max(0) as u32));
    match decode(bytes, float, want, space) {
        Some((pw, px)) => paste_off_canvas(pixels, x0, y0, pw as i32, px.into_iter(), doc),
        None => progress.damaged(layer),
    }
    Ok(())
}
