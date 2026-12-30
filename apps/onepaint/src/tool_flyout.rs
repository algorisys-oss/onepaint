//! Tool buttons that hold a group of tools (happypaint v0.259.0,
//! `tool-flyout.tsx`), like Illustrator's toolbox: the button shows the tool
//! in use, or the group's last one, and a corner mark says there are more.
//! A click picks it; a click while it is in use opens the group, and so do
//! a long press (touch and pen) and a right-click.

use crate::App;
use crate::vtools::{self, Mode};
use egui::{Area, Id, Order, Pos2, Rect, Shape, Ui, pos2, vec2};
use onepaint_engine::Tool;
use onepaint_stroke::shape::ShapeKind;
use onepaint_ui_kit::{Tokens, icons, widgets};

const LONG_PRESS_SECS: f64 = 0.45;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fly {
    Select,
    Draw,
    Shapes,
    Modify,
    Type,
    /// Pan and Zoom, in both docks.
    Navigate,
}

/// One tool in a flyout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Pen,
    Curvature,
    Shape(ShapeKind),
    /// Select Shape in one of its modes.
    Mode(Mode),
    Tool(Tool),
    Cut,
    Width,
    Builder,
}

pub struct Entry {
    pub pick: Pick,
    /// What the layout file remembers it by (happypaint's key).
    pub key: &'static str,
    pub label: &'static str,
    pub tip: &'static str,
    pub icon: &'static str,
}

const fn entry(pick: Pick, key: &'static str, label: &'static str, icon: &'static str, tip: &'static str) -> Entry {
    Entry { pick, key, label, tip, icon }
}

const SELECT: &[Entry] = &[
    entry(
        Pick::Mode(Mode::Select),
        "select",
        "Select shape",
        "mouse-pointer-2",
        "Select shape (V) — click a shape to select it (Shift adds), drag to move; double-click a path to edit its points",
    ),
    entry(
        Pick::Mode(Mode::Direct),
        "direct",
        "Direct select",
        "square-mouse-pointer",
        "Direct select (A) — click a shape to edit its points straight away; drag a point or handle to reshape",
    ),
    entry(
        Pick::Mode(Mode::Group),
        "group",
        "Group select",
        "mouse-pointer-click",
        "Group select — click picks one shape inside its group; click it again for the whole group, again for the group around that",
    ),
    entry(Pick::Mode(Mode::Lasso), "lasso", "Lasso", "lasso", "Lasso — draw round shapes to select them (Shift adds)"),
];

const TYPE: &[Entry] = &[
    entry(Pick::Tool(Tool::Text), "text", "Text", "type", "Text (T) — click empty to add; click to edit; drag to move"),
    entry(
        Pick::Mode(Mode::TypePath),
        "typepath",
        "Type on a path",
        "text-path",
        "Type on a path — click the outline of a shape or line to put text along it",
    ),
];

const NAVIGATE: &[Entry] = &[
    entry(
        Pick::Tool(Tool::Hand),
        "pan",
        "Pan",
        "hand",
        "Pan (H) — drag to move the canvas. Hold Space with any tool, or drag with the middle mouse button",
    ),
    entry(
        Pick::Tool(Tool::Zoom),
        "zoom",
        "Zoom",
        "zoom-in",
        "Zoom — click to zoom in, Alt+click to zoom out; drag right or left to zoom smoothly about where you pressed",
    ),
];

const DRAW: &[Entry] = &[
    entry(Pick::Pen, "pen", "Pen", "pen-tool", "Pen (P) — click for corners, drag for curves"),
    entry(
        Pick::Curvature,
        "curvature",
        "Curvature",
        "spline",
        "Curvature — click through points and a smooth curve is fitted through them",
    ),
    entry(
        Pick::Shape(ShapeKind::Pencil),
        "pencil",
        "Pencil",
        "pencil",
        "Pencil (Shift+N) — draw freehand; the line becomes an editable path",
    ),
    entry(
        Pick::Mode(Mode::Smooth),
        "smooth",
        "Smooth",
        "waves",
        "Smooth — drag along a path to smooth that part with fewer points; drag again for smoother. Works on the selection, or on any shape if none is selected",
    ),
    entry(
        Pick::Mode(Mode::Erase),
        "erase",
        "Path Eraser",
        "eraser",
        "Path Eraser — drag across a path to erase that part of its outline; a closed shape opens, a line splits",
    ),
    entry(
        Pick::Mode(Mode::Join),
        "join",
        "Join",
        "merge",
        "Join — drag from one open end of a path to another to join them; to the same path’s other end to close it",
    ),
    entry(
        Pick::Shape(ShapeKind::Blob),
        "blob",
        "Blob Brush",
        "paintbrush",
        "Blob Brush — paint a filled shape that merges with the same-coloured shape it touches",
    ),
];

