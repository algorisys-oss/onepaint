//! The `.happypaint` container: header, manifest, chunk area, and the rules a
//! reader applies before it trusts any of them (happypaint
//! `storage/happypaint-file.ts` and `docs/file-format-spec.md`).
//!
//! Generation 12 (happypaint v0.241.22), written now:
//!
//! ```text
//! 0   4  "HPNT"
//! 4   2  version = 12
//! 6   2  flags (0x0001: chunk refs carry `crc`)
//! 8   4  headerLen (20; a reader skips any later header fields)
//! 12  4  manifestLen
//! 16  4  headCrc = crc32(header with bytes 16..20 zeroed ‖ manifest)
//! headerLen      manifest (deflate-raw JSON)
//! …              chunk area, to the end of the file (no trailer)
//! ```
//!
//! Generations 1–11 are read: a 12-byte header (magic, version, flags,
//! manifestLen) and, with flag 0x0001, an 8-byte `HPCK` + CRC trailer.

use crate::{FormatError, corrupt, crc32, read_manifest};
use serde_json::{Map, Value};

pub const MAGIC: &[u8; 4] = b"HPNT";
/// The generation written, and the newest read.
pub const VERSION: u16 = 12;
/// The last generation with the 12-byte header and the `HPCK` trailer.
pub const VERSION_LEGACY: u16 = 11;
/// The legacy header.
pub const HEADER_BYTES: usize = 12;
/// The generation-12 header as written.
pub const HEAD_BYTES_V12: usize = 20;
const HEAD_CRC_AT: usize = 16;
const MAX_HEADER_BYTES: usize = 65_536;

// Header flags (happypaint v0.211.4), in two classes like PNG's ancillary and
// critical chunks. Bits 0–7 are optional: a reader that doesn't know one
// ignores it. Bits 8–15 are required: a reader refuses a file that sets one it
// doesn't know, rather than open it and drop data on the next save.
/// Optional: chunk refs carry `crc` (and, up to generation 11, the file ends
/// with the `HPCK` trailer).
pub const FLAG_CHECKSUMS: u16 = 0x0001;
const REQUIRED_FLAGS: u16 = 0xff00;
/// Required bits this reader understands: none defined yet.
const KNOWN_REQUIRED_FLAGS: u16 = 0x0000;
pub(crate) const TRAILER_MAGIC: &[u8; 4] = b"HPCK";
const TRAILER_BYTES: usize = 8;

/// Features a file can list in `requires`, with the first happypaint version
/// that reads each (`FEATURE_MIN_APP`). Everything else is baseline.
pub const FEATURES: &[(&str, &str)] = &[("psd-compact", "0.241.24"), ("overflow-tiles", "0.241.29")];
/// `requires` name: some PSD record is stored compactly (ZIP channels).
pub const FEATURE_PSD_COMPACT: &str = "psd-compact";
/// `requires` name: off-canvas pixels are stored as signed-grid tiles.
pub const FEATURE_OVERFLOW_TILES: &str = "overflow-tiles";

/// `doc.pixels`: how pixels are stored. A file that states anything else is
/// refused rather than misread.
pub fn pixel_conventions() -> Value {
    serde_json::json!({"tileSize": 256, "png": "straight", "float": "premultiplied-linear", "reliefRange": 16})
}

/// The 12-byte legacy header: magic, u16 version, u16 flags, u32 manifest
/// length; all little-endian.
pub fn header(version: u16, flags: u16, manifest_len: u32) -> [u8; 12] {
    let mut h = [0u8; 12];
    h[..4].copy_from_slice(MAGIC);
    h[4..6].copy_from_slice(&version.to_le_bytes());
    h[6..8].copy_from_slice(&flags.to_le_bytes());
    h[8..12].copy_from_slice(&manifest_len.to_le_bytes());
    h
}

/// A whole generation-12 file: header, `manifest` (already deflated) and the
/// chunk area.
pub fn seal_v12(flags: u16, manifest: &[u8], chunks: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEAD_BYTES_V12 + manifest.len() + chunks.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&(HEAD_BYTES_V12 as u32).to_le_bytes());
    out.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(manifest);
    let crc = crc32(&out);
    out[HEAD_CRC_AT..HEAD_CRC_AT + 4].copy_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(chunks);
    out
}

