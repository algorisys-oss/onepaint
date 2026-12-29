//! App settings (happypaint `state/settings-store.ts`, `settings-dialog.tsx`):
//! documents, brush and cursor, history. Persisted as JSON in the config
//! dir (`None` in tests and scripted runs, so nothing touches real folders).

use crate::App;
use egui::{RichText, Ui};
use onepaint_engine::{BRUSH_SIZE_HARD_MAX, Preferences};
use onepaint_ui_kit::{Tokens, theme, widgets};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const DEFAULT_MAX_BRUSH_SIZE: f64 = 1000.0;
pub const DEFAULT_MAX_OPEN_TABS: usize = 6;
pub const MIN_OPEN_TABS: usize = 2;
pub const MAX_OPEN_TABS: usize = 12;
pub const DEFAULT_HISTORY_STEPS: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SizeScaling {
    /// Brush size in document px: zooming makes the brush look bigger.
    #[default]
    Canvas,
    /// Brush size in screen px: the brush looks the same at any zoom.
    Screen,
}

/// How the timeline counts (`timelineMetric`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum TimelineMetric {
    Seconds,
    /// Also anything unrecognised (`settings-store.ts:183`).
    #[default]
    #[serde(other)]
    Frames,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CursorStyle {
    #[default]
    Ring,
    Crosshair,
    Both,
    Dot,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub max_brush_size: f64,
    pub document_tabs: bool,
    pub max_open_tabs: usize,
    pub brush_size_scaling: SizeScaling,
    pub force_size_pressure: bool,
    pub force_opacity_pressure: bool,
    /// Rejoin a pen stroke across a brief tip dip (`onepaint_input::dip`).
    /// Off by default (happypaint v0.211.7): a lift ends the stroke at once.
    pub pen_dip_recovery: bool,
    /// Draw and hold to snap a stroke to a shape (happypaint v0.258.1).
    pub quick_shape: bool,
    /// How long the pen stays still before it snaps, ms.
    pub quick_shape_hold_ms: f64,
    /// Also for mouse and trackpad strokes.
    pub quick_shape_mouse: bool,
    /// A stroke draws in the comic panel it starts in (happypaint v0.267.2).
    pub panel_follow: bool,
    /// Dip ink (happypaint v0.256.0).
    pub dip_ink: crate::dip_ink_ui::Prefs,
    pub drawing_sounds: crate::sound_ui::Prefs,
    /// Raw pen pressure → pressure, for every brush, before each brush's own
    /// curve (happypaint v0.212.0). Coerced into range on load.
    pub pen_curve: onepaint_input::PenCurve,
    pub brush_cursor: CursorStyle,
    pub cursor_use_color: bool,
    pub cursor_thickness: u8,
    /// Trace the brush tip's shape (image tips; round and square are exact already).
    pub cursor_tip_shape: bool,
    pub max_history_steps: usize,
    /// When the recovery copy is written (happypaint `autosave`, v0.205.0).
    pub autosave: crate::autosave::Mode,
    /// Saves carry a full-size picture of the drawing (happypaint v0.241.28).
    pub save_picture: bool,
    /// The whole interface's size, 0.75–2 (happypaint v0.228.4): egui's
    /// zoom factor, so the canvas still draws at the screen's resolution.
    pub ui_scale: f32,
    /// The sizes drawings were last made at, newest first (happypaint
    /// `addRecentSize`, v0.228.4).
    pub recent_sizes: Vec<[u32; 2]>,
    /// The Transform fields' reference point, shared by the Transform &
    /// Align panel and Pro's options row (happypaint v0.216.1).
    pub transform_ref: onepaint_engine::transform_numeric::RefPoint,
    /// How the Pen and Shape tool style new vector shapes (happypaint
    /// `happypaint:vector-style`).
    pub vector_style: onepaint_engine::vector::style::VectorStyle,
    /// Offset Path's distance, px (`happypaint:offset-distance`).
    pub offset_distance: f64,
    /// Simplify's precision, px (`happypaint:simplify-precision`).
    pub simplify_precision: f64,
    /// Round Corners' radius, px (`happypaint:round-radius`).
    pub round_radius: f64,
    /// Image Trace's last options (`happypaint:image-trace`).
    pub image_trace: onepaint_engine::vector::image_trace::TraceOptions,
    /// Transform Each's last options (`happypaint:transform-each`).
    pub transform_each: onepaint_engine::vector::transform_each::TransformEachOptions,
    /// Smart guides: vector shapes snap to each other
    /// (`happypaint-smart-guides`).
    pub smart_guides: bool,
    /// Moving an artboard carries the shapes on it
    /// (`happypaint:artboard-move-art`).
    pub artboard_move_art: bool,
    /// Brushes picked from the library, newest first, per tool (happypaint
    /// `happypaint-brush-recent`, v0.205.1).
    pub brush_recent: std::collections::BTreeMap<String, Vec<String>>,
    /// The brush library's tiles (happypaint v0.258.4).
    pub brush_view: crate::brush_library::View,
    /// Folded brush-library sections (`happypaint-brush-sections-collapsed`).
    pub brush_folded: Vec<String>,
    pub timeline_metric: TimelineMetric,
    /// Shortcut overrides: action id → combo (`keymap.rs`).
    pub keybindings: crate::keymap::Overrides,
    /// The size and opacity sliders beside the canvas (happypaint `sideSliders*`).
    pub side_sliders: bool,
    /// The tool dock swaps to the vector tools on a vector layer
    /// (happypaint v0.259.0).
    pub dock_follows_layer: bool,
    /// Scrollbars on the canvas when the document runs past the view.
    pub scrollbars: bool,
    /// The system's title bar instead of onepaint's header (spec 65; for
    /// window managers that misbehave without one). Read at start-up.
    pub system_title_bar: bool,
    pub side_sliders_mode: crate::side_sliders::Mode,
    /// Px from the centre along the edge.
    pub side_sliders_offset: f32,
    pub side_sliders_float: crate::side_sliders::Float,
    /// The colour panel shows the Mix grid instead of the picker.
    pub color_mix_mode: bool,
    /// The Mix grid's wells, size and space (happypaint `mix-grid-store.ts`).
    pub mix: onepaint_color::mix_grid::MixSettings,
    #[serde(skip)]
    pub path: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            max_brush_size: DEFAULT_MAX_BRUSH_SIZE,
            document_tabs: true,
            max_open_tabs: DEFAULT_MAX_OPEN_TABS,
            brush_size_scaling: SizeScaling::Canvas,
            force_size_pressure: false,
            force_opacity_pressure: false,
            pen_dip_recovery: false,
            quick_shape: true,
            quick_shape_hold_ms: DEFAULT_QUICKSHAPE_HOLD_MS,
            quick_shape_mouse: true,
            panel_follow: true,
            pen_curve: Default::default(),
            dip_ink: Default::default(),
            drawing_sounds: Default::default(),
            brush_cursor: CursorStyle::Ring,
            cursor_use_color: false,
            cursor_thickness: 1,
            cursor_tip_shape: true,
            max_history_steps: DEFAULT_HISTORY_STEPS,
            autosave: crate::autosave::Mode::Pause,
            save_picture: true,
            ui_scale: 1.0,
            recent_sizes: Vec::new(),
            transform_ref: Default::default(),
            vector_style: Default::default(),
            offset_distance: 10.0,
            simplify_precision: crate::vops::Amount::Simplify.default_value(),
            round_radius: crate::vops::Amount::Round.default_value(),
            image_trace: Default::default(),
            transform_each: Default::default(),
            smart_guides: true,
            artboard_move_art: true,
            brush_recent: Default::default(),
            brush_view: Default::default(),
            brush_folded: Vec::new(),
            keybindings: Default::default(),
            timeline_metric: TimelineMetric::Frames,
            side_sliders: true,
            dock_follows_layer: true,
            scrollbars: true,
            system_title_bar: false,
            side_sliders_mode: Default::default(),
            side_sliders_offset: 0.0,
            side_sliders_float: Default::default(),
            color_mix_mode: false,
            mix: Default::default(),
            path: None,
        }
    }
}

