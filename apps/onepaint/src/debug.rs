//! Debug automation driven by environment variables, for visual checks:
//!
//! - `ONEPAINT_TOOL=mixer|fill|selectwand|…` picks that tool.
//! - `ONEPAINT_MENU=file|edit|view|…` opens that menu in the menu bar.
//! - `ONEPAINT_SCREENSHOT=out.png` saves a screenshot of the window after a few frames.
//! - `ONEPAINT_DEMO=1` paints a small demo scene first.
//! - `ONEPAINT_POPOVER=layers|brushes|color|mix|menu|new|studio|palette|settings|export|licence|…` opens a popover (`mix`: Colour on its Mix grid;
//!   `update`: the update card offering a made-up version).
//! - `ONEPAINT_SEARCH=sound` searches Settings for that, with `ONEPAINT_POPOVER=settings`.
//! - `ONEPAINT_THEME=light` starts in the light theme.
//! - `ONEPAINT_TRANSFORM=1` starts a rotated move on the active layer.
//! - `ONEPAINT_TEXT=1` adds a text object and opens its editor.
//! - `ONEPAINT_SMUDGE=1` smudges and mixes across the demo (the last Mixer
//!   stroke from a patch loaded off the smears), plus a radial-symmetry stroke.
//! - `ONEPAINT_GUIDES=1` turns on the grid, 2-point perspective and H/V snap.
//! - `ONEPAINT_PEN=1` adds a curved, filled path layer and selects the pen.
//! - `ONEPAINT_VECTOR=1` adds a vector layer (gradient rectangle, ellipse, dashed line) with two shapes
//!   selected under Select Shape; `ONEPAINT_VECTOR=nodes` edits the ellipse's points, `aim` aims the
//!   rectangle's gradient, `build` overlaps the two shapes under Shape Builder, `isolate` groups the
//!   first two and works inside the group with the shape rows open in Layers, `artboards` adds two
//!   artboards under the Artboard tool, `textpath` sets type along the ellipse, `props` docks Properties for them, `locked` shows the licence prompt.
//! - `ONEPAINT_ANIM=1` turns the demo layers into frames (background role) with onion skins;
//!   `ONEPAINT_ANIM=tracks` also converts them to exposure-sheet tracks with markers and a range;
//!   `ONEPAINT_ANIM=pegs` opens the timing ops with two frames picked and slides a ghost off its pegs.
//! - `ONEPAINT_IMPASTO=1` paints thick, wet-impasto and oil strokes, blends one, and bevels a shape.
//! - `ONEPAINT_WET=1` paints live watercolour (blue, then yellow into it) and leaves it wet.
//! - `ONEPAINT_DOCK=1` docks Layers and Properties right and Brushes left, floats Align
//!   with two layers picked, and docks the tool bar as a left rail;
//!   `ONEPAINT_DOCK=narrow` does that with both docks at their minimum width;
//!   `ONEPAINT_DOCK=float` floats a vertical tool bar and groups Colour with Align instead.
//! - `ONEPAINT_PANELS=1` lays out a 2×2 manga page, cuts a panel, inks across a frame, and shows the Panel tool.
//! - `ONEPAINT_VIEW=gray|proof|warn|outline` turns on a present-only view mode (spec 48).
//! - `ONEPAINT_NEW=16384x12000` starts with a blank document of that size (before the demo, if any);
//!   `@8` after the size makes it 8-bit (`2048x1536@8`).
//! - `ONEPAINT_MAX_SHEET=256` caps the composite's sheet side, to see sheets (spec 40) on small documents.
//! - `ONEPAINT_SLIDERS=left|right|top|bottom|float|tools` places the size and opacity sliders
//!   (`float` lays them horizontally; in memory, not saved).
//! - `ONEPAINT_BLUR=12` adds a Gaussian blur adjustment layer of that radius on top
//!   (after the demo; spec 52 runs a lone one live on the GPU).
//! - `ONEPAINT_ADJUST=color-balance` adds an adjustment layer of that kind at its defaults
//!   (Black & White with its tint on), shown in Properties (`ONEPAINT_DOCK=1` docks it).
//! - `ONEPAINT_PAPER=khadi` starts on a new canvas of that paper, its Background the sheet colour (spec 57).
//! - `ONEPAINT_WASH=1` washes the region between the demo's strokes and lets it spread (spec 58 C).
//! - `ONEPAINT_STYLES=Gold` gives the active layer a built-in layer style (spec 56).
//!   (`ONEPAINT_VECTOR=distort`: two shapes bent by one Distort mesh. `ONEPAINT_VECTOR=blend`: two shapes blended along a curve. `ONEPAINT_VECTOR=puppet`: two shapes bent by three pins. `ONEPAINT_VECTOR=repeat`: two shapes repeated round a circle. `ONEPAINT_VECTOR=symmetry`: two shapes drawn with six-way symmetry. `ONEPAINT_VECTOR=art`: a curve in each kind of vector brush. `ONEPAINT_VECTOR=connect`: two shapes joined by a labelled connector, and one jumping it.)
//! - `ONEPAINT_FLYOUT=select|draw|shapes|modify|type|navigate` opens that group of the vector toolbox (with
//!   `ONEPAINT_VECTOR=1`); `customise` opens Customise toolbar.
//! - `ONEPAINT_LASSO=fill|erase` holds a Lasso Fill or Lasso Erase shape half drawn.
//! - `ONEPAINT_EXIT=1` closes the app after the screenshot.

use crate::{App, Popover};
use onepaint_color::Rgba;
use onepaint_engine::{Command, LayerProps};
use onepaint_stroke::StrokePoint;

#[derive(Default)]
pub struct Debug {
    frame: u64,
    shot: Option<String>,
    /// `ONEPAINT_SHOT_AT`: seconds to wait before the screenshot (for
    /// things that settle, like sharp zoom).
    shot_at: Option<f64>,
    demo: bool,
    popover: Option<Popover>,
    exit: bool,
    pub light: bool,
    transform: bool,
    text: bool,
    smudge: bool,
    guides: bool,
    pen: bool,
    /// `ONEPAINT_VECTOR`: a vector layer with shapes selected (`nodes`: one
    /// shape's points).
    vector: Option<String>,
    anim: bool,
    tracks: bool,
    pegs: bool,
    wet: bool,
    impasto: bool,
    dock: Option<String>,
    panels: bool,
    /// Start with a blank document of this size, 8-bit when set.
    new: Option<(u32, u32, bool)>,
    view: Option<String>,
}

