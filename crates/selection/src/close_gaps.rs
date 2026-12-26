//! Close gaps: a flood fill that does not leak through small openings in line
//! art (happypaint `fill/close-gaps.ts`, v0.253.12).
//!
//! The input is a match mask over the canvas: set where a pixel matches the
//! seed colour, clear on a line. An opening up to `gap` px wide counts as
//! closed:
//!
//! 1. Thicken the lines by r = ⌈gap/2⌉ px, so line ends `gap` px apart touch.
//!    Steps alternate 4 and 8 neighbours (an octagon, near a circle), so
//!    diagonal openings close at about the same size as straight ones.
//! 2. Flood what is left from the seed. This cannot pass a closed opening.
//! 3. Grow the region back to the real lines, r + 1 steps. Every other area
//!    grows at the same time and a pixel goes to whichever arrives first, so
//!    in an opening the fill stops in the middle.
//!
//! A part of the shape narrower than the gap looks like an opening, so the
//! fill reaches only about r px into it.

use rayon::prelude::*;

/// The largest gap the UI offers, px.
pub const MAX_CLOSE_GAP: u32 = 32;

/// Matching, further than r from any line.
const OPEN: u8 = 0;
/// Not matching.
const LINE: u8 = 1;
/// Matching, within r of a line.
const NEAR: u8 = 2;
/// Open, and next to a `NEAR` pixel: where growing back starts.
const EDGE: u8 = 3;

const OURS: u8 = 1;
const THEIRS: u8 = 2;

/// The first four are the 4-neighbours.
const DIRS: [(i32, i32); 8] = [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)];

fn open(s: u8) -> bool {
    s == OPEN || s == EDGE
}