/// QuickShape's hold time unless changed in Settings.
pub const DEFAULT_QUICKSHAPE_HOLD_MS: f64 = 600.0;

pub fn default_path() -> Option<PathBuf> {
    directories::ProjectDirs::from("art", "onepaint", "onepaint").map(|d| d.config_dir().join("settings.json"))
}

impl Settings {
    pub fn load(path: Option<PathBuf>) -> Self {
        let mut s =
            path.as_ref().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice::<Settings>(&b).ok()).unwrap_or_default();
        s.clamp();
        s.path = path;
        s
    }

    /// Keep every value in range (`clamp*` / `coerce*` in the store).
    fn clamp(&mut self) {
        self.max_brush_size = if self.max_brush_size.is_finite() {
            self.max_brush_size.round().clamp(10.0, BRUSH_SIZE_HARD_MAX)
        } else {
            DEFAULT_MAX_BRUSH_SIZE
        };
        self.max_open_tabs = self.max_open_tabs.clamp(MIN_OPEN_TABS, MAX_OPEN_TABS);
        self.cursor_thickness = self.cursor_thickness.clamp(1, 4);
        self.max_history_steps = self.max_history_steps.clamp(5, 1000);
        self.ui_scale = if self.ui_scale.is_finite() { self.ui_scale.clamp(MIN_UI_SCALE, MAX_UI_SCALE) } else { 1.0 };
        self.recent_sizes.retain(|s| (16..=16384).contains(&s[0]) && (16..=16384).contains(&s[1]));
        self.recent_sizes.truncate(MAX_RECENT_SIZES);
        crate::brush_library::tidy_recent(&mut self.brush_recent);
        self.mix = std::mem::take(&mut self.mix).sanitized();
        self.side_sliders_float = self.side_sliders_float.coerced();
        self.pen_curve = self.pen_curve.coerced();
        self.dip_ink = self.dip_ink.coerced();
        self.drawing_sounds = self.drawing_sounds.coerced();
        self.quick_shape_hold_ms = if self.quick_shape_hold_ms.is_finite() {
            self.quick_shape_hold_ms.round().clamp(400.0, 2000.0)
        } else {
            DEFAULT_QUICKSHAPE_HOLD_MS
        };
        if !self.side_sliders_offset.is_finite() {
            self.side_sliders_offset = 0.0;
        }
        // Unknown actions and unreadable combos are dropped (happypaint keeps them).
        self.keybindings.retain(|id, combo| crate::keymap::Action::from_id(id).is_some() && crate::keymap::is_valid(combo));
    }

    pub fn save(&self) {
        let Some(path) = &self.path else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, path);
            }
        }
    }

    /// What the engine honours, at the current zoom.
    pub fn preferences(&self, zoom: f64) -> Preferences {
        Preferences {
            max_brush_size: self.max_brush_size,
            force_size_pressure: self.force_size_pressure,
            force_flow_pressure: self.force_opacity_pressure,
            screen_zoom: (self.brush_size_scaling == SizeScaling::Screen).then_some(zoom),
            view_zoom: zoom,
            max_history_steps: self.max_history_steps,
            save_picture: self.save_picture,
        }
    }
}

