//! Cubic-bezier path geometry for the pen tool and path layers
//! (happypaint `engine/stroke/bezier-path.ts`, spec 22). Pure; document space.

use crate::connector::{ConnectorSpec, GluePoint};
use serde::{Deserialize, Serialize};

pub type Pt = [f64; 2];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnchorKind {
    #[default]
    Corner,
    Smooth,
}

/// An editable anchor; handles are offsets from it (absent = straight side).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PathAnchor {
    pub x: f64,
    pub y: f64,
    #[serde(rename = "inX", default, skip_serializing_if = "Option::is_none")]
    pub in_x: Option<f64>,
    #[serde(rename = "inY", default, skip_serializing_if = "Option::is_none")]
    pub in_y: Option<f64>,
    #[serde(rename = "outX", default, skip_serializing_if = "Option::is_none")]
    pub out_x: Option<f64>,
    #[serde(rename = "outY", default, skip_serializing_if = "Option::is_none")]
    pub out_y: Option<f64>,
    #[serde(default)]
    pub kind: AnchorKind,
    /// A live corner's radius in document px (happypaint v0.247.0): the
    /// anchor stays sharp and the outline as drawn rounds it. Absent = sharp.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
}

impl PathAnchor {
    pub fn corner(x: f64, y: f64) -> Self {
        Self { x, y, ..Default::default() }
    }

    pub fn has_in(&self) -> bool {
        self.in_x.is_some() || self.in_y.is_some()
    }

    pub fn has_out(&self) -> bool {
        self.out_x.is_some() || self.out_y.is_some()
    }

    pub fn in_handle(&self) -> Pt {
        [self.in_x.unwrap_or(0.0), self.in_y.unwrap_or(0.0)]
    }

    pub fn out_handle(&self) -> Pt {
        [self.out_x.unwrap_or(0.0), self.out_y.unwrap_or(0.0)]
    }

    fn clear_handles(&mut self) {
        (self.in_x, self.in_y, self.out_x, self.out_y) = (None, None, None, None);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Subpath {
    pub anchors: Vec<PathAnchor>,
    #[serde(default)]
    pub closed: bool,
}

/// How a path's stroke is drawn (happypaint v0.218.0): through a brush, or
/// as a plain Canvas-2D line. Absent in a file means `Brush`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StrokeKind {
    #[default]
    Brush,
    Plain,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineCap {
    Butt,
    #[default]
    Round,
    Square,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineJoin {
    Miter,
    #[default]
    Round,
    Bevel,
}

/// Absent in a file means even-odd (happypaint's default).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FillRule {
    Nonzero,
    #[default]
    Evenodd,
}

/// Unknown keys, kept so an edit never drops what a newer app wrote.
pub type Extra = serde_json::Map<String, serde_json::Value>;

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathStroke {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<StrokeKind>,
    #[serde(default)]
    pub brush_id: String,
    pub size: f64,
    /// Straight RGB 0..1.
    pub color: [f32; 3],
    pub opacity: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u32>,
    /// The brush's settings as the stroke was drawn (happypaint v0.241.26):
    /// it draws with these, whatever `brush_id` names later. `None` on
    /// strokes from before; they are given one on open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brush: Option<serde_json::Value>,
    /// Plain strokes: line ends (absent = round).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap: Option<LineCap>,
    /// Plain strokes: corners (absent = round).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join: Option<LineJoin>,
    /// Plain strokes: absent = 4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub miter_limit: Option<f64>,
    /// Plain strokes: dash and gap lengths in px.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dash: Option<Vec<f64>>,
    /// Plain strokes: a width profile (happypaint v0.248.0); see
    /// `crate::width_profile`. Points that don't read are dropped.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "lenient_widths")]
    pub widths: Option<Vec<WidthPoint>>,
    /// Brush strokes: the pen pressure the vector Pencil recorded, as points
    /// along each subpath (happypaint v0.253.0); see
    /// `crate::width_profile::pressure_at`. Absent = full pressure all along.
    /// Points that don't read are dropped.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "lenient_pressure")]
    pub pressure: Option<Vec<PressurePoint>>,
    /// Plain strokes: heads at the ends of an open line (happypaint
    /// v0.253.13); see `crate::arrowheads`. One that doesn't read is dropped.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
    pub start_head: Option<crate::arrowheads::ArrowHead>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
    pub end_head: Option<crate::arrowheads::ArrowHead>,
    /// Plain strokes: an art, scatter or pattern brush (happypaint v0.265.0);
    /// see `crate::art_brush`. The stroke draws this artwork along the path,
    /// sized by `size`. Absent = a line. One that doesn't read is dropped.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
    pub art: Option<std::sync::Arc<crate::art_brush::StrokeArt>>,
    /// Linked to this global swatch (happypaint v0.245.0). `color` still
    /// holds the colour: rendering never reads the link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swatch: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// A width point: `t` along the subpath (0..1 of its length), `w` × size.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WidthPoint {
    pub t: f64,
    pub w: f64,
}

/// Pen pressure `p` (0..1) at `t` (0..1 of a subpath's length).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PressurePoint {
    pub t: f64,
    pub p: f64,
}

fn lenient_pressure<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Vec<PressurePoint>>, D::Error> {
    let v = Option::<Vec<serde_json::Value>>::deserialize(d).unwrap_or_default();
    Ok(v.map(|list| list.into_iter().filter_map(|e| serde_json::from_value(e).ok()).collect()))
}

/// A value that doesn't read is dropped.
fn lenient<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    let v = Option::<serde_json::Value>::deserialize(d)?;
    Ok(v.and_then(|v| serde_json::from_value(v).ok()))
}

