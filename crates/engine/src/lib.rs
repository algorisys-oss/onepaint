//! The engine facade: one [`Session`] per open document.
//!
//! The UI talks to it through serialisable [`Command`]s, the stroke API and
//! drained [`Event`]s, mirroring happypaint's store handlers, `PaintSink`
//! and engine callbacks. No UI or GPU code lives here.

pub mod align;
pub mod anim;
mod canvas_ops;
mod clipboard;
mod color_drop;
mod command;
mod damage;
mod depth_ops;
mod filter_ops;
pub mod guides;
pub mod navigator;
mod step_names;
pub use command::{Command, WashFillOptions};
pub use onepaint_selection::MAX_CLOSE_GAP;
mod drawing_fonts;
mod frame_ops;
mod happy_replay;
mod height_ops;
mod liquify_ops;
mod mask_ops;
mod merge_ops;
mod paint_ops;
mod panel_ops;
mod paper_ops;
pub mod path_brush;
pub mod path_ops;
/// Shape trees, hit tests and handles for vector layers (spec 66).
pub use onepaint_vector as vector;
mod doc_key_ops;
pub mod layer_limit;
mod pdf_ops;
pub mod recording;
mod saved_selection_ops;
mod selection_ops;
pub mod sharp;
pub mod smart_filter_ops;
mod smudge_ops;
mod structure_ops;
mod styles_ops;
mod svg_ops;
mod text_ops;
pub mod text_path_ops;
mod trace_ops;
mod track_ops;
pub mod transform;
pub mod transform_numeric;
mod wet_ops;
pub use guides::Guides;
pub use onepaint_brush::symmetry::{Symmetry, SymmetryMode};
pub use saved_selection_ops::SavedSelection;
pub use smudge_ops::{MixerSettings, PaintSettings};
pub mod view;
pub mod warp;

pub use clipboard::Region;
pub use onepaint_compose::program::TileProgram;
pub use onepaint_selection::{Mask, Mode as SelectMode};

use onepaint_brush::{BrushPreset, StrokeEngine};
use onepaint_color::Rgba;
use onepaint_compose::{StrokeMode, StrokeOverlay, apply_stroke_px_at, composite_tile};
use onepaint_doc::{BlendIf, BlendMode, Document, Group, Knockout, Layer, Node, NodeId};
pub use onepaint_formats::Progress;
pub use onepaint_history::DEFAULT_BUDGET as DEFAULT_HISTORY_BUDGET;
use onepaint_history::History;
use onepaint_raster::{Rect, Surface, TILE, TILE_PX, Tile};
use onepaint_stroke::StrokePoint;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Tool {
    #[default]
    Brush,
    Eraser,
    Fill,
    Eyedropper,
    SelectRect,
    SelectEllipse,
    SelectLasso,
    SelectPoly,
    SelectWand,
    Move,
    Gradient,
    Shape,
    Text,
    Smudge,
    Mixer,
    Liquify,
    Pen,
    /// Hand: drags pan the view.
    Hand,
    /// Zoom: a click zooms in (Alt: out), a drag right or left smoothly.
    Zoom,
    /// Comic panels: draw, cut, reshape and move frames (spec 30).
    Panel,
    /// Select Shape: pick, move, scale, rotate and point-edit the shapes of
    /// a vector layer (spec 66).
    SelectShape,
    /// Artboards: draw, move, duplicate and resize export rectangles
    /// (spec 66 V5).
    Artboard,
}

impl Tool {
    /// Every tool, in declaration order. `index` is an exhaustive match, so
    /// adding a variant fails to compile until it is listed here too.
    pub const ALL: [Tool; 22] = [
        Tool::Brush,
        Tool::Eraser,
        Tool::Fill,
        Tool::Eyedropper,
        Tool::SelectRect,
        Tool::SelectEllipse,
        Tool::SelectLasso,
        Tool::SelectPoly,
        Tool::SelectWand,
        Tool::Move,
        Tool::Gradient,
        Tool::Shape,
        Tool::Text,
        Tool::Smudge,
        Tool::Mixer,
        Tool::Liquify,
        Tool::Pen,
        Tool::Hand,
        Tool::Panel,
        Tool::SelectShape,
        Tool::Artboard,
        Tool::Zoom,
    ];

    /// The tool's position in [`Tool::ALL`].
    pub const fn index(self) -> usize {
        match self {
            Tool::Brush => 0,
            Tool::Eraser => 1,
            Tool::Fill => 2,
            Tool::Eyedropper => 3,
            Tool::SelectRect => 4,
            Tool::SelectEllipse => 5,
            Tool::SelectLasso => 6,
            Tool::SelectPoly => 7,
            Tool::SelectWand => 8,
            Tool::Move => 9,
            Tool::Gradient => 10,
            Tool::Shape => 11,
            Tool::Text => 12,
            Tool::Smudge => 13,
            Tool::Mixer => 14,
            Tool::Liquify => 15,
            Tool::Pen => 16,
            Tool::Hand => 17,
            Tool::Panel => 18,
            Tool::SelectShape => 19,
            Tool::Artboard => 20,
            Tool::Zoom => 21,
        }
    }
}

/// The farthest any feathered mask, spatial layer or layer style in `nodes`
/// reads (0 without one).
fn feather_reach(nodes: &[Node]) -> i32 {
    // Effects draw as far as they reach past the pixels (spec 56).
    let styled = |s: Option<onepaint_doc::styles::LayerStyles>| s.filter(|s| s.is_active()).map_or(0, |s| s.reach() + 1);
    nodes
        .iter()
        .map(|n| match n {
            Node::Layer(l) => {
                let feather =
                    if l.mask.is_some() && l.mask_feather() > 0.0 { onepaint_compose::feather::reach(l.mask_feather()) } else { 0 };
                // A spatial layer redraws as far as its filter reads (spec 52).
                let spatial = onepaint_compose::spatial::spatial_kind(l)
                    .and(l.adjustment.as_ref())
                    .and_then(|a| onepaint_filters::Kind::parse(&a.kind).map(|k| onepaint_filters::reach(k, &a.params)))
                    .unwrap_or(0)
                    .min(1 << 16);
                feather.max(spatial).max(styled(l.styles()))
            }
            Node::Group(g) => feather_reach(&g.children).max(styled(g.styles())),
        })
        .max()
        .unwrap_or(0)
}

/// Optional layer property edits; `None` leaves a property unchanged.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LayerProps {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blend_mode: Option<BlendMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clipped: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alpha_lock: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collapsed: Option<bool>,
    /// `Some(None)` clears the knockout; layers only.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "some_option")]
    pub knockout: Option<Option<Knockout>>,
    /// How strongly the mask hides, 0..=1; layers only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask_density: Option<f32>,
    /// The mask's feather in doc px; layers only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask_feather: Option<f32>,
    /// `Some(None)` resets Blend If; layers only.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "some_option")]
    pub blend_if: Option<Option<BlendIf>>,
    /// Set (to change Apply / Invert) or, with `Some(None)`, delete the vector mask; layers only.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "some_option")]
    pub vector_mask: Option<Option<onepaint_doc::VectorMask>>,
    /// Layer styles (spec 56) as happypaint's `styles` JSON; `Some(None)` clears them.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "some_option")]
    pub styles: Option<Option<serde_json::Value>>,
}

/// Keep an explicit `null` as `Some(None)`, so "clear" survives a replay.
fn some_option<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

impl LayerProps {
    fn key(&self) -> String {
        let mut k = String::new();
        for (set, name) in [
            (self.name.is_some(), "name"),
            (self.visible.is_some(), "visible"),
            (self.opacity.is_some(), "opacity"),
            (self.blend_mode.is_some(), "blend"),
            (self.clipped.is_some(), "clipped"),
            (self.alpha_lock.is_some(), "alpha"),
            (self.locked.is_some(), "locked"),
            (self.collapsed.is_some(), "collapsed"),
            (self.knockout.is_some(), "knockout"),
            (self.mask_density.is_some(), "density"),
            (self.mask_feather.is_some(), "feather"),
            (self.blend_if.is_some(), "blendIf"),
            (self.vector_mask.is_some(), "vectorMask"),
            (self.styles.is_some(), "styles"),
        ] {
            if set {
                k.push_str(name);
            }
        }
        k
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Composite tiles changed; call [`Session::take_dirty_tiles`].
    NeedsRender,
    LayersChanged,
    ActiveLayerChanged,
    HistoryChanged {
        can_undo: bool,
        can_redo: bool,
    },
    /// The whole document was replaced (new size, new layers).
    DocumentReplaced,
    SelectionChanged,
    SavedSelectionsChanged,
    /// A document-level key changed (`symbols`, `artboards`).
    DocKeyChanged(String),
    /// A command would have taken the drawing past its layer limit.
    LayerLimit,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum EngineError {
    #[error("no such layer: {0}")]
    NoSuchLayer(String),
    #[error("can't delete the last layer")]
    LastLayer,
    #[error("invalid move")]
    InvalidMove,
    #[error("unknown brush preset: {0}")]
    UnknownPreset(String),
    #[error("nothing below to merge into")]
    NothingBelow,
    #[error("{0}")]
    Format(String),
    #[error("{0}")]
    Invalid(String),
    #[error("a drawing can have {0} layers")]
    LayerLimit(usize),
}

impl From<onepaint_formats::FormatError> for EngineError {
    fn from(e: onepaint_formats::FormatError) -> Self {
        EngineError::Format(e.to_string())
    }
}

/// App version written into saved files.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Largest selection feather, doc px; Photoshop's ceiling too (happypaint v0.209.0).
pub const FEATHER_MAX: f32 = 1000.0;

pub(crate) type TileChange = ((i32, i32), Option<Arc<Tile>>, Option<Arc<Tile>>);

/// Which surface of a layer a tile change belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Plane {
    Pixels,
    Mask,
    /// The impasto height field (spec 35).
    Height,
}

impl Plane {
    pub(crate) fn of(mask: bool) -> Self {
        if mask { Plane::Mask } else { Plane::Pixels }
    }
}

/// Tile changes between a snapshot and the current surface, over `keys`
/// (unchanged tiles share their `Arc` and are skipped). Returns them and their bytes.
pub(crate) fn tile_diff(before: &Surface, after: &Surface, keys: impl IntoIterator<Item = (i32, i32)>) -> (Vec<TileChange>, usize) {
    let mut out = Vec::new();
    let mut bytes = 0;
    for (tx, ty) in keys {
        let (b, a) = (before.tile(tx, ty).cloned(), after.tile(tx, ty).cloned());
        let same = match (&b, &a) {
            (Some(x), Some(y)) => Arc::ptr_eq(x, y),
            (None, None) => true,
            _ => false,
        };
        if !same {
            bytes += tile_bytes(&b) + tile_bytes(&a);
            out.push(((tx, ty), b, a));
        }
    }
    (out, bytes)
}

pub(crate) enum Change {
    Tiles {
        layer: NodeId,
        plane: Plane,
        tiles: Vec<TileChange>,
    },
    Tree {
        before: Vec<Node>,
        after: Vec<Node>,
        active_before: NodeId,
        active_after: NodeId,
        key: Option<String>,
    },
    Selection {
        before: Option<Arc<onepaint_selection::Mask>>,
        after: Option<Arc<onepaint_selection::Mask>>,
    },
    Document {
        before: Box<canvas_ops::DocShape>,
        after: Box<canvas_ops::DocShape>,
    },
    GuideLines {
        before: Vec<guides::GuideLine>,
        after: Vec<guides::GuideLine>,
    },
    SavedSelections {
        before: Vec<SavedSelection>,
        after: Vec<SavedSelection>,
    },
    /// One `doc` key (the symbol library, the artboards); `None` = absent.
    DocKey {
        key: String,
        before: Option<serde_json::Value>,
        after: Option<serde_json::Value>,
    },
}

struct ActiveStroke {
    layer: NodeId,
    engine: StrokeEngine,
    buffer: Surface,
    mode: StrokeMode,
    opacity: f32,
    /// Alpha-locked erase: draw nothing, record nothing.
    noop: bool,
    /// The selection (feathered) that clips this stroke.
    clip: Option<Arc<onepaint_selection::Mask>>,
    /// Painting into the layer mask.
    mask: bool,
    /// Relief per unit of dab alpha (`pigmentBody`; 0 = flat paint).
    impasto: f64,
    /// The layer's height field, when this stroke builds or carves it.
    height: Option<height_ops::HeightEdit>,
    /// Document paper and the brush's response to it (paint strokes only).
    paper: Option<(onepaint_doc::Paper, f64)>,
    /// Live exit-taper preview: `buffer` plus the deferred tail drawn tapered
    /// toward the current end, shown in its place while the stroke is live
    /// so the ink reaches the nib. Shares the buffer's COW tiles; never
    /// flattened (the real tail lands in `buffer` on lift, identically).
    live: Option<LiveTail>,
    /// The pointer's latest point (doc px): where the next Shift+click line
    /// starts once this stroke lands.
    end_pt: Option<[f64; 2]>,
}

struct LiveTail {
    surface: Surface,
    /// Where the last tail was drawn, restored from `buffer` next redraw.
    rect: Rect,
    /// Body drawn into `buffer` since the last redraw.
    body: Rect,
    /// The stroke moved since the last redraw.
    stale: bool,
}

/// App preferences the engine honours (happypaint `settings-store.ts`); not
/// part of the document or its history.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preferences {
    /// Upper limit for brush size, doc px (10..=10000; default 1000).
    pub max_brush_size: f64,
    /// Pen pressure fully drives size / flow for any brush (Photoshop's override).
    pub force_size_pressure: bool,
    pub force_flow_pressure: bool,
    /// Brush size is in screen px: strokes divide it by the zoom (`Some(zoom)`).
    pub screen_zoom: Option<f64>,
    /// The canvas zoom (screen px per doc px). The stabilizer's string is
    /// measured on screen, so strokes take it at their start.
    pub view_zoom: f64,
    /// Undo steps kept (5..=1000; default 200).
    pub max_history_steps: usize,
    /// Saves carry a full-size picture of the drawing, so other apps and
    /// versions that can't read the layers can still show it (happypaint
    /// v0.241.28, "Save a full-size picture"; default on).
    pub save_picture: bool,
}

