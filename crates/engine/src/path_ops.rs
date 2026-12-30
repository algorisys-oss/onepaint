//! Vector path layers and the path menu (spec 22). Specs live in the layer's
//! `paths` (verbatim JSON); the pixels are always their rendering.

use super::*;
use onepaint_compose::{StrokeMode, apply_stroke_px, apply_stroke_px_at};
use onepaint_selection::{Mask, Mode, rasterize_polygons};
use onepaint_stroke::bezier::{PathSpec, ShapeBlend, area_contours, flatten_subpath, simulated_pressure};
use onepaint_vector::tree::VectorNode;
use rayon::prelude::*;

pub const PATH_DEFAULT_SEED: u32 = 0x5eed;

/// Which tool Stroke Path paints with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StrokePathTool {
    #[default]
    Brush,
    Eraser,
    Smudge,
    Mixer,
}

/// Resample a polyline to ~`step` px so smoothed brushes follow it exactly.
fn densify(poly: &[[f64; 2]], step: f64) -> Vec<[f64; 2]> {
    let mut out = Vec::with_capacity(poly.len());
    for w in poly.windows(2) {
        let (a, b) = (w[0], w[1]);
        let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / step).ceil().max(1.0) as usize;
        out.extend((0..n).map(|k| {
            let t = k as f64 / n as f64;
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
        }));
    }
    out.extend(poly.last().copied());
    out
}

pub(crate) fn read_paths(l: &Layer) -> Vec<PathSpec> {
    l.extra.get("paths").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default()
}

/// Connector labels' sizes, document px.
pub const LABEL_SIZE: f64 = 14.0;
pub const LABEL_SIZE_MIN: f64 = 4.0;
pub const LABEL_SIZE_MAX: f64 = 400.0;

fn layer_in<'a>(nodes: &'a [Node], id: &str) -> Option<&'a Layer> {
    nodes.iter().find_map(|n| match n {
        Node::Layer(l) => (l.id == id).then_some(l),
        Node::Group(g) => layer_in(&g.children, id),
    })
}

/// `specs` with ids, its connectors following their shapes.
fn settled(before: &[PathSpec], mut specs: Vec<PathSpec>) -> Vec<PathSpec> {
    onepaint_vector::tree::ensure_shape_ids(&mut specs);
    onepaint_vector::connectors::settle_connectors(before, specs)
}

/// How a document's shapes render: what its pixel values mean, and how it
/// mixes pigment (a brush outline can glaze over itself).
#[derive(Clone, Copy, Debug)]
pub struct Mix {
    pub space: onepaint_color::Space,
    pub pigment: onepaint_color::pigment::PigmentModel,
}

impl Mix {
    pub fn of(doc: &onepaint_doc::Document) -> Self {
        Self { space: doc.space(), pigment: doc.pigment_model() }
    }
}

fn composite_onto(dst: &mut Surface, src: &Surface, opacity: f32, space: onepaint_color::Space) {
    composite_mode(dst, src, opacity, BlendMode::Normal, space);
}

fn composite_mode(dst: &mut Surface, src: &Surface, opacity: f32, mode: BlendMode, space: onepaint_color::Space) {
    for (tx, ty) in src.tile_keys() {
        let Some(s) = src.tile(tx, ty) else { continue };
        let s = s.to_f32();
        let mut d = dst.tile(tx, ty).map(|t| t.to_f32()).unwrap_or_else(|| vec![0.0; TILE_PX * 4]);
        for i in (0..d.len()).step_by(4) {
            if s[i + 3] == 0.0 {
                continue;
            }
            let p = (i / 4) as i32;
            let o = apply_stroke_px_at(
                space,
                [d[i], d[i + 1], d[i + 2], d[i + 3]],
                [s[i], s[i + 1], s[i + 2], s[i + 3]],
                opacity,
                StrokeMode::Paint(mode),
                tx * TILE + p % TILE,
                ty * TILE + p / TILE,
            );
            d[i..i + 4].copy_from_slice(&o);
        }
        dst.set_tile(tx, ty, Some(Arc::new(Tile::from_f32(&d))));
    }
}

