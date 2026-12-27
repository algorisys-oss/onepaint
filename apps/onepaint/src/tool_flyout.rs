//! Tool buttons that hold a group of tools (happypaint v0.259.0,
//! `tool-flyout.tsx`), like Illustrator's toolbox: the button shows the tool
//! in use, or the group's last one, and a corner mark says there are more.
//! A click picks it; a click while it is in use opens the group, and so do
//! a long press (touch and pen) and a right-click.

use crate::App;
use egui::{Area, Id, Order, Pos2, Rect, Shape, Ui, pos2, vec2};
use onepaint_engine::Tool;
use onepaint_stroke::shape::ShapeKind;
use onepaint_ui_kit::{Tokens, icons, widgets};

const LONG_PRESS_SECS: f64 = 0.45;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fly {
    Draw,
    Shapes,
    Modify,
}

/// One tool in a flyout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Pen,
    Curvature,
    Shape(ShapeKind),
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
];

impl Fly {
    pub fn entries(self) -> &'static [Entry] {
        match self {
            Fly::Draw => DRAW,
            Fly::Shapes => SHAPES,
            Fly::Modify => MODIFY,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Fly::Draw => "Draw",
            Fly::Shapes => "Shapes",
            Fly::Modify => "Modify",
        }
    }

    /// Its name in the layout file.
    pub fn id(self) -> &'static str {
        match self {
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
    let v = &app.canvas.vector;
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
        Pick::Cut | Pick::Width | Pick::Builder => {
            app.set_tool(Tool::SelectShape);
            // Locked without a licence; the prompt says so.
            if app.session.tool() != Tool::SelectShape || active(app, p) {
                return;
            }
            // Take the tool change now, or the next frame's sync clears the mode.
            app.canvas.vector.sync(&app.session);
            match p {
                Pick::Cut => crate::vcut::toggle(app, now),
                Pick::Width => crate::vwidth::toggle(app, now),
                _ => crate::vops::toggle_builder(app, now),
            }
        }
    }
}

/// The tool a group's button shows: the one in use, the last one picked
/// from it, or its first.
pub fn face(app: &App, f: Fly) -> &'static Entry {
    let all = f.entries();
    let last = app.layout.flyouts.get(f.id());
    all.iter().find(|e| active(app, e.pick)).or_else(|| all.iter().find(|e| last.is_some_and(|k| k == e.key))).unwrap_or(&all[0])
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
    let height = f.entries().len() as f32 * 28.0 + 40.0;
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
            for e in f.entries() {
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