const SHAPES: &[Entry] = &[
    entry(
        Pick::Shape(ShapeKind::Rect),
        "rect",
        "Rectangle",
        "square",
        "Rectangle (U) — drag to draw; Shift constrains, Alt draws from the centre",
    ),
    entry(
        Pick::Shape(ShapeKind::Ellipse),
        "ellipse",
        "Ellipse",
        "circle",
        "Ellipse (U) — drag to draw; Shift constrains, Alt draws from the centre",
    ),
    entry(
        Pick::Shape(ShapeKind::Polygon),
        "polygon",
        "Polygon",
        "hexagon",
        "Polygon (U) — drag to draw; Shift constrains, Alt draws from the centre",
    ),
    entry(Pick::Shape(ShapeKind::Star), "star", "Star", "star", "Star (U) — drag to draw; Shift constrains, Alt draws from the centre"),
    entry(Pick::Shape(ShapeKind::Line), "line", "Line", "slash", "Line (U) — drag to draw; Shift constrains, Alt draws from the centre"),
    entry(
        Pick::Shape(ShapeKind::Arc),
        "arc",
        "Arc",
        "shape-arc",
        "Arc — drag from one end to the other: a quarter curve; Shift: a quarter circle",
    ),
    entry(
        Pick::Shape(ShapeKind::Spiral),
        "spiral",
        "Spiral",
        "shape-spiral",
        "Spiral — drag out from the centre; Segments and Decay in the tool options",
    ),
    entry(
        Pick::Shape(ShapeKind::Grid),
        "grid",
        "Rectangular grid",
        "grid-3x3",
        "Rectangular grid — drag a box split into columns and rows; Shift: square, Alt: from the centre",
    ),
];

const MODIFY: &[Entry] = &[
    entry(
        Pick::Cut,
        "cut",
        "Scissors and Knife",
        "scissors",
        "Scissors and Knife (C) — click a path to cut it there; drag across shapes to slice them",
    ),
    entry(Pick::Width, "width", "Width", "move-horizontal", "Width (Shift+W) — drag on a stroke to make it wider or thinner there"),
    entry(
        Pick::Builder,
        "builder",
        "Shape Builder",
        "shapes",
        "Shape Builder (Shift+M) — select shapes, then drag across their pieces to merge them; Alt deletes pieces",
    ),
    entry(
        Pick::Mode(Mode::Free),
        "free",
        "Free Transform",
        "move-3d",
        "Free Transform — drag a corner to resize, the top knob to turn, a side handle across to stretch or along to slant (shear). Shift: keep proportions / scale or shear only · Alt: from the centre",
    ),
    entry(
        Pick::Mode(Mode::Rotate),
        "rotate",
        "Rotate",
        "rotate-cw",
        "Rotate — drag to turn the selected shapes about their centre; click first to set another centre. Shift: 15° steps",
    ),
    entry(
        Pick::Mode(Mode::Reflect),
        "reflect",
        "Reflect",
        "flip-horizontal-2",
        "Reflect — drag to mirror the selected shapes across a line through their centre, pointing at the cursor; click first to move the line. Shift: 45° steps",
    ),
    entry(
        Pick::Mode(Mode::Scale),
        "scale",
        "Scale",
        "scaling",
        "Scale — drag away from or towards the centre to grow or shrink the selected shapes; click first to set another centre. Shift: keep proportions",
    ),
    entry(
        Pick::Mode(Mode::Distort),
        "distort",
        "Distort",
        "shape-distort",
        "Distort — drag a point of the grid over the selected shapes to bend them: Free (four corners), Perspective (four corners; straight lines stay straight) or Mesh (a grid of points). It stays editable: change or reset it later, or Expand it to plain points",
    ),
    entry(
        Pick::Mode(Mode::Blend),
        "blend",
        "Blend",
        "shape-blend",
        "Blend — click one shape, then another: in-between shapes go from one to the other (shape, colour, size). It stays live: edit an end and the steps follow. Or select shapes and press Ctrl+Alt+B",
    ),
    entry(
        Pick::Mode(Mode::Puppet),
        "puppet",
        "Puppet Warp",
        "shape-puppet",
        "Puppet Warp — select shapes, then click on them to add pins and drag a pin to bend them like rubber; pins left alone hold their part in place. Alt+click a pin to remove it. It stays editable: move the pins later, Reset or Expand",
    ),
    entry(
        Pick::Mode(Mode::Repeat),
        "repeat",
        "Repeat",
        "shape-repeat",
        "Repeat — select shapes, then pick Radial, Grid or Mirror: live copies laid out round a centre, in rows and columns, or mirrored. Edit a shape and its copies follow; change the count, radius or gaps later, Release or Expand",
    ),
];

