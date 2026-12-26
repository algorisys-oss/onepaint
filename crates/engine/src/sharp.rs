//! Sharp zoom (spec 66 V8): zoomed in past [`MIN_SCALE`], the visible part
//! of the document is composited again at screen resolution, with text and
//! vector layers drawn at that scale, so their edges stay sharp (happypaint
//! `computeRegionStage` / `ensureRegionDisplays`).
//!
//! Everything below the lowest root node holding a sharp layer is
//! composited at document resolution and enlarged as one backdrop (what the
//! canvas shows anyway); the stack from that node up is enlarged layer by
//! layer, sharp layers redrawn, and composited at the stage's size. That
//! stack must be one the compositor draws the same at any scale: no impasto,
//! vector masks, comic panels, knockout or position-bound adjustments. Layer
//! styles scale with the stage (their px sizes times the scale; not gradient
//! or pattern overlays or bevel texture, which sit on document positions),
//! the stage reaching past the view as far as they do. The paper's tooth
//! shades the finished stage at document positions, as it shades the
//! document. A job runs off the UI thread: [`Session::sharp_job`] takes what
//! it needs.

use onepaint_doc::styles::{EffectKind, LayerStyles, MAX_EFFECT_PX};
use onepaint_doc::{Document, Layer, Node};
use onepaint_filters::Kind;
use onepaint_raster::{Rect, Surface};
use onepaint_stroke::bezier::{Affine, PathSpec, affine};
use rayon::prelude::*;

use crate::Session;
use crate::path_ops::{Mix, read_paths, render_paths};

/// Device pixels per document pixel above which sharp layers are redrawn.
pub const MIN_SCALE: f64 = 1.25;
/// How long the view must rest before a stage is built (ms).
pub const SETTLE_MS: f64 = 120.0;
/// The largest stage side, in stage pixels.
pub const MAX_SIDE: u32 = 8192;

/// A visible region of the document composited at `scale` stage pixels per
/// document pixel: premultiplied f32 RGBA in the document's space, row-major.
#[derive(Clone, Debug)]
pub struct Stage {
    /// Document pixels of stage pixel (0, 0)'s corner.
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<f32>,
}

/// What a stage needs, owned, so it can be built on another thread.
pub struct SharpJob {
    doc: Document,
    start: usize,
    x: f64,
    y: f64,
    scale: f64,
    width: u32,
    height: u32,
    /// Stage pixels composited past each side, for layer styles' reach.
    pad: u32,
}

/// A layer drawn from its objects: text without balloons, or vector shapes
/// with plain strokes only.
pub fn is_sharp_layer(l: &Layer) -> bool {
    if l.adjustment.is_some() {
        return false;
    }
    if l.extra.contains_key("texts") {
        let texts = crate::text_ops::read_texts(l);
        return !texts.is_empty() && texts.iter().all(|t| t.balloon.is_none());
    }
    if l.extra.contains_key("paths") {
        let specs = read_paths(l);
        return !specs.is_empty() && specs.iter().all(onepaint_vector::render::is_vector_spec);
    }
    false
}

/// An adjustment whose effect on a pixel depends on that pixel alone (not
/// on where it is: no fills, noise or screentone).
fn pointwise(kind: &str) -> bool {
    Kind::parse(kind).is_some_and(|k| k.is_color() && !k.is_fill() && !matches!(k, Kind::Noise | Kind::Tone))
}

/// The soften the parser allows (`sanitizeEffect`).
const MAX_SOFTEN: f32 = 16.0;

/// Can `s` be drawn at `scale` by scaling its px sizes? Not overlays bound
/// to document positions, and nothing scaled past what the parser keeps.
fn styles_scale(s: &LayerStyles, scale: f64) -> bool {
    let k = scale as f32;
    s.effects.iter().filter(|e| e.active()).all(|e| {
        !matches!(e.kind, EffectKind::GradientOverlay | EffectKind::PatternOverlay)
            && !(e.kind == EffectKind::Bevel && e.bevel.texture_on)
            && e.size * k <= MAX_EFFECT_PX
            && e.distance * k <= MAX_EFFECT_PX
            && e.bevel.soften * k <= MAX_SOFTEN
    })
}

/// `s` with its px sizes times `scale`.
fn scaled_styles(s: &LayerStyles, scale: f64) -> LayerStyles {
    let k = scale as f32;
    let mut s = s.clone();
    for e in &mut s.effects {
        e.size *= k;
        e.distance *= k;
        e.bevel.soften *= k;
    }
    s
}