/// Shapes drawn by the vector renderer (sRGB 8-bit, as happypaint's Canvas
/// 2D), as document tiles in `space`. Clipped to the canvas.
fn vector_surface(
    specs: &[PathSpec],
    tree: Option<&[VectorNode]>,
    w: u32,
    h: u32,
    space: onepaint_color::Space,
    only: Option<&[usize]>,
) -> Surface {
    let tiles = onepaint_vector::render::render_tiles(specs, tree, [0, 0, w as i32, h as i32], TILE, only);
    let converted: Vec<((i32, i32), Vec<f32>)> = tiles
        .into_par_iter()
        .map(|((tx, ty), rgba)| {
            let mut px = vec![0.0f32; TILE_PX * 4];
            for (i, c) in rgba.as_chunks::<4>().0.iter().enumerate() {
                let (x, y) = (tx * TILE + (i as i32 % TILE), ty * TILE + (i as i32 / TILE));
                if c[3] == 0 || x >= w as i32 || y >= h as i32 {
                    continue;
                }
                px[i * 4..i * 4 + 4].copy_from_slice(&space.from_srgb8(*c));
            }
            ((tx, ty), px)
        })
        .collect();
    let mut out = Surface::new();
    for ((tx, ty), px) in converted {
        out.set_tile(tx, ty, Some(Arc::new(Tile::from_f32(&px))));
    }
    out.prune_empty();
    out
}

/// Scale `buf`'s premultiplied pixels by per-tile coverage; tiles with no
/// coverage go.
fn clip_to(buf: &mut Surface, cov: &std::collections::HashMap<(i32, i32), Vec<u8>>) {
    for (tx, ty) in buf.tile_keys() {
        let Some(c) = cov.get(&(tx, ty)) else {
            buf.set_tile(tx, ty, None);
            continue;
        };
        let Some(t) = buf.tile(tx, ty) else { continue };
        let mut px = t.to_f32();
        for (p, k) in px.as_chunks_mut::<4>().0.iter_mut().zip(c) {
            let k = f32::from(*k) / 255.0;
            p.iter_mut().for_each(|v| *v *= k);
        }
        buf.set_tile(tx, ty, Some(Arc::new(Tile::from_f32(&px))));
    }
}

/// Render path objects in order (spec 66): fills and plain strokes by the
/// vector renderer, brush strokes through the brush engine. A layer of only
/// vector shapes draws in one parallel pass; hidden shapes, hidden groups
/// and clip paths don't draw.
pub fn render_paths(specs: &[PathSpec], tree: Option<&[VectorNode]>, w: u32, h: u32, mix: Mix) -> Surface {
    let space = mix.space;
    let specs = &onepaint_vector::connector_jumps::jumped(specs);
    if specs.iter().all(onepaint_vector::render::is_vector_spec) {
        return vector_surface(specs, tree, w, h, space, None);
    }
    let clips = onepaint_vector::tree::ClipLookup::new(tree, specs);
    // A shape's own opacity and blend mode go on once all of it is drawn.
    let plain: Vec<PathSpec> = specs.iter().map(PathSpec::without_look).collect();
    let mut out = Surface::new();
    for (i, spec) in specs.iter().enumerate() {
        if clips.skips(spec) {
            continue;
        }
        if spec.isolates() {
            let mut one = Surface::new();
            draw_object(&mut one, &plain, tree, i, w, h, mix);
            composite_mode(&mut out, &one, spec.look_opacity() as f32, layer_blend(spec.blend), space);
        } else {
            draw_object(&mut out, &plain, tree, i, w, h, mix);
        }
    }
    out.prune_empty();
    out
}

fn layer_blend(b: Option<ShapeBlend>) -> BlendMode {
    match b.unwrap_or_default() {
        ShapeBlend::Normal => BlendMode::Normal,
        ShapeBlend::Multiply => BlendMode::Multiply,
        ShapeBlend::Screen => BlendMode::Screen,
        ShapeBlend::Overlay => BlendMode::Overlay,
        ShapeBlend::Darken => BlendMode::Darken,
        ShapeBlend::Lighten => BlendMode::Lighten,
        ShapeBlend::ColorDodge => BlendMode::ColorDodge,
        ShapeBlend::ColorBurn => BlendMode::ColorBurn,
        ShapeBlend::HardLight => BlendMode::HardLight,
        ShapeBlend::SoftLight => BlendMode::SoftLight,
        ShapeBlend::Difference => BlendMode::Difference,
        ShapeBlend::Exclusion => BlendMode::Exclusion,
        ShapeBlend::Hue => BlendMode::Hue,
        ShapeBlend::Saturation => BlendMode::Saturation,
        ShapeBlend::Color => BlendMode::Color,
        ShapeBlend::Luminosity => BlendMode::Luminosity,
    }
}