impl Fly {
    pub const ALL: [Fly; 6] = [Fly::Select, Fly::Draw, Fly::Shapes, Fly::Modify, Fly::Type, Fly::Navigate];

    pub fn entries(self) -> &'static [Entry] {
        match self {
            Fly::Select => SELECT,
            Fly::Type => TYPE,
            Fly::Navigate => NAVIGATE,
            Fly::Draw => DRAW,
            Fly::Shapes => SHAPES,
            Fly::Modify => MODIFY,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Fly::Select => "Select",
            Fly::Type => "Type",
            Fly::Navigate => "Navigate",
            Fly::Draw => "Draw",
            Fly::Shapes => "Shapes",
            Fly::Modify => "Modify",
        }
    }

    /// Its name in the layout file.
    pub fn id(self) -> &'static str {
        match self {
            Fly::Select => "select",
            Fly::Type => "type",
            Fly::Navigate => "navigate",
            Fly::Draw => "draw",
            Fly::Shapes => "shapes",
            Fly::Modify => "modify",
        }
    }
}

/// The open group and a press that may become a long one.
#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    pub open: Option<(Fly, Rect)>,
    press: Option<(Fly, f64)>,
    /// This press opened the group: the click that ends it does nothing.
    held: bool,
}

/// None of Select Shape's modes (cut, width, Shape Builder) is on.
pub fn no_mode(app: &App) -> bool {
    plain(&app.canvas.vector)
}

pub fn plain(v: &crate::vselect::VectorState) -> bool {
    !(v.cutting || v.widthing || v.building)
}

/// Is `p` the tool in use now?
pub fn active(app: &App, p: Pick) -> bool {
    let (tool, v) = (app.session.tool(), &app.canvas.vector);
    let o = &app.canvas.options;
    match p {
        Pick::Pen => tool == Tool::Pen && !o.pen_curvature,
        Pick::Curvature => tool == Tool::Pen && o.pen_curvature,
        Pick::Shape(k) => tool == Tool::Shape && o.shape_kind == k,
        Pick::Mode(m) => tool == Tool::SelectShape && no_mode(app) && v.mode == m,
        Pick::Tool(t) => tool == t,
        Pick::Cut => tool == Tool::SelectShape && v.cutting,
        Pick::Width => tool == Tool::SelectShape && v.widthing,
        Pick::Builder => tool == Tool::SelectShape && v.building,
    }
}

pub fn choose(app: &mut App, p: Pick, now: f64) {
    match p {
        Pick::Pen | Pick::Curvature => {
            app.set_tool(Tool::Pen);
            app.canvas.options.pen_curvature = p == Pick::Curvature;
        }
        Pick::Shape(kind) => {
            app.set_tool(Tool::Shape);
            app.canvas.options.shape_kind = kind;
        }
        Pick::Mode(m) => {
            vtools::pick(app, m);
        }
        Pick::Tool(t) => app.set_tool(t),
        Pick::Cut | Pick::Width | Pick::Builder => {
            app.set_tool(Tool::SelectShape);
            // Locked without a licence; the prompt says so.
            if app.session.tool() != Tool::SelectShape || active(app, p) {
                return;
            }
            // Take the tool change now, or the next frame's sync clears the mode.
            app.canvas.vector.sync(&app.session);
            vtools::set_mode(&mut app.canvas.vector, Mode::Select);
            match p {
                Pick::Cut => crate::vcut::toggle(app, now),
                Pick::Width => crate::vwidth::toggle(app, now),
                _ => crate::vops::toggle_builder(app, now),
            }
        }
    }
}

/// The group's tools that Customise toolbar leaves in the dock.
pub fn visible(app: &App, f: Fly) -> Vec<&'static Entry> {
    f.entries().iter().filter(|e| !crate::customise_dock::hidden(app, &format!("{}:{}", f.id(), e.key))).collect()
}

/// The tool a group's button shows: the one in use, the last one picked
/// from it, or its first.
/// Tools hidden in Customise toolbar are left out.
pub fn face(app: &App, f: Fly) -> &'static Entry {
    let shown = visible(app, f);
    let all = if shown.is_empty() { f.entries().iter().collect() } else { shown };
    let last = app.layout.flyouts.get(f.id());
    all.iter().find(|e| active(app, e.pick)).or_else(|| all.iter().find(|e| last.is_some_and(|k| k == e.key))).copied().unwrap_or(all[0])
}

fn take(app: &mut App, f: Fly, e: &Entry, now: f64) {
    if app.layout.flyouts.get(f.id()).is_none_or(|k| k != e.key) {
        app.layout.flyouts.insert(f.id().to_string(), e.key.to_string());
        app.layout.save();
    }
    app.toolbar.fly.open = None;
    choose(app, e.pick, now);
}

