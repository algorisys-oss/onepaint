//! File formats: the native `.happypaint` container (v1–v11 read; written as
//! v9, v10 with float tiles or v11 with tiled relief) and PNG/JPEG helpers.
//! See `docs/specs/05-file-format.md`.

pub mod asl;
pub mod atomic;
pub mod book;
pub mod brushes;
pub mod export;
pub mod export_preview;
pub mod happy_rec;
pub mod icc_embed;
mod image;
pub mod palette;
pub mod pdf;
mod png_strips;
mod progress;
pub mod psd;
pub mod psd_adjust;
pub mod psd_desc;
pub mod psd_effects;
mod psd_enc;
pub mod psd_fill;
pub mod psd_source;
mod psd_write;
pub mod tiff_cmyk;
mod tile_float;
pub use tile_float::{FloatFormat, FloatTile, decode as decode_float_tile, encode as encode_float_tile};
pub mod video;
pub mod zip;

pub use atomic::write_atomic;
pub use image::*;
pub use progress::Progress;

use onepaint_color::Space;
use onepaint_doc::{BlendMode, Depth, Document, Extra, Group, Layer, Node};
use onepaint_raster::{Rect, Surface, TILE, Tile, pack_key, unpack_key};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::Arc;

mod blobs;
pub mod font;
pub use blobs::{HappySource, assets_of};
pub mod container;
mod overflow;
pub use container::{
    FLAG_CHECKSUMS, HEAD_BYTES_V12, HEADER_BYTES, MAGIC, SavedPicture, VERSION, VERSION_LEGACY, app_stamp, header, is_newer_version,
    parse_version, read_saved_picture, read_thumbnail, refuse_newer, seal_v12,
};
use container::{chunk, parse};

/// CRC-32 (IEEE, as ZIP and PNG), for the chunk and manifest checksums.
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut c = flate2::Crc::new();
    c.update(bytes);
    c.sum()
}
pub const MIME: &str = "application/x-happypaint";
pub const EXTENSION: &str = "happypaint";

#[derive(Debug, thiserror::Error)]
pub enum FormatError {
    #[error("not a .happypaint file")]
    BadMagic,
    #[error("This file was made by a newer version (file format {0}). Update onepaint to open it.")]
    UnsupportedVersion(u16),
    #[error("file is truncated or corrupt: {0}")]
    Corrupt(String),
    #[error("image error: {0}")]
    Image(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("cancelled")]
    Cancelled,
    /// Past a budget in [`limits`]: the message is for the user as-is.
    #[error("{0}")]
    TooLarge(String),
    /// Needs a feature this version can't read; the message is for the user as-is.
    #[error("{0}")]
    Unsupported(String),
    /// A later onepaint saved it (happypaint v0.241.23).
    #[error("This file was saved by a newer version of onepaint (v{written_by}); this is v{running}. Update onepaint to open it.")]
    Newer { written_by: String, running: String },
}

pub(crate) fn corrupt(s: impl Into<String>) -> FormatError {
    FormatError::Corrupt(s.into())
}

/// Raw RFC 1951 deflate (no zlib header), as `CompressionStream('deflate-raw')`.
pub fn deflate_raw(data: &[u8]) -> Vec<u8> {
    deflate_raw_at(data, 6)
}

/// [`deflate_raw`] at a compression level, 0–9.
pub(crate) fn deflate_raw_at(data: &[u8], level: u32) -> Vec<u8> {
    let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::new(level));
    // Writing into a Vec cannot fail.
    let _ = e.write_all(data);
    e.finish().unwrap_or_default()
}

pub fn inflate_raw(data: &[u8]) -> Result<Vec<u8>, FormatError> {
    let mut out = Vec::new();
    flate2::read::DeflateDecoder::new(data).read_to_end(&mut out)?;
    Ok(out)
}

/// Budgets a file must fit before its manifest is trusted (happypaint
/// `storage/container-guard.ts`, review F10): generous for any real drawing,
/// small enough that a broken or hostile file fails with a message instead of
/// a huge allocation.
pub mod limits {
    /// Largest manifest, inflated. A 300-layer tiled drawing is a few MB.
    pub const MAX_MANIFEST_BYTES: usize = 256 * 1024 * 1024;
    /// Largest canvas side.
    pub const MAX_CANVAS_SIDE: u64 = 32_768;
    /// Layer-tree budgets.
    pub const MAX_NODES: usize = 50_000;
    pub const MAX_DEPTH: usize = 64;
}

/// [`inflate_raw`] that gives up once the output passes `max` bytes.
pub fn inflate_raw_max(data: &[u8], max: usize, what: &str) -> Result<Vec<u8>, FormatError> {
    let mut out = Vec::new();
    flate2::read::DeflateDecoder::new(data)
        .take(max as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|_| corrupt(format!("this {what} is damaged (its contents would not unpack)")))?;
    if out.len() > max {
        return Err(FormatError::TooLarge(format!("This {what} is too large to open (its contents unpack past {} MB).", max >> 20)));
    }
    Ok(out)
}

/// Inflate and parse a manifest within [`limits::MAX_MANIFEST_BYTES`].
pub(crate) fn read_manifest(deflated: &[u8], what: &str) -> Result<Value, FormatError> {
    let v: Value = serde_json::from_slice(&inflate_raw_max(deflated, limits::MAX_MANIFEST_BYTES, what)?).map_err(|e| {
        // serde_json stops at 128 levels of JSON, about 64 of groups.
        if e.to_string().contains("recursion limit") {
            FormatError::TooLarge(format!("This {what} nests groups too deeply to open."))
        } else {
            FormatError::Json(e)
        }
    })?;
    if !v.is_object() {
        return Err(corrupt(format!("this {what} has no document inside")));
    }
    Ok(v)
}