/// Shape `i` on a layer with brush strokes: its fill and plain stroke, then
/// its brush stroke, onto `out`.
fn draw_object(out: &mut Surface, specs: &[PathSpec], tree: Option<&[VectorNode]>, i: usize, w: u32, h: u32, mix: Mix) {
    let space = mix.space;
    let spec = &specs[i];
    if spec.fill.is_some() || onepaint_vector::render::is_plain(spec.stroke.as_ref()) {
        let v = vector_surface(specs, tree, w, h, space, Some(&[i]));
        composite_onto(out, &v, 1.0, space);
    }
    let Some(st) = spec.stroke.as_ref().filter(|s| !s.is_plain()) else { return };
    let mut brush = crate::path_brush::brush_for(st);
    brush.size = st.size;
    brush.opacity = 1.0;
    brush.smoothing = 0.0;
    brush.stabilizer = None;
    let lin = space.pixel(Rgba::new(st.color[0], st.color[1], st.color[2], 1.0));
    // Pen pressure the vector Pencil recorded (happypaint v0.253.0),
    // along each subpath; without it, full pressure as before.
    let prof = st.pressure.as_deref().and_then(onepaint_stroke::width_profile::clean_pressure);
    for sub in onepaint_stroke::corners::geometry_of(spec).iter() {
        let poly = flatten_subpath(sub, 2.0);
        if poly.len() < 2 {
            continue;
        }
        let pressures: Vec<f64> = match &prof {
            Some(prof) => {
                let mut cum = vec![0.0];
                for w in poly.windows(2) {
                    cum.push(cum[cum.len() - 1] + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]));
                }
                let len = cum[cum.len() - 1];
                let len = if len > 0.0 { len } else { 1.0 };
                cum.iter().map(|c| onepaint_stroke::width_profile::pressure_at(prof, c / len)).collect()
            }
            None => vec![1.0; poly.len()],
        };
        // A closed subpath has no ends to taper: a tapering nib notched
        // it where it starts and ends (happypaint v0.217.1).
        let b = if sub.closed { onepaint_brush::BrushPreset { taper: None, ..brush.clone() } } else { brush.clone() };
        let mut eng = StrokeEngine::new(b, [lin[0], lin[1], lin[2]], st.seed.unwrap_or(PATH_DEFAULT_SEED));
        eng.set_space(space);
        let pt = |p: [f64; 2], pressure: f64| StrokePoint { x: p[0], y: p[1], pressure, ..Default::default() };
        let mut dabs = eng.begin(pt(poly[0], pressures[0]));
        for (p, q) in poly[1..].iter().zip(&pressures[1..]) {
            dabs.extend(eng.add(pt(*p, *q)));
        }
        dabs.extend(eng.end());
        let mut buf = Surface::new();
        for d in &dabs {
            eng.rasterize(&mut buf, d, None);
        }
        // Inside a clip group the clip shape bounds the brush too.
        if let Some(cov) = onepaint_vector::render::clip_coverage(specs, tree, i, &buf.tile_keys(), TILE) {
            clip_to(&mut buf, &cov);
        }
        composite_mode(out, &buf, st.opacity.clamp(0.0, 1.0), brush.blend_mode().for_pigment(mix.pigment), space);
    }
}

/// Store `specs` on the layer with its group tree kept in step
/// (`reconcileTree`: ids given, gone shapes dropped, new ones placed beside
/// their neighbours, the list in tree order), its blends' steps and its
/// repeats' copies made again, then redraw. `paths` and
/// `vectorTree` change together, so one undo step restores both.
/// An empty list keeps it a vector layer, ready for the next shape
/// (happypaint `removePathObject`).
pub(crate) fn write_paths(l: &mut Layer, specs: &[PathSpec], w: u32, h: u32, mix: Mix) {
    let old = onepaint_vector::tree::parse_tree(l.extra.get("vectorTree"));
    write_paths_tree(l, specs, old.as_deref(), w, h, mix);
}