/// Its button's name for screen readers: the tool, and the group it opens.
pub fn label(f: Fly, e: &Entry) -> String {
    format!("{} ({} tools)", e.label, f.title())
}

/// The group's button on the tool bar.
pub fn button(app: &mut App, ui: &mut Ui, f: Fly, size: f32, icon: f32) {
    let now = ui.input(|i| i.time);
    let e = face(app, f);
    let on = active(app, e.pick);
    let tip = format!("{} · click again, press and hold or right-click for the {} tools", e.tip, f.title());
    let r = icons::sized_button(ui, e.icon, size, icon, on, &label(f, e), &tip);
    let t = Tokens::get(ui.ctx());
    let c = r.rect.right_bottom() - vec2(3.0, 3.0);
    let mark = vec![c, c - vec2(4.0, 0.0), c - vec2(0.0, 4.0)];
    ui.painter().add(Shape::convex_polygon(mark, if on { t.accent } else { t.fg_muted }, egui::Stroke::NONE));

    let state = &mut app.toolbar.fly;
    // A finger or a pen held on it opens the group. The touch can end a
    // frame before the button does, so only the button ends the press.
    let mine = state.press.is_some_and(|(g, _)| g == f);
    if r.is_pointer_button_down_on() && (mine || ui.input(|i| i.any_touches())) {
        match state.press.filter(|_| mine) {
            Some((_, at)) if now - at >= LONG_PRESS_SECS && !state.held => (state.open, state.held) = (Some((f, r.rect)), true),
            Some(_) => {}
            None => (state.press, state.held) = (Some((f, now)), false),
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
    } else if mine {
        state.press = None;
        if std::mem::take(&mut state.held) {
            return;
        }
    }
    if r.secondary_clicked() {
        state.open = Some((f, r.rect));
    } else if r.clicked() {
        if state.open.is_some_and(|(g, _)| g == f) {
            state.open = None;
        } else if on {
            state.open = Some((f, r.rect));
        } else {
            take(app, f, e, now);
        }
    }
}

/// The open group: every tool by name, beside its button (`below` a
/// horizontal bar, else on the side with room).
pub fn show(app: &mut App, ctx: &egui::Context, below: bool) {
    let Some((f, at)) = app.toolbar.fly.open else { return };
    let now = ctx.input(|i| i.time);
    let view = ctx.content_rect();
    let entries = visible(app, f);
    let height = entries.len() as f32 * 28.0 + 40.0;
    let (p, pivot): (Pos2, _) = if below && at.bottom() + height > view.bottom() {
        (at.left_top() - vec2(0.0, 6.0), egui::Align2::LEFT_BOTTOM)
    } else if below {
        (at.left_bottom() + vec2(0.0, 6.0), egui::Align2::LEFT_TOP)
    } else if at.right() + 240.0 > view.right() {
        (pos2(at.left() - 8.0, at.top()), egui::Align2::RIGHT_TOP)
    } else {
        (pos2(at.right() + 8.0, at.top()), egui::Align2::LEFT_TOP)
    };
    let mut picked = None;
    let r = Area::new(Id::new("tool-flyout")).order(Order::Foreground).pivot(pivot).fixed_pos(p).constrain(true).show(ctx, |ui| {
        widgets::popover_frame(ui).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
            ui.set_width(180.0);
            widgets::section_label(ui, f.title());
            for e in entries {
                if row(ui, e, active(app, e.pick)) {
                    picked = Some(e);
                }
            }
        });
    });
    if let Some(e) = picked {
        take(app, f, e, now);
        return;
    }
    // A press anywhere else closes it (its own button handles its clicks).
    let away =
        ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|q| !r.response.rect.contains(q) && !at.contains(q)));
    if away {
        app.toolbar.fly.open = None;
    }
}

fn row(ui: &mut Ui, e: &Entry, on: bool) -> bool {
    let t = Tokens::get(ui.ctx());
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), egui::Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, format!("{} tool", e.label)));
    if on || r.hovered() {
        ui.painter().rect_filled(rect, t.radius_sm, if on { t.accent_soft } else { t.hover });
    }
    let fg = if on { t.accent } else { t.fg };
    icons::paint(ui, Rect::from_min_size(rect.min + vec2(6.0, 5.0), vec2(18.0, 18.0)), e.icon, 18.0, fg);
    ui.painter().text(
        pos2(rect.left() + 34.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        e.label,
        onepaint_ui_kit::theme::medium(13.0),
        t.fg,
    );
    r.on_hover_text(e.tip).clicked()
}
