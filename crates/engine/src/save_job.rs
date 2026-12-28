//! The slow part of a save, away from the editing thread, and what one save
//! leaves for the next: the encoded tiles and the page's picture, so only
//! what changed is composited and encoded again.

use crate::{APP_VERSION, EngineError, damage};
use onepaint_doc::Document;
use onepaint_formats::{Asset, ChunkCache, SaveParts, export};
use onepaint_raster::{Rect, TILE};
use rayon::prelude::*;
use std::sync::{Arc, Mutex};

/// What the last save made.
#[derive(Default)]
pub(crate) struct SaveCache {
    chunks: ChunkCache,
    page: Option<Page>,
}

/// The whole drawing as straight 8-bit RGBA, and the document it shows (its
/// tiles are shared, and holding them keeps the comparison by address sound).
struct Page {
    doc: Document,
    rgba: Vec<u8>,
    /// `rgba` as the file's full-size PNG, once one is made.
    png: Option<Vec<u8>>,
}

/// A save's slow part, made by [`crate::Session::prepare_save`]: the page's
/// picture and the encode. It owns a snapshot of the document (tiles are
/// shared copy-on-write), so it runs on any thread while editing goes on.
pub struct SaveJob {
    pub(crate) doc: Document,
    /// What the pictures show, when it differs from `doc` (smart filters
    /// applied, spatial adjustments rendered).
    pub(crate) shown: Option<Document>,
    pub(crate) cache: Arc<Mutex<SaveCache>>,
    /// Carry the full-size picture ([`crate::Preferences::save_picture`]).
    pub(crate) picture: bool,
    /// Custom tips and grains the path brushes use (happypaint v0.241.26).
    pub(crate) assets: Vec<Asset>,
}

impl SaveJob {
    /// The `.happypaint` bytes. Tiles unchanged since this session's last
    /// save reuse their encoded chunks and their part of the picture.
    pub fn run(self) -> Result<Vec<u8>, EngineError> {
        // Held to the end: a second save of the same drawing waits its turn.
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let (w, h) = (self.doc.width, self.doc.height);
        let p3 = is_p3(&self.doc);
        let mut page = Page::of(self.shown.unwrap_or_else(|| self.doc.clone()), cache.page.take());
        let thumb = onepaint_formats::thumbnail_of_rgba8(&page.rgba, w, h, 320, 240, p3).ok();
        // What Export PNG makes at 100 %: DPI and colour profile included.
        if self.picture && page.png.is_none() {
            page.png = export::encode_png(&page.rgba, w, h, self.doc.dpi, p3).ok();
        }
        let picture = page.png.as_deref().filter(|_| self.picture);
        let parts = SaveParts { thumbnail_jpeg: thumb.as_deref(), composite_png: picture, assets: &self.assets };
        let bytes = onepaint_formats::write_happypaint_parts(&self.doc, &parts, APP_VERSION, &mut cache.chunks)?;
        cache.page = Some(page);
        Ok(bytes)
    }
}

fn is_p3(doc: &Document) -> bool {
    doc.color_space == "display-p3"
}

impl Page {
    fn of(doc: Document, last: Option<Page>) -> Self {
        let (stale, mut rgba, png) = match last.and_then(|l| Some((stale_tiles(&l.doc, &doc)?, l.rgba, l.png))) {
            Some(kept) => kept,
            None => (doc.bounds().tiles().collect(), vec![0; doc.width as usize * doc.height as usize * 4], None),
        };
        let png = png.filter(|_| stale.is_empty());
        let p3 = is_p3(&doc);
        let fresh: Vec<_> = stale
            .into_par_iter()
            .filter_map(|(tx, ty)| {
                let at = doc.bounds().intersect(&Rect::from_tile(tx, ty))?;
                let mut px = onepaint_compose::composite_tile(&doc, tx, ty, None);
                doc.space().convert(&mut px, onepaint_color::Space::Linear);
                Some((at, export::page_rgba8(&px, p3)))
            })
            .collect();
        for (at, px) in fresh {
            for y in at.y..at.bottom() {
                let src = (((y - at.y) * TILE) * 4) as usize;
                let dst = (y as usize * doc.width as usize + at.x as usize) * 4;
                let n = at.w as usize * 4;
                rgba[dst..dst + n].copy_from_slice(&px[src..src + n]);
            }
        }
        Self { doc, rgba, png }
    }
}

/// The page's tiles that may look different in `b` than in `a`; `None`: all.
fn stale_tiles(a: &Document, b: &Document) -> Option<Vec<(i32, i32)>> {
    let same_page = (a.width, a.height, a.depth) == (b.width, b.height, b.depth)
        && a.dpi == b.dpi
        && a.color_space == b.color_space
        // Paper, pigment model and so on; what doesn't show is in there too,
        // but changes rarely.
        && a.extra == b.extra;
    if !same_page {
        return None;
    }
    let changed = damage::between(&a.root, &b.root)?;
    Some(b.bounds().tiles().filter(|k| changed.contains(k)).collect())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use crate::{Command, Session};
    use onepaint_color::Rgba;
    use onepaint_stroke::StrokePoint;

    #[test]
    fn a_stroke_redraws_only_its_tiles_of_the_picture() {
        let mut s = Session::new(1024, 1024, Some(Rgba::WHITE));
        let before = s.doc().clone();
        assert_eq!(super::stale_tiles(&before, s.doc()), Some(Vec::new()));
        s.stroke_begin(StrokePoint::at(600.0, 100.0, 1.0, 0.0));
        s.stroke_extend(&[StrokePoint::at(620.0, 100.0, 1.0, 16.0)]);
        s.stroke_end();
        assert_eq!(super::stale_tiles(&before, s.doc()), Some(vec![(2, 0)]));
        s.execute(Command::Undo).unwrap();
        assert_eq!(super::stale_tiles(&before, s.doc()), Some(Vec::new()));
        let mut other = s.doc().clone();
        other.extra.insert("paper".into(), true.into());
        assert_eq!(super::stale_tiles(&before, &other), None, "the paper covers the page");
    }
}
