//! PDF export on the session (spec 66 V6; happypaint `savePdf` and the
//! artboard PDFs).

use crate::{EngineError, Session};
use onepaint_doc::{BlendMode, Document, Layer, Node};
use onepaint_formats::pdf::{ImagePage, PdfMeta, PdfNode, build_image_pdf, build_vector_pdf, pdf_blend, rgba_to_rgb};
use onepaint_raster::Rect;
use onepaint_vector::svg_export::exports_as_paths;

fn meta(visible: bool, opacity: f32, blend: BlendMode, mask: Option<(u32, u32, Vec<u8>)>) -> PdfMeta {
    let name = serde_json::to_value(blend).ok();
    let blend = name.as_ref().and_then(|n| n.as_str()).and_then(pdf_blend);
    PdfMeta { opacity: f64::from(opacity), visible, blend, mask }
}

fn pdf_layer(d: &Document, l: &Layer) -> PdfNode {
    let (w, h) = (d.width, d.height);
    let mask = match (&l.mask, l.mask_enabled) {
        (Some(m), true) => {
            let cov: Vec<u8> = (0..h as i32)
                .flat_map(|y| (0..w as i32).map(move |x| (x, y)))
                .map(|(x, y)| (m.get(x, y)[0].clamp(0.0, 1.0) * 255.0).round() as u8)
                .collect();
            Some((w, h, cov))
        }
        _ => None,
    };
    let meta = meta(l.visible, l.opacity, l.blend_mode, mask);
    if l.extra.contains_key("paths") {
        let specs = crate::path_ops::read_paths(l);
        if exports_as_paths(&specs) {
            let tree = onepaint_vector::tree::parse_tree(l.extra.get("vectorTree"));
            return PdfNode::Vector { meta, specs, tree };
        }
    }
    if l.adjustment.is_some() {
        return PdfNode::Empty;
    }
    let page = Rect::new(0, 0, w as i32, h as i32);
    let Some(r) = l.pixels.content_bounds().and_then(|b| b.intersect(&page)) else { return PdfNode::Empty };
    let rgba = onepaint_formats::flatten_to_srgb8_in(&l.pixels.read_rect(r), d.space());
    PdfNode::Image { meta, x: f64::from(r.x), y: f64::from(r.y), width: r.w as u32, height: r.h as u32, rgba }
}

fn pdf_nodes(d: &Document, nodes: &[Node]) -> Vec<PdfNode> {
    nodes
        .iter()
        .map(|n| match n {
            Node::Layer(l) => pdf_layer(d, l),
            Node::Group(g) => PdfNode::Group { meta: meta(g.visible, g.opacity, g.blend_mode, None), children: pdf_nodes(d, &g.children) },
        })
        .collect()
}

impl Session {
    fn vector_pdf(&self, pages: &[[f64; 4]]) -> Result<Vec<u8>, EngineError> {
        let d = self.flatten_doc();
        Ok(build_vector_pdf(&d.name, d.dpi, pages, &pdf_nodes(&d, &d.root))?)
    }

    /// The drawing as a vector PDF: plain vector layers as paths, the rest
    /// as lossless images; the page size comes from the DPI.
    pub fn export_pdf(&self) -> Result<Vec<u8>, EngineError> {
        self.vector_pdf(&[[0.0, 0.0, f64::from(self.doc.width), f64::from(self.doc.height)]])
    }

    /// Every artboard as a page of one vector PDF (`None` without boards).
    pub fn export_pdf_artboards(&self) -> Result<Option<Vec<u8>>, EngineError> {
        let boards = self.artboards();
        if boards.is_empty() {
            return Ok(None);
        }
        self.vector_pdf(&boards.iter().map(|b| b.rect()).collect::<Vec<_>>()).map(Some)
    }

    /// Every artboard cut from the composite, on white, `scale`× (1–3), one
    /// picture per page (`None` without boards).
    pub fn export_pdf_artboards_flat(&self, scale: f64) -> Result<Option<Vec<u8>>, EngineError> {
        use onepaint_formats::export::{flat_to_rgba8, output_size};
        let crops = self.artboard_crops();
        if crops.is_empty() {
            return Ok(None);
        }
        let scale = scale.clamp(1.0, 3.0);
        let dpi = if self.doc.dpi > 0.0 { self.doc.dpi } else { 72.0 };
        let pages: Vec<ImagePage> = crops
            .into_iter()
            .map(|(b, px, w, h)| {
                let (nw, nh) = output_size(w, h, scale);
                ImagePage {
                    width_pt: b.width / dpi * 72.0,
                    height_pt: b.height / dpi * 72.0,
                    width: nw,
                    height: nh,
                    rgb: rgba_to_rgb(&flat_to_rgba8(&px, w, h, nw, nh, true)),
                }
            })
            .collect();
        Ok(Some(build_image_pdf(&self.doc.name, &pages)?))
    }
}
