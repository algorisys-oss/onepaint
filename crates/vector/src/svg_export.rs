//! SVG export (happypaint `storage/svg-export.ts`, spec 66 V6): every layer
//! becomes an Inkscape layer `<g>`; vector layers drawn with plain strokes
//! and fills become `<path>`s (with gradients, groups, clipping masks and
//! symbols as `<symbol>`/`<use>`); every other layer goes in as its pixels.
//! Pure string building: the caller encodes the PNGs.

use crate::gradient::{invert, linear_stops};
use crate::symbols::{instance_master, instance_parts};
use crate::tree::{ClipLookup, VectorNode, flatten_ids, has_groups};
use onepaint_stroke::bezier::{
    Affine, Gradient, GradientKind, LineCap, LineJoin, PathSpec, Spread, Subpath, segment_controls, segment_is_curved,
};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

/// What every layer carries.
#[derive(Clone, Debug, PartialEq)]
pub struct SvgMeta {
    pub name: String,
    pub opacity: f64,
    pub visible: bool,
    /// The CSS `mix-blend-mode` (None for normal).
    pub blend: Option<String>,
    /// The layer mask as a PNG data URL (white shows).
    pub mask: Option<String>,
}

impl Default for SvgMeta {
    fn default() -> Self {
        Self { name: String::new(), opacity: 1.0, visible: true, blend: None, mask: None }
    }
}

/// A layer, bottom first.
#[derive(Clone, Debug, PartialEq)]
pub enum SvgNode {
    /// Pixels at their box, as a PNG data URL.
    Image {
        meta: SvgMeta,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        href: String,
    },
    Vector {
        meta: SvgMeta,
        specs: Vec<PathSpec>,
        tree: Option<Vec<VectorNode>>,
    },
    Group {
        meta: SvgMeta,
        children: Vec<SvgNode>,
    },
    Empty {
        meta: SvgMeta,
    },
}

/// The 15 blend modes CSS has, by happypaint name.
pub fn css_blend(mode: &str) -> Option<&'static str> {
    Some(match mode {
        "multiply" => "multiply",
        "screen" => "screen",
        "overlay" => "overlay",
        "darken" => "darken",
        "lighten" => "lighten",
        "color-dodge" | "colorDodge" => "color-dodge",
        "color-burn" | "colorBurn" => "color-burn",
        "hard-light" | "hardLight" => "hard-light",
        "soft-light" | "softLight" => "soft-light",
        "difference" => "difference",
        "exclusion" => "exclusion",
        "hue" => "hue",
        "saturation" => "saturation",
        "color" => "color",
        "luminosity" => "luminosity",
        _ => return None,
    })
}

/// `v` to `digits` decimals without trailing zeros (JS
/// `String(Number(v.toFixed(d)))`); `-0` reads `0`.
pub fn fmt_num(v: f64, digits: usize) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let mut s = format!("{v:.digits$}");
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

fn num(v: f64) -> String {
    fmt_num(v, 3)
}

fn num6(v: f64) -> String {
    fmt_num(v, 6)
}

/// `#rrggbb`, lowercase.
pub fn hex_color(c: [f32; 3]) -> String {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}

pub fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// A path's `d`: `M`, `L`, `C`, `Z` joined by spaces, numbers to `digits`
/// decimals; a closed subpath draws its closing segment before `Z`
/// (`subpathsToSvgD`).
pub fn subpaths_to_svg_d(subpaths: &[Subpath], digits: usize) -> String {
    let n = |v: f64| fmt_num(v, digits);
    let mut parts: Vec<String> = Vec::new();
    for sp in subpaths {
        let Some(first) = sp.anchors.first() else { continue };
        parts.push(format!("M{} {}", n(first.x), n(first.y)));
        let seg = |a, b, parts: &mut Vec<String>| {
            if segment_is_curved(a, b) {
                let c = segment_controls(a, b);
                parts.push(format!("C{} {} {} {} {} {}", n(c[1][0]), n(c[1][1]), n(c[2][0]), n(c[2][1]), n(c[3][0]), n(c[3][1])));
            } else {
                parts.push(format!("L{} {}", n(b.x), n(b.y)));
            }
        };
        for w in sp.anchors.windows(2) {
            seg(&w[0], &w[1], &mut parts);
        }
        if sp.closed {
            if sp.anchors.len() > 1
                && let Some(last) = sp.anchors.last()
            {
                seg(last, first, &mut parts);
            }
            parts.push("Z".into());
        }
    }
    parts.join(" ")
}