/// The canvas size from a manifest's `doc`: whole numbers in 1 ..= [`limits::MAX_CANVAS_SIDE`].
fn canvas_size(d: &Map<String, Value>, what: &str) -> Result<(u32, u32), FormatError> {
    let get = |k: &str| d.get(k).and_then(Value::as_u64);
    let (w, h) = (get("width"), get("height"));
    match (w, h) {
        (Some(w), Some(h)) if (1..=limits::MAX_CANVAS_SIDE).contains(&w) && (1..=limits::MAX_CANVAS_SIDE).contains(&h) => {
            Ok((w as u32, h as u32))
        }
        (None, _) | (_, None) => Err(corrupt(format!("{what} without a canvas size"))),
        _ => Err(FormatError::TooLarge(format!(
            "This {what} has an impossible canvas size ({} × {}).",
            d.get("width").unwrap_or(&Value::Null),
            d.get("height").unwrap_or(&Value::Null)
        ))),
    }
}

/// The layer tree fits [`limits::MAX_NODES`] and [`limits::MAX_DEPTH`].
/// Iterative, so checking a deep tree can't overflow the stack.
fn check_nodes(nodes: &[Value], what: &str) -> Result<(), FormatError> {
    let mut stack: Vec<(&[Value], usize)> = vec![(nodes, 1)];
    let mut count = 0usize;
    while let Some((list, depth)) = stack.pop() {
        if depth > limits::MAX_DEPTH {
            return Err(FormatError::TooLarge(format!("This {what} nests groups too deeply to open.")));
        }
        count += list.len();
        if count > limits::MAX_NODES {
            return Err(FormatError::TooLarge(format!("This {what} has too many layers to open.")));
        }
        for n in list {
            if let Some(children) = n.get("children").and_then(Value::as_array) {
                stack.push((children, depth + 1));
            }
        }
    }
    Ok(())
}

/// happypaint's dedup hash: two FNV-1a passes, `hex(a)-hex(b)` unpadded.
pub fn fnv_pair(bytes: &[u8]) -> String {
    let (mut a, mut b) = (0x811c_9dc5u32, 0xcbf2_9ce4u32);
    for &x in bytes {
        a = (a ^ x as u32).wrapping_mul(0x0100_0193);
        b = (b ^ x as u32).wrapping_mul(0x0100_0197);
    }
    format!("{a:x}-{b:x}")
}

const LEAF_KNOWN: &[&str] = &[
    "id",
    "name",
    "visible",
    "opacity",
    "blendMode",
    "clipped",
    "locked",
    "alphaLock",
    "inheritAlpha",
    "maskEnabled",
    "tiles",
    "bbox",
    "chunk",
    "maskTiles",
    "mask",
    "height",
    "heightTiles",
    "overflow",
];
const GROUP_KNOWN: &[&str] = &["id", "name", "visible", "opacity", "blendMode", "collapsed", "children"];