pub const BRUSH_SIZE_HARD_MAX: f64 = 10000.0;

impl Default for Preferences {
    fn default() -> Self {
        Self {
            max_brush_size: 1000.0,
            force_size_pressure: false,
            force_flow_pressure: false,
            screen_zoom: None,
            view_zoom: 1.0,
            max_history_steps: onepaint_history::DEFAULT_MAX_ENTRIES,
            save_picture: true,
        }
    }
}

impl Preferences {
    /// The brush a stroke actually paints with.
    pub fn stroke_brush(&self, b: &BrushPreset) -> BrushPreset {
        let mut out = b.clone();
        // Pin the stabilizer's string to the zoom it is drawn at; a brush
        // that already carries one (a happypaint replay) keeps it.
        if let Some(s) = out.stabilizer.as_mut().filter(|s| s.enabled && s.view_scale.is_none()) {
            s.view_scale = Some(self.view_zoom);
        }
        if let Some(z) = self.screen_zoom.filter(|z| *z > 0.0) {
            out.size = (out.size / z).max(0.5);
        }
        // Forcing = full pressure response with no dynamics: `radius_for`
        // becomes size·max(0.15, cp)/2 and `flow_for` flow·cp (BE:358-368).
        if self.force_size_pressure {
            out.size_pressure = 1.0;
            if let Some(d) = out.dynamics.as_mut() {
                d.size.clear();
            }
        }
        if self.force_flow_pressure {
            out.flow_pressure = 1.0;
            if let Some(d) = out.dynamics.as_mut() {
                d.flow.clear();
            }
        }
        out
    }
}

/// A save's slow part, made by [`Session::prepare_save`]: the thumbnail
/// composite and the encode. It owns a snapshot of the document (tiles are
/// shared copy-on-write), so it runs on any thread while editing goes on.
pub struct SaveJob {
    doc: onepaint_doc::Document,
    /// What the thumbnail composites, when it differs from `doc` (smart
    /// filters applied, spatial adjustments rendered).
    shown: Option<onepaint_doc::Document>,
    cache: std::sync::Arc<std::sync::Mutex<onepaint_formats::ChunkCache>>,
    /// Carry the full-size picture ([`Preferences::save_picture`]).
    picture: bool,
    /// Custom tips and grains the path brushes use (happypaint v0.241.26).
    assets: Vec<onepaint_formats::Asset>,
}

impl SaveJob {
    /// The `.happypaint` bytes. Tiles unchanged since this session's last
    /// save reuse their encoded chunks.
    pub fn run(self) -> Result<Vec<u8>, EngineError> {
        let mut flat = onepaint_compose::flatten(self.shown.as_ref().unwrap_or(&self.doc), None);
        self.doc.space().convert(&mut flat, onepaint_color::Space::Linear);
        let (w, h) = (self.doc.width, self.doc.height);
        let thumb = onepaint_formats::thumbnail_jpeg(&flat, w, h, 320, 240).ok();
        // What Export PNG makes at 100 %: DPI and colour profile included.
        let picture = self
            .picture
            .then(|| {
                let o = onepaint_formats::export::ExportOptions {
                    dpi: self.doc.dpi,
                    display_p3: self.doc.color_space == "display-p3",
                    ..Default::default()
                };
                onepaint_formats::export::export_flat(&flat, w, h, &o).ok().map(|(png, _, _)| png)
            })
            .flatten();
        let pictures =
            onepaint_formats::SaveParts { thumbnail_jpeg: thumb.as_deref(), composite_png: picture.as_deref(), assets: &self.assets };
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        Ok(onepaint_formats::write_happypaint_parts(&self.doc, &pictures, APP_VERSION, &mut cache)?)
    }
}

pub struct Session {
    /// Encoded chunks from the last save, so the next re-encodes only
    /// changed tiles. Shared with a [`SaveJob`] running elsewhere.
    save_cache: std::sync::Arc<std::sync::Mutex<onepaint_formats::ChunkCache>>,
    /// Panel coverage kept between frames' plans (spec 44).
    plan_cache: onepaint_compose::program::PlanCache,
    /// Outline view (happypaint v0.252.12): path layers stay out of the
    /// screen composite; the canvas draws their outlines. Never saved.
    outline_view: bool,
    /// A happypaint recording's layer ids → onepaint's (spec 62 replay).
    happy_ids: std::collections::HashMap<String, NodeId>,
    prefs: Preferences,
    doc: Document,
    active: NodeId,
    tool: Tool,
    brush: BrushPreset,
    eraser: BrushPreset,
    color: Rgba,
    history: History<Change>,
    stroke: Option<ActiveStroke>,
    /// The stroke being begun is a Shift+click line (`stroke_line`).
    straight: bool,
    /// The live stroke is a closed outline (a Shape-tool or QuickShape loop):
    /// it starts and ends at one point, so it has no ends to taper.
    closed: bool,
    /// Where the last brush or eraser stroke ended (doc px), for Shift+click.
    last_stroke_end: Option<[f64; 2]>,
    events: Vec<Event>,
    /// The most layers a drawing may grow to (the free limit), if any.
    layer_limit: Option<usize>,
    dirty: BTreeSet<(i32, i32)>,
    seed: u32,
    selection: Option<Arc<onepaint_selection::Mask>>,
    feather: f32,
    clip: Option<Arc<onepaint_selection::Mask>>,
    selection_version: u64,
    transform: Option<transform::Floating>,
    color_drop: Option<color_drop::ColorDrop>,
    dip_ink: Option<onepaint_brush::dip_ink::DipInk>,
    filter: Option<filter_ops::FilterSession>,
    /// The layer whose mask strokes paint into (only while it is active).
    mask_target_layer: Option<NodeId>,
    paint: PaintSettings,
    guides: Guides,
    /// Guide lines before the edit in progress (one undo step per edit).
    guide_edit_before: Option<Vec<guides::GuideLine>>,
    saved: Vec<SavedSelection>,
    /// The next coalescing edit starts a new undo step (end of a drag).
    history_sealed: bool,
    anim: anim::AnimSettings,
    /// Animation was enabled at some point (settings are saved from then on).
    anim_ever: bool,
    anim_slot: usize,
    anim_playing: bool,
    smart_cache: smart_filter_ops::SmartCache,
    spatial_cache: smart_filter_ops::SpatialCache,
    recorder: Option<recording::Recorder>,
    /// Nesting of `execute`: only top-level calls are recorded.
    rec_depth: u32,
    smudge: Option<smudge_ops::ActiveSmudge>,
    liquify: Option<liquify_ops::ActiveLiquify>,
    /// Live wet media: the drying session and the fluid stroke feeding it.
    wet: Option<wet_ops::WetSession>,
    wet_stroke: Option<wet_ops::WetStroke>,
    wet_tilt: [f32; 2],
    /// Where wet steps run when not on the CPU (the app installs the GPU).
    wet_backend: Option<Box<dyn onepaint_brush::fluid::StepBackend>>,
    /// The Mixer's kept reservoir, keyed by the colour it was loaded with.
    mixer_held: Option<(String, onepaint_brush::smudge::Reservoir)>,
    /// The Mixer's loaded patch and its generation (the reservoir key).
    mixer_patch: Option<(u64, onepaint_brush::smudge::Reservoir)>,
    mixer_patch_gen: u64,
}

/// What [`Session::memory_use`] reports, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryUse {
    pub pixels: usize,
    pub history: usize,
}

impl MemoryUse {
    pub fn total(&self) -> usize {
        self.pixels + self.history
    }
}

fn tile_bytes(t: &Option<Arc<Tile>>) -> usize {
    t.as_ref().map_or(0, |t| t.byte_size())
}

/// Decode a `.happypaint` file without a session, so it can run on a worker
/// thread (spec 41); hand the result to [`Session::open_document`].
pub fn decode_happypaint(bytes: &[u8], progress: &Progress) -> Result<Document, EngineError> {
    // A later onepaint's file is refused before any pixel is decoded, so
    // this version never saves over what it may not fully understand.
    Ok(onepaint_formats::read_happypaint_as(bytes, progress, Some(APP_VERSION))?)
}

/// Decode a PSD/PSB as [`decode_happypaint`] does.
pub fn decode_psd(bytes: &[u8], name: &str, progress: &Progress) -> Result<Document, EngineError> {
    let mut doc = onepaint_formats::psd::read_psd_with(bytes, progress)?;
    doc.name = name.to_string();
    Ok(doc)
}

/// Decode an image as a single-layer document, as [`decode_happypaint`] does.
pub fn decode_image(bytes: &[u8], name: &str) -> Result<Document, EngineError> {
    let img = onepaint_formats::decode_image(bytes)?;
    let mut doc = Document::new(img.width, img.height, None);
    doc.name = name.to_string();
    doc.set_pigment_model(onepaint_color::pigment::PigmentModel::CURRENT);
    if let Some(l) = doc.root.first_mut().and_then(Node::as_layer_mut) {
        l.name = name.to_string();
        l.pixels = onepaint_formats::image_to_surface(&img, 0, 0);
    }
    Ok(doc)
}

impl Session {
    pub fn new(width: u32, height: u32, background: Option<Rgba>) -> Self {
        Self::from_document(Document::new(width, height, background))
    }

