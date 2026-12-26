//! Brush settings (happypaint `engine/brush/brush-presets.ts:11-246`) and the
//! full happypaint preset library (`assets/presets.json`, exported verbatim).

use onepaint_stroke::{Binding, Combine};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StabilizerSettings {
    pub enabled: bool,
    pub strength: f64,
    /// The zoom the stroke was drawn at, stamped at stroke start and never
    /// stored in presets: the string is measured on screen, so it is divided
    /// into doc px by the zoom (happypaint v0.204.17).
    #[serde(rename = "viewScale", default, skip_serializing_if = "Option::is_none")]
    pub view_scale: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Taper {
    pub entry: f64,
    pub exit: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Grain {
    pub id: String,
    #[serde(default = "default_grain_scale")]
    pub scale: f64,
    #[serde(default)]
    pub strength: f64,
    #[serde(default, rename = "move", skip_serializing_if = "Option::is_none")]
    pub moves: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub random: Option<f64>,
    /// How much of a dab still reaches the grain's valleys, 0..1, so how many
    /// passes fill the tooth (happypaint v0.253.9). Absent = the 0.12 floor
    /// every grain had before, so saved brushes keep their look.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<f64>,
}

/// The grain floor of a brush that sets no `fill` (`GRAIN_FILL_DEFAULT`).
pub const GRAIN_FILL_DEFAULT: f64 = 0.12;

impl Grain {
    /// `fill`, clamped to 0..1, or [`GRAIN_FILL_DEFAULT`].
    pub fn fill_or_default(&self) -> f64 {
        self.fill.filter(|f| f.is_finite()).map_or(GRAIN_FILL_DEFAULT, |f| f.clamp(0.0, 1.0))
    }
}

fn default_grain_scale() -> f64 {
    100.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Airbrush {
    pub rate: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RotationDynamics {
    #[serde(default)]
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jitter: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ColorDynamics {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hue: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sat: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub val: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressure_darken: Option<f64>,
    /// Hue drift across the stroke, a fraction of the wheel (−1..1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hue_shift: Option<f64>,
    /// What drives the hue shift and the two-colour load: `fade` (default) or `pressure`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hue_shift_source: Option<String>,
    /// Two-colour load: the paint fades toward this sRGB colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_color: Option<[f64; 3]>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Dynamics {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub size: Vec<Binding>,
    #[serde(default)]
    pub size_combine: Combine,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flow: Vec<Binding>,
    #[serde(default)]
    pub flow_combine: Combine,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hardness: Vec<Binding>,
    #[serde(default)]
    pub hardness_combine: Combine,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ratio: Vec<Binding>,
    #[serde(default)]
    pub ratio_combine: Combine,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spin: Vec<Binding>,
    #[serde(default)]
    pub spin_combine: Combine,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<RotationDynamics>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scatter: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorDynamics>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrushPreset {
    pub id: String,
    pub name: String,
    pub category: String,
    /// Diameter in document px at full pressure.
    pub size: f64,
    /// Gap as a fraction of the dab diameter.
    pub spacing: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing_jitter: Option<f64>,
    pub hardness: f64,
    /// Per-dab alpha.
    pub flow: f64,
    /// Stroke-level cap applied when the stroke is flattened.
    pub opacity: f64,
    pub size_pressure: f64,
    pub flow_pressure: f64,
    #[serde(default)]
    pub speed_size: f64,
    #[serde(default)]
    pub speed_flow: f64,
    pub smoothing: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stabilizer: Option<StabilizerSettings>,
    pub wash: bool,
    pub tilt_strength: f64,
    pub pressure_curve: f64,
    pub tip_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip_roundness: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamics: Option<Dynamics>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opaque_linearize: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taper: Option<Taper>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper_response: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grain: Option<Grain>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub airbrush: Option<Airbrush>,
    /// Fields onepaint does not use yet (wet media, mask tips, …).
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl BrushPreset {
    pub fn is_eraser(&self) -> bool {
        self.category == "Eraser"
    }
}

#[derive(Deserialize)]
struct Library {
    categories: Vec<String>,
    presets: Vec<BrushPreset>,
}

const LIBRARY_JSON: &str = include_str!("../assets/presets.json");

fn library() -> &'static Library {
    static L: std::sync::OnceLock<Library> = std::sync::OnceLock::new();
    L.get_or_init(|| serde_json::from_str(LIBRARY_JSON).unwrap_or(Library { categories: Vec::new(), presets: Vec::new() }))
}

/// The built-in presets, borrowed.
pub(crate) fn builtin() -> &'static [BrushPreset] {
    &library().presets
}

/// Every built-in happypaint preset (124), in happypaint's order.
/// Imported presets are in `user_presets()`.
pub fn presets() -> Vec<BrushPreset> {
    library().presets.clone()
}

/// Category names in display order.
pub fn categories() -> Vec<String> {
    library().categories.clone()
}

impl BrushPreset {
    /// The mode the stroke composites onto its layer with (`blendMode`, default normal).
    pub fn blend_mode(&self) -> onepaint_doc::BlendMode {
        self.extra.get("blendMode").and_then(|v| v.as_str()).map(onepaint_doc::BlendMode::parse).unwrap_or_default()
    }
}

/// Wet media (`wet`, `brush-presets.ts:153-196`): a brush with `wetness > 0`
/// paints through the mixer path, picking up and dragging canvas paint.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WetMedia {
    pub wetness: f64,
    /// Paint in the reservoir ("Pigment" for body paint).
    pub load: f64,
    /// 0 = all reservoir paint, 1 = all canvas pickup.
    pub mix: f64,
    /// Kubelka–Munk mixing.
    pub pigment: bool,
    /// The brush tip shapes each wet dab (else the classic soft disc).
    pub tip: bool,
    /// Levels relief instead of building it (blender).
    pub blend: f64,
    /// Dab spacing as a fraction of the size, each dab scaled to its share of
    /// a classic 0.25 one (watercolours, v0.256.3); absent = 0.25.
    pub dab_spacing: Option<f64>,
}

impl Default for WetMedia {
    fn default() -> Self {
        Self { wetness: 0.0, load: 1.0, mix: 0.5, pigment: false, tip: false, blend: 0.0, dab_spacing: None }
    }
}

/// Side-of-lead shading: how a leaned-over pencil widens and lightens
/// (`tiltShade`, happypaint v0.255.6).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TiltShade {
    /// The tilt (0 upright … 1 flat) it starts at.
    pub from: f64,
    /// Size and flow multipliers with the pen flat.
    pub size: f64,
    pub flow: f64,
}

impl TiltShade {
    /// The size and flow multipliers at `tilt`: 1 up to `from`, then a
    /// smoothstep to the flat ones.
    pub fn factors(&self, tilt: f64) -> (f64, f64) {
        if tilt <= self.from {
            return (1.0, 1.0);
        }
        let u = ((tilt - self.from) / (1.0 - self.from).max(1e-6)).min(1.0);
        let k = u * u * (3.0 - 2.0 * u);
        (1.0 + (self.size - 1.0) * k, 1.0 + (self.flow - 1.0) * k)
    }
}

impl BrushPreset {
    /// The tilt shading, clamped to sane values: it can come from a brush file.
    pub fn tilt_shade(&self) -> Option<TiltShade> {
        let v = self.extra.get("tiltShade")?;
        let n = |k: &str| v.get(k)?.as_f64().filter(|n| n.is_finite());
        Some(TiltShade { from: n("from")?.clamp(0.0, 0.95), size: n("size")?.clamp(1.0, 6.0), flow: n("flow")?.clamp(0.05, 1.0) })
    }

    /// The wet settings, when the brush paints wet (`wetness > 0`).
    pub fn wet(&self) -> Option<WetMedia> {
        let w: WetMedia = serde_json::from_value(self.extra.get("wet")?.clone()).ok()?;
        (w.wetness > 0.0).then_some(w)
    }

    /// Pigment ("Load"), which thins opacity and body even on dry brushes (default 1).
    pub fn pigment_load(&self) -> f64 {
        self.extra.get("wet").and_then(|w| w.get("load")).and_then(|v| v.as_f64()).unwrap_or(1.0)
    }

    /// Watercolour settle (`settle`), when it does anything.
    pub fn settle(&self) -> Option<crate::settle::Settle> {
        let s: crate::settle::Settle = serde_json::from_value(self.extra.get("settle")?.clone()).ok()?;
        s.is_active().then_some(s)
    }

    /// Live wet media (`fluid`): the brush paints through the simulation.
    pub fn fluid(&self) -> Option<crate::fluid::Fluid> {
        serde_json::from_value(self.extra.get("fluid")?.clone()).ok()
    }

    /// Dual brush: a second image tip multiplied into each dab (`maskTip`).
    pub fn mask_tip(&self) -> Option<(String, f64)> {
        let m = self.extra.get("maskTip")?;
        let id = m.get("id")?.as_str()?.to_string();
        let strength = m.get("strength").and_then(|v| v.as_f64()).unwrap_or(0.0).clamp(0.0, 1.0);
        (strength > 0.0).then_some((id, strength))
    }

    /// A colour tip paints its own colours instead of tinting the brush colour.
    pub fn use_tip_color(&self) -> bool {
        self.extra.get("useTipColor").and_then(|v| v.as_bool()).unwrap_or(false)
    }

    /// Colour-tip recolour (hue shift in turns, saturation and value gains).
    pub fn tip_recolor(&self) -> Option<[f64; 3]> {
        let r = self.extra.get("tipRecolor")?;
        let f = |k: &str, d: f64| r.get(k).and_then(|v| v.as_f64()).unwrap_or(d);
        let v = [f("hue", 0.0), f("sat", 1.0), f("val", 1.0)];
        (v != [0.0, 1.0, 1.0]).then_some(v)
    }

    /// Impasto depth (`impasto.depth`, 0 = flat).
    pub fn impasto_depth(&self) -> f64 {
        self.extra.get("impasto").and_then(|w| w.get("depth")).and_then(|v| v.as_f64()).unwrap_or(0.0).max(0.0)
    }

    /// The relief each unit of dab alpha builds (`pigmentBody(depth, load)`).
    pub fn impasto_body(&self) -> f64 {
        crate::height::pigment_body(self.impasto_depth(), self.pigment_load())
    }
}

/// `preset(id)` as a Brush path saved before happypaint v0.241.26 was drawn
/// with it (`getPresetAsBefore`). Such a path keeps no copy of its brush
/// and freezes to its preset on open, so a preset whose look changed since
/// must freeze to its old settings, or old drawings change. Add an entry
/// whenever a built-in preset's look changes.
pub fn preset_as_before(id: &str) -> Option<BrushPreset> {
    let mut p = preset(id)?;
    // v0.253.9: Pencil moved to the Pencil Tooth grain with a fill.
    if p.id == "pencil" {
        p.grain = Some(Grain { id: "paper".into(), scale: 60.0, strength: 0.4, moves: None, random: None, fill: None });
    }
    Some(p)
}

/// A built-in preset, or an imported one from the user library.
pub fn preset(id: &str) -> Option<BrushPreset> {
    library().presets.iter().find(|p| p.id == id).cloned().or_else(|| crate::user::user_preset(id))
}

pub const DEFAULT_BRUSH: &str = "hard-round";
pub const DEFAULT_ERASER: &str = "eraser-hard";