fn extras(o: &Map<String, Value>, known: &[&str]) -> Extra {
    o.iter().filter(|(k, _)| !known.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
}

fn s(o: &Map<String, Value>, k: &str) -> String {
    o.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn b(o: &Map<String, Value>, k: &str, d: bool) -> bool {
    o.get(k).and_then(Value::as_bool).unwrap_or(d)
}

fn f(o: &Map<String, Value>, k: &str, d: f64) -> f64 {
    o.get(k).and_then(Value::as_f64).unwrap_or(d)
}

/// Paste a decoded straight-sRGB RGBA8 image into a surface at (x, y), premultiplied linear.
#[allow(clippy::too_many_arguments)]
fn paste_color(s: &mut Surface, x: i32, y: i32, w: u32, h: u32, rgba: &[u8], clip: Rect, space: Space) {
    let r = Rect::new(x, y, w as i32, h as i32);
    let Some(ix) = r.intersect(&clip) else { return };
    let mut data = vec![0.0f32; (ix.w * ix.h * 4) as usize];
    for yy in 0..ix.h {
        for xx in 0..ix.w {
            let si = (((ix.y - y + yy) as u32 * w + (ix.x - x + xx) as u32) * 4) as usize;
            let p = space.from_srgb8([rgba[si], rgba[si + 1], rgba[si + 2], rgba[si + 3]]);
            let o = ((yy * ix.w + xx) * 4) as usize;
            data[o..o + 4].copy_from_slice(&p);
        }
    }
    s.write_rect(ix, &data);
}

/// A tile's or overflow's `fmt`: absent for PNG; an unknown one fails the
/// read (happypaint `floatFmtOf`).
pub(crate) fn float_fmt(v: &Value) -> Result<Option<FloatFormat>, FormatError> {
    match v.get("fmt") {
        None | Some(Value::Null) => Ok(None),
        Some(f) => {
            f.as_str().and_then(FloatFormat::parse).map(Some).ok_or_else(|| corrupt(format!("pixels stored in an unknown format ({f})")))
        }
    }
}

/// Masks store raw coverage in R (no transfer curve).
fn paste_mask(s: &mut Surface, x: i32, y: i32, w: u32, h: u32, rgba: &[u8], clip: Rect) {
    let r = Rect::new(x, y, w as i32, h as i32);
    let Some(ix) = r.intersect(&clip) else { return };
    for yy in 0..ix.h {
        for xx in 0..ix.w {
            let si = (((ix.y - y + yy) as u32 * w + (ix.x - x + xx) as u32) * 4) as usize;
            let m = rgba[si] as f32 / 255.0;
            s.set(ix.x + xx, ix.y + yy, [m, m, m, 1.0]);
        }
    }
}

/// Decode a layer's tile PNGs in parallel (spec 41), counting each on `progress`.
/// A tile that won't decode is left blank and its layer noted on `progress`
/// (happypaint v0.205.2, review F03): the rest of the layer, and the file,
/// still open. A chunk reference outside the file still fails the read.
fn read_tiles(
    chunks: &[u8],
    tiles: &[Value],
    doc: Rect,
    mask: bool,
    progress: &Progress,
    space: Space,
    layer: &str,
) -> Result<Surface, FormatError> {
    use rayon::prelude::*;
    let decoded: Vec<Option<Surface>> = tiles
        .par_iter()
        .map(|t| {
            progress.check()?;
            let key = t.get("key").and_then(Value::as_i64).ok_or_else(|| corrupt("tile without key"))?;
            let (tx, ty) = unpack_key((key & 0xffff_ffff) as u32);
            let Some(clip) = doc.intersect(&Rect::from_tile(tx, ty)) else {
                progress.advance(1);
                return Ok(None);
            };
            let c = chunk(chunks, t.get("chunk").ok_or_else(|| corrupt("tile without chunk"))?)?;
            if float_fmt(t)?.is_some() {
                // Exact samples (v10, review F07); the tile covers `clip`.
                let s = match tile_float::decode(c) {
                    Ok(f) if (f.width, f.height) == (clip.w as u32, clip.h as u32) => {
                        let mut s = Surface::new();
                        s.write_rect(clip, &f.pixels);
                        Some(s)
                    }
                    _ => {
                        progress.damaged(layer);
                        None
                    }
                };
                progress.advance(1);
                return Ok(s);
            }
            let Ok((w, h, rgba)) = decode_png_rgba8(c) else {
                progress.damaged(layer);
                progress.advance(1);
                // A missing mask tile hides (coverage 0); reveal instead, so
                // the damage can't hide the layer's pixels.
                if !mask {
                    return Ok(None);
                }
                let mut s = Surface::new();
                s.write_rect(clip, &[1.0f32; 4].repeat((clip.w * clip.h) as usize));
                return Ok(Some(s));
            };
            let mut s = Surface::new();
            if mask {
                paste_mask(&mut s, tx * TILE, ty * TILE, w, h, &rgba, clip);
            } else {
                paste_color(&mut s, tx * TILE, ty * TILE, w, h, &rgba, clip, space);
            }
            progress.advance(1);
            Ok(Some(s))
        })
        .collect::<Result<_, FormatError>>()?;
    // Each part holds one tile; later tiles win, as when pasted in order.
    let mut s = Surface::new();
    for part in decoded.into_iter().flatten() {
        for (tx, ty) in part.tile_keys() {
            s.set_tile(tx, ty, part.tile(tx, ty).cloned());
        }
    }
    Ok(s)
}

/// Tile entries under `nodes`, for the progress total.
fn count_tiles(nodes: &[Value]) -> u64 {
    nodes
        .iter()
        .map(|n| {
            let len = |k: &str| n.get(k).and_then(Value::as_array).map_or(0, |a| a.len() as u64);
            len("tiles") + len("maskTiles") + n.get("children").and_then(Value::as_array).map_or(0, |c| count_tiles(c))
        })
        .sum()
}

/// A mode onepaint can't composite yet keeps its name, so saving writes it
/// back (the extras are written after `blendMode`).
fn keep_raw_blend(o: &Map<String, Value>, parsed: BlendMode, extra: &mut onepaint_doc::Extra) {
    if let Some(raw) = o.get("blendMode").and_then(Value::as_str)
        && raw != parsed.as_str()
    {
        extra.insert(onepaint_doc::RAW_BLEND_KEY.into(), Value::String(raw.into()));
    }
}

pub(crate) fn read_node(
    v: &Value,
    chunks: &[u8],
    doc: Rect,
    progress: &Progress,
    space: Space,
    src: &mut HappySource,
) -> Result<Node, FormatError> {
    let mut o = v.as_object().ok_or_else(|| corrupt("node is not an object"))?.clone();
    blobs::lift_node(&mut o, chunks, src)?;
    let o = &o;
    if let Some(children) = o.get("children").and_then(Value::as_array) {
        let mut g = Group::new(&s(o, "name"));
        g.id = s(o, "id");
        g.visible = b(o, "visible", true);
        g.opacity = f(o, "opacity", 1.0) as f32;
        g.blend_mode = BlendMode::parse(&s(o, "blendMode"));
        g.collapsed = b(o, "collapsed", false);
        g.extra = extras(o, GROUP_KNOWN);
        keep_raw_blend(o, g.blend_mode, &mut g.extra);
        for c in children {
            g.children.push(read_node(c, chunks, doc, progress, space, src)?);
        }
        return Ok(Node::Group(g));
    }
    let mut l = Layer::new(&s(o, "name"));
    l.id = s(o, "id");
    l.visible = b(o, "visible", true);
    l.opacity = f(o, "opacity", 1.0) as f32;
    l.blend_mode = BlendMode::parse(&s(o, "blendMode"));
    l.clipped = b(o, "clipped", false);
    l.locked = b(o, "locked", false);
    l.alpha_lock = b(o, "alphaLock", false);
    l.inherit_alpha = b(o, "inheritAlpha", false);
    l.mask_enabled = b(o, "maskEnabled", true);
    l.extra = extras(o, LEAF_KNOWN);
    // Format v3 (before happypaint 0.64) held one text object as `text`;
    // v4 holds a list (`texts ?? (text ? [text] : undefined)`).
    if !l.extra.contains_key("texts")
        && l.extra.get("text").is_some_and(Value::is_object)
        && let Some(t) = l.extra.remove("text")
    {
        l.extra.insert("texts".into(), Value::Array(vec![t]));
    }
    keep_raw_blend(o, l.blend_mode, &mut l.extra);
    if let Some(kind) = l.extra.remove("adjustmentKind").and_then(|v| v.as_str().map(str::to_string)) {
        let params = l.extra.remove("adjustmentParams").and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        l.adjustment = Some(Box::new(onepaint_doc::Adjustment { kind, params }));
    }
    if let Some(tiles) = o.get("tiles").and_then(Value::as_array) {
        l.pixels = read_tiles(chunks, tiles, doc, false, progress, space, &l.name)?;
    } else if let (Some(bb), Some(c)) = (o.get("bbox"), o.get("chunk")) {
        match decode_png_rgba8(chunk(chunks, c)?) {
            Ok((w, h, rgba)) => {
                let x = bb.get("x").and_then(Value::as_i64).unwrap_or(0) as i32;
                let y = bb.get("y").and_then(Value::as_i64).unwrap_or(0) as i32;
                paste_color(&mut l.pixels, x, y, w, h, &rgba, doc, space);
            }
            Err(_) => progress.damaged(&l.name),
        }
    }
    if let Some(tiles) = o.get("maskTiles").and_then(Value::as_array) {
        l.mask = Some(read_tiles(chunks, tiles, doc, true, progress, space, &l.name)?);
    } else if let Some(c) = o.get("mask") {
        // A mask that won't decode is dropped, revealing the layer
        // (happypaint does the same); the layer is noted.
        match decode_png_rgba8(chunk(chunks, c)?) {
            Ok((w, h, rgba)) => {
                let mut m = Surface::new();
                paste_mask(&mut m, 0, 0, w, h, &rgba, doc);
                l.mask = Some(m);
            }
            Err(_) => progress.damaged(&l.name),
        }
    }
    if let Some(tiles) = o.get("heightTiles").and_then(Value::as_array) {
        // Tiled relief (v11): a tile that won't decode stays flat.
        let mut h = Surface::new();
        for t in tiles {
            let key = t.get("key").and_then(Value::as_i64).ok_or_else(|| corrupt("relief tile without key"))?;
            let (tx, ty) = unpack_key((key & 0xffff_ffff) as u32);
            let bytes = chunk(chunks, t.get("chunk").ok_or_else(|| corrupt("relief tile without chunk"))?)?;
            let Some(clip) = doc.intersect(&Rect::from_tile(tx, ty)) else { continue };
            match decode_png_dims(bytes).filter(|&d| d == (clip.w as u32, clip.h as u32)).map(|_| decode_height_png(bytes, clip)) {
                Some(Ok(part)) => {
                    for (kx, ky) in part.tile_keys() {
                        h.set_tile(kx, ky, part.tile(kx, ky).cloned());
                    }
                }
                _ => progress.damaged(&l.name),
            }
        }
        l.height = (h.tile_count() > 0).then_some(h);
    } else if let Some(c) = o.get("height") {
        let bytes = chunk(chunks, c)?;
        // A height PNG we can't read is kept verbatim and re-emitted.
        match decode_height_png(bytes, doc) {
            Ok(h) => l.height = (h.tile_count() > 0).then_some(h),
            Err(_) => {
                l.chunks.insert("height".into(), bytes.to_vec());
            }
        }
    }
    if let Some(ov) = o.get("overflow") {
        overflow::read(ov, chunks, &mut l.pixels, doc, space, progress, &l.name)?;
    }
    Ok(Node::Layer(l))
}

/// Read any `.happypaint` (generations 1–12) by key presence, never by version number.
pub fn read_happypaint(bytes: &[u8]) -> Result<Document, FormatError> {
    read_happypaint_with(bytes, &Progress::default())
}

/// [`read_happypaint`], counting tiles on `progress` and stopping with
/// [`FormatError::Cancelled`] once it is cancelled (spec 41).
pub fn read_happypaint_with(bytes: &[u8], progress: &Progress) -> Result<Document, FormatError> {
    read_happypaint_as(bytes, progress, None)
}

/// [`read_happypaint_with`], refusing a file a later onepaint than `running`
/// saved (happypaint v0.241.23) before any pixel is decoded.
pub fn read_happypaint_as(bytes: &[u8], progress: &Progress, running: Option<&str>) -> Result<Document, FormatError> {
    let p = parse(bytes)?;
    let m = p.manifest.as_object().ok_or_else(|| corrupt("manifest without doc"))?;
    let written_by = container::written_by(m);
    if let Some(running) = running {
        refuse_newer(written_by.as_deref(), running)?;
    }
    let mut src = HappySource { written_by, ..Default::default() };
    let mut d = p.manifest.get("doc").and_then(Value::as_object).ok_or_else(|| corrupt("manifest without doc"))?.clone();
    blobs::lift_doc(&mut d, p.chunks, &mut src)?;
    let d = &d;
    let (width, height) = canvas_size(d, "file")?;
    let mut doc = Document::new(width, height, None);
    doc.root.clear();
    doc.id = s(d, "id");
    doc.name = s(d, "name");
    doc.dpi = f(d, "dpi", 300.0);
    doc.color_space = if s(d, "colorSpace") == "display-p3" { "display-p3".into() } else { "srgb".into() };
    doc.depth = match d.get("depth").and_then(Value::as_str) {
        Some("8-bit") => Depth::Rgba8,
        Some("32-bit-float") => Depth::Rgba32F,
        Some(_) => Depth::Rgba16F,
        None => depth_before_selector(src.written_by.as_deref()),
    };
    doc.updated_at = f(d, "updatedAt", 0.0);
    doc.created_at = f(d, "createdAt", doc.updated_at);
    doc.extra = extras(d, &["id", "name", "width", "height", "dpi", "bitDepth", "colorSpace", "depth", "createdAt", "updatedAt", "pixels"]);
    let bounds = doc.bounds();
    let nodes = p.manifest.get("nodes").and_then(Value::as_array).ok_or_else(|| corrupt("manifest without nodes"))?;
    check_nodes(nodes, "file")?;
    progress.set_total(count_tiles(nodes));
    for n in nodes {
        doc.root.push(read_node(n, p.chunks, bounds, progress, doc.space(), &mut src)?);
    }
    doc.source = Some(Arc::new(src));
    Ok(doc)
}

/// JSON number: integral values print without a fraction, like JS.
fn num(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 1e15 { json!(v as i64) } else { json!((v * 1e6).round() / 1e6) }
}

/// Encoded tile chunks kept between writes of the same document, so a save
/// re-encodes only the tiles that changed (happypaint v0.205.0 reads back
/// only what changed). Tiles are copy-on-write `Arc`s: an untouched tile is
/// the same allocation, so a pointer check finds it. Holding the `Arc` keeps
/// the address from being reused by a different tile.
#[derive(Default)]
pub struct ChunkCache {
    map: HashMap<(String, u8, i32, i32), Cached>,
    /// The canvas and depth the chunks were made for; another page starts over.
    page: Option<(Rect, Depth)>,
}

struct Cached {
    tile: Option<Arc<Tile>>,
    clip: Rect,
    /// How the bytes were made: [`Variant`] as a number.
    variant: u8,
    hash: String,
    /// CRC-32 of `bytes`, for the chunk ref.
    crc: u32,
    bytes: Arc<[u8]>,
}

impl ChunkCache {
    /// Entries held (tests).
    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// What a tile chunk holds and how it is encoded; part of the cache check.
#[derive(Clone, Copy)]
enum Variant {
    ColorGamma = 0,
    ColorLinear = 1,
    F16 = 2,
    F32 = 3,
    Mask = 4,
    Height = 5,
    /// Off-canvas paint; also depends on the canvas and depth
    /// ([`ChunkCache::page`]).
    Overflow = 6,
}

/// A chunk's bytes and the ref it was written at.
type Stored = (Arc<[u8]>, Value);

/// One tile to store: its key, its part of the canvas, and the tile itself
/// (the cache's identity check).
struct Job<'a> {
    tx: i32,
    ty: i32,
    clip: Rect,
    tile: Option<&'a Arc<Tile>>,
}

pub(crate) struct Writer {
    /// The document's space: 8-bit colour tiles are saved as straight sRGB (spec 50).
    space: Space,
    /// A float drawing's colour tiles keep their exact samples (review F07).
    float: Option<FloatFormat>,
    /// `requires` features the file uses (see [`container::FEATURES`]).
    requires: std::collections::BTreeSet<&'static str>,
    chunks: Vec<u8>,
    /// Identical chunks are stored once: (hash, len) → bytes and their ref.
    dedup: HashMap<(String, usize), Vec<Stored>>,
    /// Last write's chunks, and this write's.
    old: ChunkCache,
    new: ChunkCache,
}

impl Writer {
    pub(crate) fn push(&mut self, data: &[u8]) -> Value {
        self.push_crc(data, crc32(data))
    }

    fn push_crc(&mut self, data: &[u8], crc: u32) -> Value {
        let r = json!({"offset": self.chunks.len(), "len": data.len(), "crc": crc});
        self.chunks.extend_from_slice(data);
        r
    }

    fn push_dedup(&mut self, hash: &str, bytes: &Arc<[u8]>, crc: u32) -> Value {
        let k = (hash.to_string(), bytes.len());
        if let Some((_, r)) = self.dedup.get(&k).and_then(|v| v.iter().find(|(b, _)| b[..] == bytes[..])) {
            return r.clone();
        }
        let r = self.push_crc(bytes, crc);
        self.dedup.entry(k).or_default().push((bytes.clone(), r.clone()));
        r
    }

    /// The tiles' chunks, in `jobs` order: each reused from the last write
    /// when the tile, its clip and its encoding are unchanged, the rest
    /// encoded by `enc` in parallel (encoding is the cost of a save). `None`
    /// from `enc` means nothing to store. Returns each stored tile's key,
    /// hash and chunk ref.
    fn chunks_for(
        &mut self,
        id: &str,
        variant: Variant,
        jobs: &[Job<'_>],
        enc: impl Fn(&Job<'_>) -> Result<Option<Vec<u8>>, FormatError> + Sync,
    ) -> Result<Vec<(i32, i32, String, Value)>, FormatError> {
        use rayon::prelude::*;
        // A layer's colour, mask, relief and off-canvas tiles each have their own slot.
        let slot = match variant {
            Variant::Mask => 1,
            Variant::Height => 2,
            Variant::Overflow => 3,
            _ => 0,
        };
        let hits: Vec<Option<Cached>> = jobs
            .iter()
            .map(|j| {
                self.old.map.remove(&(id.to_string(), slot, j.tx, j.ty)).filter(|c| {
                    c.variant == variant as u8
                        && c.clip == j.clip
                        && match (&c.tile, j.tile) {
                            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                            (None, None) => true,
                            _ => false,
                        }
                })
            })
            .collect();
        let fresh: Vec<Option<Cached>> = jobs
            .par_iter()
            .zip(hits.par_iter().map(Option::is_some))
            .map(|(j, hit)| {
                if hit {
                    return Ok(None);
                }
                Ok(enc(j)?.map(|bytes| Cached {
                    tile: j.tile.cloned(),
                    clip: j.clip,
                    variant: variant as u8,
                    hash: fnv_pair(&bytes),
                    crc: crc32(&bytes),
                    bytes: bytes.into(),
                }))
            })
            .collect::<Result<_, FormatError>>()?;
        let mut out = Vec::with_capacity(jobs.len());
        for ((j, hit), new) in jobs.iter().zip(hits).zip(fresh) {
            let Some(c) = hit.or(new) else { continue };
            let r = self.push_dedup(&c.hash, &c.bytes, c.crc);
            out.push((j.tx, j.ty, c.hash.clone(), r));
            self.new.map.insert((id.to_string(), slot, j.tx, j.ty), c);
        }
        Ok(out)
    }

    fn tiles(&mut self, id: &str, s: &Surface, doc: Rect, mask: bool) -> Result<Vec<Value>, FormatError> {
        let mut out = Vec::new();
        let space = self.space;
        let variant = match (mask, self.float, space) {
            (true, _, _) => Variant::Mask,
            (false, Some(FloatFormat::F16), _) => Variant::F16,
            (false, Some(FloatFormat::F32), _) => Variant::F32,
            (false, None, Space::Gamma) => Variant::ColorGamma,
            (false, None, Space::Linear) => Variant::ColorLinear,
        };
        let float = if mask { None } else { self.float };
        let mut jobs = Vec::new();
        for (tx, ty) in doc.tiles() {
            let Some(clip) = doc.intersect(&Rect::from_tile(tx, ty)) else {
                continue;
            };
            let tile = s.tile(tx, ty);
            if !mask && tile.is_none() {
                continue;
            }
            jobs.push(Job { tx, ty, clip, tile });
        }
        let enc = |j: &Job<'_>| -> Result<Option<Vec<u8>>, FormatError> {
            if !mask && j.tile.is_none_or(|t| t.is_empty()) {
                return Ok(None);
            }
            let r = j.clip;
            let px = s.read_rect(r);
            if let Some(fmt) = float {
                return tile_float::encode(&px, r.w as u32, r.h as u32, fmt).map(Some);
            }
            let mut rgba = Vec::with_capacity(px.len());
            for p in px.as_chunks::<4>().0.iter() {
                if mask {
                    let m = (p[0].clamp(0.0, 1.0) * 255.0).round_ties_even() as u8;
                    rgba.extend_from_slice(&[m, m, m, 255]);
                } else {
                    rgba.extend_from_slice(&space.to_srgb8([p[0], p[1], p[2], p[3]]));
                }
            }
            encode_png_rgba8(r.w as u32, r.h as u32, &rgba).map(Some)
        };
        for (tx, ty, hash, chunk) in self.chunks_for(id, variant, &jobs, enc)? {
            match float {
                Some(fmt) => {
                    out.push(json!({"key": pack_key(tx, ty), "hash": hash, "chunk": chunk, "fmt": fmt.as_str()}));
                }
                None => out.push(json!({"key": pack_key(tx, ty), "hash": hash, "chunk": chunk})),
            }
        }
        Ok(out)
    }

    fn height_tiles(&mut self, id: &str, h: &Surface, doc: Rect) -> Result<Vec<Value>, FormatError> {
        let mut jobs = Vec::new();
        for (tx, ty) in doc.tiles() {
            let tile = h.tile(tx, ty);
            if tile.is_none_or(|t| t.is_empty()) {
                continue;
            }
            let Some(clip) = doc.intersect(&Rect::from_tile(tx, ty)) else { continue };
            jobs.push(Job { tx, ty, clip, tile });
        }
        let stored = self.chunks_for(id, Variant::Height, &jobs, |j| encode_height_png(h, j.clip))?;
        Ok(stored.into_iter().map(|(tx, ty, hash, chunk)| json!({"key": pack_key(tx, ty), "hash": hash, "chunk": chunk})).collect())
    }

    /// The layer's paint off the canvas, within `rect`, ty-major then tx.
    fn overflow_tiles(&mut self, id: &str, s: &Surface, doc: Rect, rect: Rect) -> Result<Vec<Value>, FormatError> {
        let jobs: Vec<Job<'_>> = rect
            .tiles()
            .filter_map(|(tx, ty)| {
                let clip = rect.intersect(&Rect::from_tile(tx, ty))?;
                // A tile wholly on the canvas holds none of it.
                let off = doc.intersect(&clip) != Some(clip);
                s.tile(tx, ty).filter(|_| off).map(|t| Job { tx, ty, clip, tile: Some(t) })
            })
            .collect();
        let (space, float) = (self.space, self.float);
        let stored = self.chunks_for(id, Variant::Overflow, &jobs, |j| overflow::encode_tile(s, doc, rect, (j.tx, j.ty), space, float))?;
        Ok(stored.into_iter().map(|(x, y, _, chunk)| json!({"x": x, "y": y, "chunk": chunk})).collect())
    }

    fn node(&mut self, n: &Node, doc: Rect, src: Option<&HappySource>) -> Result<Value, FormatError> {
        let mut o = Map::new();
        let (id, name, visible, opacity, mode) = (n.id(), n.name(), n.visible(), n.opacity(), n.blend_mode());
        o.insert("id".into(), json!(id));
        o.insert("name".into(), json!(name));
        o.insert("visible".into(), json!(visible));
        o.insert("opacity".into(), num(opacity as f64));
        o.insert("blendMode".into(), json!(mode.as_str()));
        match n {
            Node::Group(g) => {
                for (k, v) in &g.extra {
                    o.insert(k.clone(), v.clone());
                }
                if blobs::lower_psd(&mut o, self, src) {
                    self.requires.insert(container::FEATURE_PSD_COMPACT);
                }
                if g.collapsed {
                    o.insert("collapsed".into(), json!(true));
                }
                let children = g.children.iter().map(|c| self.node(c, doc, src)).collect::<Result<Vec<_>, _>>()?;
                o.insert("children".into(), Value::Array(children));
            }
            Node::Layer(l) => {
                o.insert("clipped".into(), json!(l.clipped));
                o.insert("locked".into(), json!(l.locked));
                o.insert("alphaLock".into(), json!(l.alpha_lock));
                // Preserved extras keep their relative order, ahead of maskEnabled and pixels (F:274-294).
                let mut extra = l.extra.clone();
                let metallic = extra.remove("metallic");
                if let Some(m) = metallic {
                    o.insert("metallic".into(), m);
                }
                o.insert("inheritAlpha".into(), json!(l.inherit_alpha));
                for (k, v) in extra {
                    o.insert(k, v);
                }
                if blobs::lower_psd(&mut o, self, src) {
                    self.requires.insert(container::FEATURE_PSD_COMPACT);
                }
                if let Some(a) = &l.adjustment {
                    o.insert("adjustmentKind".into(), json!(a.kind));
                    o.insert("adjustmentParams".into(), serde_json::to_value(&a.params)?);
                }
                if !l.mask_enabled {
                    o.insert("maskEnabled".into(), json!(false));
                }
                // Adjustment layers carry no pixels of their own (PE:7403-7412).
                if l.adjustment.is_none() {
                    let tiles = self.tiles(&l.id, &l.pixels, doc, false)?;
                    o.insert("tiles".into(), Value::Array(tiles));
                }
                if let Some(m) = &l.mask {
                    let mt = self.tiles(&l.id, m, doc, true)?;
                    o.insert("maskTiles".into(), Value::Array(mt));
                }
                if let Some(h) = &l.height {
                    // 256² tiles, only where there is relief (v11, review F14).
                    let tiles = self.height_tiles(&l.id, h, doc)?;
                    if !tiles.is_empty() {
                        o.insert("heightTiles".into(), Value::Array(tiles));
                    }
                } else if let Some(h) = l.chunks.get("height") {
                    let r = self.push(h);
                    o.insert("height".into(), r);
                }
                if l.adjustment.is_none()
                    && let Some(rect) = overflow::bounds(&l.pixels, doc)
                {
                    let tiles = self.overflow_tiles(&l.id, &l.pixels, doc, rect)?;
                    let mut ov = json!({"rect": {"x": rect.x, "y": rect.y, "width": rect.w, "height": rect.h}, "tiles": tiles});
                    if let Some(fmt) = self.float {
                        ov["fmt"] = json!(fmt.as_str());
                    }
                    self.requires.insert(container::FEATURE_OVERFLOW_TILES);
                    o.insert("overflow".into(), ov);
                }
            }
        }
        Ok(Value::Object(o))
    }
}

/// Write a `.happypaint` (generation 12). `thumbnail_jpeg` becomes the first chunk.
pub fn write_happypaint(doc: &Document, thumbnail_jpeg: Option<&[u8]>, app_version: &str) -> Result<Vec<u8>, FormatError> {
    write_happypaint_cached(doc, thumbnail_jpeg, app_version, &mut ChunkCache::default())
}

/// [`write_happypaint`], reusing `cache`'s chunks for tiles unchanged since
/// the last write with it, and leaving this write's chunks there for the next.
pub fn write_happypaint_cached(
    doc: &Document,
    thumbnail_jpeg: Option<&[u8]>,
    app_version: &str,
    cache: &mut ChunkCache,
) -> Result<Vec<u8>, FormatError> {
    write_happypaint_parts(doc, &SaveParts { thumbnail_jpeg, ..Default::default() }, app_version, cache)
}

/// A brush tip, paper grain or font a drawing carries (`doc.assets`,
/// happypaint v0.241.26–27).
#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    /// `tip`, `grain` or `font`.
    pub kind: String,
    pub id: String,
    pub name: Option<String>,
    /// Hex SHA-256 of `bytes` (fonts).
    pub sha256: Option<String>,
    /// Tips and grains: raw square 8-bit maps. Fonts: the font file.
    pub bytes: Arc<[u8]>,
}

/// What a `.happypaint` carries beside its layers.
#[derive(Clone, Copy, Default)]
pub struct SaveParts<'a> {
    /// A small JPEG for file browsers (≤ 320 × 240).
    pub thumbnail_jpeg: Option<&'a [u8]>,
    /// The whole drawing at full size as an 8-bit PNG, what Export PNG makes
    /// (happypaint v0.241.28), so other apps and versions that can't read the
    /// layers can still show it. Saves write one; auto-saves don't.
    pub composite_png: Option<&'a [u8]>,
    /// Assets to carry beyond those the document already holds (an id
    /// already there is kept as it is).
    pub assets: &'a [Asset],
}

/// [`write_happypaint_cached`] with pictures and assets.
pub fn write_happypaint_parts(
    doc: &Document,
    pictures: &SaveParts<'_>,
    app_version: &str,
    cache: &mut ChunkCache,
) -> Result<Vec<u8>, FormatError> {
    let float = match doc.depth {
        Depth::Rgba8 => None,
        Depth::Rgba16F => Some(FloatFormat::F16),
        Depth::Rgba32F => Some(FloatFormat::F32),
    };
    let mut w = Writer {
        space: doc.space(),
        float,
        requires: Default::default(),
        chunks: Vec::new(),
        dedup: HashMap::new(),
        old: std::mem::take(cache),
        new: ChunkCache { page: Some((doc.bounds(), doc.depth)), ..Default::default() },
    };
    if w.old.page != w.new.page {
        w.old.map.clear();
    }
    let src = HappySource::of(doc);
    // Chunk order as happypaint writes it: pictures, assets, the PSD shell, nodes.
    let thumb = pictures.thumbnail_jpeg.map(|t| w.push(t));
    let composite =
        pictures.composite_png.map(|p| json!({"chunk": w.push(p), "type": "image/png", "width": doc.width, "height": doc.height}));
    let mut d = Map::new();
    d.insert("id".into(), json!(doc.id));
    d.insert("name".into(), json!(doc.name));
    d.insert("width".into(), json!(doc.width));
    d.insert("height".into(), json!(doc.height));
    d.insert("dpi".into(), num(doc.dpi));
    d.insert("bitDepth".into(), json!(doc.depth.bit_depth()));
    d.insert("colorSpace".into(), json!(doc.color_space));
    d.insert("depth".into(), json!(doc.depth.as_str()));
    for (k, v) in &doc.extra {
        d.insert(k.clone(), v.clone());
    }
    blobs::lower_assets(&mut d, &mut w, src);
    blobs::add_assets(&mut d, &mut w, pictures.assets);
    if blobs::lower_psd(&mut d, &mut w, src) {
        w.requires.insert(container::FEATURE_PSD_COMPACT);
    }
    d.insert("pixels".into(), container::pixel_conventions());
    d.insert("createdAt".into(), num(doc.created_at));
    d.insert("updatedAt".into(), num(doc.updated_at));
    let bounds = doc.bounds();
    let nodes = doc.root.iter().map(|n| w.node(n, bounds, src)).collect::<Result<Vec<_>, _>>()?;
    let mut m = Map::new();
    m.insert("app".into(), json!(app_stamp(app_version)));
    if !w.requires.is_empty() {
        let min = w
            .requires
            .iter()
            .filter_map(|r| container::FEATURES.iter().find(|(k, _)| k == r).map(|(_, v)| *v))
            .max_by_key(|v| parse_version(v))
            .unwrap_or_default();
        m.insert("requires".into(), json!(w.requires.iter().collect::<Vec<_>>()));
        m.insert("minApp".into(), json!(min));
    }
    m.insert("doc".into(), Value::Object(d));
    if let Some(t) = thumb {
        m.insert("thumbnail".into(), t);
    }
    if let Some(c) = composite {
        m.insert("composite".into(), c);
    }
    m.insert("nodes".into(), Value::Array(nodes));
    let manifest = deflate_raw(&serde_json::to_vec(&Value::Object(m))?);
    *cache = w.new;
    Ok(seal_v12(FLAG_CHECKSUMS, &manifest, &w.chunks))
}

/// Impasto height as a full-canvas PNG (`height-codec.ts`): `q = h/16 · 65535`,
/// R = high byte, G = low byte. `None` when the field is flat.
pub fn encode_height_png(field: &Surface, doc: Rect) -> Result<Option<Vec<u8>>, FormatError> {
    if field.tile_count() == 0 || doc.is_empty() {
        return Ok(None);
    }
    let (w, h) = (doc.w as usize, doc.h as usize);
    let data = field.read_rect(doc);
    let mut rgb = vec![0u8; w * h * 3];
    let mut any = false;
    for (i, px) in rgb.as_chunks_mut::<3>().0.iter_mut().enumerate() {
        let v = data[i * 4];
        any |= v > 0.0;
        let q = pack_height(v);
        px[0] = (q >> 8) as u8;
        px[1] = (q & 0xff) as u8;
    }
    if !any {
        return Ok(None);
    }
    let err = |e: png::EncodingError| FormatError::Image(e.to_string());
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, doc.w as u32, doc.h as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut wr = enc.write_header().map_err(err)?;
        wr.write_image_data(&rgb).map_err(err)?;
    }
    Ok(Some(out))
}