/// The furthest the styles in `n` reach, document px.
fn reach(n: &Node) -> i32 {
    let own = |st: Option<LayerStyles>| st.filter(LayerStyles::is_active).map_or(0, |s| s.reach());
    match n {
        Node::Group(g) if g.visible => g.children.iter().map(reach).fold(own(g.styles()), i32::max),
        Node::Layer(l) if l.visible => own(l.styles()),
        _ => 0,
    }
}

/// Does `n` composite the same, enlarged, at `scale`?
fn scale_free(n: &Node, scale: f64) -> bool {
    let styles_ok = |st: Option<LayerStyles>| st.is_none_or(|s| !s.is_active() || styles_scale(&s, scale));
    match n {
        Node::Group(g) => !g.visible || (styles_ok(g.styles()) && g.children.iter().all(|c| scale_free(c, scale))),
        Node::Layer(l) => {
            !l.visible
                || (styles_ok(l.styles())
                    && l.height.is_none()
                    && l.vector_mask().is_none_or(|v| !v.active())
                    && !l.extra.contains_key("panel")
                    && l.knockout().is_none()
                    && l.adjustment.as_ref().is_none_or(|a| pointwise(&a.kind)))
        }
    }
}

fn holds_sharp(n: &Node) -> bool {
    match n {
        Node::Group(g) => g.visible && g.children.iter().any(holds_sharp),
        Node::Layer(l) => l.visible && is_sharp_layer(l),
    }
}

/// The stage's size for `view` (document px: x, y, w, h) at `scale`.
fn stage_size(view: [f64; 4], scale: f64) -> (u32, u32) {
    ((view[2] * scale).ceil().max(1.0) as u32, (view[3] * scale).ceil().max(1.0) as u32)
}

impl Session {
    /// A job for a sharp stage of `view` (document px x, y, w, h; clipped to
    /// the canvas) at `scale` device px per document px, or `None` when
    /// nothing would change: not zoomed in enough, no sharp layer showing,
    /// a stack the compositor can't enlarge, or more than `max_px` stage
    /// pixels.
    pub fn sharp_job(&self, view: [f64; 4], scale: f64, max_px: u64) -> Option<SharpJob> {
        if !scale.is_finite() || scale <= MIN_SCALE {
            return None;
        }
        let doc = self.display_doc().into_owned();
        let (dw, dh) = (doc.width as f64, doc.height as f64);
        let x0 = view[0].max(0.0);
        let y0 = view[1].max(0.0);
        let x1 = (view[0] + view[2]).min(dw);
        let y1 = (view[1] + view[3]).min(dh);
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        // Whole stage pixels, starting on a whole document pixel.
        let (x0, y0) = (x0.floor(), y0.floor());
        let view = [x0, y0, x1.ceil() - x0, y1.ceil() - y0];
        let (width, height) = stage_size(view, scale);
        let mut start = doc.root.iter().position(holds_sharp)?;
        // A clipped layer needs its base.
        while start > 0 && matches!(&doc.root[start], Node::Layer(l) if l.clipped) {
            start -= 1;
        }
        if !doc.root[start..].iter().all(|n| scale_free(n, scale)) {
            return None;
        }
        // A blur or other spatial layer above a sharp one bakes it into its
        // document-resolution pixels: nothing would come out sharper.
        if !self.doc.root.iter().skip_while(|n| !holds_sharp(n)).all(|n| scale_free(n, scale)) {
            return None;
        }
        let r = doc.root[start..].iter().map(reach).max().unwrap_or(0);
        let pad = if r > 0 { (f64::from(r) * scale).ceil() as u32 + 2 } else { 0 };
        let (pw, ph) = (width + 2 * pad, height + 2 * pad);
        if pw > MAX_SIDE || ph > MAX_SIDE || u64::from(pw) * u64::from(ph) > max_px {
            return None;
        }
        Some(SharpJob { doc, start, x: view[0], y: view[1], scale, width, height, pad })
    }
}

impl SharpJob {
    /// The stage's place: document px of its corner, scale, size.
    pub fn key(&self) -> (f64, f64, f64, u32, u32) {
        (self.x, self.y, self.scale, self.width, self.height)
    }

