//! PDF export (spec 66 V6; happypaint `utils/pdf-vector.ts` and
//! `utils/pdf-writer.ts`).
//!
//! The vector PDF draws plain vector layers as real paths (gradients as
//! shadings, uneven stop opacity as a luminosity soft mask, clipping masks
//! as clip paths) and every other layer as a lossless image with its alpha
//! as a soft mask. Layer opacity, blend modes and masks become transparency
//! groups. One page per rectangle (the drawing, or each artboard), sized
//! from the DPI. The flattened PDF holds one RGB image per page.

use crate::FormatError;
use flate2::{Compression, write::ZlibEncoder};
use onepaint_stroke::bezier::{
    Affine, FillRule, Gradient, GradientKind, GradientStop, LineCap, LineJoin, PathSpec, Spread, segment_controls, segment_is_curved,
};
use onepaint_vector::gradient::linear_stops;
use onepaint_vector::tree::{ClipLookup, VectorNode, flatten_ids};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Write as _;

/// `v` rounded to 4 decimals, never in exponent form; `-0` reads `0`.
pub fn pdf_num(v: f64) -> String {
    let r = (v * 1e4).round() / 1e4;
    let r = if r == 0.0 || !r.is_finite() { 0.0 } else { r };
    let mut s = format!("{r:.4}");
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    if s == "-0" { "0".into() } else { s }
}

/// A PDF literal string body: `\`, `(` and `)` escaped, non-ASCII as `?`.
pub fn pdf_text(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\\' | '(' | ')' => format!("\\{c}"),
            c if c.is_ascii() && !c.is_ascii_control() => c.to_string(),
            _ => "?".into(),
        })
        .collect()
}

/// What every layer carries.
#[derive(Clone, Debug, PartialEq)]
pub struct PdfMeta {
    pub opacity: f64,
    pub visible: bool,
    /// The PDF blend mode name (`Multiply`, …); None for normal.
    pub blend: Option<&'static str>,
    /// The layer mask over the drawing: (width, height, coverage bytes).
    pub mask: Option<(u32, u32, Vec<u8>)>,
}

impl Default for PdfMeta {
    fn default() -> Self {
        Self { opacity: 1.0, visible: true, blend: None, mask: None }
    }
}

/// A layer, bottom first.
#[derive(Clone, Debug, PartialEq)]
pub enum PdfNode {
    /// Straight-alpha sRGB pixels placed at (x, y) in drawing pixels.
    Image {
        meta: PdfMeta,
        x: f64,
        y: f64,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    Vector {
        meta: PdfMeta,
        specs: Vec<PathSpec>,
        tree: Option<Vec<VectorNode>>,
    },
    Group {
        meta: PdfMeta,
        children: Vec<PdfNode>,
    },
    Empty,
}

/// PDF blend mode names for happypaint's mode names (the separable and
/// non-separable modes PDF has).
pub fn pdf_blend(mode: &str) -> Option<&'static str> {
    Some(match mode {
        "multiply" => "Multiply",
        "screen" => "Screen",
        "overlay" => "Overlay",
        "darken" => "Darken",
        "lighten" => "Lighten",
        "color-dodge" | "colorDodge" => "ColorDodge",
        "color-burn" | "colorBurn" => "ColorBurn",
        "hard-light" | "hardLight" => "HardLight",
        "soft-light" | "softLight" => "SoftLight",
        "difference" => "Difference",
        "exclusion" => "Exclusion",
        "hue" => "Hue",
        "saturation" => "Saturation",
        "color" => "Color",
        "luminosity" => "Luminosity",
        _ => return None,
    })
}

fn deflate(data: &[u8]) -> Vec<u8> {
    let mut e = ZlibEncoder::new(Vec::new(), Compression::default());
    // Writing into a Vec can't fail.
    let _ = e.write_all(data);
    e.finish().unwrap_or_default()
}

/// The object table: 1 catalog, 2 pages, 3 info, then as allocated.
struct Objects {
    objs: Vec<Vec<u8>>,
}

impl Objects {
    fn new() -> Self {
        Self { objs: vec![Vec::new(); 3] }
    }

    fn alloc(&mut self) -> usize {
        self.objs.push(Vec::new());
        self.objs.len()
    }

    fn set(&mut self, n: usize, body: impl Into<Vec<u8>>) {
        self.objs[n - 1] = body.into();
    }

    fn add(&mut self, body: impl Into<Vec<u8>>) -> usize {
        let n = self.alloc();
        self.set(n, body);
        n
    }

    /// A stream object; `deflated` compresses it.
    fn stream(&mut self, dict: &str, data: &[u8], deflated: bool) -> usize {
        let (data, filter) = if deflated { (deflate(data), " /Filter /FlateDecode") } else { (data.to_vec(), "") };
        let mut body = format!("<< {dict}{filter} /Length {} >>\nstream\n", data.len()).into_bytes();
        body.extend_from_slice(&data);
        body.extend_from_slice(b"\nendstream");
        self.add(body)
    }