/// A PNG's size from its header, without decoding it.
fn decode_png_dims(bytes: &[u8]) -> Option<(u32, u32)> {
    let info = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().ok()?;
    let i = info.info();
    Some((i.width, i.height))
}

/// The inverse of [`encode_height_png`]; pixels outside `doc` are dropped.
/// The depth of a file that names none (happypaint v0.241.33
/// `depthBeforeSelector`): versions before 0.47.0 painted in 8 bits only,
/// so their files open as 8-bit; later ones (and `dev`) take the default.
pub fn depth_before_selector(app: Option<&str>) -> Depth {
    match app.and_then(container::parse_version) {
        Some(v) if v < [0, 47, 0] => Depth::Rgba8,
        _ => Depth::Rgba16F,
    }
}

/// A height as its 16-bit store value, rounded to nearest (happypaint
/// v0.241.34 `packHeight`): heights reopen as the nearest half-float, often
/// a hair below the stored step, and truncating lost a step on every
/// reopen-and-save.
pub fn pack_height(v: f32) -> u32 {
    ((v / HEIGHT_STORE_MAX).clamp(0.0, 1.0) * 65535.0).round() as u32
}

pub fn decode_height_png(bytes: &[u8], doc: Rect) -> Result<Surface, FormatError> {
    let (w, h, rgba) = decode_png_rgba8(bytes)?;
    let mut s = Surface::new();
    for y in 0..(h as i32).min(doc.h) {
        for x in 0..(w as i32).min(doc.w) {
            let i = ((y as u32 * w + x as u32) * 4) as usize;
            let q = ((rgba[i] as u32) << 8) | rgba[i + 1] as u32;
            if q > 0 {
                let v = q as f32 / 65535.0 * HEIGHT_STORE_MAX;
                s.set(doc.x + x, doc.y + y, [v; 4]);
            }
        }
    }
    Ok(s)
}

const HEIGHT_STORE_MAX: f32 = 16.0;
