//! SVG export and import on the session (spec 66 V6; happypaint
//! `exportSvg` and `svg-import-action.ts`).

use crate::{EngineError, Session};
use onepaint_doc::artboards::{Artboard, crop_svg_to_artboard};
use onepaint_doc::{BlendMode, Document, Layer, Node};
use onepaint_raster::Rect;
use onepaint_stroke::bezier::PathSpec;
use onepaint_vector::svg_export::{SvgMeta, SvgNode, build_svg, css_blend, exports_as_paths};
use onepaint_vector::tree::VectorNode;

/// Standard base64 (RFC 4648, padded).
fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for k in 0..4 {
            if k <= c.len() {
                out.push(T[((n >> (18 - 6 * k)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn png_url(w: u32, h: u32, rgba: &[u8]) -> Result<String, EngineError> {
    Ok(format!("data:image/png;base64,{}", base64(&onepaint_formats::encode_png_rgba8(w, h, rgba)?)))
}

fn blend_css(b: BlendMode) -> Option<String> {
    let name = serde_json::to_value(b).ok()?;
    css_blend(name.as_str()?).map(str::to_string)
}

fn svg_meta(name: &str, visible: bool, opacity: f32, blend: BlendMode, mask: Option<String>) -> SvgMeta {
    SvgMeta { name: name.into(), opacity: f64::from(opacity), visible, blend: blend_css(blend), mask }
}

fn svg_layer(d: &Document, l: &Layer) -> Result<SvgNode, EngineError> {
    let (w, h) = (d.width, d.height);
    let mask = match (&l.mask, l.mask_enabled) {
        (Some(m), true) => {
            let rgba: Vec<u8> = (0..h as i32)
                .flat_map(|y| (0..w as i32).map(move |x| (x, y)))
                .flat_map(|(x, y)| {
                    let v = (m.get(x, y)[0].clamp(0.0, 1.0) * 255.0).round() as u8;
                    [v, v, v, 255]
                })
                .collect();
            Some(png_url(w, h, &rgba)?)
        }
        _ => None,
    };
    let meta = svg_meta(&l.name, l.visible, l.opacity, l.blend_mode, mask);
    if l.extra.contains_key("paths") {
        let specs = crate::path_ops::read_paths(l);
        if exports_as_paths(&specs) {
            let tree = onepaint_vector::tree::parse_tree(l.extra.get("vectorTree"));
            return Ok(SvgNode::Vector { meta, specs, tree });
        }
    }
    if l.adjustment.is_some() {
        return Ok(SvgNode::Empty { meta });
    }
    let page = Rect::new(0, 0, w as i32, h as i32);
    let Some(r) = l.pixels.content_bounds().and_then(|b| b.intersect(&page)) else { return Ok(SvgNode::Empty { meta }) };
    let rgba = onepaint_formats::flatten_to_srgb8_in(&l.pixels.read_rect(r), d.space());
    let href = png_url(r.w as u32, r.h as u32, &rgba)?;
    Ok(SvgNode::Image { meta, x: f64::from(r.x), y: f64::from(r.y), width: f64::from(r.w), height: f64::from(r.h), href })
}

fn svg_nodes(d: &Document, nodes: &[Node]) -> Result<Vec<SvgNode>, EngineError> {
    nodes
        .iter()
        .map(|n| match n {
            Node::Layer(l) => svg_layer(d, l),
            Node::Group(g) => Ok(SvgNode::Group {
                meta: svg_meta(&g.name, g.visible, g.opacity, g.blend_mode, None),
                children: svg_nodes(d, &g.children)?,
            }),
        })
        .collect()
}

impl Session {
    /// The drawing as SVG: plain vector layers as paths, the rest as their
    /// pixels (filters baked).
    pub fn export_svg(&self) -> Result<String, EngineError> {
        let d = self.flatten_doc();
        Ok(build_svg(d.width, d.height, &svg_nodes(&d, &d.root)?))
    }

    /// One SVG per artboard: the whole drawing with its view cropped.
    pub fn export_svg_artboards(&self) -> Result<Vec<(Artboard, String)>, EngineError> {
        let boards = self.artboards();
        if boards.is_empty() {
            return Ok(Vec::new());
        }
        let svg = self.export_svg()?;
        Ok(boards
            .into_iter()
            .map(|b| {
                let s = crop_svg_to_artboard(&svg, b.rect());
                (b, s)
            })
            .collect())
    }

    /// A new vector layer named `name` holding `specs` (and `tree`), above
    /// the active layer; symbols the copies use join the library.
    pub(crate) fn import_vector_layer(
        &mut self,
        name: Option<String>,
        specs: Vec<PathSpec>,
        tree: Option<Vec<VectorNode>>,
    ) -> Result<(), EngineError> {
        self.history.begin_transaction();
        let r = (|| {
            self.create_vector_layer(name)?;
            let id = self.active.clone();
            let lib = self.symbol_library();
            let merged = onepaint_vector::symbols::merge_library(&lib, std::slice::from_ref(&specs));
            self.set_path_objects(&id, specs, tree, false)?;
            if merged != lib {
                self.set_symbol_library(merged);
            }
            Ok(())
        })();
        self.history.end_transaction();
        r
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_pads() {
        assert_eq!(super::base64(b"Man"), "TWFu");
        assert_eq!(super::base64(b"Ma"), "TWE=");
        assert_eq!(super::base64(b"M"), "TQ==");
        assert_eq!(super::base64(b""), "");
    }
}
