//! What the planner keeps between frames, so panel clips, feathered and
//! vector masks, prepared adjustments and tile opacity are worked out once.

use crate::program::Coverage;
use onepaint_raster::Tile;
use std::sync::Arc;

/// A panel clip as the planner caches it.
#[derive(Clone)]
pub(crate) enum Clip {
    Full,
    Empty,
    Partial(Arc<Coverage>),
}

/// State the planner keeps between frames (spec 44): panel coverage by panel
/// spec and tile, so a panel border isn't rasterized, nor its coverage tile
/// uploaded, on every frame. Owned by the session; plans without one
/// recompute everything.
#[derive(Default)]
pub struct PlanCache {
    coverage: std::sync::Mutex<std::collections::HashMap<(u64, i32, i32), Clip>>,
    /// Prepared adjustments by kind, params and document frame, so LUTs,
    /// ramps and pattern tiles are built once, not per tile and frame.
    adjust: std::sync::Mutex<std::collections::HashMap<u64, PreparedAdjust>>,
    /// Whether a tile is fully opaque, by its address (the `Weak` keeps the
    /// address from being reused while the entry lives).
    opaque: std::sync::Mutex<std::collections::HashMap<usize, (std::sync::Weak<Tile>, bool)>>,
    /// Feathered mask tiles by the mask tiles they read (held weakly, so a
    /// freed address can't match), the feather, the tile and the document size.
    feather: std::sync::Mutex<std::collections::HashMap<u64, Feathered>>,
    /// Flattened vector masks by their JSON, and their coverage by mask and tile.
    vflat: std::sync::Mutex<std::collections::HashMap<String, Arc<crate::vmask::Flat>>>,
    vcover: std::sync::Mutex<std::collections::HashMap<(u64, i32, i32), VCover>>,
}

/// A vector mask's coverage of one tile, as the planner keeps it.
#[derive(Clone, Debug)]
pub enum VCover {
    Empty,
    Full,
    Partial(Arc<Tile>),
}

/// Cached vector mask coverage tiles kept at most; past this the cache starts over.
const MAX_CACHED_VCOVER: usize = 4096;

type Feathered = (Vec<Option<std::sync::Weak<Tile>>>, Option<Arc<Tile>>);

/// Cached feathered mask tiles kept at most; past this the cache starts over.
const MAX_CACHED_FEATHER: usize = 1024;

type PreparedAdjust = (Arc<onepaint_filters::Prepared>, Arc<onepaint_filters::gpu::GpuAdjust>);

/// Cached adjustments kept at most; past this the cache starts over.
const MAX_CACHED_ADJUST: usize = 256;

/// Cached coverage entries kept at most; past this the cache starts over.
const MAX_CACHED_CLIPS: usize = 4096;
/// Cached opacity flags kept at most (dead tiles are dropped first).
const MAX_CACHED_OPAQUE: usize = 1 << 16;

/// Every pixel's alpha is exactly 1 (f16 0x3c00).
fn is_opaque(t: &Tile) -> bool {
    t.is_opaque()
}

impl PlanCache {
    pub(crate) fn get(&self, key: &(u64, i32, i32)) -> Option<Clip> {
        self.coverage.lock().ok()?.get(key).cloned()
    }

    pub(crate) fn put(&self, key: (u64, i32, i32), c: Clip) {
        if let Ok(mut m) = self.coverage.lock() {
            if m.len() >= MAX_CACHED_CLIPS {
                m.clear();
            }
            m.insert(key, c);
        }
    }

    pub(crate) fn adjust(&self, key: u64, make: impl FnOnce() -> Option<PreparedAdjust>) -> Option<PreparedAdjust> {
        if let Some(hit) = self.adjust.lock().ok().and_then(|m| m.get(&key).cloned()) {
            return Some(hit);
        }
        let v = make()?;
        let Ok(mut m) = self.adjust.lock() else { return Some(v) };
        if m.len() >= MAX_CACHED_ADJUST {
            m.clear();
        }
        // Another thread may have prepared it meanwhile: share theirs.
        Some(m.entry(key).or_insert(v).clone())
    }

    /// The feathered mask tile `make` builds from the `window` tiles, unless
    /// one was built from the same tiles before.
    pub(crate) fn feathered(&self, key: u64, window: &[Option<Arc<Tile>>], make: impl FnOnce() -> Option<Arc<Tile>>) -> Option<Arc<Tile>> {
        let same = |w: &[Option<std::sync::Weak<Tile>>]| {
            w.len() == window.len()
                && w.iter().zip(window).all(|(a, b)| match (a, b) {
                    (None, None) => true,
                    (Some(a), Some(b)) => a.strong_count() > 0 && std::ptr::eq(a.as_ptr(), Arc::as_ptr(b)),
                    _ => false,
                })
        };
        if let Some(hit) = self.feather.lock().ok().and_then(|m| m.get(&key).filter(|e| same(&e.0)).map(|e| e.1.clone())) {
            return hit;
        }
        let v = make();
        if let Ok(mut m) = self.feather.lock() {
            if m.len() >= MAX_CACHED_FEATHER {
                m.clear();
            }
            m.insert(key, (window.iter().map(|t| t.as_ref().map(Arc::downgrade)).collect(), v.clone()));
        }
        v
    }

    /// `v`'s coverage of tile `(tx, ty)`, flattened once per mask.
    pub(crate) fn vector_cover(&self, v: &onepaint_doc::VectorMask, tx: i32, ty: i32) -> VCover {
        let json = v.key();
        let flat = {
            let hit = self.vflat.lock().ok().and_then(|m| m.get(&json).cloned());
            hit.unwrap_or_else(|| {
                let f = Arc::new(crate::vmask::flatten(v));
                if let Ok(mut m) = self.vflat.lock() {
                    if m.len() >= MAX_CACHED_ADJUST {
                        m.clear();
                    }
                    m.insert(json.clone(), f.clone());
                }
                f
            })
        };
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        json.hash(&mut h);
        let key = (h.finish(), tx, ty);
        if let Some(hit) = self.vcover.lock().ok().and_then(|m| m.get(&key).cloned()) {
            return hit;
        }
        let c = match crate::vmask::cover(&flat, tx, ty) {
            crate::vmask::Cover::Empty => VCover::Empty,
            crate::vmask::Cover::Full => VCover::Full,
            crate::vmask::Cover::Partial(t) => VCover::Partial(Arc::new(t)),
        };
        if let Ok(mut m) = self.vcover.lock() {
            if m.len() >= MAX_CACHED_VCOVER {
                m.clear();
            }
            m.insert(key, c.clone());
        }
        c
    }

    /// Whether every pixel of `t` has alpha exactly 1, cached by tile.
    pub(crate) fn opaque(&self, t: &Arc<Tile>) -> bool {
        let key = Arc::as_ptr(t) as usize;
        if let Some(hit) = self.opaque.lock().ok().and_then(|m| m.get(&key).filter(|(w, _)| w.strong_count() > 0).map(|e| e.1)) {
            return hit;
        }
        let v = is_opaque(t);
        if let Ok(mut m) = self.opaque.lock() {
            if m.len() >= MAX_CACHED_OPAQUE {
                m.retain(|_, (w, _)| w.strong_count() > 0);
                if m.len() >= MAX_CACHED_OPAQUE {
                    m.clear();
                }
            }
            m.insert(key, (Arc::downgrade(t), v));
        }
        v
    }

    /// Coverage entries held (tests).
    pub fn len(&self) -> usize {
        self.coverage.lock().map_or(0, |m| m.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
