//! Font files a drawing carries (happypaint v0.241.27): the font as added,
//! TrueType, OpenType, WOFF or WOFF2. The text engine reads plain sfnt
//! (TrueType / OpenType / collections); WOFF 1 is unwrapped here (its tables
//! are zlib streams). WOFF2 needs brotli and glyph-table transforms and is
//! not read: text in such a font keeps its pixels.

use std::io::Read;

/// What a font file is, from its first four bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontKind {
    Sfnt,
    Woff,
    Woff2,
    Unknown,
}

pub fn font_kind(b: &[u8]) -> FontKind {
    match b.get(..4) {
        Some([0, 1, 0, 0] | b"OTTO" | b"true" | b"ttcf") => FontKind::Sfnt,
        Some(b"wOFF") => FontKind::Woff,
        Some(b"wOF2") => FontKind::Woff2,
        _ => FontKind::Unknown,
    }
}

fn be16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// The font as sfnt bytes the text engine reads, or `None` (WOFF2, damaged,
/// not a font).
pub fn to_sfnt(b: &[u8]) -> Option<Vec<u8>> {
    match font_kind(b) {
        FontKind::Sfnt => Some(b.to_vec()),
        FontKind::Woff => unwoff(b),
        _ => None,
    }
}

/// Every table is at most this large unpacked (a CJK font's `glyf` is ~20 MB).
const MAX_TABLE: u32 = 64 << 20;

fn unwoff(b: &[u8]) -> Option<Vec<u8>> {
    let flavor = be32(b, 4)?;
    let n = be16(b, 12)? as usize;
    if n == 0 || n > 512 {
        return None;
    }
    let mut tables = Vec::with_capacity(n);
    for i in 0..n {
        let e = 44 + i * 20;
        let (tag, off, clen, olen, sum) =
            (be32(b, e)?, be32(b, e + 4)? as usize, be32(b, e + 8)? as usize, be32(b, e + 12)?, be32(b, e + 16)?);
        if olen > MAX_TABLE || clen > olen as usize {
            return None;
        }
        let raw = b.get(off..off.checked_add(clen)?)?;
        let data = if clen < olen as usize {
            let mut out = Vec::with_capacity(olen as usize);
            flate2::read::ZlibDecoder::new(raw).take(olen as u64).read_to_end(&mut out).ok()?;
            out
        } else {
            raw.to_vec()
        };
        if data.len() != olen as usize {
            return None;
        }
        tables.push((tag, sum, data));
    }
    // The sfnt offset table, its records, then each table 4-byte aligned.
    let pow = (n as u32).ilog2();
    let search = 16u16 << pow;
    let mut out = Vec::new();
    out.extend_from_slice(&flavor.to_be_bytes());
    out.extend_from_slice(&(n as u16).to_be_bytes());
    out.extend_from_slice(&search.to_be_bytes());
    out.extend_from_slice(&(pow as u16).to_be_bytes());
    out.extend_from_slice(&((n as u16) * 16 - search).to_be_bytes());
    let mut at = 12 + 16 * n;
    for (tag, sum, data) in &tables {
        out.extend_from_slice(&tag.to_be_bytes());
        out.extend_from_slice(&sum.to_be_bytes());
        out.extend_from_slice(&(at as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        at += data.len().next_multiple_of(4);
    }
    for (_, _, data) in &tables {
        out.extend_from_slice(data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// A two-table sfnt and its WOFF: one table compressed, one stored.
    fn sample() -> (Vec<u8>, Vec<u8>) {
        let t1 = vec![7u8; 100];
        let t2 = b"abcd".to_vec();
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(&t1).unwrap();
        let c1 = z.finish().unwrap();
        let mut w = b"wOFF".to_vec();
        w.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        w.extend_from_slice(&0u32.to_be_bytes());
        w.extend_from_slice(&2u16.to_be_bytes());
        w.resize(44, 0);
        let d1 = 44 + 40;
        let d2 = d1 + c1.len();
        for (tag, off, clen, olen) in [(b"aaaa", d1, c1.len(), t1.len()), (b"bbbb", d2, t2.len(), t2.len())] {
            w.extend_from_slice(tag);
            for v in [off, clen, olen, 0x1234] {
                w.extend_from_slice(&(v as u32).to_be_bytes());
            }
        }
        w.extend_from_slice(&c1);
        w.extend_from_slice(&t2);
        let mut s = vec![0, 1, 0, 0, 0, 2, 0, 32, 0, 1, 0, 0];
        for (tag, off, len) in [(b"aaaa", 44, 100), (b"bbbb", 144, 4)] {
            s.extend_from_slice(tag);
            for v in [0x1234, off, len] {
                s.extend_from_slice(&(v as u32).to_be_bytes());
            }
        }
        s.extend_from_slice(&t1);
        s.extend_from_slice(&t2);
        (w, s)
    }

    #[test]
    fn woff_unwraps_to_the_sfnt() {
        let (woff, sfnt) = sample();
        assert_eq!(font_kind(&woff), FontKind::Woff);
        assert_eq!(to_sfnt(&woff).unwrap(), sfnt);
        assert_eq!(to_sfnt(&sfnt).unwrap(), sfnt, "sfnt passes through");
        assert_eq!(to_sfnt(b"wOF2...."), None);
        assert_eq!(to_sfnt(&woff[..60]), None, "cut short");
    }
}