    fn finish(self) -> Vec<u8> {
        let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut offsets = Vec::with_capacity(self.objs.len());
        for (i, body) in self.objs.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        let mut x = format!("xref\n0 {}\n0000000000 65535 f \n", self.objs.len() + 1);
        for o in offsets {
            let _ = writeln!(x, "{o:010} 00000 n ");
        }
        let _ = write!(x, "trailer\n<< /Size {} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{xref}\n%%EOF\n", self.objs.len() + 1);
        out.extend_from_slice(x.as_bytes());
        out
    }
}

/// Named resources shared by every page and form.
#[derive(Default)]
struct Resources {
    ext: Vec<(String, usize)>,
    pattern: Vec<(String, usize)>,
    xobject: Vec<(String, usize)>,
}

impl Resources {
    fn dict(&self) -> String {
        let group = |key: &str, v: &[(String, usize)]| {
            if v.is_empty() {
                String::new()
            } else {
                let body: Vec<String> = v.iter().map(|(n, o)| format!("/{n} {o} 0 R")).collect();
                format!(" /{key} << {} >>", body.join(" "))
            }
        };
        format!("<<{}{}{} >>", group("ExtGState", &self.ext), group("Pattern", &self.pattern), group("XObject", &self.xobject))
    }
}

struct Writer {
    o: Objects,
    res: Resources,
    /// The resources dictionary object every page and form points at.
    res_obj: usize,
    /// Image objects by node, shared across pages.
    images: HashMap<usize, String>,
}

/// The page transform for drawing rect `r` on a `w × h` pt page.
fn page_map(r: [f64; 4], w: f64, h: f64) -> Affine {
    let (s, t) = (w / r[2], h / r[3]);
    Affine { a: s, b: 0.0, c: 0.0, d: -t, e: -r[0] * s, f: h + r[1] * t }
}

fn color_ops(c: [f32; 3], op: &str) -> String {
    format!("{} {} {} {op}\n", pdf_num(f64::from(c[0])), pdf_num(f64::from(c[1])), pdf_num(f64::from(c[2])))
}

/// Path construction ops through `m`; `closed_only` keeps closed
/// subpaths with at least 3 anchors (a fill).
fn path_ops(spec: &PathSpec, m: &Affine, closed_only: bool) -> String {
    let mut s = String::new();
    let p = |q: [f64; 2]| {
        let r = m.apply(q);
        format!("{} {}", pdf_num(r[0]), pdf_num(r[1]))
    };
    for sp in onepaint_stroke::corners::geometry_of(spec).iter() {
        if closed_only && !(sp.closed && sp.anchors.len() >= 3) {
            continue;
        }
        let Some(first) = sp.anchors.first() else { continue };
        let _ = writeln!(s, "{} m", p([first.x, first.y]));
        let seg = |a, b, s: &mut String| {
            if segment_is_curved(a, b) {
                let c = segment_controls(a, b);
                let _ = writeln!(s, "{} {} {} c", p(c[1]), p(c[2]), p(c[3]));
            } else {
                let _ = writeln!(s, "{} l", p([b.x, b.y]));
            }
        };
        for w in sp.anchors.windows(2) {
            seg(&w[0], &w[1], &mut s);
        }
        if sp.closed {
            if sp.anchors.len() > 1
                && let Some(last) = sp.anchors.last()
            {
                seg(last, first, &mut s);
            }
            s.push_str("h\n");
        }
    }
    s
}

/// Stops padded to 0 and 1, repeated over 32 periods for repeat/reflect.
fn shading_stops(g: &Gradient) -> (Vec<GradientStop>, bool) {
    let mut st = linear_stops(&g.stops);
    if st.is_empty() {
        return (st, false);
    }
    if st[0].offset > 0.0 {
        st.insert(0, GradientStop { offset: 0.0, ..st[0].clone() });
    }
    if let Some(l) = st.last().cloned().filter(|l| l.offset < 1.0) {
        st.push(GradientStop { offset: 1.0, ..l });
    }
    let periodic = matches!(g.spread, Some(Spread::Repeat | Spread::Reflect));
    if !periodic {
        return (st, false);
    }
    const N: usize = 32;
    let mut out = Vec::with_capacity(st.len() * N);
    for k in 0..N {
        let flip = g.spread == Some(Spread::Reflect) && k % 2 == 1;
        let seq: Vec<GradientStop> =
            if flip { st.iter().rev().map(|s| GradientStop { offset: 1.0 - s.offset, ..s.clone() }).collect() } else { st.clone() };
        for s in seq {
            out.push(GradientStop { offset: (k as f64 + s.offset) / N as f64, ..s });
        }
    }
    (out, true)
}