fn row(ui: &mut Ui, title: &str, sub: &str) {
    let t = Tokens::get(ui.ctx());
    ui.label(RichText::new(title).font(theme::medium(12.5)).color(t.fg));
    ui.label(RichText::new(sub).font(theme::medium(10.5)).color(t.fg_faint));
}

/// Text of Settings rows, for the search box: titles, descriptions and
/// control labels.
const AUTOSAVE: (&str, &str) = (
    "Auto-save",
    "When a recovery copy of unsaved work is written, for after a crash. It runs alongside painting. On Manual, only Save writes anything.",
);
const PICTURE: (&str, &str) = (
    "Full-size picture",
    "Each save also stores the whole drawing as a picture, so other apps, and versions that can't read its layers, can still show it. Off makes files smaller.",
);
const TABS: (&str, &str) = ("Document tabs", "One tab per open drawing in the top bar.");
const MAX_TABS: (&str, &str) = ("Maximum open tabs", "Opening past this closes the least recently used saved tab.");
const MAX_SIZE: (&str, &str) = ("Maximum brush size", "The size slider's ceiling, in document px (10–10000).");
const SCALING: (&str, &str) = ("Brush size scaling", "Relative to the canvas (zoom changes it) or to the screen.");
const FORCE: (&str, &str) = ("Pen pressure", "Pressure drives size or opacity for every brush, whatever its own settings.");
const RESPONSE: (&str, &str) = (
    "Pressure response",
    "How hard you press, for every brush. If you have to press hard to get a full line, lower Full pressure at, or press Calibrate and draw a few strokes at your normal pressure. Each brush's own Pressure setting still applies on top.",
);
const DIP: (&str, &str) = (
    "Rejoin broken pen strokes",
    "For pens that drop contact mid-stroke on a light touch. On, a brief lift followed by a nearby re-contact continues the same stroke; close, quick marks may then join into one.",
);
const QUICKSHAPE: (&str, &str) = (
    "QuickShape",
    "Hold the pen still at the end of a stroke and it snaps into a line, circle, ellipse, rectangle or polygon you can adjust. If strokes snap when you only paused, give it a longer hold or turn it off. On a trackpad, lifting your finger mid-drag counts as a hold.",
);
const PANELS: (&str, &str) = (
    "Draw in the panel under the pen",
    "Comic panels clip their art to their frame. On, a stroke that starts in another panel draws there, on the layer you last used in it, or its top paint layer. Strokes in a gutter stay on the picked layer, and so does every stroke while that layer is outside the panels.",
);
/// The hold times offered (ms).
const QUICKSHAPE_HOLDS: [f64; 6] = [400.0, 600.0, 800.0, 1000.0, 1500.0, 2000.0];