/// An inclusive box of pixels on a canvas `w` wide.
#[derive(Clone, Copy)]
struct Area {
    w: usize,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl Area {
    /// The pixel one step from `m`, if it is inside.
    fn step(&self, m: u32, d: (i32, i32)) -> Option<usize> {
        let (x, y) = ((m as usize % self.w) as i32 + d.0, (m as usize / self.w) as i32 + d.1);
        (x >= self.x0 && y >= self.y0 && x <= self.x1 && y <= self.y1).then(|| y as usize * self.w + x as usize)
    }
}

/// The region a gap-closing flood from (sx, sy) fills, non-zero where filled.
/// `None` when the seed is on a line, off the canvas, or in an area narrower
/// than the gap; the caller then floods plainly.
pub fn close_gaps_region(matches: &[u8], w: u32, h: u32, sx: i32, sy: i32, gap: u32) -> Option<Vec<u8>> {
    let (wu, n) = (w as usize, w as usize * h as usize);
    if sx < 0 || sy < 0 || sx as u32 >= w || sy as u32 >= h || matches.len() != n {
        return None;
    }
    let seed = sy as usize * wu + sx as usize;
    if matches[seed] == 0 {
        return None;
    }
    let r = gap.div_ceil(2);
    let all = Area { w: wu, x0: 0, y0: 0, x1: w as i32 - 1, y1: h as i32 - 1 };

    // 1. Thicken the lines. Only line pixels touching a match can spread.
    let mut st: Vec<u8> = matches.par_iter().map(|m| if *m == 0 { LINE } else { OPEN }).collect();
    let mut ring: Vec<u32> = matches
        .par_chunks(wu)
        .enumerate()
        .flat_map_iter(|(y, row)| {
            row.iter().enumerate().filter_map(move |(x, v)| {
                let m = y * wu + x;
                (*v == 0
                    && ((x > 0 && matches[m - 1] != 0)
                        || (x + 1 < wu && matches[m + 1] != 0)
                        || (y > 0 && matches[m - wu] != 0)
                        || (m + wu < n && matches[m + wu] != 0)))
                    .then_some(m as u32)
            })
        })
        .collect();
    let mut band: Vec<u32> = Vec::new();
    for k in 0..r {
        let mut next = Vec::new();
        for &m in &ring {
            for &d in &DIRS[..if k % 2 == 1 { 8 } else { 4 }] {
                if let Some(q) = all.step(m, d).filter(|q| st[*q] == OPEN) {
                    st[q] = NEAR;
                    next.push(q as u32);
                }
            }
        }
        band.extend_from_slice(&next);
        ring = next;
    }
    let mut edges: Vec<u32> = Vec::new();
    for &m in &band {
        for d in DIRS {
            if let Some(q) = all.step(m, d).filter(|q| st[*q] == OPEN) {
                st[q] = EDGE;
                edges.push(q as u32);
            }
        }
    }

    let start = nearest_open(&st, &all, seed as u32, r)?;
    let mut lab = vec![0u8; n];
    let filled = flood_open(&st, &mut lab, w as usize, h as usize, start as usize);

    // 3. Grow back, competing with every other area in reach.
    let pad = 2 * (r as i32 + 1);
    let near = Area {
        w: wu,
        x0: (filled.x0 - pad).max(0),
        y0: (filled.y0 - pad).max(0),
        x1: (filled.x1 + pad).min(all.x1),
        y1: (filled.y1 + pad).min(all.y1),
    };
    let (mut ours, mut theirs): (Vec<u32>, Vec<u32>) = edges.into_iter().partition(|m| lab[*m as usize] == OURS);
    theirs.retain(|m| near.step(*m, (0, 0)).is_some());
    let mut claimed: Vec<u32> = Vec::new();
    for k in 0..=r {
        let dirs = &DIRS[..if k % 2 == 1 { 8 } else { 4 }];
        // The others step first: a pixel both reach in one round is theirs,
        // so the fill stops a pixel short in an opening rather than leak.
        theirs = grow(&st, &mut lab, &near, &theirs, THEIRS, dirs);
        claimed.extend_from_slice(&theirs);
        ours = grow(&st, &mut lab, &near, &ours, OURS, dirs);
    }
    for m in claimed {
        lab[m as usize] = 0;
    }
    Some(lab)
}

/// The seed, or the closest open pixel when it sits in the thickened band
/// (a tap close to a line): over matching pixels, at most r + 1 steps away.
fn nearest_open(st: &[u8], all: &Area, seed: u32, r: u32) -> Option<u32> {
    if open(st[seed as usize]) {
        return Some(seed);
    }
    let mut seen = std::collections::HashSet::from([seed]);
    let mut front = vec![seed];
    for _ in 0..=r + 1 {
        let mut next = Vec::new();
        for &m in &front {
            for &d in &DIRS[..4] {
                let Some(q) = all.step(m, d).filter(|q| st[*q] != LINE) else { continue };
                if !seen.insert(q as u32) {
                    continue;
                }
                if open(st[q]) {
                    return Some(q as u32);
                }
                next.push(q as u32);
            }
        }
        front = next;
    }
    None
}

/// Step 2: label the 4-connected open area around `start`, a span at a time.
/// Returns its box.
fn flood_open(st: &[u8], lab: &mut [u8], w: usize, h: usize, start: usize) -> Area {
    let mut b = Area { w, x0: w as i32, y0: h as i32, x1: -1, y1: -1 };
    let mut stack = vec![start];
    while let Some(m) = stack.pop() {
        if lab[m] != 0 {
            continue;
        }
        let y = m / w;
        let (row, x) = (y * w, m % w);
        let free = |lab: &[u8], q: usize| lab[q] == 0 && open(st[q]);
        let (mut l, mut e) = (x, x);
        while l > 0 && free(lab, row + l - 1) {
            l -= 1;
        }
        while e + 1 < w && free(lab, row + e + 1) {
            e += 1;
        }
        lab[row + l..=row + e].fill(OURS);
        b = Area { w, x0: b.x0.min(l as i32), y0: b.y0.min(y as i32), x1: b.x1.max(e as i32), y1: b.y1.max(y as i32) };
        for ny in [y.wrapping_sub(1), y + 1] {
            if ny >= h {
                continue;
            }
            let mut in_run = false;
            for q in ny * w + l..=ny * w + e {
                let ok = free(lab, q);
                if ok && !in_run {
                    stack.push(q);
                }
                in_run = ok;
            }
        }
    }
    b
}

/// One step outward from `from` over the thickened band; returns what it took.
fn grow(st: &[u8], lab: &mut [u8], area: &Area, from: &[u32], id: u8, dirs: &[(i32, i32)]) -> Vec<u32> {
    let mut next = Vec::new();
    for &m in from {
        for &d in dirs {
            let Some(q) = area.step(m, d).filter(|q| lab[*q] == 0 && st[*q] == NEAR) else { continue };
            // A diagonal step may not squeeze between two line pixels: that
            // is how a 1 px diagonal line is drawn, and it would cross it.
            let line = |d| area.step(m, d).is_some_and(|s| st[s] == LINE);
            if d.0 != 0 && d.1 != 0 && line((d.0, 0)) && line((0, d.1)) {
                continue;
            }
            lab[q] = id;
            next.push(q as u32);
        }
    }
    next
}