/// A sampled function over the stops: colour (`gray` = opacity as gray).
fn function(stops: &[GradientStop], gray: bool) -> String {
    let c = |s: &GradientStop| {
        if gray {
            format!("[{}]", pdf_num(f64::from(s.opacity)))
        } else {
            format!("[{} {} {}]", pdf_num(f64::from(s.color[0])), pdf_num(f64::from(s.color[1])), pdf_num(f64::from(s.color[2])))
        }
    };
    let seg = |a: &GradientStop, b: &GradientStop| format!("<< /FunctionType 2 /Domain [0 1] /C0 {} /C1 {} /N 1 >>", c(a), c(b));
    if stops.len() <= 2 {
        let (a, b) = (&stops[0], stops.last().unwrap_or(&stops[0]));
        return seg(a, b);
    }
    let fns: Vec<String> = stops.windows(2).map(|w| seg(&w[0], &w[1])).collect();
    let bounds: Vec<String> = stops[1..stops.len() - 1].iter().map(|s| pdf_num(s.offset)).collect();
    let encode: Vec<&str> = (0..fns.len()).flat_map(|_| ["0", "1"]).collect();
    format!(
        "<< /FunctionType 3 /Domain [0 1] /Functions [{}] /Bounds [{}] /Encode [{}] >>",
        fns.join(" "),
        bounds.join(" "),
        encode.join(" ")
    )
}

impl Writer {
    fn ext(&mut self, body: String) -> String {
        let n = self.o.add(format!("<< /Type /ExtGState {body} >>"));
        let name = format!("GS{}", self.res.ext.len() + 1);
        self.res.ext.push((name.clone(), n));
        name
    }

    fn xobject(&mut self, n: usize, prefix: &str) -> String {
        let name = format!("{prefix}{}", self.res.xobject.len() + 1);
        self.res.xobject.push((name.clone(), n));
        name
    }

    /// A gradient pattern for `g` on a page drawn through `m`.
    fn pattern(&mut self, g: &Gradient, m: &Affine, gray: bool) -> Option<String> {
        onepaint_vector::gradient::invert(&g.transform)?;
        let (stops, periodic) = shading_stops(g);
        if stops.is_empty() {
            return None;
        }
        let cs = if gray { "/DeviceGray" } else { "/DeviceRGB" };
        let f = function(&stops, gray);
        let n = 32.0;
        let shading = match g.kind {
            GradientKind::Linear => {
                let coords = if periodic { format!("{} 0 {} 0", pdf_num(-n / 2.0), pdf_num(n / 2.0)) } else { "0 0 1 0".into() };
                format!("<< /ShadingType 2 /ColorSpace {cs} /Coords [{coords}] /Function {f} /Domain [0 1] /Extend [true true] >>")
            }
            GradientKind::Radial => {
                let (fx, fy) = g.focal.as_ref().map_or((0.0, 0.0), |f| (f.x, f.y));
                let coords = if periodic {
                    format!("{} {} 0 {} {} {}", pdf_num(fx), pdf_num(fy), pdf_num(fx * (1.0 - n)), pdf_num(fy * (1.0 - n)), pdf_num(n))
                } else {
                    format!("{} {} 0 0 0 1", pdf_num(fx), pdf_num(fy))
                };
                format!("<< /ShadingType 3 /ColorSpace {cs} /Coords [{coords}] /Function {f} /Extend [true true] >>")
            }
        };
        // A periodic shading's coordinates run over 32 periods of the
        // gradient (the stops were repeated to match).
        let pm = m.then_after(&g.transform);
        let mat = [pm.a, pm.b, pm.c, pm.d, pm.e, pm.f].iter().map(|v| pdf_num(*v)).collect::<Vec<_>>().join(" ");
        let sh = self.o.add(shading);
        let n = self.o.add(format!("<< /PatternType 2 /Shading {sh} 0 R /Matrix [{mat}] >>"));
        let name = format!("P{}", self.res.pattern.len() + 1);
        self.res.pattern.push((name.clone(), n));
        Some(name)
    }

    /// A form XObject drawing `content` (a transparency group).
    fn form(&mut self, content: &str, w: f64, h: f64, gray: bool) -> usize {
        let cs = if gray { "/DeviceGray" } else { "/DeviceRGB" };
        let dict = format!(
            "/Type /XObject /Subtype /Form /BBox [0 0 {} {}] /Group << /S /Transparency /CS {cs} >> /Resources {} 0 R",
            pdf_num(w),
            pdf_num(h),
            self.res_obj
        );
        self.o.stream(&dict, content.as_bytes(), true)
    }