/// [`write_paths`] for one frame of a live edit when `live`: blends keep
/// their number of steps, so every shape keeps its place in the list until
/// the edit ends ([`Session::seal_history`]). An edit that brings its own
/// `tree` may change them.
fn write_paths_live(l: &mut Layer, specs: &[PathSpec], tree: Option<&[VectorNode]>, live: bool, w: u32, h: u32, mix: Mix) {
    let old = if tree.is_none() { onepaint_vector::tree::parse_tree(l.extra.get("vectorTree")) } else { None };
    write_settled(l, specs, tree.or(old.as_deref()), live && tree.is_none(), w, h, mix);
}

/// [`write_paths`] with `tree` as the group tree to reconcile against.
pub(crate) fn write_paths_tree(l: &mut Layer, specs: &[PathSpec], tree: Option<&[VectorNode]>, w: u32, h: u32, mix: Mix) {
    write_settled(l, specs, tree, false, w, h, mix);
}

fn write_settled(l: &mut Layer, specs: &[PathSpec], tree: Option<&[VectorNode]>, live: bool, w: u32, h: u32, mix: Mix) {
    let mut specs = specs.to_vec();
    let mut tree = onepaint_vector::tree::reconcile_tree(tree, &mut specs);
    if let Some(next) = onepaint_vector::blend::settle_blends(tree.as_deref(), &specs, live) {
        (tree, specs) = next;
    }
    // After the blends, so a repeated blend copies its fresh steps.
    if let Some(next) = onepaint_vector::repeat::settle_repeats(tree.as_deref(), &specs) {
        (tree, specs) = next;
    }
    l.extra.insert("paths".into(), serde_json::to_value(&specs).unwrap_or_default());
    match &tree {
        Some(t) => {
            l.extra.insert("vectorTree".into(), serde_json::to_value(t).unwrap_or_default());
        }
        None => {
            l.extra.remove("vectorTree");
        }
    }
    l.pixels = render_paths(&specs, tree.as_deref(), w, h, mix);
}

impl Session {
    pub fn paths(&self, id: &str) -> Vec<PathSpec> {
        self.doc.layer(id).map(read_paths).unwrap_or_default()
    }

    pub fn is_path_layer(&self, id: &str) -> bool {
        self.doc.layer(id).is_some_and(|l| l.extra.contains_key("paths"))
    }

    pub(crate) fn new_path_layer(&self, specs: &[PathSpec]) -> Layer {
        let mut l = Layer::new("Path");
        write_paths(&mut l, specs, self.doc.width, self.doc.height, crate::path_ops::Mix::of(&self.doc));
        l
    }

    pub(crate) fn create_path_layer(&mut self, spec: PathSpec) -> Result<(), EngineError> {
        let l = self.new_path_layer(&[spec]);
        self.insert_above_active(Node::Layer(l))
    }

    pub(crate) fn create_vector_layer(&mut self, name: Option<String>) -> Result<(), EngineError> {
        let (w, h) = (self.doc.width, self.doc.height);
        let mix = crate::path_ops::Mix::of(&self.doc);
        let mut l = Layer::new(name.as_deref().unwrap_or("Vector"));
        write_paths(&mut l, &[], w, h, mix);
        self.insert_above_active(Node::Layer(l))
    }

    /// Is `id` a vector layer whose shapes may change (not locked)?
    pub fn is_editable_vector_layer(&self, id: &str) -> bool {
        self.doc.layer(id).is_some_and(|l| l.extra.contains_key("paths") && !l.locked)
    }

    /// The layer's group tree, if it has groups.
    pub fn vector_tree(&self, id: &str) -> Option<Vec<VectorNode>> {
        self.doc.layer(id).and_then(|l| onepaint_vector::tree::parse_tree(l.extra.get("vectorTree")))
    }

    pub(crate) fn set_path_objects(
        &mut self,
        id: &str,
        specs: Vec<PathSpec>,
        tree: Option<Vec<VectorNode>>,
        live: bool,
    ) -> Result<(), EngineError> {
        if !self.is_editable_vector_layer(id) {
            return Err(EngineError::NoSuchLayer(id.into()));
        }
        let (w, h) = (self.doc.width, self.doc.height);
        let mix = crate::path_ops::Mix::of(&self.doc);
        let key = live.then(|| format!("paths:{id}"));
        let before = self.paths_before(id, key.as_deref());
        let specs = settled(&before, specs);
        self.tree_edit(key, |s| {
            if let Some(l) = s.doc.layer_mut(id) {
                write_paths_live(l, &specs, tree.as_deref(), live, w, h, mix);
            }
            crate::text_path_ops::sync_linked_texts(&mut s.doc, id);
            Ok(())
        })
    }