fn hold_label(ms: f64) -> String {
    let default = if ms == DEFAULT_QUICKSHAPE_HOLD_MS { " (default)" } else { "" };
    format!("Hold {:.1} s{default}", ms / 1000.0)
}

const SOUNDS: (&str, &str) = (
    "Drawing sounds",
    "The sound of the real tool while you draw: a pencil's scratch, charcoal's rasp, a nib on paper, a felt marker, the airbrush's hiss. Louder and brighter as you draw faster or press harder. Other brushes stay silent.",
);
const DOCK_TOOLS: (&str, &str) =
    ("Vector toolbar tools", "Choose which tools the vector toolbar shows; a group with none left is not shown.");
const DOCK: (&str, &str) = (
    "Tool dock follows the layer",
    "On a vector layer the tool dock shows the vector tools and hides the ones that only paint pixels; a paint layer brings them back. Off keeps one dock for every layer.",
);
const SIDE: (&str, &str) =
    ("Size & opacity sliders", "Procreate's sidebar beside the canvas: brush size, opacity, undo and redo. Drag its grip to move it.");
const PLACEMENT: (&str, &str) = (
    "Placement",
    "An edge (right suits left-handed painting), floating anywhere, or inside the tool panel. Pulling the grip away from an edge also floats it.",
);
const CURSOR: (&str, &str) = ("Cursor style", "Ring, cross, both or a dot.");
const CURSOR_COLOR: (&str, &str) = ("Draw the cursor in the paint colour", "");
const SCROLLBARS: (&str, &str) =
    ("Scrollbars on the canvas", "Shown when the drawing runs past the view: drag to pan, click the track to page.");
const TITLE_BAR: (&str, &str) = ("Use the system title bar", "Takes effect when onepaint starts again.");
const TIP: (&str, &str) = ("Trace the tip", "A leaf brush shows a leaf, not a circle. Round and square tips are unaffected.");
const THICKNESS: (&str, &str) = ("Cursor thickness", "");
const STEPS: (&str, &str) = ("Undo steps", "Fewer free memory on big canvases; the memory budget still applies.");

pub const MIN_UI_SCALE: f32 = 0.75;
pub const MAX_UI_SCALE: f32 = 2.0;
/// How many recently used canvas sizes are kept.
pub const MAX_RECENT_SIZES: usize = 6;

/// Record a size a drawing was just made at: it goes first, an equal size
/// moves up instead of repeating, and the list keeps [`MAX_RECENT_SIZES`].
pub fn add_recent_size(list: &mut Vec<[u32; 2]>, size: [u32; 2]) {
    list.retain(|s| *s != size);
    list.insert(0, size);
    list.truncate(MAX_RECENT_SIZES);
}

const UI_SIZE: (&str, &str) = (
    "Interface size",
    "Buttons, panels, menus and text larger or smaller together, for big or high-resolution screens and pen displays. The canvas keeps drawing at full resolution.",
);

/// Whether a row matches the search (happypaint v0.241.12): by its name or
/// description, case-insensitively; an empty search shows everything.
pub fn matches(query: &str, row: (&str, &str)) -> bool {
    let q = query.trim().to_lowercase();
    q.is_empty() || row.0.to_lowercase().contains(&q) || row.1.to_lowercase().contains(&q)
}