    /// One shape's fill and stroke ops.
    fn spec(&mut self, s: &PathSpec, m: &Affine, page: (f64, f64)) -> String {
        // The shape's own opacity and blend mode (v0.260.0): a transparency
        // group, as a layer is.
        if s.isolates() {
            let o = s.look_opacity();
            if o <= 0.0 {
                return String::new();
            }
            let body = self.spec(&s.without_look(), m, page);
            let form = self.form(&body, page.0, page.1, false);
            let form = self.xobject(form, "Fm");
            let bm = s.blend.and_then(|b| pdf_blend(b.name())).map(|b| format!(" /BM /{b}")).unwrap_or_default();
            let gs = self.ext(format!("/ca {0} /CA {0}{bm}", pdf_num(o)));
            return format!("q\n/{gs} gs\n/{form} Do\nQ\n");
        }
        // A drop shadow goes first as a sharp offset copy: PDF has no blur
        // (v0.251.0).
        if onepaint_stroke::effects::has_shadow_entry(s) {
            let under = onepaint_stroke::effects::shadow_copy(s).map(|c| self.spec(&c, m, page)).unwrap_or_default();
            return under + &self.spec(&onepaint_stroke::effects::without_shadow(s), m, page);
        }
        // An appearance stack writes each paint in turn (v0.250.0).
        // A translucent line and its arrowheads, or a brush's artwork, are
        // one transparency group.
        if onepaint_stroke::appearance::splits(s) {
            use onepaint_stroke::arrowheads::{PaintGroup, paint_groups};
            let mut out = String::new();
            for g in paint_groups(&onepaint_stroke::appearance::paints_of(s)) {
                match g {
                    PaintGroup::Part(p) => out.push_str(&self.spec(p, m, page)),
                    PaintGroup::Group(pair, o) => {
                        let body: String = pair.iter().map(|p| self.spec(p, m, page)).collect();
                        let form = self.form(&body, page.0, page.1, false);
                        let form = self.xobject(form, "Fm");
                        let gs = self.ext(format!("/ca {0} /CA {0}", pdf_num(f64::from(o))));
                        let _ = write!(out, "q\n/{gs} gs\n/{form} Do\nQ\n");
                    }
                }
            }
            return out;
        }
        // A width profile goes out as its filled outline (v0.248.0).
        if let Some(band) = onepaint_vector::widths::width_stroke_as_fill(s) {
            let under = if s.fill.is_some() { self.spec(&PathSpec { stroke: None, ..s.clone() }, m, page) } else { String::new() };
            return under + &self.spec(&band, m, page);
        }
        let mut out = String::new();
        let scale = (m.a * m.d - m.b * m.c).abs().sqrt();
        if let Some(f) = s.fill.as_ref().filter(|f| f.opacity > 0.0) {
            let path = path_ops(s, m, true);
            if !path.is_empty() {
                let paint = if s.fill_rule == Some(FillRule::Nonzero) { "f" } else { "f*" };
                out.push_str("q\n");
                let g = f.gradient.as_ref().filter(|g| !g.stops.is_empty() && onepaint_vector::gradient::invert(&g.transform).is_some());
                let opac: Vec<f32> = g.map(|g| g.stops.iter().map(|s| s.opacity).collect()).unwrap_or_default();
                let uneven = opac.windows(2).any(|w| (w[0] - w[1]).abs() > 1e-6);
                let mut alpha = f64::from(f.opacity);
                if g.is_some() && !uneven {
                    alpha *= f64::from(opac[0]);
                }
                let mut gs = Vec::new();
                if alpha < 1.0 {
                    gs.push(format!("/ca {}", pdf_num(alpha)));
                }
                if let Some(g) = g.filter(|_| uneven)
                    && let Some(p) = self.pattern(g, m, true)
                {
                    // Uneven stop opacity: the gradient in gray is a luminosity mask.
                    let mask = format!("q\n/Pattern cs\n/{p} scn\n{path}{paint}\nQ\n");
                    let form = self.form(&mask, page.0, page.1, true);
                    gs.push(format!("/SMask << /Type /Mask /S /Luminosity /G {form} 0 R >>"));
                }
                if !gs.is_empty() {
                    let name = self.ext(gs.join(" "));
                    let _ = writeln!(out, "/{name} gs");
                }
                match g.and_then(|g| self.pattern(g, m, false)) {
                    Some(p) => {
                        let _ = write!(out, "/Pattern cs\n/{p} scn\n");
                    }
                    None => out.push_str(&color_ops(f.color, "rg")),
                }
                out.push_str(&path);
                let _ = write!(out, "{paint}\nQ\n");
            }
        }
        if let Some(k) = s.stroke.as_ref().filter(|k| k.is_plain() && k.size > 0.0 && k.opacity > 0.0) {
            let path = path_ops(s, m, false);
            if !path.is_empty() {
                out.push_str("q\n");
                if k.opacity < 1.0 {
                    let name = self.ext(format!("/CA {}", pdf_num(f64::from(k.opacity))));
                    let _ = writeln!(out, "/{name} gs");
                }
                out.push_str(&color_ops(k.color, "RG"));
                let cap = match k.cap.unwrap_or(LineCap::Round) {
                    LineCap::Butt => 0,
                    LineCap::Round => 1,
                    LineCap::Square => 2,
                };
                let join = match k.join.unwrap_or(LineJoin::Round) {
                    LineJoin::Miter => 0,
                    LineJoin::Round => 1,
                    LineJoin::Bevel => 2,
                };
                let dash: Vec<String> = match &k.dash {
                    Some(d) if d.iter().any(|v| *v > 0.0) => d.iter().map(|v| pdf_num(v * scale)).collect(),
                    _ => Vec::new(),
                };
                let _ = write!(
                    out,
                    "{} w\n{cap} J\n{join} j\n{} M\n[{}] 0 d\n{path}S\nQ\n",
                    pdf_num(k.size * scale),
                    pdf_num(k.miter_limit.unwrap_or(4.0).max(1.0)),
                    dash.join(" ")
                );
            }
        }
        out
    }