/// Every shape has no stroke or a plain one: the layer goes out as paths.
pub fn exports_as_paths(specs: &[PathSpec]) -> bool {
    specs.iter().all(|s| s.stroke.as_ref().is_none_or(|k| k.is_plain()))
}

/// The `<defs>` being gathered, with their counters.
#[derive(Default)]
pub struct Defs {
    pub body: String,
    gradients: usize,
    clips: usize,
    symbols: usize,
    masks: usize,
    shadows: usize,
}

fn gradient_element(g: &Gradient, id: &str) -> String {
    let mut s = match g.kind {
        GradientKind::Linear => format!(r#"<linearGradient id="{id}" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="1" y2="0""#),
        GradientKind::Radial => {
            let mut s = format!(r#"<radialGradient id="{id}" gradientUnits="userSpaceOnUse" cx="0" cy="0" r="1""#);
            if let Some(f) = &g.focal {
                let _ = write!(s, r#" fx="{}" fy="{}""#, num6(f.x), num6(f.y));
            }
            s
        }
    };
    match g.spread {
        Some(Spread::Reflect) => s.push_str(r#" spreadMethod="reflect""#),
        Some(Spread::Repeat) => s.push_str(r#" spreadMethod="repeat""#),
        _ => {}
    }
    let m = &g.transform;
    let _ =
        write!(s, r#" gradientTransform="matrix({} {} {} {} {} {})">"#, num6(m.a), num6(m.b), num6(m.c), num6(m.d), num6(m.e), num6(m.f));
    for st in linear_stops(&g.stops) {
        let _ = write!(s, r#"<stop offset="{}" stop-color="{}""#, num(st.offset), hex_color(st.color));
        if st.opacity < 1.0 {
            let _ = write!(s, r#" stop-opacity="{}""#, num(f64::from(st.opacity)));
        }
        s.push_str("/>");
    }
    s.push_str(match g.kind {
        GradientKind::Linear => "</linearGradient>",
        GradientKind::Radial => "</radialGradient>",
    });
    s
}

fn cap_name(c: LineCap) -> &'static str {
    match c {
        LineCap::Butt => "butt",
        LineCap::Round => "round",
        LineCap::Square => "square",
    }
}

fn join_name(j: LineJoin) -> &'static str {
    match j {
        LineJoin::Miter => "miter",
        LineJoin::Round => "round",
        LineJoin::Bevel => "bevel",
    }
}

fn rule_name(s: &PathSpec) -> &'static str {
    match s.fill_rule {
        Some(onepaint_stroke::bezier::FillRule::Nonzero) => "nonzero",
        _ => "evenodd",
    }
}

/// One shape as a `<path/>` (empty when it has no geometry). Gradients go
/// into `defs`; without one a gradient fill writes its solid colour.
pub fn path_element(spec: &PathSpec, mut defs: Option<&mut Defs>) -> String {
    use onepaint_stroke::effects::{has_shadow_entry, shadow_of, without_shadow};
    // The shape's own opacity and blend mode (v0.260.0): a group around it,
    // so its parts fade and blend as one.
    if spec.isolates() {
        let inner = path_element(&spec.without_look(), defs);
        if inner.is_empty() {
            return inner;
        }
        let mut a = String::new();
        if spec.look_opacity() < 1.0 {
            let _ = write!(a, r#" opacity="{}""#, num(spec.look_opacity()));
        }
        if let Some(b) = spec.blend.and_then(|b| css_blend(b.name())) {
            let _ = write!(a, r#" style="mix-blend-mode:{b}""#);
        }
        return format!("<g{a}>{inner}</g>");
    }
    // A drop shadow (v0.251.0): the shape in a group with an feDropShadow
    // filter. Without `defs` to put the filter in, it is left out.
    if has_shadow_entry(spec) {
        let inner = path_element(&without_shadow(spec), defs.as_deref_mut());
        let (Some(sh), Some(defs)) = (shadow_of(spec), defs) else { return inner };
        let Some(b) = crate::render::spec_bounds(spec) else { return inner };
        if inner.is_empty() {
            return inner;
        }
        defs.shadows += 1;
        let id = format!("shadow{}", defs.shadows);
        let _ = write!(
            defs.body,
            r#"<filter id="{id}" filterUnits="userSpaceOnUse" x="{}" y="{}" width="{}" height="{}" color-interpolation-filters="sRGB"><feDropShadow dx="{}" dy="{}" stdDeviation="{}" flood-color="{}" flood-opacity="{}"/></filter>"#,
            num(b[0]),
            num(b[1]),
            num(b[2]),
            num(b[3]),
            num(sh.dx),
            num(sh.dy),
            num(sh.blur.max(0.0) / 2.0),
            hex_color(sh.color),
            num(f64::from(sh.opacity)),
        );
        return format!(r#"<g filter="url(#{id})">{inner}</g>"#);
    }
    // An appearance stack writes one element per paint in a group (v0.250.0).
    // Arrowheads likewise: the line cut back, then the heads filled; and a
    // brush's artwork, piece by piece (v0.265.0).
    if onepaint_stroke::appearance::splits(spec) {
        use onepaint_stroke::arrowheads::{PaintGroup, paint_groups};
        let mut parts = String::new();
        for g in paint_groups(&onepaint_stroke::appearance::paints_of(spec)) {
            match g {
                PaintGroup::Part(p) => parts.push_str(&path_element(p, defs.as_deref_mut())),
                PaintGroup::Group(pair, o) => {
                    let inner: String = pair.iter().map(|p| path_element(p, defs.as_deref_mut())).collect();
                    let _ = write!(parts, r#"<g opacity="{}">{inner}</g>"#, num(f64::from(o)));
                }
            }
        }
        return if parts.is_empty() { parts } else { format!("<g>{parts}</g>") };
    }
    // A width profile (v0.248.0) goes out as its outline, filled: SVG strokes
    // are one width.
    if crate::widths::has_widths(spec.stroke.as_ref()) {
        let under =
            if spec.fill.is_some() { path_element(&PathSpec { stroke: None, ..spec.clone() }, defs.as_deref_mut()) } else { String::new() };
        let band = crate::widths::width_stroke_as_fill(spec).map(|b| path_element(&b, None)).unwrap_or_default();
        return under + &band;
    }
    let geometry = onepaint_stroke::corners::geometry_of(spec);
    let d = subpaths_to_svg_d(&geometry, 2);
    if d.is_empty() {
        return String::new();
    }
    let mut s = format!(r#"<path d="{d}""#);
    let closed = geometry.iter().any(|p| p.closed && p.anchors.len() >= 3);
    match &spec.fill {
        Some(f) if f.opacity > 0.0 && closed => {
            let paint = match (&f.gradient, defs) {
                (Some(g), Some(defs)) => {
                    defs.gradients += 1;
                    let id = format!("gradient{}", defs.gradients);
                    defs.body.push_str(&gradient_element(g, &id));
                    format!("url(#{id})")
                }
                _ => hex_color(f.color),
            };
            let _ = write!(s, r#" fill="{paint}" fill-rule="{}""#, rule_name(spec));
            if f.opacity < 1.0 {
                let _ = write!(s, r#" fill-opacity="{}""#, num(f64::from(f.opacity)));
            }
        }
        _ => s.push_str(r#" fill="none""#),
    }
    if let Some(k) = spec.stroke.as_ref().filter(|k| k.is_plain() && k.size > 0.0 && k.opacity > 0.0) {
        let _ = write!(s, r#" stroke="{}" stroke-width="{}""#, hex_color(k.color), num(k.size));
        if k.opacity < 1.0 {
            let _ = write!(s, r#" stroke-opacity="{}""#, num(f64::from(k.opacity)));
        }
        let join = k.join.unwrap_or(LineJoin::Round);
        let _ = write!(s, r#" stroke-linecap="{}" stroke-linejoin="{}""#, cap_name(k.cap.unwrap_or(LineCap::Round)), join_name(join));
        let ml = k.miter_limit.unwrap_or(4.0);
        if join == LineJoin::Miter && (ml - 4.0).abs() > 1e-9 {
            let _ = write!(s, r#" stroke-miterlimit="{}""#, num(ml));
        }
        if let Some(dash) = k.dash.as_ref().filter(|d| d.iter().any(|v| *v > 0.0)) {
            let _ = write!(s, r#" stroke-dasharray="{}""#, dash.iter().map(|v| num(*v)).collect::<Vec<_>>().join(" "));
        }
    }
    s.push_str("/>");
    s
}

/// A similarity (rotation, uniform scale, maybe a flip, a move).
fn is_similarity(m: &Affine) -> bool {
    let (sx, sy) = (m.a.hypot(m.b), m.c.hypot(m.d));
    sx > 1e-9 && (sx - sy).abs() <= 1e-6 * sx.max(1.0) && (m.a * m.c + m.b * m.d).abs() <= 1e-6 * sx * sy.max(1.0)
}

/// A master's JSON with numbers rounded to 1e-4 and links and ids dropped:
/// two copies of one symbol compare equal.
fn master_key(master: &[PathSpec]) -> String {
    fn round(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Number(n) => {
                if let Some(f) = n.as_f64() {
                    let r = (f * 1e4).round() / 1e4;
                    *v = serde_json::json!(if r == 0.0 { 0.0 } else { r });
                }
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(round),
            serde_json::Value::Object(o) => o.values_mut().for_each(round),
            _ => {}
        }
    }
    let specs: Vec<PathSpec> = master.iter().map(|s| PathSpec { symbol: None, id: None, ..s.clone() }).collect();
    let mut v = serde_json::to_value(specs).unwrap_or_default();
    round(&mut v);
    v.to_string()
}

/// A flat (ungrouped) vector layer: shapes in order, a whole symbol copy as
/// a `<use>` when it is a moved, turned or evenly scaled copy of the first.
fn flat_paths(specs: &[PathSpec], defs: &mut Defs) -> String {
    let mut out = String::new();
    // symbol id → (its `<symbol>` id, its master's key).
    let mut syms: HashMap<String, (String, String)> = HashMap::new();
    let mut i = 0;
    while i < specs.len() {
        let s = &specs[i];
        if let Some(link) = &s.symbol {
            let parts = instance_parts(specs, i);
            let run_ok = parts.len() > 1 || parts == [i];
            let contiguous = run_ok && parts.first() == Some(&i) && parts.windows(2).all(|w| w[1] == w[0] + 1);
            if contiguous && is_similarity(&link.transform) && parts.iter().all(|&k| !specs[k].hidden) {
                let master = instance_master(specs, &parts);
                if let (Some(master), Some(_)) = (master, invert(&link.transform)) {
                    let key = master_key(&master);
                    let sym = match syms.get(&link.id) {
                        Some((sid, k)) if *k == key => Some(sid.clone()),
                        Some(_) => None,
                        None => {
                            defs.symbols += 1;
                            let sid = format!("symbol{}", defs.symbols);
                            let body: String = master.iter().map(|m| path_element(m, Some(defs))).collect();
                            let _ = write!(
                                defs.body,
                                r#"<symbol id="{sid}" inkscape:label="{}" overflow="visible">{body}</symbol>"#,
                                escape_xml(&link.name)
                            );
                            syms.insert(link.id.clone(), (sid.clone(), key));
                            Some(sid)
                        }
                    };
                    if let Some(sid) = sym {
                        let m = &link.transform;
                        let _ = write!(
                            out,
                            r##"<use href="#{sid}" transform="matrix({} {} {} {} {} {})"/>"##,
                            num6(m.a),
                            num6(m.b),
                            num6(m.c),
                            num6(m.d),
                            num6(m.e),
                            num6(m.f)
                        );
                        i += parts.len();
                        continue;
                    }
                }
            }
        }
        if !s.hidden {
            out.push_str(&path_element(s, Some(defs)));
        }
        i += 1;
    }
    out
}

/// A grouped vector layer: `<g>` per group, a clipping mask as a
/// `<clipPath>` on its group; hidden shapes and groups dropped.
fn tree_paths(specs: &[PathSpec], tree: &[VectorNode], defs: &mut Defs) -> String {
    let look = ClipLookup::new(Some(tree), specs);
    let by_id: HashMap<&str, &PathSpec> = specs.iter().filter_map(|s| s.id.as_deref().map(|id| (id, s))).collect();
    let mut clips: HashMap<String, String> = HashMap::new();
    fn walk(
        ns: &[VectorNode],
        by_id: &HashMap<&str, &PathSpec>,
        look: &ClipLookup<'_>,
        defs: &mut Defs,
        clips: &mut HashMap<String, String>,
        out: &mut String,
    ) {
        for n in ns {
            match n {
                VectorNode::Shape { id } => {
                    if let Some(s) = by_id.get(id.as_str())
                        && !look.skips(s)
                    {
                        out.push_str(&path_element(s, Some(defs)));
                    }
                }
                VectorNode::Group { group, children } => {
                    if group.hidden {
                        continue;
                    }
                    let name = escape_xml(&group.name);
                    match children.last() {
                        Some(VectorNode::Shape { id: top }) if group.clip => {
                            let clip_id = match (clips.get(top), by_id.get(top.as_str())) {
                                (Some(c), _) => Some(c.clone()),
                                (None, Some(s)) => {
                                    defs.clips += 1;
                                    let c = format!("clip{}", defs.clips);
                                    let d = subpaths_to_svg_d(&onepaint_stroke::corners::geometry_of(s), 2);
                                    let _ = write!(
                                        defs.body,
                                        r#"<clipPath id="{c}" clipPathUnits="userSpaceOnUse"><path d="{d}" clip-rule="{}"/></clipPath>"#,
                                        rule_name(s)
                                    );
                                    clips.insert(top.clone(), c.clone());
                                    Some(c)
                                }
                                _ => None,
                            };
                            match clip_id {
                                Some(c) => {
                                    let _ = write!(out, r#"<g inkscape:label="{name}" clip-path="url(#{c})">"#);
                                }
                                None => {
                                    let _ = write!(out, r#"<g inkscape:label="{name}">"#);
                                }
                            }
                            walk(&children[..children.len() - 1], by_id, look, defs, clips, out);
                            out.push_str("</g>");
                        }
                        _ => {
                            let _ = write!(out, r#"<g inkscape:label="{name}">"#);
                            walk(children, by_id, look, defs, clips, out);
                            out.push_str("</g>");
                        }
                    }
                }
            }
        }
    }
    let mut out = String::new();
    walk(tree, &by_id, &look, defs, &mut clips, &mut out);
    // Shapes the tree doesn't name go on top.
    let named: HashSet<String> = flatten_ids(tree).into_iter().collect();
    for s in specs {
        if s.id.as_ref().is_none_or(|id| !named.contains(id)) && !s.hidden {
            out.push_str(&path_element(s, Some(defs)));
        }
    }
    out
}

/// A vector layer's contents.
pub fn vector_paths(specs: &[PathSpec], tree: Option<&[VectorNode]>, defs: &mut Defs) -> String {
    let specs = &crate::connector_jumps::jumped(specs);
    match tree {
        Some(t) if has_groups(Some(t)) => tree_paths(specs, t, defs),
        _ => flat_paths(specs, defs),
    }
}

struct Ctx<'a> {
    defs: &'a mut Defs,
    layers: usize,
    size: (f64, f64),
}

fn meta_of(n: &SvgNode) -> &SvgMeta {
    match n {
        SvgNode::Image { meta, .. } | SvgNode::Vector { meta, .. } | SvgNode::Group { meta, .. } | SvgNode::Empty { meta } => meta,
    }
}

fn node(n: &SvgNode, cx: &mut Ctx<'_>) -> String {
    let meta = meta_of(n);
    cx.layers += 1;
    let mut s = format!(r#"<g id="layer{}" inkscape:groupmode="layer" inkscape:label="{}""#, cx.layers, escape_xml(&meta.name));
    if meta.opacity < 1.0 {
        let _ = write!(s, r#" opacity="{}""#, num(meta.opacity.max(0.0)));
    }
    let mut style = Vec::new();
    if !meta.visible {
        style.push("display:none".to_string());
    }
    if let Some(b) = &meta.blend {
        style.push(format!("mix-blend-mode:{b}"));
    }
    if !style.is_empty() {
        let _ = write!(s, r#" style="{}""#, style.join(";"));
    }
    if let Some(png) = &meta.mask {
        cx.defs.masks += 1;
        let id = format!("mask{}", cx.defs.masks);
        let (w, h) = (num(cx.size.0), num(cx.size.1));
        let _ = write!(
            cx.defs.body,
            r#"<mask id="{id}" maskUnits="userSpaceOnUse" x="0" y="0" width="{w}" height="{h}"><image x="0" y="0" width="{w}" height="{h}" href="{png}"/></mask>"#
        );
        let _ = write!(s, r#" mask="url(#{id})""#);
    }
    s.push('>');
    match n {
        SvgNode::Image { x, y, width, height, href, .. } => {
            let _ =
                write!(s, r#"<image x="{}" y="{}" width="{}" height="{}" href="{href}"/>"#, num(*x), num(*y), num(*width), num(*height));
        }
        SvgNode::Vector { specs, tree, .. } => s.push_str(&vector_paths(specs, tree.as_deref(), cx.defs)),
        SvgNode::Group { children, .. } => {
            let inner: Vec<String> = children.iter().map(|c| node(c, cx)).collect();
            s.push_str(&inner.join("\n"));
        }
        SvgNode::Empty { .. } => {}
    }
    s.push_str("</g>");
    s
}

/// The whole drawing as an SVG document.
pub fn build_svg(width: u32, height: u32, nodes: &[SvgNode]) -> String {
    let mut defs = Defs::default();
    let mut cx = Ctx { defs: &mut defs, layers: 0, size: (f64::from(width), f64::from(height)) };
    let layers: Vec<String> = nodes.iter().map(|n| node(n, &mut cx)).collect();
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let _ = writeln!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="{width}" height="{height}" viewBox="0 0 {width} {height}">"#
    );
    if !defs.body.is_empty() {
        let _ = writeln!(out, "<defs>{}</defs>", defs.body);
    }
    out.push_str(&layers.join("\n"));
    out.push_str("\n</svg>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::symbols::{make_symbol, place_instance};
    use crate::tree::Group;
    use onepaint_stroke::bezier::{FillRule, GradientStop, PathAnchor, PathFill, PathStroke, StrokeKind, XY};

    fn tri() -> Vec<Subpath> {
        vec![Subpath {
            anchors: vec![PathAnchor::corner(0.0, 0.0), PathAnchor::corner(10.0, 0.0), PathAnchor::corner(10.0, 10.0)],
            closed: true,
        }]
    }

    fn plain(size: f64) -> PathStroke {
        PathStroke {
            kind: Some(StrokeKind::Plain),
            brush_id: "hard-round".into(),
            size,
            color: [0.0, 0.0, 0.0],
            opacity: 1.0,
            ..Default::default()
        }
    }

    fn red(opacity: f32) -> PathFill {
        PathFill { color: [1.0, 0.0, 0.0], opacity, ..Default::default() }
    }

    #[test]
    fn a_plain_shape_writes_its_fill_and_stroke() {
        let s = PathSpec {
            subpaths: tri(),
            fill: Some(red(0.5)),
            stroke: Some(PathStroke {
                cap: Some(LineCap::Butt),
                join: Some(LineJoin::Miter),
                miter_limit: Some(6.0),
                dash: Some(vec![12.0, 8.0]),
                ..plain(4.0)
            }),
            ..Default::default()
        };
        assert_eq!(
            path_element(&s, None),
            r##"<path d="M0 0 L10 0 L10 10 L0 0 Z" fill="#ff0000" fill-rule="evenodd" fill-opacity="0.5" stroke="#000000" stroke-width="4" stroke-linecap="butt" stroke-linejoin="miter" stroke-miterlimit="6" stroke-dasharray="12 8"/>"##
        );
        let nz = PathSpec { fill_rule: Some(FillRule::Nonzero), ..s.clone() };
        assert!(path_element(&nz, None).contains(r#"fill-rule="nonzero""#));
        let open = PathSpec { fill: None, stroke: Some(plain(2.0)), ..s.clone() };
        let e = path_element(&open, None);
        assert!(e.contains(r#"fill="none""#) && e.contains(r#"stroke-linecap="round" stroke-linejoin="round""#), "{e}");
        assert!(!e.contains("miterlimit") && !e.contains("dasharray"));
        let brush = PathSpec { stroke: Some(PathStroke { kind: Some(StrokeKind::Brush), ..plain(2.0) }), ..s.clone() };
        assert!(!path_element(&brush, None).contains("stroke="));
        assert!(exports_as_paths(std::slice::from_ref(&open)));
        assert!(!exports_as_paths(&[open, brush]));
        assert!(exports_as_paths(&[PathSpec { stroke: None, ..s }]));
    }

    #[test]
    fn helpers_format_colours_text_and_numbers() {
        assert_eq!(hex_color([1.0, 0.5, 0.0]), "#ff8000");
        assert_eq!(escape_xml("a<b>&\"'"), "a&lt;b&gt;&amp;&quot;&apos;");
        assert_eq!(fmt_num(-0.0001, 3), "0");
        assert_eq!(fmt_num(1.23456, 3), "1.235");
        assert_eq!(fmt_num(20.0, 2), "20");
    }

    #[test]
    fn layers_keep_names_opacity_blend_visibility_and_masks() {
        let meta = |name: &str| SvgMeta { name: name.into(), ..Default::default() };
        let nodes = vec![
            SvgNode::Image { meta: meta("Paper"), x: 0.0, y: 0.0, width: 100.0, height: 80.0, href: "data:image/png;base64,AAA".into() },
            SvgNode::Group {
                meta: SvgMeta { opacity: 0.8, blend: Some("multiply".into()), ..meta("Ink & \"colour\" <1>") },
                children: vec![SvgNode::Vector {
                    meta: SvgMeta { visible: false, mask: Some("data:image/png;base64,BBB".into()), ..meta("Lines") },
                    specs: vec![PathSpec { subpaths: tri(), fill: Some(red(1.0)), ..Default::default() }],
                    tree: None,
                }],
            },
            SvgNode::Empty { meta: meta("Empty") },
        ];
        let svg = build_svg(100, 80, &nodes);
        assert!(svg.contains(r#"width="100" height="80" viewBox="0 0 100 80""#));
        assert!(svg.contains(r#"<image x="0" y="0" width="100" height="80" href="data:image/png;base64,AAA"/>"#));
        assert!(svg.contains(r#"inkscape:label="Ink &amp; &quot;colour&quot; &lt;1&gt;""#));
        assert!(svg.contains(r#"opacity="0.8" style="mix-blend-mode:multiply""#));
        assert!(svg.contains(r#"style="display:none" mask="url(#mask1)""#));
        assert!(svg.contains(r#"<mask id="mask1" maskUnits="userSpaceOnUse""#));
        assert!(!svg.contains("mix-blend-mode:normal"));
        for k in 1..=4 {
            assert!(svg.contains(&format!(r#"id="layer{k}""#)));
        }
        assert_eq!(svg.matches("inkscape:groupmode").count(), 4);
        assert!(svg.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg "));
        assert!(svg.ends_with("</g>\n</svg>\n"));
    }

    fn stop(offset: f64, color: [f32; 3], opacity: f32) -> GradientStop {
        GradientStop { offset, color, opacity, ..Default::default() }
    }

    #[test]
    fn gradients_go_in_defs() {
        let g = Gradient {
            kind: GradientKind::Radial,
            transform: Affine { a: 5.0, b: 0.0, c: 0.0, d: 5.0, e: 5.0, f: 5.0 },
            stops: vec![stop(0.0, [1.0, 0.0, 0.0], 1.0), stop(1.0, [0.0, 0.0, 1.0], 0.5)],
            focal: None,
            spread: None,
            extra: Default::default(),
        };
        let s = PathSpec { subpaths: tri(), fill: Some(PathFill { gradient: Some(g.clone()), ..red(1.0) }), ..Default::default() };
        let mut defs = Defs::default();
        let e = path_element(&s, Some(&mut defs));
        assert!(
            defs.body.contains(r#"<radialGradient id="gradient1" gradientUnits="userSpaceOnUse" cx="0" cy="0" r="1" gradientTransform="matrix(5 0 0 5 5 5)">"#),
            "{}",
            defs.body
        );
        assert!(defs.body.contains(r##"<stop offset="1" stop-color="#0000ff" stop-opacity="0.5"/>"##));
        assert!(e.contains(r#"fill="url(#gradient1)""#));
        assert!(path_element(&s, None).contains(r##"fill="#ff0000""##));
        let f = Gradient { focal: Some(XY { x: 0.25, y: -0.5 }), spread: Some(Spread::Repeat), ..g };
        let s = PathSpec { fill: Some(PathFill { gradient: Some(f), ..red(1.0) }), ..s };
        let mut defs = Defs::default();
        path_element(&s, Some(&mut defs));
        assert!(defs.body.contains(r#"fx="0.25" fy="-0.5""#) && defs.body.contains(r#"spreadMethod="repeat""#));
    }

    fn square(x: f64, y: f64, w: f64) -> PathSpec {
        PathSpec {
            subpaths: vec![Subpath {
                anchors: vec![
                    PathAnchor::corner(x, y),
                    PathAnchor::corner(x + w, y),
                    PathAnchor::corner(x + w, y + w),
                    PathAnchor::corner(x, y + w),
                ],
                closed: true,
            }],
            fill: Some(red(1.0)),
            ..Default::default()
        }
    }

    #[test]
    fn symbol_copies_become_uses() {
        let master = make_symbol(&[square(0.0, 0.0, 10.0)], "Badge", "s1", "i1");
        let (c, s) = (0.5f64.cos() * 2.0, 0.5f64.sin() * 2.0);
        let turned = Affine { a: c, b: s, c: -s, d: c, e: 100.0, f: 40.0 };
        let second = place_instance(&master, &turned, "i2");
        let specs: Vec<PathSpec> = master.iter().cloned().chain(second.clone()).collect();
        let mut defs = Defs::default();
        let out = vector_paths(&specs, None, &mut defs);
        assert_eq!(defs.body.matches("<symbol ").count(), 1);
        assert!(defs.body.contains(r#"inkscape:label="Badge""#));
        assert_eq!(out.matches("<use ").count(), 2);
        assert_eq!(format!("{out}{}", defs.body).matches("<path").count(), 1);
        assert!(out.contains(r##"<use href="#symbol1" transform="matrix(1 0 0 1 0 0)"/>"##), "{out}");
        assert!(out.contains("matrix(1.755165 0.958851 -0.958851 1.755165 100 40)"), "{out}");
        // An edited copy goes out as paths.
        let mut edited = second.clone();
        edited[0].subpaths[0].anchors[0].x += 30.0;
        let specs: Vec<PathSpec> = master.iter().cloned().chain(edited).collect();
        let mut defs = Defs::default();
        let out = vector_paths(&specs, None, &mut defs);
        assert_eq!(out.matches("<use ").count(), 1);
        assert_eq!(format!("{out}{}", defs.body).matches("<path").count(), 2);
        // A stretched lone copy too.
        let stretched = place_instance(&master, &Affine { a: 3.0, ..Affine::default() }, "i3");
        let mut defs = Defs::default();
        let out = vector_paths(&stretched, None, &mut defs);
        assert_eq!((out.matches("<use ").count(), defs.body.matches("<symbol").count()), (0, 0));
    }

    fn with_id(s: PathSpec, id: &str) -> PathSpec {
        PathSpec { id: Some(id.into()), ..s }
    }

    fn group(name: &str, clip: bool, children: Vec<VectorNode>) -> VectorNode {
        VectorNode::Group { group: Group { id: name.into(), name: name.into(), clip, ..Default::default() }, children }
    }

    fn shape(id: &str) -> VectorNode {
        VectorNode::Shape { id: id.into() }
    }

    #[test]
    fn groups_and_clipping_masks_nest() {
        let specs =
            vec![with_id(square(0.0, 0.0, 10.0), "a"), with_id(square(20.0, 0.0, 10.0), "b"), with_id(square(40.0, 0.0, 10.0), "c")];
        let tree = vec![group("Logo", false, vec![shape("a"), shape("b")]), shape("c")];
        let mut defs = Defs::default();
        let out = vector_paths(&specs, Some(&tree), &mut defs);
        assert!(out.starts_with(r#"<g inkscape:label="Logo"><path"#) && out.contains("/><path") && out.contains("</g><path"), "{out}");
        let tree = vec![group("Clip Group 1", true, vec![shape("a"), shape("b"), shape("c")])];
        let mut defs = Defs::default();
        let out = vector_paths(&specs, Some(&tree), &mut defs);
        assert_eq!(out.matches(r#"clip-path="url(#clip1)""#).count(), 1);
        assert_eq!(out.matches("<path").count(), 2, "the clip shape isn't drawn");
        assert!(out.starts_with(r#"<g inkscape:label="Clip Group 1" clip-path="url(#clip1)"><path"#), "{out}");
        assert!(defs.body.contains(r#"<clipPath id="clip1" clipPathUnits="userSpaceOnUse"><path d="M40 0"#));
    }
}