fn lenient_widths<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Vec<WidthPoint>>, D::Error> {
    let v = Option::<Vec<serde_json::Value>>::deserialize(d).unwrap_or_default();
    Ok(v.map(|list| list.into_iter().filter_map(|e| serde_json::from_value(e).ok()).collect()))
}

impl PathStroke {
    pub fn is_plain(&self) -> bool {
        self.kind == Some(StrokeKind::Plain)
    }
}

/// Blend modes a shape can take within its layer (happypaint v0.260.0): the
/// ones Canvas 2D, CSS `mix-blend-mode` and PDF `/BM` all have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ShapeBlend {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

impl ShapeBlend {
    pub const ALL: [ShapeBlend; 16] = {
        use ShapeBlend::*;
        [
            Normal, Multiply, Screen, Overlay, Darken, Lighten, ColorDodge, ColorBurn, HardLight, SoftLight, Difference, Exclusion, Hue,
            Saturation, Color, Luminosity,
        ]
    };

    /// Its name in files and in CSS.
    pub fn name(self) -> &'static str {
        match self {
            ShapeBlend::Normal => "normal",
            ShapeBlend::Multiply => "multiply",
            ShapeBlend::Screen => "screen",
            ShapeBlend::Overlay => "overlay",
            ShapeBlend::Darken => "darken",
            ShapeBlend::Lighten => "lighten",
            ShapeBlend::ColorDodge => "color-dodge",
            ShapeBlend::ColorBurn => "color-burn",
            ShapeBlend::HardLight => "hard-light",
            ShapeBlend::SoftLight => "soft-light",
            ShapeBlend::Difference => "difference",
            ShapeBlend::Exclusion => "exclusion",
            ShapeBlend::Hue => "hue",
            ShapeBlend::Saturation => "saturation",
            ShapeBlend::Color => "color",
            ShapeBlend::Luminosity => "luminosity",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ShapeBlend::Normal => "Normal",
            ShapeBlend::Multiply => "Multiply",
            ShapeBlend::Screen => "Screen",
            ShapeBlend::Overlay => "Overlay",
            ShapeBlend::Darken => "Darken",
            ShapeBlend::Lighten => "Lighten",
            ShapeBlend::ColorDodge => "Color Dodge",
            ShapeBlend::ColorBurn => "Color Burn",
            ShapeBlend::HardLight => "Hard Light",
            ShapeBlend::SoftLight => "Soft Light",
            ShapeBlend::Difference => "Difference",
            ShapeBlend::Exclusion => "Exclusion",
            ShapeBlend::Hue => "Hue",
            ShapeBlend::Saturation => "Saturation",
            ShapeBlend::Color => "Color",
            ShapeBlend::Luminosity => "Luminosity",
        }
    }
}