/// The Settings dialog.
pub fn dialog(app: &mut App, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    ui.set_width(700.0);
    ui.label(RichText::new("Settings").font(theme::semibold(15.0)).color(t.fg));
    ui.add(egui::TextEdit::singleline(&mut app.settings_query).desired_width(f32::INFINITY).hint_text("Search settings and shortcuts…"));
    let before = app.settings.clone();
    let q = app.settings_query.clone();
    let hit = |row: (&str, &str)| matches(&q, row) && (row != SOUNDS || crate::sound_ui::AVAILABLE);
    let any = |rows: &[(&str, &str)]| rows.iter().any(|r| hit(*r));
    let s = &mut app.settings;
    let docs = [AUTOSAVE, PICTURE, TABS, MAX_TABS];
    let brush = [MAX_SIZE, SCALING, FORCE, RESPONSE, DIP, QUICKSHAPE, PANELS, SIDE, PLACEMENT, SOUNDS];
    let cursor = [CURSOR, CURSOR_COLOR, SCROLLBARS, TITLE_BAR, TIP, THICKNESS];
    let interface = [UI_SIZE, DOCK, DOCK_TOOLS];
    let hidden = app.layout.hidden_tools.len();
    let keys = shortcut_hits(&q, &s.keybindings);
    if !any(&docs) && !any(&brush) && !any(&cursor) && !any(&interface) && !hit(STEPS) && keys == 0 {
        ui.label(RichText::new("No setting matches.").color(t.fg_muted));
    }
    egui::ScrollArea::vertical().max_height(ui.ctx().content_rect().height() - 190.0).show(ui, |ui| {
        ui.columns(2, |cols| {
            let ui = &mut cols[0];
            if any(&docs) {
                widgets::section_label(ui, "Documents");
            }
            if hit(AUTOSAVE) {
                row(ui, AUTOSAVE.0, AUTOSAVE.1);
                egui::ComboBox::from_id_salt("autosave-mode").selected_text(s.autosave.label()).width(180.0).show_ui(ui, |ui| {
                    for m in crate::autosave::Mode::ALL {
                        ui.selectable_value(&mut s.autosave, m, m.label());
                    }
                });
            }
            if hit(PICTURE) {
                row(ui, PICTURE.0, PICTURE.1);
                widgets::toggle(ui, &mut s.save_picture, "Save a full-size picture");
            }
            if hit(TABS) {
                row(ui, TABS.0, TABS.1);
                widgets::toggle(ui, &mut s.document_tabs, "Show document tabs");
            }
            if hit(MAX_TABS) {
                row(ui, MAX_TABS.0, MAX_TABS.1);
                let mut tabs = s.max_open_tabs as f32;
                if widgets::slider_row(ui, "Tabs", &mut tabs, MIN_OPEN_TABS as f32..=MAX_OPEN_TABS as f32, |v| format!("{v:.0}")).changed()
                {
                    s.max_open_tabs = tabs.round() as usize;
                }
            }
            if any(&docs) {
                widgets::hairline(ui);
            }

            if any(&brush) {
                widgets::section_label(ui, "Brush");
            }
            if hit(MAX_SIZE) {
                row(ui, MAX_SIZE.0, MAX_SIZE.1);
                let mut max = s.max_brush_size as f32;
                if widgets::slider_row(ui, "Max size", &mut max, 10.0..=BRUSH_SIZE_HARD_MAX as f32, |v| format!("{v:.0} px")).changed() {
                    s.max_brush_size = max.round() as f64;
                }
            }
            if hit(SCALING) {
                row(ui, SCALING.0, SCALING.1);
                let cur = usize::from(s.brush_size_scaling == SizeScaling::Screen);
                if let Some(i) = crate::chrome::segmented(ui, &["Relative to canvas", "Relative to screen"], cur) {
                    s.brush_size_scaling = if i == 1 { SizeScaling::Screen } else { SizeScaling::Canvas };
                }
            }
            if hit(FORCE) {
                row(ui, FORCE.0, FORCE.1);
                widgets::toggle(ui, &mut s.force_size_pressure, "Always use pressure for size");
                widgets::toggle(ui, &mut s.force_opacity_pressure, "Always use pressure for opacity");
            }
            if hit(RESPONSE) {
                row(ui, RESPONSE.0, RESPONSE.1);
                crate::pen_pressure_ui::setting(ui, &mut s.pen_curve);
            }
            if hit(DIP) {
                row(ui, DIP.0, DIP.1);
                let label = if s.pen_dip_recovery { "On" } else { "Off" };
                widgets::toggle(ui, &mut s.pen_dip_recovery, label);
            }
            if hit(QUICKSHAPE) {
                row(ui, QUICKSHAPE.0, QUICKSHAPE.1);
                widgets::toggle(ui, &mut s.quick_shape, "Snap to a shape when you hold");
                ui.add_enabled_ui(s.quick_shape, |ui| {
                    widgets::toggle(ui, &mut s.quick_shape_mouse, "Also with a mouse or trackpad");
                    let now = hold_label(s.quick_shape_hold_ms);
                    egui::ComboBox::from_id_salt("quickshape-hold").selected_text(now).width(180.0).show_ui(ui, |ui| {
                        for ms in QUICKSHAPE_HOLDS {
                            ui.selectable_value(&mut s.quick_shape_hold_ms, ms, hold_label(ms));
                        }
                    });
                });
            }
            if hit(PANELS) {
                row(ui, PANELS.0, PANELS.1);
                widgets::toggle(ui, &mut s.panel_follow, "Follow the pen between panels");
            }
            if hit(SIDE) {
                row(ui, SIDE.0, SIDE.1);
                let on_label = if s.side_sliders { "On" } else { "Off" };
                widgets::toggle(ui, &mut s.side_sliders, on_label);
            }
            if hit(PLACEMENT) {
                row(ui, PLACEMENT.0, PLACEMENT.1);
                ui.add_enabled_ui(s.side_sliders, |ui| {
                    let mut mode = s.side_sliders_mode;
                    egui::ComboBox::from_id_salt("side-sliders-mode").selected_text(mode.label()).width(180.0).show_ui(ui, |ui| {
                        for m in crate::side_sliders::Mode::ALL {
                            ui.selectable_value(&mut mode, m, m.label());
                        }
                    });
                    if mode != s.side_sliders_mode {
                        s.side_sliders_mode = mode;
                        s.side_sliders_offset = 0.0;
                    }
                });
            }
            if hit(SOUNDS) {
                row(ui, SOUNDS.0, SOUNDS.1);
                let p = &mut s.drawing_sounds;
                widgets::toggle(ui, &mut p.on, "Play sounds");
                if p.on {
                    widgets::slider_row(ui, "Sound volume", &mut p.volume, 0.0..=1.0, |v| format!("{:.0} %", v * 100.0));
                }
            }

            let ui = &mut cols[1];
            if any(&interface) {
                widgets::section_label(ui, "Interface");
            }
            if hit(UI_SIZE) {
                row(ui, UI_SIZE.0, UI_SIZE.1);
                let mut pct = s.ui_scale * 100.0;
                if widgets::slider_row(ui, "Size", &mut pct, MIN_UI_SCALE * 100.0..=MAX_UI_SCALE * 100.0, |v| format!("{v:.0} %")).changed()
                {
                    // Whole 5 % steps, applied when the slider is let go.
                    s.ui_scale = (pct / 5.0).round() * 5.0 / 100.0;
                }
            }
            if hit(DOCK) {
                row(ui, DOCK.0, DOCK.1);
                let label = if s.dock_follows_layer { "On" } else { "Off" };
                widgets::toggle(ui, &mut s.dock_follows_layer, label);
            }
            if hit(DOCK_TOOLS) {
                row(ui, DOCK_TOOLS.0, DOCK_TOOLS.1);
                ui.horizontal(|ui| {
                    if widgets::secondary_button(ui, "Customise…", 110.0).clicked() {
                        app.customise_dock = true;
                    }
                    if hidden > 0 {
                        ui.label(egui::RichText::new(format!("{hidden} hidden")).color(onepaint_ui_kit::Tokens::get(ui.ctx()).fg_muted));
                    }
                });
            }
            if any(&interface) {
                widgets::hairline(ui);
            }
            if any(&cursor) {
                widgets::section_label(ui, "Cursor");
            }
            if hit(CURSOR) {
                let styles = [CursorStyle::Ring, CursorStyle::Crosshair, CursorStyle::Both, CursorStyle::Dot];
                let cur = styles.iter().position(|c| *c == s.brush_cursor).unwrap_or(0);
                if let Some(i) = crate::chrome::segmented(ui, &["Ring", "Cross", "Both", "Dot"], cur) {
                    s.brush_cursor = styles[i];
                }
            }
            if hit(CURSOR_COLOR) {
                widgets::toggle(ui, &mut s.cursor_use_color, CURSOR_COLOR.0);
            }
            if hit(SCROLLBARS) {
                widgets::toggle(ui, &mut s.scrollbars, SCROLLBARS.0).on_hover_text(SCROLLBARS.1);
            }
            if !cfg!(target_os = "macos") && hit(TITLE_BAR) {
                widgets::toggle(ui, &mut s.system_title_bar, TITLE_BAR.0).on_hover_text(TITLE_BAR.1);
            }
            if hit(TIP) {
                widgets::toggle(ui, &mut s.cursor_tip_shape, TIP.0).on_hover_text(TIP.1);
            }
            if hit(THICKNESS) {
                let mut th = s.cursor_thickness as f32;
                if widgets::slider_row(ui, "Thickness", &mut th, 1.0..=4.0, |v| format!("{v:.0} px")).changed() {
                    s.cursor_thickness = th.round() as u8;
                }
            }
            if any(&cursor) {
                widgets::hairline(ui);
            }

            if hit(STEPS) {
                widgets::section_label(ui, "History");
                row(ui, STEPS.0, STEPS.1);
                let mut steps = s.max_history_steps as f32;
                if widgets::slider_row(ui, "Steps", &mut steps, 5.0..=1000.0, |v| format!("{v:.0}")).changed() {
                    s.max_history_steps = steps.round() as usize;
                }
            }
        });
        if keys > 0 {
            ui.add_space(8.0);
            widgets::hairline(ui);
            shortcuts(ui, &mut s.keybindings, &mut app.capture, &q);
        }
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if widgets::secondary_button(ui, "Reset all shortcuts", 150.0).clicked() {
            app.settings.keybindings.clear();
            app.capture = None;
        }
        if widgets::secondary_button(ui, "Reset to defaults", 140.0).clicked() {
            let path = app.settings.path.take();
            app.settings = Settings { path, ..Settings::default() };
        }
        if widgets::primary_button(ui, "Done", 90.0).clicked() {
            app.popover = None;
        }
    });
    if app.settings != before {
        app.settings.clamp();
        app.settings.save();
    }
}