    pub fn from_document(mut doc: Document) -> Self {
        path_brush::register_assets(&doc);
        path_brush::freeze(&mut doc);
        drawing_fonts::register(&mut doc);
        let active = doc.layer_ids().last().cloned().or_else(|| doc.root.last().map(|n| n.id().to_string())).unwrap_or_default();
        let mut s = Self {
            doc,
            active,
            tool: Tool::Brush,
            brush: onepaint_brush::preset(onepaint_brush::DEFAULT_BRUSH).unwrap_or_else(|| onepaint_brush::presets().remove(0)),
            eraser: onepaint_brush::preset(onepaint_brush::DEFAULT_ERASER).unwrap_or_else(|| onepaint_brush::presets().remove(0)),
            color: Rgba::BLACK,
            history: History::new(),
            prefs: Preferences::default(),
            stroke: None,
            straight: false,
            closed: false,
            last_stroke_end: None,
            events: Vec::new(),
            layer_limit: None,
            dirty: BTreeSet::new(),
            seed: 1,
            selection: None,
            feather: 0.0,
            clip: None,
            selection_version: 0,
            transform: None,
            color_drop: None,
            dip_ink: None,
            filter: None,
            mask_target_layer: None,
            paint: PaintSettings::default(),
            guides: Guides::default(),
            guide_edit_before: None,
            saved: Vec::new(),
            history_sealed: false,
            anim: Default::default(),
            anim_ever: false,
            anim_slot: 0,
            anim_playing: false,
            smart_cache: Default::default(),
            spatial_cache: Default::default(),
            recorder: None,
            rec_depth: 0,
            smudge: None,
            liquify: None,
            wet: None,
            wet_stroke: None,
            wet_tilt: [0.0; 2],
            wet_backend: None,
            mixer_held: None,
            mixer_patch: None,
            mixer_patch_gen: 0,
            plan_cache: Default::default(),
            outline_view: false,
            save_cache: Default::default(),
            happy_ids: Default::default(),
        };
        s.load_saved_selections();
        s.adopt_legacy_border_layer();
        s.convert_shared_borders();
        s.quantize_document();
        s.load_anim();
        s.guides = s.doc.extra.get("guides").and_then(|v| serde_json::from_value::<Guides>(v.clone()).ok()).unwrap_or_default().sanitized();
        s.mark_all_dirty();
        s
    }

    /// Replace the document (open / new), clearing history.
    pub fn replace_document(&mut self, doc: Document) {
        let (tool, brush, eraser, color, paint) = (self.tool, self.brush.clone(), self.eraser.clone(), self.color, self.paint);
        *self = Self::from_document(doc);
        (self.tool, self.brush, self.eraser, self.color, self.paint) = (tool, brush, eraser, color, paint);
        self.events.push(Event::DocumentReplaced);
        self.events.push(Event::LayersChanged);
        self.history_changed();
    }

    /// Take the tool, brushes, colour and painting options of another session
    /// (switching drawings keeps what you were painting with).
    pub fn carry_tools_from(&mut self, other: &Session) {
        (self.tool, self.brush, self.eraser, self.color, self.paint) =
            (other.tool, other.brush.clone(), other.eraser.clone(), other.color, other.paint);
    }

    pub fn doc(&self) -> &Document {
        &self.doc
    }

    pub fn doc_mut_meta(&mut self) -> &mut Document {
        &mut self.doc
    }

    pub fn active(&self) -> &str {
        &self.active
    }

    pub fn tool(&self) -> Tool {
        self.tool
    }

    pub fn preferences(&self) -> Preferences {
        self.prefs
    }

    pub fn set_preferences(&mut self, p: Preferences) {
        let mut p = p;
        p.max_brush_size = p.max_brush_size.round().clamp(10.0, BRUSH_SIZE_HARD_MAX);
        p.max_history_steps = p.max_history_steps.clamp(5, 1000);
        self.history.set_max_entries(p.max_history_steps);
        self.prefs = p;
        for b in [&mut self.brush, &mut self.eraser] {
            b.size = b.size.min(p.max_brush_size);
        }
    }

    pub fn color(&self) -> Rgba {
        self.color
    }

    /// The eraser preset for the eraser tool, otherwise the brush preset.
    pub fn current_brush(&self) -> &BrushPreset {
        match self.tool {
            Tool::Eraser => &self.eraser,
            _ => &self.brush,
        }
    }

    fn current_brush_mut(&mut self) -> &mut BrushPreset {
        match self.tool {
            Tool::Eraser => &mut self.eraser,
            _ => &mut self.brush,
        }
    }

    /// The bytes undo and redo may keep (history's byte budget).
    pub fn history_budget(&self) -> usize {
        self.history.budget()
    }

    /// Change the undo byte budget; drops the oldest steps if over it.
    pub fn set_history_budget(&mut self, bytes: usize) {
        self.history.set_budget(bytes);
    }

    pub fn history_len(&self) -> usize {
        self.history.undo_len()
    }

    /// Memory the drawing holds now: its painted tiles (layers, masks and
    /// relief) and its undo history (happypaint's Document Properties
    /// Memory row, v0.208.1). Tiles are sparse, so a blank layer costs nothing.
    pub fn memory_use(&self) -> MemoryUse {
        let surf = |s: &onepaint_raster::Surface| s.tiles().map(|(_, t)| t.byte_size()).sum::<usize>();
        let pixels = self
            .doc
            .layer_ids()
            .iter()
            .filter_map(|id| self.doc.layer(id))
            .map(|l| surf(&l.pixels) + l.mask.as_ref().map_or(0, surf) + l.height.as_ref().map_or(0, surf))
            .sum();
        MemoryUse { pixels, history: self.history.bytes() }
    }

    /// With a filter panel open, Undo always does something: it steps the
    /// panel back, or closes it.
    pub fn can_undo(&self) -> bool {
        self.filter.is_some() || self.history.can_undo()
    }

    /// With a filter panel open, Redo steps only the panel.
    pub fn can_redo(&self) -> bool {
        if self.filter.is_some() { self.filter_can_step(false) } else { self.history.can_redo() }
    }

    pub fn is_stroking(&self) -> bool {
        self.stroke.is_some() || self.smudge.is_some() || self.liquify.is_some() || self.wet_stroke.is_some()
    }

    pub fn drain_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    // ── Rendering ──

    /// Outline view (Ctrl+Shift+Y): on screen only, path layers are left out
    /// of the composite. Exports, saves and thumbnails still draw them.
    pub fn set_outline_view(&mut self, on: bool) {
        if self.outline_view != on {
            self.outline_view = on;
            self.mark_all_dirty();
        }
    }

    pub fn outline_view(&self) -> bool {
        self.outline_view
    }

    fn mark_all_dirty(&mut self) {
        self.dirty.extend(self.doc.bounds().tiles());
        self.events.push(Event::NeedsRender);
    }

    fn mark_dirty(&mut self, r: Rect) {
        // A feathered mask spreads an edit (of the mask, or of what it
        // covers) as far as its blur reaches.
        let r = r.inflate(feather_reach(&self.doc.root));
        if let Some(r) = r.intersect(&self.doc.bounds()) {
            self.dirty.extend(r.tiles());
            self.events.push(Event::NeedsRender);
        }
    }

    /// Composite tiles that changed since the last call.
    pub fn take_dirty_tiles(&mut self) -> Vec<(i32, i32)> {
        self.redraw_live_tail();
        std::mem::take(&mut self.dirty).into_iter().collect()
    }