    /// End a live edit. Its last frame kept the blends' step counts; now they
    /// are worked out for real (a spacing by distance can change them), in
    /// the same undo step.
    pub(crate) fn seal_history(&mut self) -> Result<(), EngineError> {
        let key = match self.history.top_mut() {
            Some(crate::Change::Tree { key: Some(k), .. }) if !self.history_sealed => k.clone(),
            _ => String::new(),
        };
        let id = key.strip_prefix("paths:").or_else(|| key.strip_prefix("path:")?.rsplit_once(':').map(|(id, _)| id));
        let settled = id.and_then(|id| {
            let tree = self.vector_tree(id)?;
            onepaint_vector::blend::settle_blends(Some(&tree), &self.paths(id), false).map(|(tree, specs)| (id, tree, specs))
        });
        if let Some((id, tree, specs)) = settled {
            let (w, h) = (self.doc.width, self.doc.height);
            let mix = Mix::of(&self.doc);
            self.tree_edit(Some(key.clone()), |s| {
                if let Some(l) = s.doc.layer_mut(id) {
                    write_paths_tree(l, &specs, tree.as_deref(), w, h, mix);
                }
                Ok(())
            })?;
        }
        self.history_sealed = true;
        Ok(())
    }

    /// A layer's shapes before the edit coming with `key`: for one that will
    /// join a live edit, before that one began.
    fn paths_before(&mut self, id: &str, key: Option<&str>) -> Vec<PathSpec> {
        let sealed = self.history_sealed;
        if let (Some(key), Some(crate::Change::Tree { before, key: Some(k), .. })) = (key.filter(|_| !sealed), self.history.top_mut())
            && k == key
            && let Some(l) = layer_in(before, id)
        {
            return read_paths(l);
        }
        self.paths(id)
    }

    /// Set a connector's label (empty: remove it): its text as outlines in
    /// the connector's colour, on a shape that rides along the line. One
    /// undo step.
    pub(crate) fn set_connector_label(&mut self, id: &str, connector: &str, text: &str, size: f64) -> Result<(), EngineError> {
        use onepaint_stroke::connector::ConnectorLabel;
        let mut specs = self.paths(id);
        let bad = || EngineError::Invalid("not a connector".into());
        let at = specs.iter().position(|s| s.id.as_deref() == Some(connector)).ok_or_else(bad)?;
        let color = specs[at].stroke.as_ref().map_or(([0.0; 3], 1.0), |s| (s.color, s.opacity));
        let c = specs[at].connector.as_mut().ok_or_else(bad)?;
        let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
        if text.is_empty() {
            if c.label.take().is_none() {
                return Ok(());
            }
            specs.retain(|s| s.label_for.as_deref() != Some(connector));
            return self.set_path_objects(id, specs, None, false);
        }
        let size = if size.is_finite() { size.clamp(LABEL_SIZE_MIN, LABEL_SIZE_MAX) } else { LABEL_SIZE };
        let spec = onepaint_text::TextSpec { text: text.clone(), font_size_px: size, ..Default::default() };
        let subpaths: Vec<_> =
            onepaint_text::outline::outline_specs(&spec).into_iter().filter(|s| s.fill.is_some()).flat_map(|s| s.subpaths).collect();
        if subpaths.is_empty() {
            return Err(EngineError::Invalid("could not draw that label".into()));
        }
        c.label = Some(ConnectorLabel { text, at: c.label.as_ref().map_or(0.5, |l| l.at), size });
        let mut label = PathSpec {
            subpaths,
            fill: Some(onepaint_stroke::bezier::PathFill { color: color.0, opacity: color.1, ..Default::default() }),
            fill_rule: Some(onepaint_stroke::bezier::FillRule::Nonzero),
            label_for: Some(connector.into()),
            ..Default::default()
        };
        if let Some(p) = onepaint_vector::connectors::place_label(&label, &specs[at]) {
            label = p;
        }
        match specs.iter().position(|s| s.label_for.as_deref() == Some(connector)) {
            Some(i) => {
                label.id = specs[i].id.take();
                specs[i] = label;
            }
            None => specs.push(label),
        }
        self.set_path_objects(id, specs, None, false)
    }