/// A generation-12 header's CRC: the header with the CRC field zeroed, then
/// the manifest.
pub fn head_crc(header: &[u8], manifest: &[u8]) -> u32 {
    let mut c = flate2::Crc::new();
    c.update(&header[..HEAD_CRC_AT]);
    c.update(&[0; 4]);
    c.update(&header[HEAD_CRC_AT + 4..]);
    c.update(manifest);
    c.sum()
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32_at(b: &[u8], at: usize) -> usize {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize
}

fn refuse(msg: impl Into<String>) -> FormatError {
    FormatError::Unsupported(msg.into())
}

/// Where the manifest and chunk area sit, from the header alone.
struct Layout {
    flags: u16,
    manifest: std::ops::Range<usize>,
    chunk_end: usize,
}

fn layout(bytes: &[u8]) -> Result<Layout, FormatError> {
    if bytes.len() < HEADER_BYTES || &bytes[..4] != MAGIC {
        return Err(FormatError::BadMagic);
    }
    let version = u16_at(bytes, 4);
    if version > VERSION {
        return Err(FormatError::UnsupportedVersion(version));
    }
    let flags = u16_at(bytes, 6);
    let past_end = || corrupt("its contents run past the end of the file");
    if version > VERSION_LEGACY {
        if bytes.len() < HEAD_BYTES_V12 {
            return Err(corrupt("its header is cut short"));
        }
        let head = u32_at(bytes, 8);
        if !(HEAD_BYTES_V12..=MAX_HEADER_BYTES).contains(&head) {
            return Err(corrupt("its header is unreadable"));
        }
        let len = u32_at(bytes, 12);
        let end = head.checked_add(len).filter(|&e| len > 0 && e <= bytes.len()).ok_or_else(past_end)?;
        if head_crc(&bytes[..head], &bytes[head..end]) != u32_at(bytes, HEAD_CRC_AT) as u32 {
            return Err(corrupt("its layer list failed its checksum"));
        }
        return Ok(Layout { flags, manifest: head..end, chunk_end: bytes.len() });
    }
    // Generations ≤ 11: the trailer sits past the last chunk, where older
    // readers never look. A file cut short has lost it; its manifest is then
    // read unverified, and each chunk still answers to its own `crc`.
    let trailer = flags & FLAG_CHECKSUMS != 0
        && bytes.len() >= HEADER_BYTES + TRAILER_BYTES
        && &bytes[bytes.len() - TRAILER_BYTES..bytes.len() - 4] == TRAILER_MAGIC;
    let chunk_end = if trailer { bytes.len() - TRAILER_BYTES } else { bytes.len() };
    let len = u32_at(bytes, 8);
    let end = HEADER_BYTES.checked_add(len).filter(|&e| e <= chunk_end).ok_or_else(past_end)?;
    if trailer && u32_at(bytes, chunk_end + 4) as u32 != crc32(&bytes[..end]) {
        return Err(corrupt("its layer list failed its checksum"));
    }
    Ok(Layout { flags, manifest: HEADER_BYTES..end, chunk_end })
}

pub(crate) struct Parsed<'a> {
    pub manifest: Value,
    pub chunks: &'a [u8],
}

/// A `.happypaint` file's manifest (tests and tools).
pub fn manifest_of(bytes: &[u8]) -> Result<Value, FormatError> {
    parse(bytes).map(|p| p.manifest)
}

pub(crate) fn parse(bytes: &[u8]) -> Result<Parsed<'_>, FormatError> {
    let l = layout(bytes)?;
    if l.flags & REQUIRED_FLAGS & !KNOWN_REQUIRED_FLAGS != 0 {
        return Err(refuse("This file was made by a newer version and uses features this version can't read. Update onepaint to open it."));
    }
    let manifest = read_manifest(&bytes[l.manifest.clone()], "file")?;
    check_policy(&manifest)?;
    Ok(Parsed { manifest, chunks: &bytes[l.manifest.end..l.chunk_end] })
}