    /// A vector layer's shapes, each inside its clip paths.
    fn vector(&mut self, specs: &[PathSpec], tree: Option<&[VectorNode]>, m: &Affine, page: (f64, f64)) -> String {
        let specs = &onepaint_vector::connector_jumps::jumped(specs);
        let look = ClipLookup::new(tree, specs);
        // Draw in tree order (shapes the tree misses on top), else list order.
        let order: Vec<&PathSpec> = match tree {
            Some(t) => {
                let by_id: HashMap<&str, &PathSpec> = specs.iter().filter_map(|s| s.id.as_deref().map(|i| (i, s))).collect();
                let ids = flatten_ids(t);
                let named: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
                ids.iter()
                    .filter_map(|i| by_id.get(i.as_str()).copied())
                    .chain(specs.iter().filter(|s| s.id.as_deref().is_none_or(|i| !named.contains(i))))
                    .collect()
            }
            None => specs.iter().collect(),
        };
        let mut out = String::new();
        for s in order {
            if look.skips(s) {
                continue;
            }
            let clips = look.clips_of(s);
            if clips.is_empty() {
                out.push_str(&self.spec(s, m, page));
                continue;
            }
            out.push_str("q\n");
            for c in clips {
                let w = if c.fill_rule == Some(FillRule::Nonzero) { "W" } else { "W*" };
                let _ = writeln!(out, "{}{w} n", path_ops(c, m, true));
            }
            out.push_str(&self.spec(s, m, page));
            out.push_str("Q\n");
        }
        out
    }

    /// Straight sRGB8 pixels as an image XObject (alpha as a soft mask when
    /// any pixel isn't opaque).
    fn image(&mut self, w: u32, h: u32, rgba: &[u8]) -> usize {
        let rgb: Vec<u8> = rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
        let smask = rgba.as_chunks::<4>().0.iter().any(|p| p[3] < 255).then(|| {
            let a: Vec<u8> = rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
            self.o.stream(
                &format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceGray /BitsPerComponent 8"),
                &a,
                true,
            )
        });
        let sm = smask.map_or(String::new(), |n| format!(" /SMask {n} 0 R"));
        self.o.stream(
            &format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8{sm}"),
            &rgb,
            true,
        )
    }

    fn node(&mut self, n: &PdfNode, key: &mut usize, m: &Affine, page: (f64, f64)) -> String {
        *key += 1;
        let k = *key;
        let meta = match n {
            PdfNode::Empty => return String::new(),
            PdfNode::Image { meta, .. } | PdfNode::Vector { meta, .. } | PdfNode::Group { meta, .. } => meta,
        };
        if !meta.visible || meta.opacity <= 0.0 {
            // Children still take their keys, so images line up across pages.
            if let PdfNode::Group { children, .. } = n {
                *key += count(children);
            }
            return String::new();
        }
        let body = match n {
            PdfNode::Image { x, y, width, height, rgba, .. } => {
                let name = match self.images.get(&k) {
                    Some(name) => name.clone(),
                    None => {
                        let obj = self.image(*width, *height, rgba);
                        let name = self.xobject(obj, "Im");
                        self.images.insert(k, name.clone());
                        name
                    }
                };
                // The image's unit square, flipped to run top-down.
                let tl = m.apply([*x, *y]);
                let br = m.apply([*x + f64::from(*width), *y + f64::from(*height)]);
                format!(
                    "q\n{} 0 0 {} {} {} cm\n/{name} Do\nQ\n",
                    pdf_num(br[0] - tl[0]),
                    pdf_num(tl[1] - br[1]),
                    pdf_num(tl[0]),
                    pdf_num(br[1])
                )
            }
            PdfNode::Vector { specs, tree, .. } => self.vector(specs, tree.as_deref(), m, page),
            PdfNode::Group { children, .. } => {
                let mut s = String::new();
                for c in children {
                    s.push_str(&self.node(c, key, m, page));
                }
                s
            }
            PdfNode::Empty => String::new(),
        };
        if meta.opacity >= 1.0 && meta.blend.is_none() && meta.mask.is_none() {
            return body;
        }
        // A transparency group drawn with the layer's opacity, mode and mask.
        let form = self.form(&body, page.0, page.1, false);
        let fname = self.xobject(form, "Fm");
        let mut gs = Vec::new();
        if meta.opacity < 1.0 {
            gs.push(format!("/ca {0} /CA {0}", pdf_num(meta.opacity)));
        }
        if let Some(b) = meta.blend {
            gs.push(format!("/BM /{b}"));
        }
        if let Some((mw, mh, cov)) = &meta.mask {
            let rgba: Vec<u8> = cov.iter().flat_map(|&v| [v, v, v, 255]).collect();
            let img = self.image(*mw, *mh, &rgba);
            let iname = self.xobject(img, "Im");
            let tl = m.apply([0.0, 0.0]);
            let br = m.apply([f64::from(*mw), f64::from(*mh)]);
            let draw = format!(
                "q\n{} 0 0 {} {} {} cm\n/{iname} Do\nQ\n",
                pdf_num(br[0] - tl[0]),
                pdf_num(tl[1] - br[1]),
                pdf_num(tl[0]),
                pdf_num(br[1])
            );
            let mform = self.form(&draw, page.0, page.1, false);
            gs.push(format!("/SMask << /Type /Mask /S /Luminosity /G {mform} 0 R >>"));
        }
        let gname = self.ext(gs.join(" "));
        format!("q\n/{gname} gs\n/{fname} Do\nQ\n")
    }
}