impl Debug {
    /// A scripted run (demo or screenshot): it never autosaves or offers recovery,
    /// so visual checks leave nothing behind in the user's autosave folder.
    pub fn scripted(&self) -> bool {
        self.demo
            || self.shot.is_some()
            || self.popover.is_some()
            || self.transform
            || self.text
            || self.smudge
            || self.guides
            || self.pen
            || self.vector.is_some()
            || self.anim
            || self.impasto
            || self.wet
            || self.dock.is_some()
            || self.panels
            || self.new.is_some()
            || self.view.is_some()
    }

    pub fn from_env() -> Self {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        Self {
            frame: 0,
            shot: var("ONEPAINT_SCREENSHOT"),
            shot_at: var("ONEPAINT_SHOT_AT").and_then(|v| v.parse().ok()),
            demo: var("ONEPAINT_DEMO").is_some(),
            popover: var("ONEPAINT_POPOVER").and_then(|p| match p.as_str() {
                "layers" => Some(Popover::Layers),
                "brushes" => Some(Popover::Brushes),
                "color" | "mix" => Some(Popover::Color),
                "new" => Some(Popover::NewDoc),
                "selection" => Some(Popover::Selection),
                "curves" => Some(Popover::Filter),
                "guides" => Some(Popover::Guides),
                "pen" => Some(Popover::PenOptions),
                "panel" => Some(Popover::PanelOptions),
                "adjustments" => Some(Popover::Adjustments),
                "mixer" => Some(Popover::MixerOptions),
                "liquify" => Some(Popover::LiquifyOptions),
                "studio" => Some(Popover::BrushStudio),
                "gradient" => Some(Popover::GradientOptions),
                "palette" => Some(Popover::CommandPalette),
                "settings" => Some(Popover::Settings),
                "export" => Some(Popover::Export),
                "licence" => Some(Popover::Licence),
                _ => None,
            }),
            exit: var("ONEPAINT_EXIT").is_some(),
            light: var("ONEPAINT_THEME").is_some_and(|t| t == "light"),
            transform: var("ONEPAINT_TRANSFORM").is_some(),
            text: var("ONEPAINT_TEXT").is_some(),
            smudge: var("ONEPAINT_SMUDGE").is_some(),
            guides: var("ONEPAINT_GUIDES").is_some(),
            pen: var("ONEPAINT_PEN").is_some(),
            vector: var("ONEPAINT_VECTOR"),
            anim: var("ONEPAINT_ANIM").is_some(),
            tracks: var("ONEPAINT_ANIM").is_some_and(|v| v == "tracks"),
            pegs: var("ONEPAINT_ANIM").is_some_and(|v| v == "pegs"),
            impasto: var("ONEPAINT_IMPASTO").is_some(),
            wet: var("ONEPAINT_WET").is_some(),
            dock: var("ONEPAINT_DOCK"),
            panels: var("ONEPAINT_PANELS").is_some(),
            view: var("ONEPAINT_VIEW"),
            new: var("ONEPAINT_NEW").and_then(|v| {
                let (size, depth) = v.split_once('@').unwrap_or((&v, ""));
                let (w, h) = size.split_once('x')?;
                Some((w.parse().ok()?, h.parse().ok()?, depth == "8"))
            }),
        }
    }
}

fn wave(app: &mut App, y: f64, amp: f64, color: Rgba, preset: &str, size: f64) {
    let _ = app.session.execute(Command::SetBrush { preset_id: preset.into() });
    let _ = app.session.execute(Command::SetBrushSize { size });
    app.set_color(color);
    let w = app.session.doc().width as f64;
    let n = 80;
    for i in 0..=n {
        let f = i as f64 / n as f64;
        let p = StrokePoint::at(w * 0.12 + f * w * 0.76, y + (f * 9.0).sin() * amp, (f * std::f64::consts::PI).sin().max(0.1), f * 900.0);
        if i == 0 {
            app.session.stroke_begin(p);
        } else {
            app.session.stroke_extend(&[p]);
        }
    }
    app.session.stroke_end();
    app.push_recent();
}