    fn overlay(&self) -> Option<StrokeOverlay<'_>> {
        if let Some(t) = self.transform_overlay() {
            return Some(t);
        }
        self.stroke.as_ref().filter(|s| !s.noop).map(|s| StrokeOverlay {
            mask: s.mask,
            layer_id: &s.layer,
            stroke: s.live.as_ref().map_or(&s.buffer, |l| &l.surface),
            opacity: s.opacity,
            mode: s.mode,
        })
    }

    /// Composite the given tiles, including any stroke in progress.
    pub fn composite(&self, keys: &[(i32, i32)]) -> Vec<((i32, i32), Tile)> {
        // Wet paint shows on screen while it dries (its preview has the damp veil, so it stays out of exports).
        let ov = self.overlay().or_else(|| self.wet_overlay());
        onepaint_compose::composite_tiles(&self.display_doc(), keys, ov.as_ref())
    }

    /// Plan the given tiles for the GPU compositor, including any stroke in
    /// progress. Returns the programs and the tiles that need [`Self::composite`].
    pub fn plan(&self, keys: &[(i32, i32)]) -> (Vec<TileProgram>, Vec<(i32, i32)>) {
        let ov = self.overlay().or_else(|| self.wet_overlay());
        // A lone top-level blur stays live and runs on the GPU (spec 52).
        let doc = self.display_doc_gpu();
        // Spec 38: split at the layer being changed, so the rest is cached.
        let hot = ov.as_ref().map_or(self.active.as_str(), |o| o.layer_id).to_string();
        onepaint_compose::program::plan_tiles_cached(&doc, keys, ov.as_ref(), Some(&hot), Some(&self.plan_cache))
    }

    /// [`Self::flatten`] as premultiplied linear light, whatever the
    /// document's depth (exports, thumbnails, recordings).
    pub fn flatten_linear(&self) -> Vec<f32> {
        let mut f = self.flatten();
        self.doc.space().convert(&mut f, onepaint_color::Space::Linear);
        f
    }

    /// Flattened canvas as premultiplied f32 in the document's space
    /// (linear light, or sRGB values in 8-bit documents; spec 50).
    pub fn flatten(&self) -> Vec<f32> {
        onepaint_compose::flatten(&self.flatten_doc(), self.overlay().as_ref())
    }

    /// The document [`Self::flatten`] composites: smart filters applied and
    /// spatial adjustment layers rendered.
    pub(crate) fn flatten_doc(&self) -> std::borrow::Cow<'_, onepaint_doc::Document> {
        if self.has_smart_filters() || Self::has_spatial_adjustments(&self.doc.root) {
            let mut d = self.doc.clone();
            self.apply_smart_filters(&mut d.root);
            self.render_spatial_adjustments(&mut d.root, true);
            return std::borrow::Cow::Owned(d);
        }
        std::borrow::Cow::Borrowed(&self.doc)
    }

    /// Eyedropper: the composite colour at a canvas pixel, or `None` outside the
    /// canvas or where it is fully transparent (happypaint `pickColor`).
    pub fn sample_color(&self, x: i32, y: i32) -> Option<Rgba> {
        self.sample_color_sized(x, y, 1)
    }

    /// [`Self::sample_color`] averaged over a `size` × `size` square about the
    /// pixel, clipped to the canvas (happypaint v0.240.4: point, 3 × 3, 5 × 5
    /// or 11 × 11). The mean is of premultiplied pixels, so transparent ones
    /// don't grey it; `None` when the whole square is transparent.
    pub fn sample_color_sized(&self, x: i32, y: i32, size: u32) -> Option<Rgba> {
        let (w, h) = (self.doc.width as i32, self.doc.height as i32);
        if x < 0 || y < 0 || x >= w || y >= h {
            return None;
        }
        let half = (size.max(1) as i32 - 1) / 2;
        let r = Rect::new((x - half).max(0), (y - half).max(0), 0, 0);
        let r = Rect::new(r.x, r.y, (x + half + 1).min(w) - r.x, (y + half + 1).min(h) - r.y);
        let shown = self.display_doc();
        let overlay = self.overlay();
        let mut sum = [0.0f64; 4];
        for (tx, ty) in r.tiles() {
            let b = composite_tile(&shown, tx, ty, overlay.as_ref());
            let Some(part) = r.intersect(&Rect::from_tile(tx, ty)) else { continue };
            for py in part.y..part.bottom() {
                for px in part.x..part.right() {
                    let i = (((py - ty * TILE) * TILE + (px - tx * TILE)) * 4) as usize;
                    for (k, v) in sum.iter_mut().enumerate() {
                        *v += f64::from(b[i + k]);
                    }
                }
            }
        }
        if sum[3] <= 0.0 {
            return None;
        }
        let n = f64::from(r.w * r.h);
        let mut c = self.doc.space().color(sum.map(|v| (v / n) as f32));
        c.a = 1.0;
        Some(c)
    }

    /// Eyedropper on the composite.
    pub fn pick_color(&self, x: i32, y: i32) -> Rgba {
        let (tx, ty) = onepaint_raster::tile_of(x, y);
        let b = composite_tile(&self.doc, tx, ty, self.overlay().as_ref());
        let i = (((y - ty * TILE) * TILE + (x - tx * TILE)) * 4) as usize;
        let mut c = self.doc.space().color([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        c.a = 1.0;
        c
    }

    // ── Files ──

    /// Open a `.happypaint` file, replacing the current document.
    pub fn open_happypaint(&mut self, bytes: &[u8]) -> Result<(), EngineError> {
        let doc = decode_happypaint(bytes, &Progress::default())?;
        self.replace_document(doc);
        Ok(())
    }

    /// Open a PNG/JPEG/WebP/BMP/GIF/TIFF as a new single-layer document.
    pub fn open_image(&mut self, bytes: &[u8], name: &str) -> Result<(), EngineError> {
        let doc = decode_image(bytes, name)?;
        self.replace_document(doc);
        Ok(())
    }

    /// Open a PSD/PSB (8/16-bit RGB or grey) as layers, replacing the current document.
    pub fn open_psd(&mut self, bytes: &[u8], name: &str) -> Result<(), EngineError> {
        let doc = decode_psd(bytes, name, &Progress::default())?;
        self.replace_document(doc);
        Ok(())
    }

    /// Open a document decoded off the UI thread by one of the `decode_*`
    /// functions (spec 41), replacing the current document.
    pub fn open_document(&mut self, mut doc: Document) {
        // The tips and grains it carries resolve for this run; strokes from
        // before path brushes were kept take the brush their id names now.
        path_brush::register_assets(&doc);
        path_brush::freeze(&mut doc);
        drawing_fonts::register(&mut doc);
        self.replace_document(doc);
    }

    /// The document as an 8-bit RGB PSD with layers, groups, masks and a merged composite.
    pub fn export_psd(&mut self) -> Result<Vec<u8>, EngineError> {
        self.commit_transform();
        self.dry_wet();
        let flat = self.flatten();
        Ok(onepaint_formats::psd::write_psd(&self.doc, &flat)?)
    }

    /// The document's drawing guides.
    pub fn guides(&self) -> &Guides {
        &self.guides
    }

    /// Serialise the document as `.happypaint` with a JPEG thumbnail.
    pub fn save_happypaint(&mut self) -> Result<Vec<u8>, EngineError> {
        self.prepare_save().run()
    }

    /// The quick part of a save, on the editing thread: settle what's in
    /// progress (a transform, wet paint), store guides, saved selections and
    /// animation into the document, and snapshot it. [`SaveJob::run`] does
    /// the rest anywhere.
    pub fn prepare_save(&mut self) -> SaveJob {
        self.commit_transform();
        self.dry_wet();
        if self.guides.configured() {
            self.doc.extra.insert("guides".into(), serde_json::to_value(&self.guides).unwrap_or_default());
        } else {
            self.doc.extra.remove("guides");
        }
        self.store_saved_selections();
        self.store_anim();
        self.doc.touch();
        let shown = match self.flatten_doc() {
            std::borrow::Cow::Owned(d) => Some(d),
            std::borrow::Cow::Borrowed(_) => None,
        };
        let assets = path_brush::assets_for_save(&self.doc);
        SaveJob { doc: self.doc.clone(), shown, cache: self.save_cache.clone(), picture: self.prefs.save_picture, assets }
    }

    /// What you see (the current animation frame, without onion ghosts), encoded.
    pub fn export_image(&self, o: &onepaint_formats::export::ExportOptions) -> Result<Vec<u8>, EngineError> {
        self.export_image_with(o, onepaint_color::cmyk::builtin_press())
    }

    /// As `export_image`, with a CMYK TIFF separated through `press`. A
    /// Display-P3 document exports P3 values tagged with the P3 profile.
    pub fn export_image_with(
        &self,
        o: &onepaint_formats::export::ExportOptions,
        press: &onepaint_color::cmyk::Press,
    ) -> Result<Vec<u8>, EngineError> {
        let flat = if self.anim.enabled && anim::total_slots(&self.doc.root) > 0 {
            let mut v = anim::view_document(&self.doc, &self.anim, self.anim_slot, false, &self.active);
            self.apply_smart_filters(&mut v.root);
            self.render_spatial_adjustments(&mut v.root, true);
            let mut f = onepaint_compose::flatten(&v, None);
            self.doc.space().convert(&mut f, onepaint_color::Space::Linear);
            f
        } else {
            self.flatten_linear()
        };
        let o = onepaint_formats::export::ExportOptions { dpi: self.doc.dpi, display_p3: self.doc.color_space == "display-p3", ..*o };
        Ok(onepaint_formats::export::export_flat_with(&flat, self.doc.width, self.doc.height, &o, press)?.0)
    }

    /// The flattened canvas as an 8-bit straight-alpha sRGB PNG.
    pub fn export_png(&self) -> Result<Vec<u8>, EngineError> {
        let rgba = onepaint_formats::flatten_to_srgb8(&self.flatten_linear());
        Ok(onepaint_formats::encode_png_rgba8(self.doc.width, self.doc.height, &rgba)?)
    }

    // ── Strokes (happypaint PaintSink) ──

    pub fn stroke_begin(&mut self, p: StrokePoint) {
        // Any live stroke is cancelled first, so a recording logs its Cancel
        // ahead of this Begin (a replay would otherwise cancel the new one).
        self.stroke_cancel();
        let (zoom, straight, closed) = (self.prefs.view_zoom, self.straight, self.closed);
        self.rec(|t| recording::RecEvent::Begin { t, p, zoom: Some(zoom), straight, closed });
        self.commit_filter();
        self.commit_transform();
        if !self.mask_target() {
            self.ensure_raster();
        }
        // Fluid brushes feed the live wet simulation; any other stroke dries it first.
        if self.wet_brush() {
            self.wet_begin(p);
            return;
        }
        self.dry_wet();
        // Wet presets paint through the mixer path (paint-canvas.tsx:5706-5758).
        let wet_brush = self.tool == Tool::Brush && !self.mask_target() && self.brush.wet().is_some();
        if matches!(self.tool, Tool::Smudge | Tool::Mixer) || wet_brush {
            self.smudge_begin(p);
            return;
        }
        if self.tool == Tool::Liquify {
            self.liquify_begin(p);
            return;
        }
        let Some(layer) = self.doc.layer(&self.active) else {
            return;
        };
        if layer.locked || !layer.visible {
            return;
        }
        let erase = self.tool == Tool::Eraser;
        let to_mask = self.mask_target();
        let noop = erase && layer.alpha_lock && !to_mask;
        // The brush's own blend mode (add, multiply, pigment…) applies to layer strokes.
        let bm = self.current_brush().blend_mode().for_pigment(self.doc.pigment_model());
        let mode = match (to_mask, erase, layer.alpha_lock) {
            // Masks keep alpha 1: paint coverage with alpha locked (PE:798-801).
            (true, _, _) => StrokeMode::AlphaLock(BlendMode::Normal),
            (false, true, _) => StrokeMode::Erase,
            (false, false, true) => StrokeMode::AlphaLock(bm),
            (false, false, false) => StrokeMode::Paint(bm),
        };
        let mut brush = self.prefs.stroke_brush(self.current_brush());
        if self.straight {
            // A Shift+click line: smoothing would bow it and stop it short of
            // the press, and tapered ends would pinch every joint of a chain.
            brush.smoothing = 0.0;
            brush.stabilizer = None;
            brush.taper = None;
        }
        if self.closed {
            // A tapering nib (G-pen) thinned both ends of a loop to a notch
            // where it starts and ends (happypaint v0.217.1).
            brush.taper = None;
        }
        let lin = if to_mask {
            // Mask coverage = the brush colour's luminance (white for the eraser), no transfer curve.
            let c = self.color;
            let l = if erase { 1.0 } else { 0.299 * c.r + 0.587 * c.g + 0.114 * c.b };
            [l, l, l, 1.0]
        } else {
            self.doc.space().pixel(self.color)
        };
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        // Pigment thins a paint stroke to a glaze (`pigmentOpacity`, PE:825).
        let paint = !erase && !to_mask;
        let opacity =
            if paint { brush.opacity * onepaint_brush::height::pigment_opacity(brush.pigment_load()) } else { brush.opacity } as f32;
        let impasto = if paint { brush.impasto_body() } else { 0.0 };
        // Paint laid over impasto covers it (happypaint v0.252.9): a Normal
        // stroke that builds no relief carves the field by its coverage ×
        // opacity, as the eraser does. Other blend modes tint without
        // covering; the Oil Blender levels through the smudge path.
        let covers = paint && impasto <= 0.0 && bm == BlendMode::Normal;
        let carves = ((erase && !noop) || covers) && !to_mask && layer.height.is_some();
        let height = if impasto > 0.0 || carves { self.height_begin(&self.active) } else { None };
        // The paper bites paint going on, never an erase or a mask (PE:805).
        let paper = self.doc.paper().filter(|_| paint).map(|p| (p, brush.paper_response.unwrap_or(1.0)));
        let mut engine = StrokeEngine::new(brush, [lin[0], lin[1], lin[2]], self.seed);
        // Masks hold coverage, which no space changes.
        engine.set_space(if to_mask { onepaint_color::Space::Linear } else { self.doc.space() });
        engine.set_symmetry(self.symmetry_transforms());
        // Never the eraser.
        engine.set_dip_ink(self.dip_ink.filter(|_| self.tool == Tool::Brush));
        let mut st = ActiveStroke {
            layer: self.active.clone(),
            engine,
            buffer: Surface::new(),
            mode,
            opacity,
            noop,
            clip: self.clip.clone(),
            mask: to_mask,
            impasto,
            height,
            paper,
            live: None,
            end_pt: Some([p.x, p.y]),
        };
        let dabs = st.engine.begin(p);
        self.stroke = Some(st);
        let body = self.draw_dabs(dabs);
        self.refresh_live_tail(body);
    }

    /// Where the last brush or eraser stroke of this document ended (doc
    /// px): a Shift+click line starts here. A cancelled stroke leaves it.
    pub fn last_stroke_end(&self) -> Option<[f64; 2]> {
        self.last_stroke_end
    }

    /// Stroke a straight line from `a` to `b` with the current brush, without
    /// smoothing, stabilizer or taper (Photoshop's Shift+click, happypaint
    /// v0.204.14). Called again while the line is live, it re-aims it: the
    /// line restarts, so it stays one undo step at [`Self::stroke_end`].
    /// Begin a stroke along a closed outline (a Shape-tool or QuickShape
    /// circle, rectangle or polygon): as [`Self::stroke_begin`], with the
    /// brush's taper off.
    pub fn stroke_begin_closed(&mut self, p: StrokePoint) {
        self.closed = true;
        self.stroke_begin(p);
        self.closed = false;
    }

    pub fn stroke_line(&mut self, a: StrokePoint, b: StrokePoint) {
        self.straight = true;
        self.stroke_begin(a);
        self.straight = false;
        self.stroke_extend(&[b]);
    }

    pub fn stroke_extend(&mut self, pts: &[StrokePoint]) {
        if self.recorder.is_some() {
            let v = pts.to_vec();
            self.rec(|t| recording::RecEvent::Extend { t, pts: v });
        }
        if self.wet_stroke.is_some() {
            self.wet_extend(pts);
            return;
        }
        if self.smudge.is_some() {
            self.smudge_extend(pts);
            return;
        }
        if self.liquify.is_some() {
            self.liquify_extend(pts);
            return;
        }
        let Some(st) = self.stroke.as_mut() else {
            return;
        };
        let mut dabs = Vec::new();
        for p in pts {
            dabs.extend(st.engine.add(*p));
        }
        if let Some(p) = pts.last() {
            st.end_pt = Some([p.x, p.y]);
        }
        let body = self.draw_dabs(dabs);
        self.refresh_live_tail(body);
    }

    /// Note that the stroke moved, for the live exit-taper preview: the tail
    /// is redrawn once per frame, in [`Self::take_dirty_tiles`], not per pen
    /// event (a taper-length of dabs each time). A no-op unless the brush has
    /// exit taper.
    fn refresh_live_tail(&mut self, body: Rect) {
        let Some(st) = self.stroke.as_mut() else { return };
        if st.noop || !st.engine.defers_tail() {
            return;
        }
        let live = st.live.get_or_insert_with(|| LiveTail {
            surface: st.buffer.clone(),
            rect: Rect::default(),
            body: Rect::default(),
            stale: false,
        });
        live.body = live.body.union(&body);
        live.stale = true;
        // The tail's tiles change on screen; they're redrawn before anyone composites them.
        let old = live.rect;
        self.mark_dirty(old);
    }

    /// Redraw the live exit-taper preview: restore the tiles the last tail and
    /// the new body touched from `buffer`, then draw the deferred tail tapered
    /// toward the current end.
    fn redraw_live_tail(&mut self) {
        let Some(st) = self.stroke.as_mut() else { return };
        if !st.live.as_ref().is_some_and(|l| l.stale) {
            return;
        }
        let tooth = paper_tooth(&self.doc, st);
        let tail = st.engine.live_tail();
        let Some(live) = st.live.as_mut() else { return };
        let (old, body) = (live.rect, std::mem::take(&mut live.body));
        live.stale = false;
        let reach = tail.iter().fold(Rect::default(), |r, d| r.union(&onepaint_brush::dab_bounds(d)));
        for (tx, ty) in old.union(&body).union(&reach).tiles() {
            let src = st.buffer.tile(tx, ty);
            let mine = live.surface.tile(tx, ty);
            // The tail is about to land here: overwrite the preview's own copy
            // in place, so the buffer's tile is never shared, and never copied
            // on the next body dab. Elsewhere, share the buffer's tile.
            match src {
                Some(src) if reach.intersect(&Rect::from_tile(tx, ty)).is_some() => {
                    if !mine.is_some_and(|m| Arc::ptr_eq(m, src)) {
                        live.surface.tile_mut(tx, ty).clone_from(src);
                    }
                }
                _ => live.surface.set_tile(tx, ty, src.cloned()),
            }
        }
        let mut r = Rect::default();
        for d in &tail {
            r = r.union(&st.engine.rasterize_on_paper(&mut live.surface, d, st.clip.as_deref(), tooth.as_ref()));
        }
        live.rect = r;
        drop(tooth);
        self.mark_dirty(old.union(&r));
    }

    /// Draw dabs into the stroke buffer; returns the box they touched.
    fn draw_dabs(&mut self, dabs: Vec<onepaint_brush::Dab>) -> Rect {
        let Some(st) = self.stroke.as_mut() else {
            return Rect::default();
        };
        if st.noop || dabs.is_empty() {
            return Rect::default();
        }
        let tooth = paper_tooth(&self.doc, st);
        let mut r = Rect::default();
        for d in &dabs {
            r = r.union(&st.engine.rasterize_on_paper(&mut st.buffer, d, st.clip.as_deref(), tooth.as_ref()));
        }
        drop(tooth);
        let relief = height_ops::dry_height_dabs(st.impasto, &dabs);
        let layer = (!relief.is_empty()).then(|| st.layer.clone());
        self.mark_dirty(r);
        if let Some(layer) = layer {
            self.height_stamp(&layer, &relief);
        }
        r
    }

    /// Advance time-based brush effects (airbrush) while a stroke is held.
    pub fn stroke_tick(&mut self, now_ms: f64) {
        if self.stroke.is_some() {
            self.rec(|t| recording::RecEvent::Tick { t, now: now_ms });
        }
        let Some(st) = self.stroke.as_mut() else { return };
        let dabs = st.engine.airbrush_tick(now_ms);
        let body = self.draw_dabs(dabs);
        self.refresh_live_tail(body);
    }

    /// Whether the current stroke wants frames while the pointer is still (airbrush).
    pub fn stroke_wants_ticks(&self) -> bool {
        self.stroke.as_ref().is_some_and(|s| s.engine.brush().airbrush.as_ref().is_some_and(|a| a.rate > 0.0))
    }

    pub fn stroke_cancel(&mut self) {
        if self.is_stroking() {
            self.rec(|t| recording::RecEvent::Cancel { t });
        }
        // A cancelled fluid stroke keeps what it laid down: the paint is wet.
        self.wet_end();
        self.smudge_cancel();
        self.liquify_cancel();
        if let Some(st) = self.stroke.take() {
            for (tx, ty) in st.buffer.tile_keys() {
                self.mark_dirty(Rect::from_tile(tx, ty));
            }
            if let Some(live) = &st.live {
                self.mark_dirty(live.rect);
            }
            if let Some(h) = st.height {
                self.height_cancel(h);
            }
        }
    }

    /// The nib's load for the next stroke (`None` = endless ink).
    pub fn dip_ink(&self) -> Option<onepaint_brush::dip_ink::DipInk> {
        self.dip_ink
    }

    /// Ink on the nib now, mid-stroke included.
    pub fn ink_left(&self) -> Option<f64> {
        self.stroke.as_ref().and_then(|s| s.engine.ink_left()).or(self.dip_ink.map(|i| i.level))
    }

    /// Flatten the stroke into its layer as one undo step.
    pub fn stroke_end(&mut self) {
        let (n, tool) = (self.history.pushed(), self.tool);
        self.stroke_end_inner();
        if self.history.pushed() != n {
            self.history.label_top(step_names::stroke_label(tool));
        }
    }

    fn stroke_end_inner(&mut self) {
        if self.is_stroking() {
            self.rec(|t| recording::RecEvent::End { t });
        }
        self.wet_end();
        self.smudge_end();
        self.liquify_end();
        let Some(tail) = self.stroke.as_mut().map(|st| st.engine.end()) else {
            return;
        };
        self.draw_dabs(tail);
        let Some(mut st) = self.stroke.take() else {
            return;
        };
        if let Some(live) = st.live.take() {
            self.mark_dirty(live.rect);
        }
        // A cancelled stroke never gets here: it gives its ink back.
        if let (Some(ink), Some(left)) = (&mut self.dip_ink, st.engine.ink_left()) {
            ink.level = left;
        }
        if st.end_pt.is_some() {
            self.last_stroke_end = st.end_pt;
        }
        if st.noop {
            return;
        }
        // A soft Normal stroke is rounded to 8 bits once, here: dithered, so its
        // fine steps don't band. Not a settled one (happypaint v0.255.3).
        let dither = (self.eight_bit()
            && !st.mask
            && matches!(st.mode, StrokeMode::Paint(BlendMode::Normal) | StrokeMode::AlphaLock(BlendMode::Normal))
            && st.engine.brush().settle().is_none())
        .then_some(self.seed);
        // Watercolour settle: rim and granulation, on paint going on (PE:977).
        if !st.mask
            && st.mode != StrokeMode::Erase
            && let Some(fx) = st.engine.brush().settle()
        {
            let b = st.engine.brush();
            let grain = b.grain.as_ref().and_then(|g| {
                Some(onepaint_brush::settle::SettleGrain { tex: onepaint_brush::grain_for(&g.id)?, scale: g.scale.max(1.0) })
            });
            let hardness = b.hardness;
            onepaint_brush::settle::apply(&mut st.buffer, self.doc.bounds(), fx, grain.as_ref(), hardness);
            for (tx, ty) in st.buffer.tile_keys() {
                self.mark_dirty(Rect::from_tile(tx, ty));
            }
        }
        // A height edit on a stroke that builds no relief is a carve: the
        // eraser, or Normal paint covering impasto.
        if st.height.is_some() && st.impasto <= 0.0 {
            self.height_carve(&st.layer, &st.buffer, st.opacity);
        }
        let relief = st.height.take().and_then(|h| self.height_end(h));
        // Masks hold coverage, not colour: no space.
        let space = if st.mask { onepaint_color::Space::Linear } else { self.doc.space() };
        let Some(layer) = self.doc.layer_mut(&st.layer) else {
            return;
        };
        let target = match (st.mask, layer.mask.as_mut()) {
            (true, Some(m)) => m,
            (true, None) => return,
            (false, _) => &mut layer.pixels,
        };
        let mut changes = Vec::new();
        let mut bytes = 0;
        for (tx, ty) in st.buffer.tile_keys() {
            let Some(src) = st.buffer.tile(tx, ty) else {
                continue;
            };
            let before = target.tile(tx, ty).cloned();
            let mut dst = before.as_ref().map(|t| t.to_f32()).unwrap_or_else(|| vec![0.0; TILE_PX * 4]);
            let s = src.to_f32();
            for i in (0..dst.len()).step_by(4) {
                if s[i + 3] == 0.0 && s[i] == 0.0 && s[i + 1] == 0.0 && s[i + 2] == 0.0 {
                    continue;
                }
                let p = (i / 4) as i32;
                let (x, y) = (tx * TILE + p % TILE, ty * TILE + p / TILE);
                let mut o = apply_stroke_px_at(
                    space,
                    [dst[i], dst[i + 1], dst[i + 2], dst[i + 3]],
                    [s[i], s[i + 1], s[i + 2], s[i + 3]],
                    st.opacity,
                    st.mode,
                    x,
                    y,
                );
                if let Some(seed) = dither {
                    o = depth_ops::dither(o, x, y, seed);
                }
                dst[i..i + 4].copy_from_slice(&o);
            }
            let t = Tile::from_f32(&dst);
            let after = (!t.is_empty()).then(|| Arc::new(t));
            target.set_tile(tx, ty, after.clone());
            bytes += tile_bytes(&before) + tile_bytes(&after);
            changes.push(((tx, ty), before, after));
        }
        let paint =
            (!changes.is_empty()).then(|| (Change::Tiles { layer: st.layer.clone(), plane: Plane::of(st.mask), tiles: changes }, bytes));
        self.push_with_height(paint, relief);
    }

    fn history_changed(&mut self) {
        self.events.push(Event::HistoryChanged { can_undo: self.history.can_undo(), can_redo: self.history.can_redo() });
    }

    // ── Commands ──

    pub fn execute(&mut self, cmd: Command) -> Result<(), EngineError> {
        // A command mid-ColorDrop abandons the drop.
        if self.color_drop.is_some() {
            self.cancel_color_drop();
        }
        self.check_layer_room(&cmd)?;
        if self.recorder.is_some() {
            let c = cmd.clone();
            self.rec(|t| recording::RecEvent::Cmd { t, cmd: Box::new(c) });
        }
        self.rec_depth += 1;
        // Name the step the command makes (Undo History, happypaint v0.217.0).
        let label = step_names::command_label(&cmd);
        let n = self.history.pushed();
        let r = self.execute_inner(cmd);
        if self.history.pushed() != n {
            self.history.label_top(&label);
        }
        self.rec_depth -= 1;
        r
    }

    fn execute_inner(&mut self, cmd: Command) -> Result<(), EngineError> {
        // Wet paint dries before anything that edits or replaces the document
        // (happypaint's dryWet() call sites); brush and colour choices keep it wet.
        if self.wet.is_some()
            && !matches!(
                cmd,
                Command::SetColor { .. }
                    | Command::SetTool { .. }
                    | Command::SetBrush { .. }
                    | Command::SetBrushPreset { .. }
                    | Command::SetCurrentBrush { .. }
                    | Command::SetBrushSize { .. }
                    | Command::SetBrushOpacity { .. }
                    | Command::SetBrushFlow { .. }
                    | Command::SetSymmetry { .. }
                    | Command::SetGuides { .. }
                    | Command::SetSmudgeStrength { .. }
                    | Command::SetMixer { .. }
                    | Command::ClearMixerPatch
                    | Command::SetLiquify { .. }
                    | Command::SetWetTilt { .. }
                    | Command::SetDipInk { .. }
                    | Command::SetPaper { .. }
                    | Command::SetPigmentModel { .. }
                    | Command::WashFill { .. }
            )
        {
            self.dry_wet();
        }
        if self.filter.is_some() {
            match &cmd {
                Command::UpdateFilter { .. } | Command::CommitFilter | Command::CancelFilter => {}
                // Undo steps the panel's settings back; with none left it
                // closes the panel (the layer goes back as it was) and
                // undoes the document as usual. Redo only steps the panel
                // (happypaint v0.215.12).
                Command::Undo => {
                    if !self.filter_step(true) {
                        self.cancel_filter();
                        self.undo();
                    }
                    return Ok(());
                }
                Command::Redo => {
                    self.filter_step(false);
                    return Ok(());
                }
                Command::SetActiveLayer { id } if self.retarget_filter(id) => {
                    self.sync_playhead_to_active();
                    return Ok(());
                }
                _ => self.commit_filter(),
            }
        }
        if self.transform.is_some() {
            match &cmd {
                Command::SetTransform { .. }
                | Command::CommitTransform
                | Command::CancelTransform
                | Command::BeginDistort
                | Command::BeginWarp
                | Command::SetWarp { .. } => {}
                Command::SetColor { .. }
                | Command::SetTool { .. }
                | Command::SetBrush { .. }
                | Command::SetBrushPreset { .. }
                | Command::SetCurrentBrush { .. }
                | Command::SetBrushSize { .. }
                | Command::SetBrushOpacity { .. }
                | Command::SetBrushFlow { .. }
                | Command::SetSymmetry { .. }
                | Command::SetGuides { .. }
                | Command::EditGuideLines { .. }
                | Command::CommitGuideLines
                | Command::SetSmudgeStrength { .. }
                | Command::SetMixer { .. }
                | Command::CleanMixer
                | Command::ClearMixerPatch
                | Command::SetLiquify { .. } => {}
                // Undo abandons a pending transform; an untouched box (the
                // Move tool keeps one open) steps aside and the undo goes ahead.
                Command::Undo => {
                    let pending = self.transform_pending();
                    self.cancel_transform();
                    if pending {
                        return Ok(());
                    }
                }
                _ => self.commit_transform(),
            }
        }
        match cmd {
            Command::BeginTransform { ids } => self.begin_transform(ids),
            Command::AlignLayers { moves } => self.align_layers(moves),
            Command::LayerViaCopy { cut } => self.layer_via_copy(cut),
            Command::ResizeCanvas { width, height, dx, dy } => self.resize_canvas(width, height, dx, dy),
            Command::ScaleImage { width, height } => self.scale_image(width, height),
            Command::BeginFilter { kind } => self.begin_filter(&kind),
            Command::UpdateFilter { params } => {
                self.edit_filter(params);
                Ok(())
            }
            Command::CommitFilter => {
                self.commit_filter();
                Ok(())
            }
            Command::CancelFilter => {
                self.cancel_filter();
                Ok(())
            }
            Command::AddAdjustmentLayer { kind, params } => self.add_adjustment_layer(&kind, params),
            Command::SetColorLabel { id, label } => self.set_color_label(&id, label),
            Command::AddText { spec } => self.add_text(spec),
            Command::UpdateText { id, index, spec } => self.update_text(&id, index, Some(spec)),
            Command::DeleteText { id, index } => self.update_text(&id, index, None),
            Command::RasterizeText { id } => self.rasterize_text(&id),
            Command::CreatePanelGrid { rows, cols, gutter, margin, border } => self.create_panel_grid(rows, cols, gutter, margin, border),
            Command::CreatePanel { a, b, gutter, border } => self.create_panel(a, b, gutter, border),
            Command::SplitPanel { id, a, b } => self.split_panel(&id, a, b),
            Command::SetPanelOutline { id, outline } => self.set_panel_outline(&id, outline),
            Command::SetPanelStyle { id, gutter, border } => self.set_panel_style(id.as_deref(), gutter, border),
            Command::AddMask => self.add_mask(),
            Command::DeleteMask { id } => self.delete_mask(&id),
            Command::ApplyMask { id } => self.apply_mask(&id),
            Command::SetMaskEnabled { id, enabled } => self.set_mask_enabled(&id, enabled),
            Command::SetMaskTarget { on } => {
                self.mask_target_layer =
                    (on && self.doc.layer(&self.active).is_some_and(|l| l.mask.is_some())).then(|| self.active.clone());
                Ok(())
            }
            Command::SetAdjustment { id, params } => self.set_adjustment(&id, params),
            Command::SetTransform { matrix } => {
                self.set_transform(matrix);
                Ok(())
            }
            Command::CommitTransform => {
                self.commit_transform();
                Ok(())
            }
            Command::CancelTransform => {
                self.cancel_transform();
                Ok(())
            }
            Command::AddLayer => self.insert_above_active(Node::Layer(Layer::new(&self.next_layer_name()))),
            Command::AddGroup => self.insert_above_active(Node::Group(Group::new(&self.next_group_name()))),
            Command::DeleteLayer { id } => self.delete(&id),
            Command::DuplicateLayer { id } => self.duplicate(&id),
            Command::MoveLayer { id, parent, index } => self.move_layer(&id, parent, index),
            Command::SetActiveLayer { id } => {
                self.doc.find(&id).ok_or_else(|| EngineError::NoSuchLayer(id.clone()))?;
                self.active = id;
                self.events.push(Event::ActiveLayerChanged);
                self.sync_playhead_to_active();
                Ok(())
            }
            Command::SetAnimation { settings } => {
                self.set_anim(*settings);
                Ok(())
            }
            Command::SetAnimSlot { slot } => {
                self.set_anim_slot(slot);
                Ok(())
            }
            Command::SetAnimPlaying { playing } => {
                self.anim_playing = playing;
                self.mark_all_dirty();
                Ok(())
            }
            Command::AddFrame => self.add_frame(),
            Command::SetFrameHold { id, hold } => {
                self.set_frame_meta(&id, "holdFrames", (hold != 1).then(|| serde_json::json!(hold.clamp(1, 99))))
            }
            Command::SetFramesDuration { ids, hold } => self.set_frames_duration(&ids, hold as usize),
            Command::SplitFrames { ids, duration } => self.split_frames(&ids, duration as usize),
            Command::AddInbetweens { ids } => self.add_inbetweens(&ids),
            Command::DuplicateFrames { ids } => self.duplicate_frames(&ids),
            Command::DeleteFrames { ids } => self.delete_frames(&ids),
            Command::ConvertToTracks => self.convert_to_tracks(),
            Command::MoveSheet { id, column } => self.move_sheet(&id, column),
            Command::AddSheet { track, column } => self.add_sheet(&track, column),
            Command::AddTrack => self.add_track(),
            Command::StartTracks => self.start_tracks(),
            Command::DeleteTrack { id } => self.delete_track(&id),
            Command::MoveTrack { id, delta } => self.move_track(&id, delta),
            Command::SetFrameRole { id, role } => self.set_frame_meta(&id, "animRole", role.map(serde_json::Value::String)),
            Command::SetLayerProps { id, props } => self.set_props(&id, props),
            Command::MergeDown { id } => self.merge_down(&id),
            Command::GroupLayer { id } => self.group_node(&id),
            Command::GroupLayers { ids } => self.group_nodes(&ids),
            Command::MergeLayers { ids } => self.merge_layers(&ids),
            Command::Batch { commands } => self.batch(commands),
            Command::ImportVectorLayer { name, specs, tree } => self.import_vector_layer(name, specs, tree),
            Command::CreateOutlines { id, indices } => self.create_outlines(&id, indices).map(|_| ()),
            Command::Ungroup { id } => self.ungroup(&id),
            Command::MergeVisible => self.merge_visible(),
            Command::FlattenImage => self.flatten_image(),
            Command::InvertMask { id } => self.invert_mask(&id),
            Command::AddRevealMask => self.add_mask_from(false),
            Command::BakeStyles { id } => self.bake_styles(&id),
            Command::FillLayerSolid { id, rgba } => self.fill_layer_solid(&id, rgba),
            Command::ApplyGlobalLight { angle, altitude } => self.apply_global_light(angle, altitude),
            Command::ClearLayer { id } => self.clear_layer(&id),
            Command::BevelFromAlpha { id, depth, softness } => {
                let o = onepaint_brush::height::BevelOptions { depth, softness, ..Default::default() };
                self.bevel_from_alpha(&id, o).map(|_| ())
            }
            Command::ClearBevel { id } => self.clear_height(&id).map(|_| ()),
            Command::DryWet => {
                self.dry_wet();
                Ok(())
            }
            Command::SetPaper { paper } => {
                self.set_paper(paper);
                Ok(())
            }
            Command::SetPigmentModel { model } => {
                self.set_pigment_model(model);
                Ok(())
            }
            Command::SetDipInk { ink } => {
                self.dip_ink = ink.map(onepaint_brush::dip_ink::DipInk::coerced);
                Ok(())
            }
            Command::SetConnectorLabel { id, connector, text, size } => self.set_connector_label(&id, &connector, &text, size),
            Command::ToneFill { x, y, tolerance, grow, gap } => self.tone_fill(x, y, tolerance, grow.min(8), gap),
            Command::SetWetTilt { x, y } => {
                self.set_wet_tilt(x, y);
                Ok(())
            }
            Command::SetTool { tool } => {
                self.tool = tool;
                Ok(())
            }
            Command::SetSymmetry { symmetry } => {
                self.guides.symmetry = symmetry;
                self.guides = std::mem::take(&mut self.guides).sanitized();
                Ok(())
            }
            Command::SetGuides { guides } => {
                self.guides = guides.sanitized();
                Ok(())
            }
            Command::EditGuideLines { lines } => {
                if self.guide_edit_before.is_none() {
                    self.guide_edit_before = Some(self.guides.lines.clone());
                }
                self.guides.lines = lines;
                self.guides = std::mem::take(&mut self.guides).sanitized();
                Ok(())
            }
            Command::SaveSelection { name } => self.save_selection(name),
            Command::CreatePathLayer { spec } => self.create_path_layer(*spec),
            Command::AddPathObject { id, spec } => self.add_path_object(&id, *spec),
            Command::UpdatePathObject { id, index, spec } => self.update_path_object(&id, index, spec.map(|s| *s)),
            Command::RasterizePath { id } => self.rasterize_path(&id),
            Command::CreateVectorLayer { name } => self.create_vector_layer(name),
            Command::SetPathObjects { id, specs, tree, live } => self.set_path_objects(&id, specs, tree, live),
            Command::SetArtboards { artboards } => {
                self.set_artboards(artboards);
                Ok(())
            }
            Command::SetSymbolLibrary { symbols } => {
                self.set_symbol_library(symbols);
                Ok(())
            }
            Command::TraceToLayer { source, specs } => self.trace_to_layer(&source, specs),
            Command::SetGlobalSwatches { swatches } => {
                self.set_global_swatches(swatches);
                Ok(())
            }
            Command::SelectFromPath { mode } => self.select_from_path(mode),
            Command::FillPath => self.fill_path(),
            Command::SetSmartFilters { id, filters } => self.set_smart_filters(&id, filters),
            Command::AddSmartFilter { id, kind, params } => self.add_smart_filter(&id, &kind, params),
            Command::BakeSmartFilters { id } => self.bake_smart_filters(&id),
            Command::FillShape { points, opacity, erase, antialias } => {
                self.fill_shape(&points, opacity.clamp(0.0, 1.0), erase, antialias);
                Ok(())
            }
            Command::BeginDistort => {
                self.begin_warp(false);
                Ok(())
            }
            Command::BeginWarp => {
                self.begin_warp(true);
                Ok(())
            }
            Command::SetWarp { warp } => {
                self.set_warp(warp);
                Ok(())
            }
            Command::SealHistory => {
                self.history_sealed = true;
                Ok(())
            }
            Command::StrokePath { tool, simulate_pressure } => self.stroke_path(tool, simulate_pressure),
            Command::MaskFromPath => self.mask_from_path(),
            Command::DeleteSavedSelection { id } => {
                self.delete_saved_selection(&id);
                Ok(())
            }
            Command::LoadSelection { id, mode } => {
                self.load_selection(&id, mode);
                Ok(())
            }
            Command::CommitGuideLines => {
                if let Some(before) = self.guide_edit_before.take()
                    && before != self.guides.lines
                {
                    let bytes = 64 * (before.len() + self.guides.lines.len()) + 64;
                    self.record(Change::GuideLines { before, after: self.guides.lines.clone() }, bytes);
                    self.history_changed();
                }
                Ok(())
            }
            Command::SetSmudgeStrength { strength } => {
                self.paint.smudge_strength = strength.clamp(0.0, 1.0);
                Ok(())
            }
            Command::SetMixer { mixer } => {
                let c = |v: f64| v.clamp(0.0, 1.0);
                self.paint.mixer = MixerSettings { wet: c(mixer.wet), load: c(mixer.load), mix: c(mixer.mix), keep: mixer.keep };
                if !mixer.keep {
                    self.mixer_held = None;
                }
                Ok(())
            }
            Command::CleanMixer => {
                self.clean_mixer();
                Ok(())
            }
            Command::LoadMixerPatch { x, y, size } => self.load_mixer_patch(x, y, size),
            Command::ClearMixerPatch => {
                self.mixer_patch = None;
                Ok(())
            }
            Command::SetLiquify { mode, strength } => {
                self.paint.liquify_mode = mode;
                self.paint.liquify_strength = strength.clamp(0.0, 1.0);
                Ok(())
            }
            // Any brush works as an eraser: on the Eraser it stays one
            // (happypaint's brush library); an eraser preset picks the Eraser.
            Command::SetBrush { preset_id } => {
                let p = onepaint_brush::preset(&preset_id).ok_or(EngineError::UnknownPreset(preset_id))?;
                if p.is_eraser() || self.tool == Tool::Eraser {
                    self.eraser = p;
                    self.tool = Tool::Eraser;
                } else {
                    self.brush = p;
                    self.tool = Tool::Brush;
                }
                Ok(())
            }
            Command::SetBrushPreset { preset } => {
                if preset.is_eraser() {
                    self.eraser = *preset;
                    self.tool = Tool::Eraser;
                } else {
                    self.brush = *preset;
                    self.tool = Tool::Brush;
                }
                Ok(())
            }
            Command::SetCurrentBrush { preset } => {
                *self.current_brush_mut() = *preset;
                Ok(())
            }
            Command::SetBrushSize { size } => {
                let max = self.prefs.max_brush_size;
                self.current_brush_mut().size = size.clamp(1.0, max);
                Ok(())
            }
            Command::SetBrushOpacity { opacity } => {
                self.current_brush_mut().opacity = opacity.clamp(0.01, 1.0);
                Ok(())
            }
            Command::SetBrushFlow { flow } => {
                self.current_brush_mut().flow = flow.clamp(0.01, 1.0);
                Ok(())
            }
            Command::SetColor { rgba } => {
                // A new colour drops a loaded patch (paint-canvas.tsx:2559).
                if rgba.to_hex() != self.color.to_hex() {
                    self.mixer_patch = None;
                }
                self.color = rgba;
                Ok(())
            }
            Command::Undo => {
                self.undo();
                Ok(())
            }
            Command::Redo => {
                self.redo();
                Ok(())
            }
            other => self.execute_selection(other),
        }
    }

    /// Where a layer-panel drop lands (happypaint `layer-panel.tsx:285-407`):
    /// `frac` is the pointer's position within the target row (0 = top).
    /// Returns `(parent, index)` for [`Command::MoveLayer`] (index after removal),
    /// or `None` for an invalid drop.
    pub fn resolve_drop(&self, dragged: &str, target: &str, frac: f32) -> Option<(Option<NodeId>, usize)> {
        if dragged == target && !self.doc.find(target)?.is_group() {
            return None;
        }
        if dragged == target || self.is_descendant(target, dragged) {
            return None;
        }
        let t = self.doc.find(target)?;
        let parent = self.doc.parent_of(target)?;
        let idx = *self.doc.path_of(target)?.last()?;
        let (parent, mut index) = match t {
            Node::Group(g) if frac >= 0.34 => (Some(target.to_string()), g.children.len()),
            Node::Group(_) => (parent, idx + 1),
            _ if frac < 0.5 => (parent, idx + 1),
            _ => (parent, idx),
        };
        // MoveLayer removes first: indices above the dragged layer shift down.
        if self.doc.parent_of(dragged)? == parent {
            let di = *self.doc.path_of(dragged)?.last()?;
            if di < index {
                index -= 1;
            }
        }
        Some((parent, index))
    }

    /// The layer colour labels happypaint offers (`engine/layer.ts:43`).
    pub const COLOR_LABELS: [&'static str; 7] = ["red", "orange", "yellow", "green", "blue", "violet", "gray"];

    pub fn color_label(&self, id: &str) -> Option<String> {
        let extra = match self.doc.find(id)? {
            Node::Layer(l) => &l.extra,
            Node::Group(g) => &g.extra,
        };
        extra.get("colorLabel")?.as_str().map(str::to_string)
    }

    fn set_color_label(&mut self, id: &str, label: Option<String>) -> Result<(), EngineError> {
        self.doc.find(id).ok_or_else(|| EngineError::NoSuchLayer(id.into()))?;
        if label.as_deref().is_some_and(|l| !Self::COLOR_LABELS.contains(&l)) {
            return Err(EngineError::NoSuchLayer(format!("label {}", label.unwrap_or_default())));
        }
        self.tree_edit(None, |s| {
            let extra = match s.doc.find_mut(id) {
                Some(Node::Layer(l)) => &mut l.extra,
                Some(Node::Group(g)) => &mut g.extra,
                None => return Ok(()),
            };
            match label {
                Some(l) => extra.insert("colorLabel".into(), serde_json::Value::String(l)),
                None => extra.remove("colorLabel"),
            };
            Ok(())
        })
    }

    fn next_layer_name(&self) -> String {
        let n = self
            .doc
            .layer_ids()
            .iter()
            .filter_map(|id| self.doc.find(id)?.name().strip_prefix("Layer ")?.parse::<usize>().ok())
            .max()
            .unwrap_or(0);
        format!("Layer {}", n.max(self.doc.layer_ids().len().saturating_sub(1)) + 1)
    }

    fn next_group_name(&self) -> String {
        fn count(nodes: &[Node]) -> usize {
            nodes.iter().map(|n| if let Node::Group(g) = n { 1 + count(&g.children) } else { 0 }).sum()
        }
        format!("Group {}", count(&self.doc.root) + 1)
    }

    /// Run a tree edit as one undo step (whole-tree snapshot: tiles are shared, so it's cheap).
    fn tree_edit(&mut self, key: Option<String>, f: impl FnOnce(&mut Self) -> Result<(), EngineError>) -> Result<(), EngineError> {
        self.tree_step(key, f)?;
        self.mark_all_dirty();
        Ok(())
    }

    /// [`Self::tree_edit`] for an edit that changes nothing on screen but the
    /// tree: only the tiles it can touch are redrawn.
    fn tree_edit_local(&mut self, key: Option<String>, f: impl FnOnce(&mut Self) -> Result<(), EngineError>) -> Result<(), EngineError> {
        let shown = self.doc.root.clone();
        self.tree_step(key, f)?;
        self.mark_tree_dirty(&shown);
        Ok(())
    }

    /// Redraw what differs between the tree on screen, `shown`, and the
    /// document's. Animation views and floating paint aren't in the tree:
    /// with one, everything is redrawn.
    fn mark_tree_dirty(&mut self, shown: &[Node]) {
        let floating =
            self.anim.enabled || self.is_stroking() || self.transform.is_some() || self.overlay().is_some() || self.wet.is_some();
        match damage::between(shown, &self.doc.root).filter(|_| !floating) {
            Some(tiles) => {
                let page: BTreeSet<_> = self.doc.bounds().tiles().collect();
                self.dirty.extend(tiles.intersection(&page));
                self.events.push(Event::NeedsRender);
            }
            None => self.mark_all_dirty(),
        }
    }

    fn tree_step(&mut self, key: Option<String>, f: impl FnOnce(&mut Self) -> Result<(), EngineError>) -> Result<(), EngineError> {
        let before = self.doc.root.clone();
        let active_before = self.active.clone();
        f(self)?;
        let after = self.doc.root.clone();
        let active_after = self.active.clone();
        let sealed = std::mem::take(&mut self.history_sealed);
        let coalesced = !sealed && key.is_some() && matches!(self.history.top_mut(), Some(Change::Tree { key: k, .. }) if *k == key) && {
            if let Some(Change::Tree { after: a, active_after: aa, .. }) = self.history.top_mut() {
                *a = after.clone();
                *aa = active_after.clone();
            }
            true
        };
        if !coalesced {
            self.record(Change::Tree { before, after, active_before, active_after, key }, 1024);
        }
        self.doc.touch();
        self.events.push(Event::LayersChanged);
        self.events.push(Event::ActiveLayerChanged);
        self.history_changed();
        Ok(())
    }

    fn insert_above_active(&mut self, node: Node) -> Result<(), EngineError> {
        let id = node.id().to_string();
        self.tree_edit_local(None, |s| {
            let (parent, index) = match s.doc.path_of(&s.active) {
                Some(p) => (s.doc.parent_of(&s.active).flatten(), p.last().map_or(0, |i| i + 1)),
                None => (None, s.doc.root.len()),
            };
            s.doc.insert(parent.as_deref(), index, node);
            s.active = id;
            Ok(())
        })
    }

    fn delete(&mut self, id: &str) -> Result<(), EngineError> {
        self.doc.find(id).ok_or_else(|| EngineError::NoSuchLayer(id.into()))?;
        let remaining = self.doc.layer_ids().into_iter().filter(|l| l != id && !self.is_descendant(l, id)).count();
        if remaining == 0 {
            return Err(EngineError::LastLayer);
        }
        self.tree_edit_local(None, |s| {
            let (node, parent, idx) = s.doc.remove(id).ok_or_else(|| EngineError::NoSuchLayer(id.into()))?;
            // A deleted panel takes its border with it (happypaint v0.252.6).
            if node.as_group().and_then(onepaint_panel::panel_of).is_some() {
                s.rebuild_panel_borders();
            }
            if s.doc.find(&s.active).is_none() {
                let siblings = s.doc.children(parent.as_deref()).cloned().unwrap_or_default();
                s.active = match siblings.get(idx.saturating_sub(1)).or_else(|| siblings.get(idx)) {
                    Some(n) => n.id().to_string(),
                    None => parent.clone().or_else(|| s.doc.layer_ids().last().cloned()).unwrap_or_default(),
                };
            }
            Ok(())
        })
    }

    fn is_descendant(&self, id: &str, ancestor: &str) -> bool {
        match (self.doc.path_of(id), self.doc.path_of(ancestor)) {
            (Some(p), Some(a)) => p.len() > a.len() && p.starts_with(&a),
            _ => false,
        }
    }

    fn duplicate(&mut self, id: &str) -> Result<(), EngineError> {
        let mut node = self.doc.find(id).ok_or_else(|| EngineError::NoSuchLayer(id.into()))?.clone();
        node.reassign_ids();
        let name = format!("{} copy", node.name());
        node.set_name(name);
        let new_id = node.id().to_string();
        self.tree_edit_local(None, |s| {
            let parent = s.doc.parent_of(id).flatten();
            let idx = s.doc.path_of(id).and_then(|p| p.last().copied()).unwrap_or(0);
            s.doc.insert(parent.as_deref(), idx + 1, node);
            s.active = new_id;
            Ok(())
        })
    }

    fn move_layer(&mut self, id: &str, parent: Option<NodeId>, index: usize) -> Result<(), EngineError> {
        self.doc.find(id).ok_or_else(|| EngineError::NoSuchLayer(id.into()))?;
        if let Some(p) = &parent {
            let g = self.doc.find(p).ok_or_else(|| EngineError::NoSuchLayer(p.clone()))?;
            if !g.is_group() || p == id || self.is_descendant(p, id) {
                return Err(EngineError::InvalidMove);
            }
        }
        self.tree_edit_local(None, |s| {
            let (node, _, _) = s.doc.remove(id).ok_or(EngineError::InvalidMove)?;
            s.doc.insert(parent.as_deref(), index, node);
            Ok(())
        })
    }

    fn set_props(&mut self, id: &str, p: LayerProps) -> Result<(), EngineError> {
        self.doc.find(id).ok_or_else(|| EngineError::NoSuchLayer(id.into()))?;
        let key = Some(format!("{id}:{}", p.key()));
        self.tree_edit_local(key, |s| {
            let Some(n) = s.doc.find_mut(id) else {
                return Ok(());
            };
            if let Some(v) = p.name {
                n.set_name(v);
            }
            if let Some(v) = p.visible {
                n.set_visible(v);
            }
            if let Some(v) = p.opacity {
                n.set_opacity(v);
            }
            if let Some(v) = p.blend_mode {
                n.set_blend_mode(v);
            }
            let styles = p.styles.map(|v| v.and_then(|j| onepaint_doc::styles::LayerStyles::from_json(&j)));
            match n {
                Node::Layer(l) => {
                    if let Some(v) = p.clipped {
                        l.clipped = v;
                    }
                    if let Some(v) = p.alpha_lock {
                        l.alpha_lock = v;
                    }
                    if let Some(v) = p.locked {
                        l.locked = v;
                    }
                    if let Some(v) = p.knockout {
                        l.set_knockout(v);
                    }
                    if let Some(v) = p.mask_density {
                        l.set_mask_density(v);
                    }
                    if let Some(v) = p.mask_feather {
                        l.set_mask_feather(v);
                    }
                    if let Some(v) = p.blend_if {
                        l.set_blend_if(v);
                    }
                    if let Some(v) = p.vector_mask {
                        l.set_vector_mask(v);
                    }
                    // Adjustment and fill layers take no styles (happypaint `canStyle`).
                    if let Some(v) = styles.filter(|_| l.adjustment.is_none()) {
                        l.set_styles(v);
                    }
                }
                Node::Group(g) => {
                    if let Some(v) = p.collapsed {
                        g.collapsed = v;
                    }
                    if let Some(v) = styles {
                        g.set_styles(v);
                    }
                }
            }
            Ok(())
        })
    }

    /// Bake a layer into the paint layer directly below it (keeps the lower layer's props).
    fn merge_down(&mut self, id: &str) -> Result<(), EngineError> {
        let path = self.doc.path_of(id).ok_or_else(|| EngineError::NoSuchLayer(id.into()))?;
        let idx = *path.last().ok_or(EngineError::NothingBelow)?;
        if idx == 0 {
            return Err(EngineError::NothingBelow);
        }
        let mut below_path = path.clone();
        *below_path.last_mut().ok_or(EngineError::NothingBelow)? = idx - 1;
        let below = self.doc.node_at(&below_path).and_then(Node::as_layer).ok_or(EngineError::NothingBelow)?.clone();
        let upper = self.doc.node_at(&path).cloned().ok_or(EngineError::NothingBelow)?;
        // Nothing merges into an adjustment layer: it has no pixels (PE:7614).
        if below.adjustment.is_some() {
            return Err(EngineError::NothingBelow);
        }
        // A panel's border is derived from its frame: art merged into it
        // would go at the next redraw.
        if onepaint_panel::is_border(&below) || upper.as_layer().is_some_and(onepaint_panel::is_border) {
            return Err(EngineError::Invalid("a panel's border can't be merged".into()));
        }
        // Two plain vector layers merge as shapes (happypaint v0.255.2).
        if let Node::Layer(u) = &upper
            && merge_ops::can_merge_as_vectors(u, &below)
        {
            return self.merge_vector_layers(&u.clone(), &below);
        }
        // The upper layer goes onto the lower one's raw pixels: its opacity,
        // blend mode and mask stay on the layer, not baked (PE:7665).
        let mut base = below.clone();
        base.opacity = 1.0;
        base.blend_mode = BlendMode::Normal;
        base.clipped = false;
        base.mask = None;
        let mut upper = upper;
        if let Node::Layer(l) = &mut upper {
            l.clipped = false;
        }
        // Relief stays a height field: merge the paint unlit, then add the
        // upper layer's relief onto the lower one's when it shows (PE:7062).
        let height = match &upper {
            Node::Layer(l) if l.visible && l.opacity > 0.0 => {
                let mut h = below.height.clone().unwrap_or_default();
                if let Some(up) = &l.height {
                    onepaint_brush::height::add_into(&mut h, up);
                }
                (h.tile_count() > 0).then_some(h)
            }
            _ => below.height.clone(),
        };
        fn unlit(n: &mut Node) {
            match n {
                Node::Layer(l) => l.height = None,
                Node::Group(g) => g.children.iter_mut().for_each(unlit),
            }
        }
        base.height = None;
        unlit(&mut upper);
        // In the document's depth, so 8-bit documents merge in gamma space.
        let mut tmp = Document::new_in(self.doc.width, self.doc.height, None, self.doc.depth);
        tmp.set_pigment_model(self.doc.pigment_model());
        tmp.root = vec![Node::Layer(base), upper];
        let mut keys: BTreeSet<(i32, i32)> = below.pixels.tile_keys().into_iter().collect();
        fn collect(n: &Node, out: &mut BTreeSet<(i32, i32)>) {
            match n {
                Node::Layer(l) => out.extend(l.pixels.tile_keys()),
                Node::Group(g) => g.children.iter().for_each(|c| collect(c, out)),
            }
        }
        collect(&tmp.root[1], &mut keys);
        // Both layers' styles bake in (spec 56), as far as their effects reach.
        let reach = |n: &Node| match n {
            Node::Layer(l) => l.styles().filter(|s| s.is_active()).map_or(0, |s| s.reach() + 1),
            Node::Group(g) => g.styles().filter(|s| s.is_active()).map_or(0, |s| s.reach() + 1),
        };
        let reach = reach(&tmp.root[0]).max(reach(&tmp.root[1]));
        let keys = styles_ops::grown_keys(keys, reach, self.doc.bounds());
        let merged = onepaint_compose::composite_tiles(&tmp, &keys, None);
        let below_id = below.id.clone();
        self.tree_edit(None, |s| {
            if let Some(l) = s.doc.layer_mut(&below_id) {
                for ((tx, ty), t) in merged {
                    l.pixels.set_tile(tx, ty, (!t.is_empty()).then(|| Arc::new(t)));
                }
                l.height = height;
                l.set_styles(None);
                // The result is pixels: leftover shapes or text would redraw
                // the layer without the merged art at their next edit.
                for k in ["paths", "vectorTree", "texts", "text"] {
                    l.extra.remove(k);
                }
            }
            s.doc.remove(id);
            s.active = below_id;
            Ok(())
        })
    }

    fn clear_layer(&mut self, id: &str) -> Result<(), EngineError> {
        let l = self.doc.layer(id).ok_or_else(|| EngineError::NoSuchLayer(id.into()))?;
        let tiles: Vec<TileChange> = l.pixels.tiles().map(|(k, t)| (k, Some(t.clone()), None)).collect();
        let bytes = tiles.iter().map(|(_, b, _)| tile_bytes(b)).sum();
        // Clearing paint clears its relief too (PE clearLayer).
        let relief = self.height_begin(id);
        if let Some(l) = self.doc.layer_mut(id) {
            l.pixels.clear();
            l.height = None;
        }
        let relief = relief.and_then(|h| self.height_end(h));
        self.push_with_height(Some((Change::Tiles { layer: id.to_string(), plane: Plane::Pixels, tiles }, bytes)), relief);
        self.mark_all_dirty();
        Ok(())
    }

    fn apply(&mut self, undo: bool, entries: Vec<ChangeRef>) {
        for c in entries {
            match c {
                ChangeRef::Tiles { layer, plane, tiles } => {
                    if let Some(l) = self.doc.layer_mut(&layer) {
                        for (k, before, after) in &tiles {
                            let t = if undo { before.clone() } else { after.clone() };
                            match plane {
                                Plane::Mask => {
                                    if let Some(m) = l.mask.as_mut() {
                                        m.set_tile(k.0, k.1, t);
                                    }
                                }
                                Plane::Pixels => l.pixels.set_tile(k.0, k.1, t),
                                Plane::Height => l.height.get_or_insert_default().set_tile(k.0, k.1, t),
                            }
                        }
                        if l.height.as_ref().is_some_and(|h| h.tile_count() == 0) {
                            l.height = None;
                        }
                    }
                    for (k, _, _) in tiles {
                        self.mark_dirty(Rect::from_tile(k.0, k.1));
                    }
                }
                ChangeRef::Tree { root, active } => {
                    let shown = std::mem::replace(&mut self.doc.root, root);
                    self.active = active;
                    self.events.push(Event::LayersChanged);
                    self.events.push(Event::ActiveLayerChanged);
                    self.mark_tree_dirty(&shown);
                }
                ChangeRef::Selection(m) => self.set_selection_raw(m),
                ChangeRef::Document(d) => self.apply_shape(*d),
                ChangeRef::GuideLines(lines) => self.guides.lines = lines,
                ChangeRef::SavedSelections(list) => {
                    self.saved = list;
                    self.events.push(Event::SavedSelectionsChanged);
                }
                ChangeRef::DocKey(key, value) => self.put_doc_key(&key, value),
            }
        }
        self.history_changed();
    }

    fn snapshot(c: &Change, undo: bool) -> ChangeRef {
        match c {
            Change::Tiles { layer, plane, tiles } => ChangeRef::Tiles { layer: layer.clone(), plane: *plane, tiles: tiles.clone() },
            Change::Tree { before, after, active_before, active_after, .. } => ChangeRef::Tree {
                root: if undo { before.clone() } else { after.clone() },
                active: if undo { active_before.clone() } else { active_after.clone() },
            },
            Change::Selection { before, after } => ChangeRef::Selection(if undo { before.clone() } else { after.clone() }),
            Change::Document { before, after } => ChangeRef::Document(Box::new(if undo { (**before).clone() } else { (**after).clone() })),
            Change::GuideLines { before, after } => ChangeRef::GuideLines(if undo { before.clone() } else { after.clone() }),
            Change::SavedSelections { before, after } => ChangeRef::SavedSelections(if undo { before.clone() } else { after.clone() }),
            Change::DocKey { key, before, after } => ChangeRef::DocKey(key.clone(), if undo { before.clone() } else { after.clone() }),
        }
    }

    pub fn undo(&mut self) {
        self.stroke_cancel();
        let Some(es) = self.history.undo() else {
            return;
        };
        let refs: Vec<_> = es.into_iter().map(|c| Self::snapshot(c, true)).collect();
        self.apply(true, refs);
    }

    /// Changes whenever an edit, Undo or Redo may have changed the pixels:
    /// steps pushed so far and steps applied now (the Navigator redraws on
    /// a change).
    pub fn edit_marker(&self) -> (u64, usize) {
        (self.history.pushed(), self.history.undo_len())
    }

    /// Undo History (happypaint v0.217.0): the kept steps by name, oldest
    /// first; the first `.0.len()` are applied, the rest (`.1`) can be redone.
    pub fn history_labels(&self) -> (Vec<&str>, Vec<&str>) {
        self.history.labels()
    }

    /// Go to the state after `step` kept steps (0 is Start, before them all).
    /// Each step passed is an ordinary Undo or Redo, so Ctrl+Z and Ctrl+Y
    /// walk the same list.
    pub fn go_to_history_step(&mut self, step: usize) -> Result<(), EngineError> {
        loop {
            let (done, todo) = self.history.labels();
            let (done, todo) = (done.len(), todo.len());
            if step < done {
                self.execute(Command::Undo)?;
            } else if step > done && todo > 0 {
                self.execute(Command::Redo)?;
            } else {
                return Ok(());
            }
            if self.history.labels().0.len() == done {
                return Ok(()); // nothing moved (a filter panel stepped instead)
            }
        }
    }

    pub fn redo(&mut self) {
        self.stroke_cancel();
        let Some(es) = self.history.redo() else {
            return;
        };
        let refs: Vec<_> = es.into_iter().map(|c| Self::snapshot(c, false)).collect();
        self.apply(false, refs);
    }
}

enum ChangeRef {
    Tiles { layer: NodeId, plane: Plane, tiles: Vec<TileChange> },
    Tree { root: Vec<Node>, active: NodeId },
    Selection(Option<Arc<onepaint_selection::Mask>>),
    Document(Box<canvas_ops::DocShape>),
    GuideLines(Vec<guides::GuideLine>),
    SavedSelections(Vec<SavedSelection>),
    DocKey(String, Option<serde_json::Value>),
}

/// The paper tooth a stroke's dabs bite: bare paper only; paint and relief
/// already on the layer fill it.
fn paper_tooth<'a>(doc: &'a Document, st: &ActiveStroke) -> Option<onepaint_brush::paper::PaperTooth<'a>> {
    st.paper.as_ref().and_then(|(p, response)| {
        let layer = doc.layer(&st.layer);
        onepaint_brush::paper::PaperTooth::new(p, doc.dpi, *response, layer.map(|l| &l.pixels), layer.and_then(|l| l.height.as_ref()))
    })
}