fn count(nodes: &[PdfNode]) -> usize {
    nodes.iter().map(|n| 1 + if let PdfNode::Group { children, .. } = n { count(children) } else { 0 }).sum()
}

/// The vector PDF: one page per drawing rectangle in `pages` (x, y, w, h
/// in drawing pixels), sized at `dpi`.
pub fn build_vector_pdf(title: &str, dpi: f64, pages: &[[f64; 4]], nodes: &[PdfNode]) -> Result<Vec<u8>, FormatError> {
    if pages.is_empty() {
        return Err(FormatError::Image("no pages to write".into()));
    }
    let dpi = if dpi > 0.0 { dpi } else { 72.0 };
    let mut w = Writer { o: Objects::new(), res: Resources::default(), res_obj: 0, images: HashMap::new() };
    w.res_obj = w.o.alloc();
    let mut kids = Vec::new();
    for r in pages {
        let (pw, ph) = (r[2] / dpi * 72.0, r[3] / dpi * 72.0);
        let m = page_map(*r, pw, ph);
        let mut key = 0;
        let mut content = String::new();
        for n in nodes {
            content.push_str(&w.node(n, &mut key, &m, (pw, ph)));
        }
        let c = w.o.stream("", content.as_bytes(), true);
        let page = w.o.add(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources {} 0 R /Contents {c} 0 R /Group << /S /Transparency /CS /DeviceRGB >> >>",
            pdf_num(pw),
            pdf_num(ph),
            w.res_obj
        ));
        kids.push(page);
    }
    let res = w.res.dict();
    w.o.set(w.res_obj, res);
    let icc = onepaint_color::icc::build_icc_profile(onepaint_color::icc::RgbSpace::Srgb);
    let icc_obj = w.o.stream("/N 3 /Alternate /DeviceRGB", &icc, true);
    let intent = w.o.add(format!(
        "<< /Type /OutputIntent /S /GTS_PDFA1 /OutputConditionIdentifier (sRGB IEC61966-2.1) /Info (sRGB IEC61966-2.1) /DestOutputProfile {icc_obj} 0 R >>"
    ));
    w.o.set(1, format!("<< /Type /Catalog /Pages 2 0 R /OutputIntents [{intent} 0 R] >>"));
    let kid_refs: Vec<String> = kids.iter().map(|k| format!("{k} 0 R")).collect();
    w.o.set(2, format!("<< /Type /Pages /Kids [{}] /Count {} >>", kid_refs.join(" "), kids.len()));
    w.o.set(3, format!("<< /Title ({}) /Producer (onepaint) >>", pdf_text(title)));
    Ok(w.o.finish())
}

/// One page of a flattened PDF: an RGB picture filling a `w × h` pt page.
pub struct ImagePage {
    pub width_pt: f64,
    pub height_pt: f64,
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

/// Straight RGBA over white as RGB.
pub fn rgba_to_rgb(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = u32::from(p[3]);
            let over = |c: u8| ((u32::from(c) * a + 255 * (255 - a) + 127) / 255) as u8;
            [over(p[0]), over(p[1]), over(p[2])]
        })
        .collect()
}

/// The flattened PDF (`buildPdf`): fixed numbering, 1 catalog, 2 pages,
/// 3 info, then page / contents / image as 4+3i, 5+3i, 6+3i.
pub fn build_image_pdf(title: &str, pages: &[ImagePage]) -> Result<Vec<u8>, FormatError> {
    if pages.is_empty() {
        return Err(FormatError::Image("no pages to write".into()));
    }
    let n3 = |v: f64| {
        let r = (v * 1e3).round() / 1e3;
        crate::pdf::trim(format!("{r:.3}"))
    };
    let mut o = Objects::new();
    let mut kids = Vec::new();
    for (i, p) in pages.iter().enumerate() {
        let (page, contents, image) = (4 + 3 * i, 5 + 3 * i, 6 + 3 * i);
        let _ = (o.alloc(), o.alloc(), o.alloc());
        let (w, h) = (n3(p.width_pt), n3(p.height_pt));
        o.set(
            page,
            format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Resources << /XObject << /Im{i} {image} 0 R >> >> /Contents {contents} 0 R >>"),
        );
        let content = format!("q {w} 0 0 {h} 0 0 cm /Im{i} Do Q\n");
        o.set(contents, format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()));
        let data = deflate(&p.rgb);
        let mut body = format!(
            "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
            p.width,
            p.height,
            data.len()
        )
        .into_bytes();
        body.extend_from_slice(&data);
        body.extend_from_slice(b"\nendstream");
        o.set(image, body);
        kids.push(format!("{page} 0 R"));
    }
    o.set(1, "<< /Type /Catalog /Pages 2 0 R >>");
    o.set(2, format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len()));
    o.set(3, format!("<< /Title ({}) /Producer (onepaint) >>", pdf_text(title)));
    Ok(o.finish())
}