    pub fn run(self) -> Stage {
        let SharpJob { doc, start, x, y, scale, width, height, pad } = self;
        let (space, mix) = (doc.space(), Mix::of(&doc));
        let p = f64::from(pad) / scale;
        let place = Place { x: x - p, y: y - p, scale, width: width + 2 * pad, height: height + 2 * pad };
        // Below: composited at document resolution, enlarged.
        let mut below = doc.clone();
        below.root.truncate(start);
        below.extra.remove("paper");
        let backdrop = {
            let r = place.source_rect();
            let mut buf = vec![0.0; (r.w * r.h * 4) as usize];
            let keys: Vec<(i32, i32)> =
                r.tiles().filter(|&(tx, ty)| Rect::from_tile(tx, ty).intersect(&below.bounds()).is_some()).collect();
            for ((tx, ty), tile) in onepaint_compose::composite_tiles(&below, &keys, None) {
                let Some(ix) = r.intersect(&Rect::from_tile(tx, ty)) else { continue };
                let t = tile.to_f32();
                for yy in ix.y..ix.bottom() {
                    let s = (((yy - ty * 256) * 256 + (ix.x - tx * 256)) * 4) as usize;
                    let d = (((yy - r.y) * r.w + (ix.x - r.x)) * 4) as usize;
                    let n = (ix.w * 4) as usize;
                    buf[d..d + n].copy_from_slice(&t[s..s + n]);
                }
            }
            place.enlarge(&buf, r)
        };
        let mut bl = Layer::new("backdrop");
        bl.pixels = backdrop;
        let mut root = vec![Node::Layer(bl)];
        root.extend(doc.root[start..].iter().map(|n| place.node(n, mix)));
        let paper = doc.paper();
        let dpi = doc.dpi;
        let stage = Document { width: place.width, height: place.height, root, extra: doc.clone_shallow().extra, ..doc };
        let padded = onepaint_compose::flatten(&stage, None);
        let mut pixels = crop(&padded, place.width, pad, width, height);
        if let Some(paper) = paper
            && let Some(tex) = onepaint_brush::paper::PaperTexture::new(&paper, dpi)
        {
            shade_paper(&mut pixels, &tex, paper.strength(), Place { x, y, scale, width, height }, space);
        }
        Stage { x, y, scale, width, height, pixels }
    }
}

/// The `width` × `height` stage inside `src` (`src_w` wide), `pad` in.
fn crop(src: &[f32], src_w: u32, pad: u32, width: u32, height: u32) -> Vec<f32> {
    if pad == 0 {
        return src.to_vec();
    }
    let (sw, p, w) = (src_w as usize, pad as usize, width as usize);
    (0..height as usize).flat_map(|j| &src[((j + p) * sw + p) * 4..((j + p) * sw + p + w) * 4]).copied().collect()
}

/// The paper's visible tooth on the stage, at the document positions of
/// its pixels (as `compose` shades the document: `paper::shade_tile`).
fn shade_paper(px: &mut [f32], tex: &onepaint_brush::paper::PaperTexture, strength: f64, at: Place, space: onepaint_color::Space) {
    let amt = onepaint_brush::paper::visible_amount(strength);
    if amt <= 0.0 {
        return;
    }
    let w = at.width as usize;
    px.par_chunks_mut(w * 4).enumerate().for_each(|(j, row)| {
        let dy = at.y + (j as f64 + 0.5) / at.scale;
        for (i, p) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if p[0] == 0.0 && p[1] == 0.0 && p[2] == 0.0 {
                continue;
            }
            let k = onepaint_brush::paper::shade_at(tex, amt, at.x + (i as f64 + 0.5) / at.scale, dy, space);
            for c in 0..3 {
                p[c] = (p[c] * k[c]).min(p[3]);
            }
        }
    });
}

/// Where the stage sits in the document.
#[derive(Clone, Copy)]
struct Place {
    x: f64,
    y: f64,
    scale: f64,
    width: u32,
    height: u32,
}

impl Place {
    /// Document pixels the stage reads, one more each side for the filter.
    fn source_rect(&self) -> Rect {
        let x0 = self.x.floor() as i32 - 1;
        let y0 = self.y.floor() as i32 - 1;
        let x1 = (self.x + self.width as f64 / self.scale).ceil() as i32 + 1;
        let y1 = (self.y + self.height as f64 / self.scale).ceil() as i32 + 1;
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }

    /// Document → stage.
    fn affine(&self) -> Affine {
        Affine { a: self.scale, b: 0.0, c: 0.0, d: self.scale, e: -self.x * self.scale, f: -self.y * self.scale }
    }