    pub(crate) fn add_path_objects(&mut self, id: &str, added: Vec<PathSpec>) -> Result<(), EngineError> {
        if !self.is_path_layer(id) {
            return Err(EngineError::NoSuchLayer(id.into()));
        }
        let (w, h) = (self.doc.width, self.doc.height);
        let mix = crate::path_ops::Mix::of(&self.doc);
        self.tree_edit(None, |s| {
            if let Some(l) = s.doc.layer_mut(id) {
                let before = read_paths(l);
                let mut specs = before.clone();
                specs.extend(added);
                write_paths(l, &settled(&before, specs), w, h, mix);
            }
            Ok(())
        })
    }

    /// Replace (live edits coalesce per object) or remove (`None`) one object.
    pub(crate) fn update_path_object(&mut self, id: &str, index: usize, spec: Option<PathSpec>) -> Result<(), EngineError> {
        if self.paths(id).len() <= index {
            return Err(EngineError::NoSuchLayer(format!("{id} path {index}")));
        }
        let (w, h) = (self.doc.width, self.doc.height);
        let mix = crate::path_ops::Mix::of(&self.doc);
        let live = spec.is_some();
        let key = live.then(|| format!("path:{id}:{index}"));
        // This shape as the gesture found it; the others as they are now.
        let first = self.paths_before(id, key.as_deref()).get(index).cloned();
        self.tree_edit(key, |s| {
            if let Some(l) = s.doc.layer_mut(id) {
                let mut before = read_paths(l);
                let mut specs = before.clone();
                if let (Some(b), Some(first)) = (before.get_mut(index), first) {
                    *b = first;
                }
                match spec {
                    Some(sp) => specs[index] = sp,
                    None => {
                        specs.remove(index);
                    }
                }
                write_paths_live(l, &settled(&before, specs), None, live, w, h, mix);
            }
            crate::text_path_ops::sync_linked_texts(&mut s.doc, id);
            Ok(())
        })
    }

    pub(crate) fn rasterize_path(&mut self, id: &str) -> Result<(), EngineError> {
        if !self.is_path_layer(id) {
            return Ok(());
        }
        self.tree_edit(None, |s| {
            if let Some(l) = s.doc.layer_mut(id) {
                l.extra.remove("paths");
                l.extra.remove("vectorTree");
            }
            Ok(())
        })
    }

    /// The plain paint layer directly below the active path layer.
    pub fn path_op_target(&self) -> Option<NodeId> {
        let parent = self.doc.parent_of(&self.active)?;
        let siblings = self.doc.children(parent.as_deref())?;
        let i = siblings.iter().position(|n| n.id() == self.active)?;
        let below = siblings.get(i.checked_sub(1)?)?.as_layer()?;
        let plain = below.adjustment.is_none() && !below.extra.contains_key("texts") && !below.extra.contains_key("paths");
        plain.then(|| below.id.clone())
    }

    fn path_coverage(&self) -> Option<Mask> {
        let contours = area_contours(&self.paths(&self.active));
        (!contours.is_empty()).then(|| rasterize_polygons(self.doc.width, self.doc.height, &contours))
    }

    pub(crate) fn select_from_path(&mut self, mode: Mode) -> Result<(), EngineError> {
        let Some(mut cov) = self.path_coverage() else { return Ok(()) };
        cov.data_mut().iter_mut().for_each(|v| *v = if *v >= 128 { 255 } else { 0 });
        let m = self.region_combined(&cov, mode);
        self.commit_selection(Some(m));
        Ok(())
    }