/// `requires`, `doc.pixels`, `doc.colorSpace` and `doc.depth`: a file that
/// needs more than this reader knows is refused, naming what it needs.
fn check_policy(m: &Value) -> Result<(), FormatError> {
    if let Some(r) = m.get("requires") {
        let names = r
            .as_array()
            .and_then(|a| a.iter().map(Value::as_str).collect::<Option<Vec<_>>>())
            .ok_or_else(|| corrupt("its feature list is unreadable"))?;
        let unknown: Vec<String> =
            names.iter().filter(|n| !FEATURES.iter().any(|(k, _)| k == *n)).map(|n| n.chars().take(40).collect()).collect();
        if !unknown.is_empty() {
            let min = m
                .get("minApp")
                .and_then(Value::as_str)
                .map(|v| format!(" (happypaint {} or later reads it)", v.chars().take(20).collect::<String>()))
                .unwrap_or_default();
            return Err(refuse(format!(
                "This file uses features this version of onepaint can't read ({}){min}. Update onepaint to open it.",
                unknown.join(", ")
            )));
        }
    }
    let Some(d) = m.get("doc").and_then(Value::as_object) else { return Ok(()) };
    if let Some(p) = d.get("pixels") {
        let conv = pixel_conventions();
        let ok = p.as_object().is_some_and(|p| conv.as_object().is_some_and(|c| c.iter().all(|(k, v)| p.get(k).is_none_or(|x| x == v))));
        if !ok {
            return Err(refuse("This file stores its pixels in a layout this version of onepaint can't read. Update onepaint to open it."));
        }
    }
    if let Some(c) = d.get("colorSpace")
        && !matches!(c.as_str(), Some("srgb" | "display-p3"))
    {
        return Err(refuse(format!("This file uses a colour space this version of onepaint can't show ({c}).")));
    }
    if let Some(c) = d.get("depth")
        && !matches!(c.as_str(), Some("8-bit" | "16-bit-float" | "32-bit-float"))
    {
        return Err(refuse(format!("This file uses a colour depth this version of onepaint can't show ({c}).")));
    }
    Ok(())
}

/// A chunk's bytes. One that runs past the end of the file (a file cut short)
/// or whose bytes don't match its stored `crc` reads as empty: the decoders
/// fail on it, and the damage path blanks only that part (happypaint
/// v0.211.4, v0.241.22). A ref that isn't two whole non-negative numbers is
/// refused.
pub(crate) fn chunk<'a>(chunks: &'a [u8], r: &Value) -> Result<&'a [u8], FormatError> {
    let bad = || corrupt("a layer's pixels point outside the file");
    let off = r.get("offset").and_then(Value::as_u64).ok_or_else(bad)? as usize;
    let len = r.get("len").and_then(Value::as_u64).ok_or_else(bad)? as usize;
    let Some(data) = off.checked_add(len).filter(|&e| e <= chunks.len()).map(|e| &chunks[off..e]) else {
        return Ok(&[]);
    };
    match r.get("crc").and_then(Value::as_u64) {
        Some(c) if c != u64::from(crc32(data)) => Ok(&[]),
        _ => Ok(data),
    }
}

/// The JPEG thumbnail, if the file has one.
pub fn read_thumbnail(bytes: &[u8]) -> Result<Option<Vec<u8>>, FormatError> {
    let p = parse(bytes)?;
    match p.manifest.get("thumbnail") {
        Some(r) => Ok(Some(chunk(p.chunks, r)?.to_vec()).filter(|t| !t.is_empty())),
        None => Ok(None),
    }
}

/// The full-size picture a generation-12 file carries (happypaint v0.241.28):
/// what the drawing looks like, as an 8-bit PNG.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedPicture {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// The drawing's name, when it has one.
    pub name: Option<String>,
}