/// A shape's link to a symbol (happypaint `SymbolLink`): which symbol,
/// which placed copy, and the copy's transform (symbol space → document).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SymbolLink {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub instance: String,
    #[serde(default)]
    pub transform: Affine,
}

fn lenient_link<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<SymbolLink>, D::Error> {
    let v = Option::<serde_json::Value>::deserialize(d)?;
    Ok(v.and_then(|v| serde_json::from_value(v).ok()))
}

/// x' = a·x + c·y + e, y' = b·x + d·y + f (canvas `setTransform` order).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Affine {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

impl Default for Affine {
    fn default() -> Self {
        Self { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 }
    }
}

impl Affine {
    pub fn apply(&self, p: Pt) -> Pt {
        [self.a * p[0] + self.c * p[1] + self.e, self.b * p[0] + self.d * p[1] + self.f]
    }

    /// The map back; `None` when it flattens the plane.
    pub fn inverse(&self) -> Option<Affine> {
        let det = self.a * self.d - self.b * self.c;
        if det.is_nan() || det.abs() < 1e-12 {
            return None;
        }
        let (a, b, c, d) = (self.d / det, -self.b / det, -self.c / det, self.a / det);
        Some(Affine { a, b, c, d, e: -(a * self.e + c * self.f), f: -(b * self.e + d * self.f) })
    }