/// A shortcut row matches by its action's name or its keys.
fn shortcut_matches(query: &str, a: crate::keymap::Action, ov: &crate::keymap::Overrides) -> bool {
    // As shown ("Shift + H") and as typed ("shift+h").
    let keys =
        crate::keymap::combos_for(a, ov).iter().map(|c| format!("{} {c}", crate::keymap::format_combo(c))).collect::<Vec<_>>().join(" ");
    matches(query, (a.label(), &keys))
}

/// How many shortcuts match the search.
fn shortcut_hits(query: &str, ov: &crate::keymap::Overrides) -> usize {
    crate::keymap::Action::ALL.iter().filter(|a| shortcut_matches(query, **a, ov)).count()
}

/// Settings ▸ Keyboard shortcuts (`settings-dialog.tsx:104-143`).
fn shortcuts(ui: &mut Ui, ov: &mut crate::keymap::Overrides, capture: &mut Option<crate::keymap::Action>, query: &str) {
    use crate::keymap::{Action, Category, combos_for, duplicated, format_combo};
    let t = Tokens::get(ui.ctx());
    widgets::section_label(ui, "Keyboard shortcuts");
    ui.label(
        RichText::new("Click a shortcut, then press the new key combination. Esc cancels.").font(theme::medium(10.5)).color(t.fg_faint),
    );
    let dups = duplicated(ov);
    ui.columns(2, |cols| {
        for (i, cat) in Category::ALL.iter().enumerate() {
            let ui = &mut cols[usize::from(i >= 2)];
            let shown: Vec<Action> =
                Action::ALL.iter().copied().filter(|a| a.category() == *cat && shortcut_matches(query, *a, ov)).collect();
            if shown.is_empty() {
                continue;
            }
            ui.label(RichText::new(cat.label()).font(theme::semibold(12.5)).color(t.fg));
            // What the widest key button, its reset and the gaps leave: a
            // grid cell grows to its text, so a long name would widen the dialog.
            let keys = |a: &Action| {
                let text = combos_for(*a, ov).first().map_or_else(String::new, |c| format_combo(c));
                ui.painter().layout_no_wrap(text, theme::mono(11.0), t.fg).size().x + 2.0 * ui.spacing().button_padding.x
            };
            let keys = shown.iter().map(keys).fold(96.0, f32::max);
            let reset = 20.0 + 2.0 * ui.spacing().button_padding.x;
            let name_width = (ui.available_width() - keys - reset - 2.0 * ui.spacing().item_spacing.x - 8.0).max(80.0);
            egui::Grid::new(("keys", cat.label())).num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                for a in shown {
                    ui.scope(|ui| {
                        ui.set_max_width(name_width);
                        ui.add(egui::Label::new(RichText::new(a.label()).color(t.fg_muted)).wrap());
                    });
                    ui.horizontal(|ui| {
                        if dups.contains(&a) {
                            ui.label(RichText::new("duplicate").font(theme::medium(10.0)).color(t.danger))
                                .on_hover_text("This shortcut is used by another action");
                        }
                        let capturing = *capture == Some(a);
                        let text = if capturing {
                            "Press keys…".to_string()
                        } else {
                            combos_for(a, ov).first().map_or_else(String::new, |c| format_combo(c))
                        };
                        let b = egui::Button::new(RichText::new(text).font(theme::mono(11.0)).color(if capturing {
                            t.on_accent
                        } else {
                            t.fg
                        }))
                        .fill(if capturing { t.accent } else { t.field })
                        .min_size(egui::vec2(96.0, 20.0));
                        let r = ui.add(b);
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{} shortcut", a.label())));
                        if r.clicked() {
                            *capture = if capturing { None } else { Some(a) };
                        }
                        let custom = ov.contains_key(a.id());
                        let reset = ui.add_enabled(custom, egui::Button::new("↺").min_size(egui::vec2(20.0, 20.0)));
                        reset.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Button, custom, format!("Reset {} shortcut", a.label()))
                        });
                        if reset.on_hover_text("Reset to default").clicked() {
                            ov.remove(a.id());
                        }
                    });
                    ui.end_row();
                }
            });
            ui.add_space(6.0);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// happypaint v0.241.12: the search matches a setting's name or
    /// description, and a shortcut's action or keys, case-insensitively.
    /// happypaint `saved-presets.test.ts` (v0.228.4).
    #[test]
    fn recent_sizes_go_first_without_repeats_and_keep_six() {
        let mut list = Vec::new();
        add_recent_size(&mut list, [100, 200]);
        add_recent_size(&mut list, [2480, 3508]);
        add_recent_size(&mut list, [100, 200]);
        assert_eq!(list, [[100, 200], [2480, 3508]]);
        for i in 0..10 {
            add_recent_size(&mut list, [10 + i, 10]);
        }
        assert_eq!(list.len(), MAX_RECENT_SIZES);
        assert_eq!(list[0], [19, 10]);
    }

    #[test]
    fn settings_search_matches_names_descriptions_and_keys() {
        assert!(matches("", STEPS) && matches("  ", STEPS));
        assert!(matches("UNDO", STEPS), "by name");
        assert!(matches("memory budget", STEPS), "by description");
        assert!(!matches("undo", AUTOSAVE));
        let ov = crate::keymap::Overrides::new();
        assert!(shortcut_hits("mirror", &ov) >= 2, "by action");
        assert!(shortcut_hits("shift+h", &ov) > 0, "by keys");
        assert_eq!(shortcut_hits("no such thing anywhere", &ov), 0);
        assert_eq!(shortcut_hits("", &ov), crate::keymap::Action::ALL.len());
    }

    #[test]
    fn load_clamps_and_falls_back_to_defaults() {
        let dir = std::env::temp_dir().join(format!("onepaint-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("settings.json");
        std::fs::write(&p, r#"{"maxBrushSize": 99999, "maxOpenTabs": 1, "cursorThickness": 9, "brushCursor": "dot", "timelineMetric": "minutes", "bogus": 1}"#).unwrap();
        let s = Settings::load(Some(p.clone()));
        assert_eq!((s.max_brush_size, s.max_open_tabs, s.cursor_thickness), (10000.0, 2, 4));
        assert_eq!((s.brush_cursor, s.timeline_metric), (CursorStyle::Dot, TimelineMetric::Frames));
        assert!(s.document_tabs, "absent keys keep their defaults");
        let mut t = s.clone();
        t.force_size_pressure = true;
        t.save();
        assert!(Settings::load(Some(p)).force_size_pressure);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(Settings::load(None), Settings::default());
        let pr = Settings { brush_size_scaling: SizeScaling::Screen, ..Default::default() }.preferences(2.0);
        assert_eq!(pr.screen_zoom, Some(2.0));
    }

    /// happypaint v0.212.0 / v0.211.7: the pen curve is clamped on load;
    /// dip recovery is off unless chosen.
    #[test]
    fn the_pen_curve_and_dip_recovery_load_safely() {
        let s: Settings = serde_json::from_str(r#"{"penCurve": {"gamma": 99, "full": 0.01}}"#).unwrap();
        let mut s = s;
        s.clamp();
        assert_eq!(s.pen_curve, onepaint_input::PenCurve { gamma: 3.0, full: 0.2 });
        assert!(!s.pen_dip_recovery);
        assert!(s.quick_shape && s.quick_shape_mouse && s.quick_shape_hold_ms == 600.0);
        let mut q: Settings = serde_json::from_str(r#"{"quickShapeHoldMs": 90}"#).unwrap();
        q.clamp();
        assert_eq!(q.quick_shape_hold_ms, 400.0);
        let s: Settings = serde_json::from_str(r#"{"penDipRecovery": true}"#).unwrap();
        assert!(s.pen_dip_recovery);
        assert_eq!(s.pen_curve, onepaint_input::PenCurve::default());
    }
}