    pub(crate) fn fill_path(&mut self) -> Result<(), EngineError> {
        let target = self.path_op_target().ok_or_else(|| EngineError::Invalid("no paint layer below the path".into()))?;
        let Some(cov) = self.path_coverage() else { return Ok(()) };
        let sel = self.clip.clone();
        let c = self.doc.space().pixel(self.color);
        let (w, h) = (self.doc.width, self.doc.height);
        self.tree_edit(None, |s| {
            let Some(l) = s.doc.layer_mut(&target).filter(|l| !l.locked) else { return Ok(()) };
            let mut buf = Surface::new();
            let data: Vec<f32> = cov
                .data()
                .iter()
                .enumerate()
                .flat_map(|(i, &v)| {
                    let k = sel.as_ref().map_or(1.0, |m| m.data()[i] as f32 / 255.0);
                    let a = v as f32 / 255.0 * k;
                    [c[0] * a, c[1] * a, c[2] * a, a]
                })
                .collect();
            buf.write_rect(Rect::new(0, 0, w as i32, h as i32), &data);
            buf.prune_empty();
            let mode = if l.alpha_lock { StrokeMode::AlphaLock(BlendMode::Normal) } else { StrokeMode::Paint(BlendMode::Normal) };
            for (tx, ty) in buf.tile_keys() {
                let Some(src) = buf.tile(tx, ty) else { continue };
                let s32 = src.to_f32();
                let mut d = l.pixels.tile(tx, ty).map(|t| t.to_f32()).unwrap_or_else(|| vec![0.0; TILE_PX * 4]);
                for i in (0..d.len()).step_by(4) {
                    let o = apply_stroke_px([d[i], d[i + 1], d[i + 2], d[i + 3]], [s32[i], s32[i + 1], s32[i + 2], s32[i + 3]], 1.0, mode);
                    d[i..i + 4].copy_from_slice(&o);
                }
                l.pixels.set_tile(tx, ty, Some(Arc::new(Tile::from_f32(&d))));
            }
            Ok(())
        })
    }

    /// Create Vector Mask (happypaint `maskFromPaths`): the active path
    /// layer's paths become the vector mask of the paint layer below,
    /// replacing any vector mask it had; its pixel mask stays.
    pub(crate) fn mask_from_path(&mut self) -> Result<(), EngineError> {
        let target = self.path_op_target().ok_or_else(|| {
            EngineError::Invalid("Create Vector Mask masks the paint layer directly below the path — there isn’t one".into())
        })?;
        let v =
            vector_mask_from_paths(&self.paths(&self.active)).ok_or_else(|| EngineError::Invalid("That path encloses no area".into()))?;
        self.tree_edit(None, |s| {
            if let Some(l) = s.doc.layer_mut(&target) {
                l.set_vector_mask(Some(v));
            }
            Ok(())
        })
    }

    /// Stroke each subpath onto the target layer with a painting tool, as one step.
    pub(crate) fn stroke_path(&mut self, tool: StrokePathTool, simulate_pressure: bool) -> Result<(), EngineError> {
        let target = self.path_op_target().ok_or_else(|| EngineError::Invalid("no paint layer below the path".into()))?;
        let specs = self.paths(&self.active);
        let (active, prev_tool) = (self.active.clone(), self.tool);
        self.active = target;
        self.tool = match tool {
            StrokePathTool::Brush => Tool::Brush,
            StrokePathTool::Eraser => Tool::Eraser,
            StrokePathTool::Smudge => Tool::Smudge,
            StrokePathTool::Mixer => Tool::Mixer,
        };
        self.history.begin_transaction();
        for spec in &specs {
            for sub in onepaint_stroke::corners::geometry_of(spec).iter() {
                let poly = densify(&flatten_subpath(sub, 2.0), 2.0);
                if poly.len() < 2 {
                    continue;
                }
                let pressure = if simulate_pressure { simulated_pressure(&poly) } else { vec![1.0; poly.len()] };
                let pts: Vec<StrokePoint> = poly
                    .iter()
                    .zip(&pressure)
                    .enumerate()
                    .map(|(i, (p, &pr))| StrokePoint { x: p[0], y: p[1], pressure: pr, t: Some(i as f64), ..Default::default() })
                    .collect();
                self.stroke_begin(pts[0]);
                self.stroke_extend(&pts[1..]);
                self.stroke_end();
            }
        }
        self.history.end_transaction();
        self.active = active;
        self.tool = prev_tool;
        self.history_changed();
        Ok(())
    }
}