    /// `self` after `first`: apply `first`, then `self`.
    pub fn then_after(&self, first: &Affine) -> Affine {
        let (m, n) = (self, first);
        Affine {
            a: m.a * n.a + m.c * n.b,
            b: m.b * n.a + m.d * n.b,
            c: m.a * n.c + m.c * n.d,
            d: m.b * n.c + m.d * n.d,
            e: m.a * n.e + m.c * n.f + m.e,
            f: m.b * n.e + m.d * n.f + m.f,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GradientKind {
    #[default]
    Linear,
    Radial,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Spread {
    #[default]
    Pad,
    Reflect,
    Repeat,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct XY {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GradientStop {
    pub offset: f64,
    /// Straight RGB 0..1.
    pub color: [f32; 3],
    pub opacity: f32,
    /// Where the colour is halfway to the next stop, 0..1 of the gap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mid: Option<f64>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// A shape's gradient fill (happypaint `engine/vector/gradient.ts`). In
/// gradient space a linear one runs (0,0)→(1,0) and a radial one fills the
/// unit circle; `transform` maps that space to the document.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Gradient {
    pub kind: GradientKind,
    pub transform: Affine,
    pub stops: Vec<GradientStop>,
    /// Radial: the focal point in gradient space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focal: Option<XY>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spread: Option<Spread>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PathFill {
    pub color: [f32; 3],
    pub opacity: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<Gradient>,
    /// Linked to this global swatch (happypaint v0.245.0); see `PathStroke`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swatch: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathSpec {
    pub subpaths: Vec<Subpath>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<PathStroke>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<PathFill>,
    /// Absent = even-odd.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_rule: Option<FillRule>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
    /// A symbol instance's link (spec 66, V5): parts sharing `id` and
    /// `instance` are one placed copy. A link that doesn't read is dropped.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "lenient_link")]
    pub symbol: Option<SymbolLink>,
    /// Unique within the drawing; `vectorTree` refers to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Extra fills and strokes, bottom first (happypaint v0.250.0); see
    /// `crate::appearance`. Absent = the shape's own fill and stroke only.
    /// Entries that don't read are dropped.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "lenient_appearance")]
    pub appearance: Option<Vec<AppearanceEntry>>,
    /// Live effects (happypaint v0.251.0); see `crate::effects`. Ones
    /// this build can't draw are kept for the file.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "lenient_effects")]
    pub effects: Option<Vec<crate::effects::ShapeEffect>>,
    /// A line that joins shapes and follows them (happypaint v0.254.0); see
    /// `onepaint_vector::connectors`. One that doesn't read is dropped, and
    /// the shape stays as the plain line it last was.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
    pub connector: Option<ConnectorSpec>,
    /// The id of the connector whose label (its text as outlines) this is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_for: Option<String>,
    /// Glue points: extra places on the outline a connector can attach.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
    pub glue: Option<Vec<GluePoint>>,
    /// The whole shape's opacity, 0 to 1 (happypaint v0.260.0): fill,
    /// strokes, arrowheads and shadow fade as one image, so their overlaps
    /// don't show darker. Absent = 1.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
    pub opacity: Option<f64>,
    /// How the whole shape blends with the shapes below it on its layer
    /// (happypaint v0.260.0). Absent = normal.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
    pub blend: Option<ShapeBlend>,
    /// Set only on parts from `crate::appearance::paints_of`; never saved.
    #[serde(skip)]
    pub head: crate::arrowheads::HeadRole,
    #[serde(flatten)]
    pub extra: Extra,
}

/// One paint of an appearance stack (happypaint `AppearanceEntry`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum AppearanceEntry {
    Fill {
        fill: PathFill,
        #[serde(default, skip_serializing_if = "is_false")]
        hidden: bool,
    },
    /// Always a plain stroke.
    Stroke {
        stroke: PathStroke,
        #[serde(default, skip_serializing_if = "is_false")]
        hidden: bool,
    },
    /// Where the shape's own fill, then stroke, are drawn.
    Base,
}

fn lenient_effects<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Vec<crate::effects::ShapeEffect>>, D::Error> {
    let v = Option::<Vec<serde_json::Value>>::deserialize(d).unwrap_or_default();
    Ok(v.map(|list| list.into_iter().filter_map(|e| serde_json::from_value(e).ok()).collect()))
}

fn lenient_appearance<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Vec<AppearanceEntry>>, D::Error> {
    let v = Option::<Vec<serde_json::Value>>::deserialize(d).unwrap_or_default();
    Ok(v.map(|list| list.into_iter().filter_map(|e| serde_json::from_value(e).ok()).collect()))
}

impl PathSpec {
    pub fn fill_rule(&self) -> FillRule {
        self.fill_rule.unwrap_or_default()
    }

    /// The shape's own opacity, 0 to 1.
    pub fn look_opacity(&self) -> f64 {
        self.opacity.filter(|o| o.is_finite()).map_or(1.0, |o| o.clamp(0.0, 1.0))
    }

    /// Must it draw as one image: its own opacity below 1, or a blend mode?
    pub fn isolates(&self) -> bool {
        self.look_opacity() < 1.0 || self.blend.is_some_and(|b| b != ShapeBlend::Normal)
    }

    /// The shape without its own opacity and blend.
    pub fn without_look(&self) -> PathSpec {
        PathSpec { opacity: None, blend: None, ..self.clone() }
    }
}

// ── Segments ──

pub fn segment_controls(a: &PathAnchor, b: &PathAnchor) -> [Pt; 4] {
    let (o, i) = (a.out_handle(), b.in_handle());
    [[a.x, a.y], [a.x + o[0], a.y + o[1]], [b.x + i[0], b.y + i[1]], [b.x, b.y]]
}

pub fn segment_is_curved(a: &PathAnchor, b: &PathAnchor) -> bool {
    a.has_out() || b.has_in()
}

pub fn cubic_at(p: &[Pt; 4], t: f64) -> Pt {
    let mt = 1.0 - t;
    let (a, b, c, d) = (mt * mt * mt, 3.0 * mt * mt * t, 3.0 * mt * t * t, t * t * t);
    [a * p[0][0] + b * p[1][0] + c * p[2][0] + d * p[3][0], a * p[0][1] + b * p[1][1] + c * p[2][1] + d * p[3][1]]
}

fn dist(a: Pt, b: Pt) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// Mean of the chord and the control-net length.
pub fn segment_length(p: &[Pt; 4]) -> f64 {
    (dist(p[0], p[3]) + dist(p[0], p[1]) + dist(p[1], p[2]) + dist(p[2], p[3])) / 2.0
}

/// A subpath as a polyline (curved segments sampled every ~`step` px).
pub fn flatten_subpath(sub: &Subpath, step: f64) -> Vec<Pt> {
    let a = &sub.anchors;
    let n = a.len();
    if n == 0 {
        return Vec::new();
    }
    let mut out = vec![[a[0].x, a[0].y]];
    if n == 1 {
        return out;
    }
    let segs = if sub.closed { n } else { n - 1 };
    for s in 0..segs {
        let (p, q) = (&a[s], &a[(s + 1) % n]);
        if !segment_is_curved(p, q) {
            out.push([q.x, q.y]);
            continue;
        }
        let c = segment_controls(p, q);
        let steps = ((segment_length(&c) / step).ceil() as usize).clamp(2, 96);
        out.extend((1..=steps).map(|k| cubic_at(&c, k as f64 / steps as f64)));
    }
    out
}

// ── Editing ──

/// Quantise a handle to the nearest 45°, keeping its length.
pub fn constrain_handle(dx: f64, dy: f64) -> Pt {
    let len = dx.hypot(dy);
    if len < 1e-6 {
        return [dx, dy];
    }
    let step = std::f64::consts::FRAC_PI_4;
    let ang = (dy.atan2(dx) / step).round() * step;
    [ang.cos() * len, ang.sin() * len]
}

/// Smooth anchors through `points` (Catmull-Rom → bezier, handles = chord / 6).
pub fn catmull_rom_anchors(points: &[Pt], closed: bool) -> Vec<PathAnchor> {
    let n = points.len();
    if n < 2 {
        return points.iter().map(|p| PathAnchor::corner(p[0], p[1])).collect();
    }
    let at = |i: i64| -> Pt { if closed { points[i.rem_euclid(n as i64) as usize] } else { points[i.clamp(0, n as i64 - 1) as usize] } };
    (0..n)
        .map(|i| {
            let (p, prev, next) = (points[i], at(i as i64 - 1), at(i as i64 + 1));
            let (tx, ty) = ((next[0] - prev[0]) / 6.0, (next[1] - prev[1]) / 6.0);
            let is_end = !closed && (i == 0 || i == n - 1);
            PathAnchor {
                x: p[0],
                y: p[1],
                in_x: Some(-tx),
                in_y: Some(-ty),
                out_x: Some(tx),
                out_y: Some(ty),
                kind: if is_end && tx == 0.0 && ty == 0.0 { AnchorKind::Corner } else { AnchorKind::Smooth },
                radius: None,
            }
        })
        .collect()
}

pub fn move_anchor(anchors: &mut [PathAnchor], i: usize, x: f64, y: f64) {
    if let Some(a) = anchors.get_mut(i) {
        (a.x, a.y) = (x, y);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandleSide {
    In,
    Out,
}

/// Set a handle; a smooth anchor mirrors the partner.
pub fn set_handle(anchors: &mut [PathAnchor], i: usize, side: HandleSide, h: Pt) {
    let Some(a) = anchors.get_mut(i) else { return };
    let smooth = a.kind == AnchorKind::Smooth;
    match side {
        HandleSide::Out => {
            (a.out_x, a.out_y) = (Some(h[0]), Some(h[1]));
            if smooth {
                (a.in_x, a.in_y) = (Some(-h[0]), Some(-h[1]));
            }
        }
        HandleSide::In => {
            (a.in_x, a.in_y) = (Some(h[0]), Some(h[1]));
            if smooth {
                (a.out_x, a.out_y) = (Some(-h[0]), Some(-h[1]));
            }
        }
    }
}

/// Drop anchor `i`'s out-handle and make it a corner, keeping the in-handle:
/// Photoshop's (Alt+)click on the anchor just drawn, so the next segment
/// leaves it straight instead of carrying the curve on (happypaint v0.204.13).
pub fn cut_out_handle(anchors: &mut [PathAnchor], i: usize) {
    let Some(a) = anchors.get_mut(i) else { return };
    (a.out_x, a.out_y) = (None, None);
    a.kind = AnchorKind::Corner;
}

/// Set anchor `i`'s out-handle alone, as a corner (the in-handle is not
/// mirrored): Photoshop's Alt+drag, aiming the next segment without bending
/// the last.
pub fn set_out_handle_only(anchors: &mut [PathAnchor], i: usize, h: Pt) {
    let Some(a) = anchors.get_mut(i) else { return };
    (a.out_x, a.out_y) = (Some(h[0]), Some(h[1]));
    a.kind = AnchorKind::Corner;
}

/// Corner ↔ smooth (smoothing derives ⅓-chord handles along the neighbours' tangent).
pub fn toggle_anchor_kind(anchors: &mut [PathAnchor], i: usize) {
    let n = anchors.len();
    if i >= n {
        return;
    }
    if anchors[i].kind == AnchorKind::Smooth {
        anchors[i].clear_handles();
        anchors[i].kind = AnchorKind::Corner;
        return;
    }
    let (prev, next, a) = (anchors[(i + n - 1) % n], anchors[(i + 1) % n], anchors[i]);
    let (mut tx, mut ty) = (next.x - prev.x, next.y - prev.y);
    let len = match tx.hypot(ty) {
        0.0 => 1.0,
        l => l,
    };
    (tx, ty) = (tx / len, ty / len);
    let or20 = |d: f64| if d == 0.0 { 20.0 } else { d };
    let d_out = or20((next.x - a.x).hypot(next.y - a.y) / 3.0);
    let d_in = or20((a.x - prev.x).hypot(a.y - prev.y) / 3.0);
    let a = &mut anchors[i];
    (a.out_x, a.out_y, a.in_x, a.in_y) = (Some(tx * d_out), Some(ty * d_out), Some(-tx * d_in), Some(-ty * d_in));
    a.kind = AnchorKind::Smooth;
}

/// Delete anchor `i` unless that would leave fewer than 2.
pub fn delete_anchor(sub: &mut Subpath, i: usize) {
    if sub.anchors.len() > 2 && i < sub.anchors.len() {
        sub.anchors.remove(i);
    }
}

/// Nearest (segment, t, distance) to `p`, within `tol`.
pub fn closest_segment(sub: &Subpath, p: Pt, tol: f64) -> Option<(usize, f64, f64)> {
    let a = &sub.anchors;
    let n = a.len();
    if n < 2 {
        return None;
    }
    let segs = if sub.closed { n } else { n - 1 };
    let mut best: Option<(usize, f64, f64)> = None;
    for s in 0..segs {
        let c = segment_controls(&a[s], &a[(s + 1) % n]);
        for k in 0..=24 {
            let t = k as f64 / 24.0;
            let d = dist(cubic_at(&c, t), p);
            if best.is_none_or(|b| d < b.2) {
                best = Some((s, t, d));
            }
        }
    }
    let (seg, bt, bd) = best.filter(|b| b.2 <= tol)?;
    // Refine inside the best sample's cell (golden section): the samples
    // alone put an inserted point up to 1/48 of a segment off (v0.243.0).
    let c = segment_controls(&a[seg], &a[(seg + 1) % n]);
    let dist_at = |t: f64| dist(cubic_at(&c, t), p);
    let g = (5f64.sqrt() - 1.0) / 2.0;
    let (mut lo, mut hi) = ((bt - 1.0 / 24.0).max(0.0), (bt + 1.0 / 24.0).min(1.0));
    for _ in 0..30 {
        if hi - lo <= 1e-9 {
            break;
        }
        let (x, y) = (hi - g * (hi - lo), lo + g * (hi - lo));
        if dist_at(x) < dist_at(y) {
            hi = y;
        } else {
            lo = x;
        }
    }
    let t = (lo + hi) / 2.0;
    let d = dist_at(t);
    Some(if d < bd { (seg, t, d) } else { (seg, bt, bd) })
}

/// Insert an anchor on segment `seg` at `t`, keeping the curve (de Casteljau).
pub fn insert_anchor_at(sub: &mut Subpath, seg: usize, t: f64) {
    let n = sub.anchors.len();
    if n < 2 || seg >= n {
        return;
    }
    let (ia, ib) = (seg, (seg + 1) % n);
    let (a, b) = (sub.anchors[ia], sub.anchors[ib]);
    let lerp = |p: Pt, q: Pt| [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t];
    let na = if !segment_is_curved(&a, &b) {
        // `t` is a parameter of the segment's cubic, whose handles sit on
        // the ends, so it lies 3t² − 2t³ of the way along (v0.243.0).
        let u = t * t * (3.0 - 2.0 * t);
        PathAnchor::corner(a.x + (b.x - a.x) * u, a.y + (b.y - a.y) * u)
    } else {
        let c = segment_controls(&a, &b);
        let (a1, b1, c1) = (lerp(c[0], c[1]), lerp(c[1], c[2]), lerp(c[2], c[3]));
        let (d1, e1) = (lerp(a1, b1), lerp(b1, c1));
        let f = lerp(d1, e1);
        let pa = &mut sub.anchors[ia];
        (pa.out_x, pa.out_y) = (Some(a1[0] - a.x), Some(a1[1] - a.y));
        let pb = &mut sub.anchors[ib];
        (pb.in_x, pb.in_y) = (Some(c1[0] - b.x), Some(c1[1] - b.y));
        PathAnchor {
            x: f[0],
            y: f[1],
            in_x: Some(d1[0] - f[0]),
            in_y: Some(d1[1] - f[1]),
            out_x: Some(e1[0] - f[0]),
            out_y: Some(e1[1] - f[1]),
            kind: AnchorKind::Smooth,
            radius: None,
        }
    };
    sub.anchors.insert(seg + 1, na);
}

// ── Whole-path operations ──

/// Bounds of every subpath (flattened), padded by half the stroke width.
pub fn bounds(specs: &[PathSpec]) -> Option<[f64; 4]> {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for s in specs {
        let pad = s.stroke.as_ref().map_or(0.0, |st| st.size / 2.0 * crate::width_profile::max_width_mul(Some(st)));
        for sub in crate::corners::geometry_of(s).iter() {
            for p in flatten_subpath(sub, 4.0) {
                (x0, y0, x1, y1) = (x0.min(p[0] - pad), y0.min(p[1] - pad), x1.max(p[0] + pad), y1.max(p[1] + pad));
            }
        }
    }
    (x1 >= x0).then_some([x0, y0, x1 - x0, y1 - y0])
}

/// A stroke scaled by `k`: its width, and how far its arrowheads sit off.
fn scaled_stroke(s: &PathStroke, k: f64) -> PathStroke {
    let mut out = PathStroke { size: s.size * k, ..s.clone() };
    for h in [&mut out.start_head, &mut out.end_head].into_iter().flatten() {
        h.offset = h.offset.map(|o| o * k);
    }
    out
}

/// Map a path through an affine transform exactly; the stroke width scales by √|det|.
pub fn affine(spec: &PathSpec, m: &Affine) -> PathSpec {
    let lin = |x: f64, y: f64| [m.a * x + m.c * y, m.b * x + m.d * y];
    let k = (m.a * m.d - m.b * m.c).abs().sqrt();
    let subpaths = spec
        .subpaths
        .iter()
        .map(|sub| Subpath {
            closed: sub.closed,
            anchors: sub
                .anchors
                .iter()
                .map(|a| {
                    let p = lin(a.x, a.y);
                    // A live corner's radius scales with the shape (happypaint v0.247.0).
                    let radius = a.radius.map(|r| r * k);
                    let mut o = PathAnchor { x: p[0] + m.e, y: p[1] + m.f, kind: a.kind, radius, ..Default::default() };
                    if a.has_in() {
                        let h = lin(a.in_handle()[0], a.in_handle()[1]);
                        (o.in_x, o.in_y) = (Some(h[0]), Some(h[1]));
                    }
                    if a.has_out() {
                        let h = lin(a.out_handle()[0], a.out_handle()[1]);
                        (o.out_x, o.out_y) = (Some(h[0]), Some(h[1]));
                    }
                    o
                })
                .collect(),
        })
        .collect();
    // A gradient moves with its shape, and so do a pattern and a colour field
    // (happypaint v0.266.0, v0.268.0), which this build keeps but can't draw.
    let map_fill = |f: &PathFill| {
        let mut f = f.clone();
        if let Some(g) = &mut f.gradient {
            g.transform = m.then_after(&g.transform);
        }
        for key in ["pattern", "field"] {
            if let Some(p) = f.extra.get_mut(key).and_then(|p| p.as_object_mut()) {
                crate::effects::carry_map(p, "transform", m);
            }
        }
        f
    };
    let fill = spec.fill.as_ref().map(map_fill);
    // A symbol copy's placement moves with it.
    let symbol = spec.symbol.clone().map(|l| SymbolLink { transform: m.then_after(&l.transform), ..l });
    // An appearance stack's strokes and gradients scale with it too.
    let appearance = spec.appearance.as_ref().map(|l| {
        l.iter()
            .map(|e| match e {
                AppearanceEntry::Stroke { stroke, hidden } => AppearanceEntry::Stroke { stroke: scaled_stroke(stroke, k), hidden: *hidden },
                AppearanceEntry::Fill { fill, hidden } => AppearanceEntry::Fill { fill: map_fill(fill), hidden: *hidden },
                AppearanceEntry::Base => AppearanceEntry::Base,
            })
            .collect()
    });
    PathSpec {
        subpaths,
        stroke: spec.stroke.as_ref().map(|s| scaled_stroke(s, k)),
        fill,
        symbol,
        appearance,
        effects: spec.effects.as_ref().map(|l| crate::effects::affine_effects(l, m)),
        // A connector's label scales with it.
        connector: spec.connector.clone().map(|mut c| {
            if let Some(l) = &mut c.label {
                l.size *= k;
            }
            c
        }),
        ..spec.clone()
    }
}

/// Every subpath as a closed contour (for selection, fill and masks).
pub fn area_contours(specs: &[PathSpec]) -> Vec<Vec<Pt>> {
    let mut out = Vec::new();
    for s in specs {
        for sub in crate::corners::geometry_of(s).iter() {
            if sub.anchors.len() < 2 {
                continue;
            }
            let poly = flatten_subpath(&Subpath { anchors: sub.anchors.clone(), closed: true }, 2.0);
            if poly.len() >= 3 {
                out.push(poly);
            }
        }
    }
    out
}

/// Photoshop's Simulate Pressure: a smoothstep taper at both ends.
pub fn simulated_pressure(poly: &[Pt]) -> Vec<f64> {
    let (fraction, max_taper, floor) = (0.3, 400.0, 0.05);
    if poly.is_empty() {
        return Vec::new();
    }
    let mut cum = vec![0.0];
    for w in poly.windows(2) {
        cum.push(cum.last().copied().unwrap_or(0.0) + dist(w[0], w[1]));
    }
    let len = cum.last().copied().unwrap_or(0.0);
    if len <= 0.0 {
        return vec![1.0; poly.len()];
    }
    let taper = (len * fraction).min(max_taper);
    let ease = |t: f64| {
        let c = t.clamp(0.0, 1.0);
        c * c * (3.0 - 2.0 * c)
    };
    cum.iter().map(|&s| floor + (1.0 - floor) * ease(s / taper).min(ease((len - s) / taper))).collect()
}