    fn node(&self, n: &Node, mix: Mix) -> Node {
        let scale = |st: Option<LayerStyles>| st.filter(LayerStyles::is_active).map(|s| scaled_styles(&s, self.scale));
        match n {
            Node::Group(g) => {
                let mut g = g.clone();
                g.children = g.children.iter().map(|c| self.node(c, mix)).collect();
                if let Some(s) = scale(g.styles()) {
                    g.set_styles(Some(s));
                }
                Node::Group(g)
            }
            Node::Layer(l) => {
                let mut l = self.layer(l, mix);
                if let Some(s) = scale(l.styles()) {
                    l.set_styles(Some(s));
                }
                Node::Layer(l)
            }
        }
    }

    fn layer(&self, l: &Layer, mix: Mix) -> Layer {
        let mut out = l.clone();
        if l.adjustment.is_some() || !l.visible {
            out.pixels = Surface::new();
        } else if is_sharp_layer(l) {
            out.pixels = self.draw(l, mix);
        } else {
            out.pixels = self.enlarge_surface(&l.pixels);
        }
        out.mask = l.mask.as_ref().map(|m| self.enlarge_surface(m));
        out
    }

    /// A sharp layer drawn at the stage's scale.
    fn draw(&self, l: &Layer, mix: Mix) -> Surface {
        let m = self.affine();
        if l.extra.contains_key("texts") {
            let specs: Vec<PathSpec> =
                crate::text_ops::read_texts(l).iter().flat_map(onepaint_text::outline::outline_specs).map(|s| affine(&s, &m)).collect();
            return render_paths(&specs, None, self.width, self.height, mix);
        }
        // Line jumps and arrowheads have least sizes in document px.
        let k = (m.a * m.d - m.b * m.c).abs().sqrt();
        let paths = read_paths(l);
        let specs: Vec<PathSpec> = onepaint_vector::connector_jumps::jumped(&paths)
            .iter()
            .map(|s| affine(&onepaint_stroke::arrowheads::zoomed(s, k), &m))
            .collect();
        let tree = onepaint_vector::tree::parse_tree(l.extra.get("vectorTree"));
        render_paths(&specs, tree.as_deref(), self.width, self.height, mix)
    }

    fn enlarge_surface(&self, s: &Surface) -> Surface {
        let r = self.source_rect();
        if s.tiles().all(|((tx, ty), _)| Rect::from_tile(tx, ty).intersect(&r).is_none()) {
            return Surface::new();
        }
        self.enlarge(&s.read_rect(r), r)
    }

    /// `src` (the pixels of `r`) enlarged to the stage, bilinearly, as the
    /// canvas magnifies the composite.
    fn enlarge(&self, src: &[f32], r: Rect) -> Surface {
        let (w, h) = (self.width as usize, self.height as usize);
        let mut out = vec![0.0f32; w * h * 4];
        let at = |x: i32, y: i32| -> [f32; 4] {
            let x = (x - r.x).clamp(0, r.w - 1);
            let y = (y - r.y).clamp(0, r.h - 1);
            let o = ((y * r.w + x) * 4) as usize;
            [src[o], src[o + 1], src[o + 2], src[o + 3]]
        };
        out.par_chunks_mut(w * 4).enumerate().for_each(|(j, row)| {
            let dy = self.y + (j as f64 + 0.5) / self.scale - 0.5;
            let y0 = dy.floor();
            let fy = (dy - y0) as f32;
            for i in 0..w {
                let dx = self.x + (i as f64 + 0.5) / self.scale - 0.5;
                let x0 = dx.floor();
                let fx = (dx - x0) as f32;
                let (xi, yi) = (x0 as i32, y0 as i32);
                let (a, b, c, d) = (at(xi, yi), at(xi + 1, yi), at(xi, yi + 1), at(xi + 1, yi + 1));
                for k in 0..4 {
                    let top = a[k] + (b[k] - a[k]) * fx;
                    let bottom = c[k] + (d[k] - c[k]) * fx;
                    row[i * 4 + k] = top + (bottom - top) * fy;
                }
            }
        });
        let mut s = Surface::new();
        s.write_rect(Rect::new(0, 0, w as i32, h as i32), &out);
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_size_rounds_up() {
        assert_eq!(stage_size([0.0, 0.0, 10.0, 5.0], 2.5), (25, 13));
    }

    #[test]
    fn only_pointwise_adjustments_enlarge() {
        assert!(pointwise("levels"));
        assert!(!pointwise("gaussian-blur"));
        assert!(!pointwise("noise"));
    }
}
