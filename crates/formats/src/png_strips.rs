//! PNG encoding across cores, for whole pages: a 4096 × 3072 picture took
//! seconds on one. The rows are cut into strips, each filtered and deflated
//! on its own; a sync flush ends each strip on a byte boundary, so the strips
//! join into one ordinary zlib stream (as pigz does).

use crate::FormatError;
use rayon::prelude::*;

/// Filtered bytes per strip: large enough that starting each with an empty
/// window costs well under 1 % in size.
const STRIP_BYTES: usize = 1 << 20;

/// Straight RGBA8 as a PNG, with its resolution in pixels per metre.
pub(crate) fn encode_rgba8(w: u32, h: u32, rgba: &[u8], ppm: u32) -> Result<Vec<u8>, FormatError> {
    let stride = w as usize * 4;
    if stride == 0 || h == 0 || rgba.len() != stride * h as usize {
        return Err(FormatError::Image("png size mismatch".into()));
    }
    let rows = (STRIP_BYTES / (stride + 1)).max(1);
    let last = (h as usize - 1) / rows;
    let strips = rgba
        .par_chunks(stride * rows)
        .enumerate()
        .map(|(i, strip)| {
            let above = (i > 0).then(|| &rgba[i * rows * stride - stride..i * rows * stride]);
            let raw = filter_rows(strip, above, stride);
            Ok((deflate_strip(&raw, i == last)?, adler32(&raw), raw.len()))
        })
        .collect::<Result<Vec<_>, FormatError>>()?;

    let mut out = Vec::with_capacity(strips.iter().map(|(z, ..)| z.len() + 12).sum::<usize>() + 128);
    out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    let mut head = Vec::with_capacity(13);
    head.extend_from_slice(&w.to_be_bytes());
    head.extend_from_slice(&h.to_be_bytes());
    head.extend_from_slice(&[8, 6, 0, 0, 0]); // 8 bits, RGBA, deflate, adaptive filters, not interlaced
    chunk(&mut out, b"IHDR", &[&head]);
    chunk(&mut out, b"pHYs", &[&ppm.to_be_bytes(), &ppm.to_be_bytes(), &[1]]);
    let sum = strips.iter().fold(1, |s, (_, a, n)| adler32_combine(s, *a, *n)).to_be_bytes();
    for (i, (z, ..)) in strips.iter().enumerate() {
        let (start, end): (&[u8], &[u8]) = (if i == 0 { &[0x78, 0x9c] } else { &[] }, if i == last { &sum } else { &[] });
        chunk(&mut out, b"IDAT", &[start, z, end]);
    }
    chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], parts: &[&[u8]]) {
    let len: usize = parts.iter().map(|p| p.len()).sum();
    out.extend_from_slice(&(len as u32).to_be_bytes());
    let mut crc = flate2::Crc::new();
    for p in std::iter::once(&kind[..]).chain(parts.iter().copied()) {
        crc.update(p);
        out.extend_from_slice(p);
    }
    out.extend_from_slice(&crc.sum().to_be_bytes());
}

/// Each row behind its filter byte, with the filter whose output is nearest
/// zero (the PNG specification's heuristic).
fn filter_rows(strip: &[u8], above: Option<&[u8]>, stride: usize) -> Vec<u8> {
    let zero = vec![0u8; stride];
    let mut up = above.unwrap_or(&zero);
    let mut tries: [Vec<u8>; 5] = std::array::from_fn(|_| vec![0u8; stride]);
    let mut out = Vec::with_capacity(strip.len() + strip.len() / stride);
    for row in strip.chunks_exact(stride) {
        // `left` and `corner`: a pixel back on this row and the one above.
        let start = [0u8; 4];
        let left = || start.iter().chain(row);
        let corner = || start.iter().chain(up);
        let [none, sub, over, mean, paeth] = &mut tries;
        none.copy_from_slice(row);
        for ((o, x), a) in sub.iter_mut().zip(row).zip(left()) {
            *o = x.wrapping_sub(*a);
        }
        for ((o, x), b) in over.iter_mut().zip(row).zip(up) {
            *o = x.wrapping_sub(*b);
        }
        for (((o, x), a), b) in mean.iter_mut().zip(row).zip(left()).zip(up) {
            *o = x.wrapping_sub(((*a as u16 + *b as u16) / 2) as u8);
        }
        for ((((o, x), a), b), c) in paeth.iter_mut().zip(row).zip(left()).zip(up).zip(corner()) {
            *o = x.wrapping_sub(predict(*a, *b, *c));
        }
        let cost = |t: &[u8]| t.iter().map(|&v| (v as i8).unsigned_abs() as u32).sum::<u32>();
        let best = (0..tries.len()).min_by_key(|&i| cost(&tries[i])).unwrap_or(0);
        out.push(best as u8);
        out.extend_from_slice(&tries[best]);
        up = row;
    }
    out
}