fn trim(mut s: String) -> String {
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" { "0".into() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;
    use onepaint_stroke::bezier::{PathAnchor, PathFill, PathStroke, StrokeKind, Subpath};

    /// Every xref entry points at its `N 0 obj`.
    fn xref_ok(pdf: &[u8]) {
        let x = pdf.windows(10).rposition(|w| w == b"startxref\n").unwrap();
        let tail = std::str::from_utf8(&pdf[x + 10..]).unwrap();
        let at: usize = tail.lines().next().unwrap().parse().unwrap();
        let table = std::str::from_utf8(&pdf[at..]).unwrap();
        let mut lines = table.lines().skip(1);
        let count: usize = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
        lines.next();
        for (k, l) in lines.take(count - 1).enumerate() {
            let off: usize = l[..10].parse().unwrap();
            let head = format!("{} 0 obj", k + 1);
            assert_eq!(&pdf[off..off + head.len()], head.as_bytes(), "object {}", k + 1);
        }
    }

    fn inflate_all(pdf: &[u8]) -> String {
        // Every Flate stream, inflated, joined (for asserting on content).
        let mut out = String::from_utf8_lossy(pdf).to_string();
        let mut i = 0;
        while let Some(p) = find(&pdf[i..], b">>\nstream\n") {
            let start = i + p + 10;
            let Some(e) = find(&pdf[start..], b"\nendstream") else { break };
            let mut d = flate2::read::ZlibDecoder::new(&pdf[start..start + e]);
            let mut s = Vec::new();
            if std::io::Read::read_to_end(&mut d, &mut s).is_ok() {
                out.push_str(&String::from_utf8_lossy(&s));
                out.push('\n');
            }
            i = start + e;
        }
        out
    }

    fn find(h: &[u8], n: &[u8]) -> Option<usize> {
        h.windows(n.len()).position(|w| w == n)
    }

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Vec<Subpath> {
        vec![Subpath {
            anchors: vec![
                PathAnchor::corner(x, y),
                PathAnchor::corner(x + w, y),
                PathAnchor::corner(x + w, y + h),
                PathAnchor::corner(x, y + h),
            ],
            closed: true,
        }]
    }

    const PAGE: [f64; 4] = [100.0, 50.0, 200.0, 100.0];

    fn pdf(nodes: &[PdfNode]) -> String {
        // 200×100 px at 36 dpi: a 400×200 pt page.
        let bytes = build_vector_pdf("Test", 36.0, &[PAGE], nodes).unwrap();
        xref_ok(&bytes);
        inflate_all(&bytes)
    }

    fn vector(specs: Vec<PathSpec>) -> PdfNode {
        PdfNode::Vector { meta: PdfMeta::default(), specs, tree: None }
    }

    #[test]
    fn numbers_round_to_four_places() {
        assert_eq!(pdf_num(1e-9), "0");
        assert_eq!(pdf_num(-0.00001), "0");
        assert_eq!(pdf_num(12.345678), "12.3457");
        assert_eq!(pdf_text("Cover (v2)"), "Cover \\(v2\\)");
    }

    #[test]
    fn fills_and_strokes_are_real_paths() {
        let fill = PathSpec {
            subpaths: rect(110.0, 60.0, 100.0, 50.0),
            fill: Some(PathFill { color: [1.0, 0.0, 0.0], opacity: 1.0, ..Default::default() }),
            ..Default::default()
        };
        let s = pdf(&[vector(vec![fill.clone()])]);
        assert!(s.contains("20 180 m") && s.contains("220 80 l") && s.contains("1 0 0 rg"), "{s}");
        assert!(s.contains("\nh\nf*\n"));
        let nz = PathSpec { fill_rule: Some(FillRule::Nonzero), ..fill.clone() };
        assert!(pdf(&[vector(vec![nz])]).contains("\nh\nf\nQ"));
        let stroke = PathSpec {
            fill: None,
            stroke: Some(PathStroke {
                kind: Some(StrokeKind::Plain),
                size: 3.0,
                color: [0.0, 0.0, 1.0],
                opacity: 0.5,
                cap: Some(LineCap::Butt),
                join: Some(LineJoin::Miter),
                dash: Some(vec![4.0, 2.0]),
                ..Default::default()
            }),
            ..fill
        };
        let s = pdf(&[vector(vec![stroke])]);
        for want in ["0 0 1 RG", "6 w", "0 J", "0 j", "[8 4] 0 d", "/CA 0.5"] {
            assert!(s.contains(want), "{want} in {s}");
        }
    }

    /// A translucent line and its arrowhead are one group: no dark overlap.
    #[test]
    fn a_translucent_arrow_is_one_group() {
        use onepaint_stroke::arrowheads::{ArrowHead, ArrowHeadKind};
        let line = PathSpec {
            subpaths: vec![Subpath { closed: false, anchors: vec![PathAnchor::corner(10.0, 10.0), PathAnchor::corner(90.0, 10.0)] }],
            stroke: Some(PathStroke {
                kind: Some(StrokeKind::Plain),
                size: 4.0,
                opacity: 0.5,
                end_head: Some(ArrowHead::new(ArrowHeadKind::Triangle)),
                ..Default::default()
            }),
            ..Default::default()
        };
        let s = pdf(&[vector(vec![line])]);
        assert!(s.contains("/ca 0.5 /CA 0.5") && s.contains("/Group << /S /Transparency"), "{s}");
        assert_eq!(s.matches("/Type /ExtGState").count(), 1, "{s}");
    }

    #[test]
    fn a_shape_with_its_own_look_is_a_transparency_group() {
        let red = PathSpec {
            subpaths: rect(110.0, 60.0, 100.0, 50.0),
            fill: Some(PathFill { color: [1.0, 0.0, 0.0], opacity: 1.0, ..Default::default() }),
            ..Default::default()
        };
        let look = PathSpec { opacity: Some(0.25), blend: Some(onepaint_stroke::bezier::ShapeBlend::Screen), ..red.clone() };
        let s = pdf(&[vector(vec![look])]);
        for want in ["/BM /Screen", "/ca 0.25 /CA 0.25", "/Group << /S /Transparency"] {
            assert!(s.contains(want), "{want}");
        }
        assert!(!pdf(&[vector(vec![red])]).contains("/Subtype /Form"));
    }

    #[test]
    fn layer_modes_become_transparency_groups() {
        let fill = PathSpec {
            subpaths: rect(110.0, 60.0, 100.0, 50.0),
            fill: Some(PathFill { color: [1.0, 0.0, 0.0], opacity: 1.0, ..Default::default() }),
            ..Default::default()
        };
        let node = PdfNode::Vector {
            meta: PdfMeta { opacity: 0.5, blend: Some("Multiply"), ..Default::default() },
            specs: vec![fill],
            tree: None,
        };
        let s = pdf(&[node]);
        for want in ["/BM /Multiply", "/ca 0.5 /CA 0.5", "/Subtype /Form", "/Group << /S /Transparency"] {
            assert!(s.contains(want), "{want}");
        }
        assert!(s.contains("/OutputIntents"));
    }

    #[test]
    fn gradients_are_shadings_and_fading_stops_a_soft_mask() {
        let g = Gradient {
            kind: GradientKind::Linear,
            transform: Affine { a: 100.0, b: 0.0, c: 0.0, d: 100.0, e: 110.0, f: 60.0 },
            stops: vec![
                GradientStop { offset: 0.0, color: [1.0, 0.0, 0.0], opacity: 0.5, ..Default::default() },
                GradientStop { offset: 1.0, color: [0.0, 0.0, 1.0], opacity: 0.0, ..Default::default() },
            ],
            focal: None,
            spread: None,
            extra: Default::default(),
        };
        let spec = PathSpec {
            subpaths: rect(110.0, 60.0, 100.0, 50.0),
            fill: Some(PathFill { color: [1.0, 0.0, 0.0], opacity: 1.0, gradient: Some(g), ..Default::default() }),
            ..Default::default()
        };
        let hidden = PdfNode::Vector {
            meta: PdfMeta { visible: false, ..Default::default() },
            specs: vec![PathSpec {
                subpaths: rect(0.0, 0.0, 10.0, 10.0),
                fill: Some(PathFill { color: [0.0, 1.0, 0.0], opacity: 1.0, ..Default::default() }),
                ..Default::default()
            }],
            tree: None,
        };
        let s = pdf(&[vector(vec![spec]), hidden]);
        for want in [
            "/ShadingType 2",
            "/Pattern cs",
            "/Matrix [200 0 0 -200 20 180]",
            "/S /Luminosity",
            "/ColorSpace /DeviceGray",
            "/C0 [0.5] /C1 [0]",
        ] {
            assert!(s.contains(want), "{want} in {s}");
        }
        assert!(!s.contains("0 1 0 rg"), "the hidden layer is left out");
    }

    #[test]
    fn images_carry_their_alpha() {
        let rgba = [255, 0, 0, 128, 0, 255, 0, 255];
        let s = pdf(&[PdfNode::Image { meta: PdfMeta::default(), x: 100.0, y: 50.0, width: 200, height: 100, rgba: rgba.repeat(10000) }]);
        assert!(s.contains("/SMask"));
        assert!(s.contains("400 0 0 200 0 0 cm"));
    }

    #[test]
    fn the_flattened_pdf_has_a_page_per_picture() {
        let pages = [
            ImagePage { width_pt: 72.0, height_pt: 48.0, width: 2, height: 1, rgb: rgba_to_rgb(&[255, 0, 0, 255, 255, 0, 0, 255]) },
            ImagePage { width_pt: 144.5, height_pt: 144.5, width: 1, height: 1, rgb: vec![0, 0, 0] },
        ];
        let b = build_image_pdf("Cover (v2)", &pages).unwrap();
        xref_ok(&b);
        let s = String::from_utf8_lossy(&b);
        for want in ["/Count 2", "/MediaBox [0 0 72 48]", "/MediaBox [0 0 144.5 144.5]", "/Title (Cover \\(v2\\))"] {
            assert!(s.contains(want), "{want}");
        }
        assert!(inflate_all(&b).contains("\u{ff}\0\0\u{ff}\0\0") || find(&b, b"/Width 2").is_some());
        assert_eq!(rgba_to_rgb(&[0, 0, 0, 0]), [255, 255, 255]);
        assert!(build_image_pdf("x", &[]).is_err());
    }
}