pub fn tick(app: &mut App, ctx: &egui::Context) {
    let frame = app.debug.frame;
    app.debug.frame += 1;
    // ONEPAINT_TOOL=mixer: that tool (its options row shows).
    if frame == 2
        && let Ok(name) = std::env::var("ONEPAINT_TOOL")
        && let Some(t) = onepaint_engine::Tool::ALL.into_iter().find(|t| format!("{t:?}").eq_ignore_ascii_case(&name))
    {
        app.set_tool(t);
    }
    if frame >= 5
        && let Ok(kind) = std::env::var("ONEPAINT_LASSO")
    {
        app.set_tool(onepaint_engine::Tool::Fill);
        app.canvas.demo_lasso(&app.session, kind == "erase");
    }
    if frame == 6
        && let Ok(name) = std::env::var("ONEPAINT_FLYOUT")
        && let Some(bar) = app.toolbar.rect
    {
        use crate::tool_flyout::Fly;
        app.customise_dock = name == "customise";
        if let Some(f) = Fly::ALL.into_iter().find(|f| f.id() == name) {
            let at = egui::Rect::from_min_size(egui::pos2(bar.left(), bar.top() + 64.0), egui::vec2(bar.width(), 28.0));
            app.toolbar.fly.open = Some((f, at));
        }
    }
    // ONEPAINT_MENU=view: that menu open in the menu bar (and ONEPAINT_SUBMENU=0..: a submenu of Adjust).
    if frame >= 2
        && let Ok(m) = std::env::var("ONEPAINT_MENU")
        && let Some(i) = ["file", "edit", "view", "image", "layer", "select", "adjust", "help"].iter().position(|t| *t == m)
        && !onepaint_ui_kit::menu_bar::is_open(ctx)
        && frame < 4
    {
        onepaint_ui_kit::menu_bar::open(ctx, i);
    }
    if frame == 1
        && let Ok(id) = std::env::var("ONEPAINT_PAPER")
        && let Some(i) = onepaint_doc::PAPER_PRESETS.iter().position(|p| p.id == id)
    {
        app.new_paper = i;
        let (w, h) = (app.session.doc().width, app.session.doc().height);
        app.new_document(w, h);
    }
    if frame == 1
        && let Some((w, h, eight)) = app.debug.new
    {
        if eight {
            app.new_depth = onepaint_doc::Depth::Rgba8;
        }
        app.new_document(w, h);
    }
    if frame == 3
        && let Some(v) = &app.debug.view
    {
        use onepaint_color::cmyk::ViewModes;
        if v == "outline" {
            app.session.set_outline_view(true);
        }
        let modes = match v.as_str() {
            "outline" => ViewModes::default(),
            "proof" => ViewModes { proof: true, ..Default::default() },
            "warn" => ViewModes { gamut_warn: 2.0, ..Default::default() },
            _ => ViewModes { grayscale: true, ..Default::default() },
        };
        app.canvas.set_view_modes(modes);
    }
    if frame == 2 && app.debug.demo {
        let h = app.session.doc().height as f64;
        let hex = |s: &str| Rgba::from_hex(s).unwrap_or_default();
        wave(app, h * 0.3, 60.0, hex("#4c8dff"), "soft-round", 60.0);
        let _ = app.session.execute(Command::AddLayer);
        wave(app, h * 0.5, 90.0, hex("#e5484d"), "hard-round", 28.0);
        let id = app.session.active().to_string();
        let _ = app.session.execute(Command::SetLayerProps { id, props: LayerProps { opacity: Some(0.8), ..Default::default() } });
        let _ = app.session.execute(Command::AddLayer);
        wave(app, h * 0.68, 40.0, hex("#1d1d1f"), "comic-inker", 14.0);
        wave(app, h * 0.82, 20.0, hex("#ddb42c"), "soft-airbrush", 120.0);
        let _ = app.session.execute(Command::SetBrush { preset_id: "hard-round".into() });
        if let Some(mode) = app.debug.dock.clone() {
            dock_demo(app, &mode);
        }
        if app.debug.popover == Some(Popover::Selection) {
            let (w, h) = (app.session.doc().width as f64, app.session.doc().height as f64);
            let contour = onepaint_selection::ellipse_polygon([w * 0.3, h * 0.2], [w * 0.7, h * 0.75]);
            let _ = app.session.execute(Command::SelectShape {
                contours: vec![contour],
                mode: onepaint_selection::Mode::Replace,
                antialias: false,
            });
            app.set_tool(onepaint_engine::Tool::SelectEllipse);
        }
    }
    if frame == 3 && app.debug.text {
        let spec = onepaint_text::TextSpec {
            text: "onepaint\ntext layers".into(),
            x: 700.0,
            y: 520.0,
            font_size_px: 120.0,
            bold: true,
            color: "#4c8dff".into(),
            outline_width: Some(6.0),
            outline_color: Some("#1d1d1f".into()),
            rotation: -0.12,
            balloon: Some(onepaint_text::balloon::Balloon {
                tail: Some(onepaint_text::balloon::tail_from_angle(120.0, 120.0)),
                ..onepaint_text::balloon::default_balloon(onepaint_text::balloon::BalloonShape::Oval)
            }),
            ..Default::default()
        };
        // A rich run: "text" in red italics.
        let spec = onepaint_text::runs::apply_style(&spec, 9..13, &onepaint_text::runs::StyleEdit::Color("#e5484d".into()));
        let spec = onepaint_text::runs::apply_style(&spec, 9..13, &onepaint_text::runs::StyleEdit::Italic);
        let _ = app.session.execute(Command::AddText { spec: spec.clone() });
        app.set_tool(onepaint_engine::Tool::Text);
        let id = app.session.active().to_string();
        app.canvas.text_edit = Some(crate::canvas::TextEdit { target: Some((id, 0)), spec });
    }
    if frame == 3 && app.debug.smudge {
        use onepaint_engine::{Symmetry, SymmetryMode, Tool};
        let (w, h) = (app.session.doc().width as f64, app.session.doc().height as f64);
        let drag = |app: &mut App, x: f64, y0: f64, y1: f64| {
            for i in 0..=60 {
                let p = StrokePoint::at(x + (i as f64 * 0.3).sin() * 6.0, y0 + (y1 - y0) * i as f64 / 60.0, 1.0, i as f64 * 16.0);
                if i == 0 {
                    app.session.stroke_begin(p);
                } else {
                    app.session.stroke_extend(&[p]);
                }
            }
            app.session.stroke_end();
        };
        let _ = app.session.execute(Command::SetBrush { preset_id: "soft-round".into() });
        let _ = app.session.execute(Command::SetBrushSize { size: 70.0 });
        app.set_tool(Tool::Smudge);
        let _ = app.session.execute(Command::SetSmudgeStrength { strength: 0.8 });
        for k in 0..5 {
            drag(app, w * (0.2 + k as f64 * 0.06), h * 0.55, h * 0.95);
        }
        app.set_tool(Tool::Mixer);
        app.set_color(Rgba::from_hex("#ddb42c").unwrap_or_default());
        for k in 0..4 {
            drag(app, w * (0.55 + k as f64 * 0.06), h * 0.2, h * 0.9);
        }
        // Load the brush from the smears and paint with the patch.
        let _ = app.session.execute(Command::LoadMixerPatch { x: w * 0.3, y: h * 0.75, size: 70.0 });
        drag(app, w * 0.88, h * 0.2, h * 0.9);
        let _ = app.session.execute(Command::SetSymmetry {
            symmetry: Symmetry { mode: SymmetryMode::Radial, radial_count: 8, cx: 0.5, cy: 0.5, angle: 0.0 },
        });
        app.set_tool(Tool::Liquify);
        let _ = app.session.execute(Command::SetBrushSize { size: 160.0 });
        let _ = app.session.execute(Command::SetLiquify { mode: onepaint_filters::liquify::LiquifyMode::TwirlLeft, strength: 0.3 });
        drag(app, w * 0.3, h * 0.67, h * 0.69);
        app.set_tool(Tool::Brush);
        let _ = app.session.execute(Command::SetBrush { preset_id: "hard-round".into() });
        let _ = app.session.execute(Command::SetBrushSize { size: 10.0 });
        app.set_color(Rgba::from_hex("#a06cf0").unwrap_or_default());
        for i in 0..=40 {
            let f = i as f64 / 40.0;
            let p = StrokePoint::at(w * 0.5 + 80.0 + f * 260.0, h * 0.5 + (f * 7.0).sin() * 50.0, 1.0, f * 600.0);
            if i == 0 {
                app.session.stroke_begin(p);
            } else {
                app.session.stroke_extend(&[p]);
            }
        }
        app.session.stroke_end();
        // Leave a patch loaded across the yellow and white, for the Mixer's swatch.
        let _ = app.session.execute(Command::LoadMixerPatch { x: w * 0.6, y: h * 0.5, size: 160.0 });
    }
    if frame == 3 && app.debug.wet {
        let h = app.session.doc().height as f64;
        let hex = |s: &str| Rgba::from_hex(s).unwrap_or_default();
        let _ = app.session.execute(Command::AddLayer);
        wave(app, h * 0.45, 40.0, hex("#2f6690"), "watercolor-live", 90.0);
        wave(app, h * 0.55, 60.0, hex("#e8c547"), "watercolor-live", 70.0);
    }
    if frame == 3
        && let Some(r) = std::env::var("ONEPAINT_BLUR").ok().and_then(|v| v.parse::<f32>().ok())
    {
        let params = onepaint_filters::Params { radius: Some(r), ..Default::default() };
        let _ = app.session.execute(Command::AddAdjustmentLayer { kind: "gaussian-blur".into(), params });
    }
    if frame == 3
        && let Some(kind) = std::env::var("ONEPAINT_ADJUST").ok().and_then(|k| onepaint_filters::Kind::parse(&k))
    {
        let mut params = onepaint_filters::default_params(kind);
        if kind == onepaint_filters::Kind::BlackWhite {
            params.bw_tint = Some(true);
        }
        let _ = app.session.execute(Command::AddAdjustmentLayer { kind: kind.as_str().into(), params });
    }
    if frame == 4 && std::env::var("ONEPAINT_WASH").is_ok() {
        let (w, h) = (app.session.doc().width as f64, app.session.doc().height as f64);
        app.set_color(Rgba::from_hex("#3b6fb6").unwrap_or_default());
        let options = crate::canvas::WashSettings { water: 0.7, pigment: 0.6, grade: 0.4, ..Default::default() }.options(0.15, 1, 0);
        let _ = app.session.execute(Command::WashFill { x: (w * 0.5) as i32, y: (h * 0.42) as i32, options });
        // Let it spread and settle for a few seconds.
        for i in 1..=200 {
            app.session.wet_tick(f64::from(i) * 64.0);
        }
    }
    if frame == 4
        && let Ok(name) = std::env::var("ONEPAINT_STYLES")
        && let Some((_, st)) = onepaint_doc::styles::builtin_presets().into_iter().find(|(n, _)| n.eq_ignore_ascii_case(&name))
    {
        let id = app.session.active().to_string();
        let props = onepaint_engine::LayerProps { styles: Some(Some(st.to_json())), ..Default::default() };
        let _ = app.session.execute(Command::SetLayerProps { id, props });
    }
    if frame == 3 && app.debug.impasto {
        let (w, h) = (app.session.doc().width as f64, app.session.doc().height as f64);
        let hex = |s: &str| Rgba::from_hex(s).unwrap_or_default();
        let _ = app.session.execute(Command::AddLayer);
        wave(app, h * 0.2, 50.0, hex("#c8553d"), "thick-paint", 70.0);
        wave(app, h * 0.38, 40.0, hex("#2f6690"), "impasto", 80.0);
        wave(app, h * 0.56, 30.0, hex("#e8c547"), "oil-paint", 90.0);
        let _ = app.session.execute(Command::SetBrush { preset_id: "oil-blender".into() });
        let _ = app.session.execute(Command::SetBrushSize { size: 120.0 });
        for i in 0..=40 {
            let p = StrokePoint::at(w * 0.7, h * 0.12 + i as f64 * h * 0.012, 1.0, i as f64 * 16.0);
            if i == 0 {
                app.session.stroke_begin(p);
            } else {
                app.session.stroke_extend(&[p]);
            }
        }
        app.session.stroke_end();
        let _ = app.session.execute(Command::AddLayer);
        let contour = onepaint_selection::ellipse_polygon([w * 0.3, h * 0.68], [w * 0.7, h * 0.92]);
        let _ = app.session.execute(Command::SelectShape {
            contours: vec![contour],
            mode: onepaint_selection::Mode::Replace,
            antialias: false,
        });
        app.set_color(hex("#7a9e7e"));
        let _ = app.session.execute(Command::FillSelection);
        let _ = app.session.execute(Command::Deselect);
        let id = app.session.active().to_string();
        let _ = app.session.execute(Command::BevelFromAlpha { id, depth: 0.6, softness: 0.25 });
    }
    if frame == 3 && app.debug.guides {
        let mut g = app.session.guides().clone();
        g.grid.enabled = true;
        g.grid.size = 128.0;
        g.grid.subdivisions = 2;
        g.perspective.enabled = true;
        if std::env::var("ONEPAINT_GUIDES").is_ok_and(|v| v == "fisheye") {
            g.perspective.curved = true;
            g.perspective.points = onepaint_engine::guides::perspective_preset(5);
        }
        g.snap_hv = true;
        g.rulers = true;
        let (w, h) = (app.session.doc().width as f64, app.session.doc().height as f64);
        g.lines = vec![
            onepaint_engine::guides::GuideLine::new("a", w * 0.25, h * 0.4, 0.0),
            onepaint_engine::guides::GuideLine::new("b", w * 0.7, h * 0.5, 1.2),
        ];
        let _ = app.session.execute(Command::SetGuides { guides: Box::new(g) });
        app.canvas.persp_editing = true;
        app.canvas.measure = Some(([w * 0.2, h * 0.75], [w * 0.55, h * 0.6]));
    }
    if frame == 3
        && let Some(mode) = app.debug.vector.clone()
    {
        vector_scene(app, &mode);
    }
    if frame == 3 && app.debug.pen {
        use onepaint_stroke::bezier::*;
        let (w, h) = (app.session.doc().width as f64, app.session.doc().height as f64);
        let pts = [[w * 0.3, h * 0.35], [w * 0.5, h * 0.2], [w * 0.7, h * 0.4], [w * 0.55, h * 0.7], [w * 0.35, h * 0.6]];
        let spec = PathSpec {
            subpaths: vec![Subpath { anchors: catmull_rom_anchors(&pts, true), closed: true }],
            stroke: Some(PathStroke {
                brush_id: "comic-inker".into(),
                size: 14.0,
                color: [0.1, 0.1, 0.12],
                opacity: 1.0,
                seed: Some(9),
                brush: None,
                ..Default::default()
            }),
            fill: Some(PathFill { color: [0.3, 0.55, 1.0], opacity: 0.6, ..Default::default() }),
            ..Default::default()
        };
        let _ = app.session.execute(Command::CreatePathLayer { spec: Box::new(spec) });
        app.set_tool(onepaint_engine::Tool::Pen);
    }
    if frame == 3 && app.debug.panels {
        let o = app.canvas.panel_options;
        let _ = app.session.execute(Command::CreatePanelGrid {
            rows: 2,
            cols: 2,
            gutter: o.gutter as f64,
            margin: o.margin as f64,
            border: o.border as f64,
        });
        if let Some((id, outline)) = app.session.panel_frames().into_iter().nth(3) {
            let (cx, cy) = (outline.iter().map(|p| p.x).sum::<f64>() / 4.0, outline.iter().map(|p| p.y).sum::<f64>() / 4.0);
            let _ = app.session.execute(Command::SplitPanel { id, a: [cx - 300.0, cy - 400.0], b: [cx + 300.0, cy + 400.0] });
        }
        // Ink across the first panel's frame: the art stops at it.
        if let Some((_, o)) = app.session.panel_frames().into_iter().next() {
            let y = (o[0].y + o[2].y) / 2.0;
            let _ = app.session.execute(Command::SetBrush { preset_id: "comic-inker".into() });
            let _ = app.session.execute(Command::SetBrushSize { size: 40.0 });
            app.set_color(Rgba::new(0.1, 0.1, 0.14, 1.0));
            let (x0, x1) = (o[0].x - 120.0, o[1].x + 120.0);
            for i in 0..=40 {
                let f = i as f64 / 40.0;
                let p = StrokePoint::at(x0 + (x1 - x0) * f, y + (f * 6.0).sin() * 80.0, 0.8, f * 600.0);
                if i == 0 { app.session.stroke_begin(p) } else { app.session.stroke_extend(&[p]) }
            }
            app.session.stroke_end();
        }
        app.set_tool(onepaint_engine::Tool::Panel);
    }
    if frame == 3 && app.debug.anim {
        let bg = app.session.doc().root[0].id().to_string();
        let _ = app.session.execute(Command::SetFrameRole { id: bg, role: Some("background".into()) });
        crate::timeline::toggle(app);
        let _ = app.session.execute(Command::SetAnimSlot { slot: 1 });
        if app.debug.tracks {
            let _ = app.session.execute(Command::ConvertToTracks);
            let _ = app.session.execute(Command::AddTrack);
            let t = onepaint_engine::anim::tracks_of(&app.session.doc().root);
            if let Some(tr) = t.iter().find(|t| t.sheets.as_ref().is_some_and(|s| s.len() > 1)) {
                let last = tr.sheets.as_ref().and_then(|s| s.last()).map(|f| f.id.clone()).unwrap_or_default();
                let _ = app.session.execute(Command::MoveSheet { id: last, column: 6 });
            }
            let mut a = app.session.anim_settings().clone();
            a.add_marker(2);
            (a.mark_in, a.mark_out) = (Some(1), Some(5));
            let _ = app.session.execute(Command::SetAnimation { settings: Box::new(a) });
            let _ = app.session.execute(Command::SetAnimSlot { slot: 3 });
        }
        if app.debug.pegs {
            let ids: Vec<String> = app.session.anim_frames().into_iter().map(|f| f.id).collect();
            app.timing.set_select_mode(true);
            app.timing.selected = ids.iter().skip(1).take(2).cloned().collect();
            if let Some(first) = ids.first() {
                let mut a = app.session.anim_settings().clone();
                a.out_of_pegs.insert(first.clone(), onepaint_engine::anim::Peg { dx: 120.0, dy: 40.0, rot: 0.3, scale: 1.2 });
                let _ = app.session.execute(Command::SetAnimation { settings: Box::new(a) });
                app.timing.set_peg_mode(true);
                app.timing.peg_target = Some(first.clone());
            }
        }
    }
    if frame == 3 && app.debug.transform {
        app.set_tool(onepaint_engine::Tool::Move);
        let p = onepaint_engine::transform::TransformParams { rotation: 0.25, sx: 0.8, sy: 0.8, dx: 60.0, dy: -40.0 };
        app.canvas.xform_about_centre(&mut app.session, |_| p);
    }
    if frame == 3 && app.debug.popover == Some(Popover::Filter) {
        let _ = app.session.execute(Command::BeginFilter { kind: "curves".into() });
        let s_curve = vec![
            onepaint_stroke::CurvePoint::new(0.0, 0.0),
            onepaint_stroke::CurvePoint::new(0.25, 0.12),
            onepaint_stroke::CurvePoint::new(0.75, 0.9),
            onepaint_stroke::CurvePoint::new(1.0, 1.0),
        ];
        let _ = app.session.execute(Command::UpdateFilter {
            params: onepaint_filters::Params { curve: Some(s_curve), curve_mode: Some("smooth".into()), ..Default::default() },
        });
    }
    if frame == 1
        && let Ok(m) = std::env::var("ONEPAINT_SLIDERS")
        && let Ok(mode) = serde_json::from_value::<crate::side_sliders::Mode>(serde_json::Value::String(m))
    {
        app.settings.side_sliders_mode = mode;
        app.settings.side_sliders_float = crate::side_sliders::Float { x: 300.0, y: 420.0, horizontal: true };
    }
    if frame == 3 && std::env::var("ONEPAINT_POPOVER").is_ok_and(|p| p == "update") {
        app.updater.show_sample();
    }
    if frame == 3 && app.debug.popover.is_some() {
        app.popover = app.debug.popover;
        app.settings_query = std::env::var("ONEPAINT_SEARCH").unwrap_or_default();
        if app.popover == Some(Popover::GradientOptions) {
            app.set_tool(onepaint_engine::Tool::Gradient);
            // Something to look at: three stops, one with a midpoint.
            use onepaint_filters::gradient_model::{ColorStop, StopSource};
            let mut mid = ColorStop::new(0.0, StopSource::Fg, [0.0; 3], 1.0);
            mid.mid = Some(0.3);
            app.canvas.gradient.stops = vec![
                mid,
                ColorStop::new(0.6, StopSource::Fixed, [0.95, 0.75, 0.2], 1.0),
                ColorStop::new(1.0, StopSource::Bg, [1.0; 3], 0.0),
            ];
        }
        // `mix` shows the Colour panel's Mix grid (in memory; not saved).
        if std::env::var("ONEPAINT_POPOVER").as_deref() == Ok("mix") {
            app.settings.color_mix_mode = true;
        }
    }
    if frame == 8 && app.debug.popover == Some(Popover::BrushStudio) {
        let lin = app.session.color().to_linear_premul();
        let b = app.session.current_brush().clone();
        app.studio.scribble(&b, [lin[0], lin[1], lin[2]]);
    }
    let due = match app.debug.shot_at {
        Some(at) => frame > 12 && ctx.input(|i| i.time) >= at && app.debug.shot.is_some(),
        None => frame == 12 && app.debug.shot.is_some(),
    };
    if due {
        app.debug.shot_at = None;
        app.debug.frame = 13;
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
    }
    let active = app.debug.demo || app.debug.popover.is_some() || app.debug.shot.is_some();
    if active && (frame < 40 || app.debug.shot_at.is_some()) {
        ctx.request_repaint();
    }
    let shots: Vec<_> = ctx.input(|i| {
        i.raw.events.iter().filter_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }).collect()
    });
    for img in shots {
        if let Some(path) = app.debug.shot.take() {
            let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
            match onepaint_formats::encode_png_rgba8(img.size[0] as u32, img.size[1] as u32, &rgba).map(|b| std::fs::write(&path, b)) {
                Ok(Ok(())) => log::info!("screenshot saved to {path}"),
                e => log::error!("screenshot failed: {e:?}"),
            }
            if app.debug.exit {
                // A scripted run never asks to save its demo drawing.
                app.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

fn dock_demo(app: &mut App, mode: &str) {
    use crate::layout::{DockSide, Orientation, PanelId, Placement};
    let l = &mut app.layout;
    let ids = app.session.doc().layer_ids();
    app.layer_picks = ids.iter().rev().take(2).cloned().collect();
    if mode == "float" {
        l.toolbar.orientation = Orientation::Vertical;
        l.toolbar.pos = Some([300.0, 90.0]);
        l.set_placement(PanelId::Align, Placement::Float { x: 760.0, y: 160.0 }, None);
        l.join_group(PanelId::Color, PanelId::Align, egui::Rect::from_min_size(egui::pos2(760.0, 160.0), egui::vec2(300.0, 420.0)));
        l.set_open(PanelId::Align, true);
        l.set_open(PanelId::Color, true);
        return;
    }
    l.tools_dock = Some(DockSide::Left);
    l.set_placement(PanelId::Layers, Placement::Dock { side: DockSide::Right }, Some(0));
    l.set_placement(PanelId::Brush, Placement::Dock { side: DockSide::Left }, None);
    l.set_placement(PanelId::Align, Placement::Float { x: 520.0, y: 120.0 }, None);
    for id in [PanelId::Layers, PanelId::Properties, PanelId::Brush, PanelId::Align] {
        l.set_open(id, true);
    }
    if mode == "narrow" {
        // Both docks at their narrowest: nothing in them may be cut off.
        l.width = [crate::layout::DOCK_MIN_W; 2];
    }
}

/// A vector layer: a gradient rectangle under a plain stroke, an ellipse
/// and a dashed line, two of them selected (or the ellipse's points).
/// The scene's rectangle and ellipse with a wall between them, joined by an
/// elbow connector with an arrowhead, and a second connector jumping it.
fn connectors(mut specs: Vec<onepaint_stroke::bezier::PathSpec>, w: f64, h: f64) -> Vec<onepaint_stroke::bezier::PathSpec> {
    use onepaint_engine::vector::connectors::{closest_pair, route_connector};
    use onepaint_stroke::arrowheads::{ArrowHead, ArrowHeadKind};
    use onepaint_stroke::bezier::{PathAnchor, PathSpec, PathStroke, StrokeKind, Subpath};
    use onepaint_stroke::connector::{ConnectorRoute, ConnectorSpec};
    specs.truncate(2);
    for (s, id) in specs.iter_mut().zip(["a", "b"]) {
        s.id = Some(id.into());
    }
    let line = |id: &str, pts: [[f64; 2]; 2], c: ConnectorSpec| PathSpec {
        id: Some(id.into()),
        subpaths: vec![Subpath { closed: false, anchors: pts.map(|p| PathAnchor::corner(p[0], p[1])).to_vec() }],
        stroke: Some(PathStroke {
            kind: Some(StrokeKind::Plain),
            size: 5.0,
            color: [0.1, 0.1, 0.12],
            opacity: 1.0,
            end_head: Some(ArrowHead::new(ArrowHeadKind::Triangle)),
            ..Default::default()
        }),
        connector: Some(c),
        ..Default::default()
    };
    let [from, to] = closest_pair(&specs[0], "a", &specs[1], "b").map_or([None, None], |e| e.map(Some));
    let k1 = ConnectorSpec { from, to, radius: Some(20.0), ..Default::default() };
    let k1 = line("k1", [[0.0, 0.0], [w, h]], k1);
    let k1 = route_connector(&k1, &specs, 2).unwrap_or(k1);
    let k2 = ConnectorSpec { route: ConnectorRoute::Straight, jumps: true, ..Default::default() };
    let mid =
        k1.subpaths[0].anchors.windows(2).map(|p| [(p[0].x + p[1].x) / 2.0, (p[0].y + p[1].y) / 2.0]).nth(1).unwrap_or([w / 2.0, h / 2.0]);
    let k2 = line("k2", [[mid[0] - w * 0.2, mid[1] - h * 0.02], [mid[0] + w * 0.2, mid[1] + h * 0.02]], k2);
    specs.extend([k1, k2]);
    specs
}

fn vector_scene(app: &mut App, mode: &str) {
    let nodes = mode == "nodes";
    use onepaint_stroke::bezier::{
        Affine, Gradient, GradientKind, GradientStop, LineCap, PathAnchor, PathFill, PathSpec, PathStroke, StrokeKind, Subpath,
    };
    use onepaint_stroke::shape::{Shape, shape_to_subpath};
    let (w, h) = (app.session.doc().width as f64, app.session.doc().height as f64);
    let plain = |size: f64, color: [f32; 3]| PathStroke {
        kind: Some(StrokeKind::Plain),
        brush_id: "plain".into(),
        size,
        color,
        opacity: 1.0,
        ..Default::default()
    };
    let stop = |offset: f64, color: [f32; 3]| GradientStop { offset, color, opacity: 1.0, ..Default::default() };
    let rect = Shape::Rect { cx: w * 0.3, cy: h * 0.35, hw: w * 0.16, hh: h * 0.12, rot: 0.0 };
    let gradient = Gradient {
        kind: GradientKind::Linear,
        transform: Affine { a: w * 0.32, b: 0.0, c: 0.0, d: h * 0.24, e: w * 0.14, f: h * 0.23 },
        stops: vec![stop(0.0, [0.95, 0.35, 0.3]), stop(1.0, [0.25, 0.35, 0.95])],
        ..Default::default()
    };
    let specs = vec![
        PathSpec {
            subpaths: vec![shape_to_subpath(&rect)],
            fill: Some(PathFill { color: [1.0, 0.5, 0.2], opacity: 1.0, gradient: Some(gradient), ..Default::default() }),
            stroke: Some(plain(6.0, [0.1, 0.1, 0.12])),
            ..Default::default()
        },
        PathSpec {
            subpaths: vec![shape_to_subpath(&Shape::Ellipse {
                cx: if mode == "build" { w * 0.45 } else { w * 0.62 },
                cy: h * 0.55,
                rx: w * 0.14,
                ry: h * 0.1,
                rot: 0.3,
            })],
            fill: Some(PathFill { color: [0.2, 0.7, 0.45], opacity: 0.85, ..Default::default() }),
            ..Default::default()
        },
        PathSpec {
            subpaths: vec![shape_to_subpath(&Shape::Line { a: [w * 0.15, h * 0.75], b: [w * 0.85, h * 0.8] })],
            stroke: Some(PathStroke { cap: Some(LineCap::Round), dash: Some(vec![24.0, 16.0]), ..plain(8.0, [0.15, 0.15, 0.2]) }),
            ..Default::default()
        },
    ];
    let specs = if mode == "connect" { connectors(specs, w, h) } else { specs };
    let _ = app.session.execute(Command::CreateVectorLayer { name: None });
    let id = app.session.active().to_string();
    let _ = app.session.execute(Command::SetPathObjects { id: id.clone(), specs, tree: None, live: false });
    app.set_tool(onepaint_engine::Tool::SelectShape);
    app.canvas.vector.sync(&app.session);
    app.canvas.vector.sel = if nodes { vec![1] } else { vec![0, 1] };
    app.canvas.vector.nodes = nodes;
    app.canvas.vector.set_layer(&id);
    match mode {
        "connect" => {
            let _ =
                app.session.execute(Command::SetConnectorLabel { id: id.clone(), connector: "k1".into(), text: "Yes".into(), size: 40.0 });
            app.canvas.vector.sel = vec![2];
        }
        "aim" => {
            app.canvas.vector.sel = vec![0];
            app.canvas.vector.aiming = true;
        }
        "build" => app.canvas.vector.building = true,
        // Both shapes bent by one mesh, its grid shown.
        "distort" => {
            use onepaint_stroke::envelope::{Envelope, EnvelopeMode, box_frame};
            let mut specs = app.session.paths(&id);
            crate::vtools::set_mode(&mut app.canvas.vector, crate::vtools::Mode::Distort);
            if let Some(b) = onepaint_engine::vector::select::geometry_box(&specs[..2]) {
                let mut env = Envelope::flat(box_frame(b), EnvelopeMode::Mesh, 2, 3);
                env.group = Some("demo".into());
                for (k, dx, dy) in [(1, 0.0, -0.25), (2, 0.0, 0.2), (5, 0.05, 0.15), (11, 0.12, 0.1)] {
                    env.pts[k][0] += dx * b[2];
                    env.pts[k][1] += dy * b[3];
                }
                for s in &mut specs[..2] {
                    *s = onepaint_stroke::effects::with_envelope(s, &env);
                }
                let _ = app.session.execute(Command::SetPathObjects { id: id.clone(), specs, tree: None, live: false });
            }
        }
        // The rectangle and the ellipse bent by one set of pins.
        "puppet" => {
            use onepaint_stroke::puppet::Puppet;
            crate::vtools::set_mode(&mut app.canvas.vector, crate::vtools::Mode::Puppet);
            let mut specs = app.session.paths(&id);
            let mut warp = Puppet { group: Some("demo".into()), ..Default::default() };
            for (x, y) in [(0.16, 0.26), (0.3, 0.35), (0.44, 0.44)] {
                warp = warp.with_pin([w * x, h * y]).unwrap_or(warp);
            }
            warp = warp.with_pin_at(0, [w * 0.14, h * 0.4]).with_pin_at(2, [w * 0.48, h * 0.3]);
            for s in specs.iter_mut().take(2) {
                *s = onepaint_stroke::effects::with_puppet(s, &warp);
            }
            let _ = app.session.execute(Command::SetPathObjects { id: id.clone(), specs, tree: None, live: false });
            let sel = app.canvas.vector.sel.clone();
            app.canvas.vector.pin = Some((id.clone(), sel, 2));
        }
        // The rectangle and the ellipse, small, six times round a circle.
        "repeat" => {
            use onepaint_engine::vector::repeat::RepeatKind;
            crate::vtools::set_mode(&mut app.canvas.vector, crate::vtools::Mode::Repeat);
            let m = onepaint_stroke::bezier::Affine { a: 0.3, d: 0.3, e: w * 0.4, f: h * 0.02, ..Default::default() };
            let specs = app.session.paths(&id).iter().take(2).map(|s| onepaint_stroke::bezier::affine(s, &m)).collect();
            let _ = app.session.execute(Command::SetPathObjects { id: id.clone(), specs, tree: None, live: false });
            app.canvas.vector.select(&id, vec![0, 1]);
            crate::vrepeat::make(app, RepeatKind::Radial, 0.0);
        }
        // Six curves: art, scatter and pattern brushes, one see-through; the
        // leaves are selected.
        "art" => {
            let names = ["taper", "leaves", "chain", "confetti", "zigzag", "comet"];
            let colours = [[0.2, 0.3, 0.8], [0.15, 0.55, 0.3], [0.75, 0.45, 0.1], [0.0; 3], [0.7, 0.2, 0.5], [0.85, 0.3, 0.2]];
            let curve = |i: usize| {
                let y = h * (0.12 + 0.15 * i as f64);
                let a = PathAnchor { out_x: Some(w * 0.25), out_y: Some(h * 0.18), ..PathAnchor::corner(w * 0.12, y) };
                let b = PathAnchor { in_x: Some(-w * 0.25), in_y: Some(-h * 0.18), ..PathAnchor::corner(w * 0.88, y) };
                Subpath { closed: false, anchors: vec![a, b] }
            };
            let one = |(i, (name, c)): (usize, (&str, [f32; 3]))| {
                let art = onepaint_stroke::art_presets::art_preset(&format!("builtin:{name}")).map(std::sync::Arc::new);
                let opacity = if name == "chain" { 0.5 } else { 1.0 };
                let stroke = PathStroke { art, seed: Some(7), opacity, ..plain(44.0, c) };
                PathSpec { subpaths: vec![curve(i)], stroke: Some(stroke), ..Default::default() }
            };
            let specs = names.into_iter().zip(colours).enumerate().map(one).collect();
            let _ = app.session.execute(Command::SetPathObjects { id: id.clone(), specs, tree: None, live: false });
            app.canvas.vector.select(&id, vec![1]);
        }
        // The rectangle and the ellipse drawn with six-way symmetry on.
        "symmetry" => {
            use onepaint_engine::{Symmetry, SymmetryMode};
            let _ = app
                .session
                .execute(Command::SetSymmetry { symmetry: Symmetry { mode: SymmetryMode::Radial, radial_count: 6, ..Default::default() } });
            let m = onepaint_stroke::bezier::Affine { a: 0.3, d: 0.3, e: w * 0.4, f: h * 0.02, ..Default::default() };
            let two: Vec<PathSpec> = app.session.paths(&id).iter().take(2).map(|s| onepaint_stroke::bezier::affine(s, &m)).collect();
            let specs = two.into_iter().flat_map(|s| app.session.with_symmetry(s)).map(|s| PathSpec { id: None, ..s }).collect();
            let _ = app.session.execute(Command::SetPathObjects { id: id.clone(), specs, tree: None, live: false });
            app.canvas.vector.select(&id, vec![0]);
        }
        // The first two blended along a curve.
        "blend" => {
            let arc = Subpath {
                closed: false,
                anchors: vec![
                    PathAnchor { out_x: Some(w * 0.2), out_y: Some(-h * 0.35), ..PathAnchor::corner(w * 0.2, h * 0.5) },
                    PathAnchor { in_x: Some(-w * 0.2), in_y: Some(h * 0.35), ..PathAnchor::corner(w * 0.8, h * 0.5) },
                ],
            };
            let mut specs = app.session.paths(&id);
            specs.push(PathSpec { subpaths: vec![arc], ..Default::default() });
            let _ = app.session.execute(Command::SetPathObjects { id: id.clone(), specs, tree: None, live: false });
            crate::vtools::set_mode(&mut app.canvas.vector, crate::vtools::Mode::Blend);
            crate::vblend::make(app, 0.0);
            let last = app.session.paths(&id).len() - 1;
            app.canvas.vector.sel.push(last);
            crate::vblend::act(app, crate::vblend::Act::Spine, 0.0);
        }
        "props" => {
            crate::dock::set_panel_open(app, crate::layout::PanelId::Layers, false);
            crate::dock::set_panel_open(app, crate::layout::PanelId::Properties, true);
        }
        // V4: the first two in a group, worked on inside (isolation), the
        // shapes listed in Layers.
        "isolate" => {
            crate::vops::group(app, false, 0.0);
            let g = onepaint_engine::vector::edit::list_groups(app.session.vector_tree(&id).as_deref());
            if let Some(g) = g.first() {
                app.canvas.vector.isolation =
                    Some(crate::vselect::Isolation { group: g.group.id.clone(), name: g.group.name.clone(), symbol: None });
            }
            app.canvas.vector.sel = vec![1];
            app.vector_rows.open.insert(id.clone());
        }
        // Spec 67: acting unlicensed, Select Shape asks for a licence.
        "locked" => {
            app.as_unlicensed = true;
            app.set_tool(onepaint_engine::Tool::SelectShape);
            // Held up for the screenshot.
            if let Some(l) = app.locked.as_mut() {
                l.1 = f64::MAX;
            }
        }
        // V7: type on the ellipse.
        "textpath" => {
            app.set_tool(onepaint_engine::Tool::SelectShape);
            app.canvas.vector.sync(&app.session);
            app.canvas.vector.sel = vec![1];
            crate::text_shapes::type_on_path(app, 0.0);
            if let Some(te) = app.canvas.text_edit.as_mut() {
                te.spec.text = "onepaint sets type along any path".into();
                te.spec.font_size_px = 80.0;
                crate::text_ui::apply(app);
            }
        }
        // V8: zoomed in on the type, for sharp zoom (with ONEPAINT_SHOT_AT).
        "sharp" => {
            app.set_tool(onepaint_engine::Tool::SelectShape);
            app.canvas.vector.sync(&app.session);
            app.canvas.vector.sel = vec![1];
            crate::text_shapes::type_on_path(app, 0.0);
            if let Some(te) = app.canvas.text_edit.as_mut() {
                te.spec.text = "sharp at any zoom".into();
                te.spec.font_size_px = 60.0;
                crate::text_ui::apply(app);
            }
            crate::text_ui::finish(app);
            app.set_tool(onepaint_engine::Tool::Brush);
            app.canvas.vector.sel.clear();
            // ONEPAINT_SHARP_STYLED=1: with a drop shadow on the type and paper.
            if std::env::var_os("ONEPAINT_SHARP_STYLED").is_some() {
                let id = app.session.active().to_string();
                let styles = serde_json::json!({"fillOpacity": 1.0, "effects": [
                    {"kind": "drop-shadow", "enabled": true, "opacity": 0.6, "color": "#3050c0", "angle": 120.0, "distance": 4.0, "size": 2.0}
                ]});
                let props = onepaint_engine::LayerProps { styles: Some(Some(styles)), ..Default::default() };
                let _ = app.session.execute(Command::SetLayerProps { id, props });
                let paper = onepaint_doc::Paper { grain_id: "rough-tooth".into(), scale: None, strength: 0.85 };
                let _ = app.session.execute(Command::SetPaper { paper: Some(paper) });
            }
            app.canvas.zoom_debug(6.0, [0.735, 0.645]);
        }
        // V5: two artboards, the second picked under the Artboard tool.
        "artboards" => {
            use onepaint_doc::artboards::Artboard;
            let b = |id: &str, name: &str, r: [f64; 4]| Artboard {
                id: id.into(),
                name: name.into(),
                x: r[0],
                y: r[1],
                width: r[2],
                height: r[3],
            };
            let boards =
                vec![b("a1", "Cover", [w * 0.08, h * 0.12, w * 0.4, h * 0.6]), b("a2", "Story", [w * 0.55, h * 0.2, w * 0.3, h * 0.65])];
            let _ = app.session.execute(Command::SetArtboards { artboards: boards });
            app.set_tool(onepaint_engine::Tool::Artboard);
            app.canvas.boards.selected = Some("a2".into());
        }
        _ => {}
    }
}