const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// The manifest's `composite` entry as a chunk ref and size, or `None` when it
/// is missing or malformed (never a refusal).
pub(crate) fn composite_ref(m: &Value) -> Option<(&Value, u32, u32)> {
    let c = m.get("composite")?.as_object()?;
    if c.get("type").and_then(Value::as_str) != Some("image/png") {
        return None;
    }
    let r = c.get("chunk")?;
    r.get("offset")?.as_u64()?;
    if r.get("len")?.as_u64()? == 0 {
        return None;
    }
    if r.get("crc").is_some_and(|c| c.as_u64().is_none()) {
        return None;
    }
    let side = |k: &str| c.get(k).and_then(Value::as_u64).filter(|v| (1..=1 << 20).contains(v)).map(|v| v as u32);
    Some((r, side("width")?, side("height")?))
}

/// The saved picture of a generation-12 file, read without decoding the
/// drawing, so a file this version refuses (a later generation, a feature it
/// doesn't know) can still be shown. `None` when there is none, or it is
/// damaged.
pub fn read_saved_picture(bytes: &[u8]) -> Option<SavedPicture> {
    if bytes.len() < HEAD_BYTES_V12 || &bytes[..4] != MAGIC || u16_at(bytes, 4) <= VERSION_LEGACY {
        return None;
    }
    let head = u32_at(bytes, 8);
    let len = u32_at(bytes, 12);
    if !(HEAD_BYTES_V12..=MAX_HEADER_BYTES).contains(&head) || !(1..=crate::limits::MAX_MANIFEST_BYTES).contains(&len) {
        return None;
    }
    let end = head.checked_add(len).filter(|&e| e <= bytes.len())?;
    let m = read_manifest(&bytes[head..end], "file").ok()?;
    let (r, width, height) = composite_ref(&m)?;
    let png = chunk(&bytes[end..], r).ok()?;
    if !png.starts_with(PNG_SIGNATURE) {
        return None;
    }
    let name = m
        .get("doc")
        .and_then(|d| d.get("name"))
        .and_then(Value::as_str)
        .filter(|n| !n.trim().is_empty())
        .map(|n| n.chars().take(200).collect());
    Some(SavedPicture { png: png.to_vec(), width, height, name })
}

// ── Who wrote a file ──

/// The prefix onepaint writes in the manifest's `app`. happypaint compares a
/// bare `x.y.z` there against its own version; a prefixed stamp doesn't parse
/// for it, so a onepaint file never looks "newer" to happypaint, and onepaint
/// compares only against its own stamps (divergence 69).
pub const APP_STAMP_PREFIX: &str = "onepaint ";

/// The manifest's `app` for this build.
pub fn app_stamp(version: &str) -> String {
    format!("{APP_STAMP_PREFIX}{version}")
}

/// `x.y.z` as numbers (happypaint `parseVersion`): anything else, a
/// pre-release or `dev` included, is `None`.
pub fn parse_version(v: &str) -> Option<[u32; 3]> {
    let mut it = v.trim().split('.');
    let mut out = [0u32; 3];
    for slot in &mut out {
        let p = it.next()?;
        if p.is_empty() || p.len() > 6 || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *slot = p.parse().ok()?;
    }
    it.next().is_none().then_some(out)
}

/// `a` is a strictly later version than `b`; never when either is unknown.
pub fn is_newer_version(a: &str, b: &str) -> bool {
    matches!((parse_version(a), parse_version(b)), (Some(a), Some(b)) if a > b)
}

/// The onepaint version a file's `app` stamp names, when a onepaint wrote it.
pub fn onepaint_writer(app: &str) -> Option<&str> {
    app.strip_prefix(APP_STAMP_PREFIX)
}

/// Refuse a file a later onepaint wrote (happypaint `refuseNewerFile`): any
/// later version counts, even one that added nothing, so this one can never
/// save over a drawing it might not fully understand.
pub fn refuse_newer(app: Option<&str>, running: &str) -> Result<(), FormatError> {
    if let Some(v) = app.and_then(onepaint_writer)
        && is_newer_version(v, running)
    {
        return Err(FormatError::Newer { written_by: v.chars().take(40).collect(), running: running.into() });
    }
    Ok(())
}

/// The manifest's `app`, cut to 40 characters.
pub(crate) fn written_by(m: &Map<String, Value>) -> Option<String> {
    m.get("app").and_then(Value::as_str).map(|s| s.chars().take(40).collect())
}