impl Session {
    /// The shape's silhouette (even-odd) filled with the current colour at
    /// `opacity`, or erased by it, replicated through symmetry and confined
    /// to the selection; one undo step (happypaint `fillShape`). Alpha lock
    /// recolours in place, and blocks erasing. Without `antialias` a pixel is
    /// in when half of it or more is.
    pub(crate) fn fill_shape(&mut self, points: &[[f64; 2]], opacity: f32, erase: bool, antialias: bool) {
        use onepaint_panel::geometry::Pt;
        if points.len() < 3 {
            return;
        }
        self.ensure_raster();
        let Some(l) = self.doc.layer(&self.active) else { return };
        if !l.visible || l.locked || l.adjustment.is_some() || (erase && l.alpha_lock) {
            return;
        }
        let alpha_lock = l.alpha_lock;
        let tfs = self.symmetry_transforms();
        let polys: Vec<Vec<Pt>> = if tfs.is_empty() {
            vec![points.iter().map(|p| Pt { x: p[0], y: p[1] }).collect()]
        } else {
            let at = |t: &onepaint_brush::symmetry::SymTransform, p: &[f64; 2]| {
                let (x, y) = t.apply(p[0], p[1]);
                Pt { x, y }
            };
            tfs.iter().map(|t| points.iter().map(|p| at(t, p)).collect()).collect()
        };
        // Only the shape's own box, inside the canvas, is rasterized.
        let (w, h) = (f64::from(self.doc.width), f64::from(self.doc.height));
        let (mut lo, mut hi) = ([w, h], [0.0f64; 2]);
        for p in polys.iter().flatten() {
            lo = [lo[0].min(p.x.floor()).max(0.0), lo[1].min(p.y.floor()).max(0.0)];
            hi = [hi[0].max(p.x.ceil()).min(w), hi[1].max(p.y.ceil()).min(h)];
        }
        if hi[0] <= lo[0] || hi[1] <= lo[1] {
            return;
        }
        let r = Rect::new(lo[0] as i32, lo[1] as i32, (hi[0] - lo[0]) as i32, (hi[1] - lo[1]) as i32);
        let mut cov = vec![0u8; r.w as usize * r.h as usize];
        for poly in &polys {
            let one = onepaint_panel::coverage::rasterize_coverage(std::slice::from_ref(poly), r.x, r.y, r.w as u32, r.h as u32);
            cov.iter_mut().zip(one).for_each(|(c, v)| *c = (*c).max(v));
        }
        if !antialias {
            cov.iter_mut().for_each(|c| *c = if *c >= 128 { 255 } else { 0 });
        }
        let sel = self.clip.clone();
        let c = self.doc.space().pixel(self.color);
        let id = self.active.clone();
        self.modify_layer(&id, r, |x, y, p| {
            let v = cov[(y - r.y) as usize * r.w as usize + (x - r.x) as usize];
            let a = f32::from(v) / 255.0 * opacity * sel.as_ref().map_or(1.0, |m| m.coverage(x, y));
            if a <= 0.0 {
                return p;
            }
            let k = 1.0 - a;
            if erase {
                p.map(|v| v * k)
            } else if alpha_lock {
                [c[0] * a * p[3] + p[0] * k, c[1] * a * p[3] + p[1] * k, c[2] * a * p[3] + p[2] * k, p[3]]
            } else {
                [c[0] * a + p[0] * k, c[1] * a + p[1] * k, c[2] * a + p[2] * k, a + p[3] * k]
            }
        });
    }
}

/// Pen paths as a vector mask (`vectorMaskFromPathSpecs`): each subpath of
/// two or more anchors becomes a combined, even-odd path with absolute
/// handles (a missing handle sits on its anchor). Like happypaint, an open
/// subpath is filled as closed through its end handles.
pub fn vector_mask_from_paths(specs: &[PathSpec]) -> Option<onepaint_doc::VectorMask> {
    use onepaint_doc::{VectorMask, VectorPath};
    let paths: Vec<VectorPath> = specs
        .iter()
        .flat_map(|p| onepaint_stroke::corners::geometry_of(p).into_owned())
        .filter(|sub| sub.anchors.len() >= 2)
        .map(|sub| VectorPath {
            knots: sub
                .anchors
                .iter()
                .map(|a| {
                    [
                        a.x + a.in_x.unwrap_or(0.0),
                        a.y + a.in_y.unwrap_or(0.0),
                        a.x,
                        a.y,
                        a.x + a.out_x.unwrap_or(0.0),
                        a.y + a.out_y.unwrap_or(0.0),
                    ]
                })
                .collect(),
            ..Default::default()
        })
        .collect();
    (!paths.is_empty()).then(|| VectorMask { paths, ..Default::default() })
}