/// The Paeth predictor.
fn predict(a: u8, b: u8, c: u8) -> u8 {
    let (ia, ib, ic) = (a as i16, b as i16, c as i16);
    let (pa, pb, pc) = ((ib - ic).abs(), (ia - ic).abs(), (ia + ib - 2 * ic).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Raw deflate, ended by a sync flush, or by the final block for the `last` strip.
fn deflate_strip(raw: &[u8], last: bool) -> Result<Vec<u8>, FormatError> {
    use flate2::{Compress, Compression, FlushCompress, Status};
    let err = |e: flate2::CompressError| FormatError::Image(e.to_string());
    let mut z = Compress::new(Compression::default(), false);
    let mut out = Vec::with_capacity(raw.len() / 2 + 1024);
    let flush = if last { FlushCompress::Finish } else { FlushCompress::Sync };
    loop {
        let status = z.compress_vec(&raw[z.total_in() as usize..], &mut out, flush).map_err(err)?;
        // Room left over means everything pending was written.
        let done = if last { status == Status::StreamEnd } else { z.total_in() as usize == raw.len() && out.len() < out.capacity() };
        if done {
            return Ok(out);
        }
        out.reserve(raw.len() / 4 + 1024);
    }
}

const ADLER: u32 = 65_521;

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    // The most bytes before `b` could overflow.
    for part in data.chunks(5552) {
        for &x in part {
            a += x as u32;
            b += a;
        }
        a %= ADLER;
        b %= ADLER;
    }
    b << 16 | a
}

/// The checksum of two runs joined, the second `len` bytes long.
fn adler32_combine(first: u32, second: u32, len: usize) -> u32 {
    let (m, n) = (ADLER as u64, len as u64 % ADLER as u64);
    let ((a1, b1), (a2, b2)) = ((first as u64 & 0xffff, first as u64 >> 16), (second as u64 & 0xffff, second as u64 >> 16));
    let a = (a1 + a2 + m - 1) % m;
    let b = (b1 + b2 + n * (a1 + m - 1)) % m;
    (b << 16 | a) as u32
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn noise(n: usize, seed: u32) -> Vec<u8> {
        let mut h = seed;
        (0..n)
            .map(|i| {
                h ^= h << 13;
                h ^= h >> 17;
                h ^= h << 5;
                // Smooth runs and noisy ones, so every filter gets picked.
                if (i / 5000).is_multiple_of(2) { h as u8 } else { (i / 7) as u8 }
            })
            .collect()
    }

    #[test]
    fn decodes_to_the_same_pixels_whatever_the_strips() {
        // One row, one strip exactly, many strips, a short last one, rows wider than a strip.
        for (w, h) in [(1u32, 1u32), (3, 7), (1024, 255), (1024, 256), (1000, 1003), (300_000, 3)] {
            let rgba = noise((w * h * 4) as usize, w ^ h | 1);
            let png = encode_rgba8(w, h, &rgba, 11811).unwrap();
            let (dw, dh, got) = crate::decode_png_rgba8(&png).unwrap();
            assert_eq!((dw, dh), (w, h));
            assert!(got == rgba, "{w} x {h}");
        }
    }

    #[test]
    fn incompressible_strips_are_complete() {
        let mut h = 9u32;
        let rgba: Vec<u8> = (0..700 * 900 * 4)
            .map(|_| {
                h = h.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (h >> 24) as u8
            })
            .collect();
        let (_, _, got) = crate::decode_png_rgba8(&encode_rgba8(700, 900, &rgba, 1).unwrap()).unwrap();
        assert!(got == rgba);
    }

    #[test]
    fn checksums_join() {
        let d = noise(200_001, 5);
        for cut in [0, 1, 5552, 65_521, 131_042, 200_000, 200_001] {
            assert_eq!(adler32_combine(adler32(&d[..cut]), adler32(&d[cut..]), d.len() - cut), adler32(&d), "cut at {cut}");
        }
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    }

    #[test]
    fn a_wrong_size_is_an_error() {
        assert!(encode_rgba8(2, 2, &[0; 15], 1).is_err());
        assert!(encode_rgba8(0, 2, &[], 1).is_err());
    }
}
