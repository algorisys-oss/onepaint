//! The tool bar (happypaint `components/toolbar/toolbar.tsx`): every tool
//! has a button. It floats where you drag it by its grip, flips between a
//! horizontal and a vertical grid (double-click the grip), docks to a side
//! as a full-height rail, and resizes by whole button columns. Narrow
//! windows turn it into a scrolling strip above the status bar.

use crate::layout::{self, DockSide, Orientation};
use crate::tool_flyout::{self, Fly, Pick};
use crate::{App, Popover, dock};
use egui::{Align2, Area, Id, Order, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};
use onepaint_engine::Tool;
use onepaint_ui_kit::widgets::{self, glass_frame};
use onepaint_ui_kit::{Tokens, icons};

/// Button size; a cell is this plus the gap (`layout::TOOL_CELL`).
const BTN: f32 = 28.0;
/// The icon inside it.
const ICON: f32 = 18.0;
const GAP: f32 = layout::TOOL_CELL - BTN;
/// The frame's inner margin.
const PAD: f32 = 4.0;
/// Room above each group in a vertical bar.
const GROUP_GAP: f32 = 6.0;
/// The grip's thickness across the bar.
const GRIP: f32 = 14.0;
/// Margin from the window edges.
const M: f32 = 12.0;
/// Height of the compact strip.
const STRIP_H: f32 = 46.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Item {
    Tool(Tool, &'static str, &'static str),
    /// Undo and redo, when the side sliders (which carry them) are off.
    Undo,
    Redo,
    ClearLayer,
    Zen,
    /// What is left on the nib, in dip-ink mode (last, so nothing shifts).
    Ink,
    Sep,
    /// The vector toolbox's heading (vertical bars).
    Kind,
    /// A button that holds a group of vector tools.
    Fly(Fly),
    Connector,
}

/// The paint dock, in short groups like Krita's toolbox (happypaint
/// v0.258.5): paint, transform, vector and text, layout, selection,
/// history, canvas.
const ITEMS: &[Item] = &[
    Item::Tool(Tool::Brush, "brush", "Brush (B)"),
    Item::Tool(Tool::Eraser, "eraser", "Eraser (E)"),
    Item::Tool(Tool::Smudge, "fingerprint", "Smudge (S)"),
    Item::Tool(Tool::Mixer, "palette", "Mixer brush (Shift+B)"),
    Item::Tool(Tool::Fill, "paint-bucket", "Fill (G)"),
    Item::Tool(Tool::Gradient, "droplet", "Gradient"),
    Item::Tool(Tool::Eyedropper, "pipette", "Eyedropper (I)"),
    Item::Sep,
    Item::Tool(Tool::Move, "move", "Move / transform (V)"),
    Item::Tool(Tool::Liquify, "waves", "Liquify"),
    Item::Sep,
    Item::Tool(Tool::Text, "type", "Text (T)"),
    Item::Tool(Tool::Pen, "pen-tool", "Pen (P)"),
    Item::Tool(Tool::Shape, "square", "Shape (U)"),
    Item::Tool(Tool::SelectShape, "mouse-pointer-2", "Select Shape (V or A on a vector layer)"),
    Item::Sep,
    Item::Tool(
        Tool::Artboard,
        "frame",
        "Artboard (Shift+C) — drag on the canvas to draw an artboard, drag one to move it (with its shapes), drag a handle to resize; each exports as its own file",
    ),
    Item::Tool(Tool::Panel, "layout-panel-top", "Panel (manga)"),
    Item::Sep,
    Item::Tool(Tool::SelectRect, "square-dashed", "Rectangle select (M)"),
    Item::Tool(Tool::SelectEllipse, "circle-dashed", "Ellipse select"),
    Item::Tool(Tool::SelectLasso, "lasso", "Lasso select (L)"),
    Item::Tool(Tool::SelectPoly, "pentagon", "Polygon select"),
    Item::Tool(Tool::SelectWand, "wand", "Magic wand (W)"),
    Item::Sep,
    Item::Undo,
    Item::Redo,
    Item::Sep,
    Item::Fly(Fly::Navigate),
    Item::ClearLayer,
    Item::Zen,
    Item::Ink,
];

/// The vector toolbox, on a vector layer (happypaint v0.259.0): the tools that
/// only paint pixels are gone; Move, Text, the Eyedropper, the selection
/// tools and Pan are in both.
const VECTOR_ITEMS: &[Item] = &[
    Item::Kind,
    Item::Fly(Fly::Select),
    Item::Tool(Tool::Move, "move", "Move / transform the layer (Ctrl+T)"),
    Item::Sep,
    Item::Fly(Fly::Draw),
    Item::Fly(Fly::Shapes),
    Item::Connector,
    Item::Fly(Fly::Modify),
    Item::Sep,
    Item::Fly(Fly::Type),
    Item::Tool(Tool::Eyedropper, "pipette", "Eyedropper (I)"),
    Item::Tool(
        Tool::Artboard,
        "frame",
        "Artboard (Shift+C) — drag on the canvas to draw an artboard, drag one to move it (with its shapes), drag a handle to resize; each exports as its own file",
    ),
    Item::Sep,
    Item::Tool(Tool::SelectRect, "square-dashed", "Rectangle select (M)"),
    Item::Tool(Tool::SelectEllipse, "circle-dashed", "Ellipse select"),
    Item::Tool(Tool::SelectLasso, "lasso", "Lasso select (L)"),
    Item::Tool(Tool::SelectPoly, "pentagon", "Polygon select"),
    Item::Tool(Tool::SelectWand, "wand", "Magic wand (W)"),
    Item::Sep,
    Item::Undo,
    Item::Redo,
    Item::Sep,
    Item::Fly(Fly::Navigate),
    Item::ClearLayer,
    Item::Zen,
    Item::Ink,
];

const CONNECTOR_LABEL: &str = "Connector — drag from one shape to another; the line follows when they move";
/// Height of the VECTOR heading; its row still takes a cell.
const KIND_H: f32 = 12.0;

impl Item {
    fn is_button(self) -> bool {
        !matches!(self, Item::Sep | Item::Kind)
    }
}

/// The Navigate group's button while it holds Pan.
#[cfg(test)]
pub const PAN_LABEL: &str = "Pan (Navigate tools)";
pub const GRIP_LABEL: &str = "Drag to move · double-click to flip orientation";

/// Tools without a button of their own, and how they are reached (none now).
#[cfg(test)]
pub const NO_BUTTON: &[(Tool, &str)] = &[];

/// The tools with their own button, and its accessible label.
#[cfg(test)]
pub fn tool_buttons() -> Vec<(Tool, &'static str)> {
    ITEMS
        .iter()
        .flat_map(|i| match i {
            Item::Tool(t, _, l) => vec![(*t, *l)],
            Item::Fly(f) => {
                let tool = |e: &tool_flyout::Entry| if let Pick::Tool(t) = e.pick { Some((t, e.label)) } else { None };
                f.entries().iter().filter_map(tool).collect()
            }
            _ => Vec::new(),
        })
        .collect()
}

/// The items this frame: undo and redo only when the side sliders are off.
fn items(app: &App) -> Vec<Item> {
    let (sliders, ink) = (app.settings.side_sliders, crate::dip_ink_ui::shown(app));
    let all = if crate::tool_dock::vector(app) { VECTOR_ITEMS } else { ITEMS };
    let vector = crate::tool_dock::vector(app);
    let mut out: Vec<Item> = all
        .iter()
        .copied()
        .filter(|i| !(sliders && matches!(i, Item::Undo | Item::Redo)) && (*i != Item::Ink || ink) && !(vector && left_out(app, *i)))
        .collect();
    // A group with every tool hidden leaves no gap.
    out.dedup_by(|a, b| *a == Item::Sep && matches!(b, Item::Sep | Item::Kind));
    out
}

/// Hidden in Customise toolbar: the tool, or every tool of the group.
fn left_out(app: &App, i: Item) -> bool {
    let hidden = |k| crate::customise_dock::hidden(app, k);
    match i {
        Item::Fly(f) => tool_flyout::visible(app, f).is_empty(),
        Item::Connector => hidden("tool:connector"),
        Item::Tool(Tool::Move, ..) => hidden("tool:move"),
        Item::Tool(Tool::Eyedropper, ..) => hidden("tool:eyedropper"),
        Item::Tool(Tool::Artboard, ..) => hidden("tool:artboard"),
        _ => false,
    }
}

fn button_count(items: &[Item]) -> usize {
    items.iter().filter(|i| i.is_button()).count()
}

/// The rail's width: the user's columns, or two.
pub fn rail_width(app: &App) -> f32 {
    layout::toolbar_width(app.layout.toolbar.cols.unwrap_or(2))
}

/// The tool bar's drag in progress: grab offset from its top-left.
#[derive(Clone, Copy, Debug, Default)]
pub struct ToolbarUi {
    drag: Option<Vec2>,
    /// Where the bar was drawn last frame.
    pub rect: Option<Rect>,
    /// The vector tool groups' open list.
    pub fly: tool_flyout::State,
}

/// Draw the tool bar; `topbar_right` is where the top-left bar ends (the
/// default horizontal bar never reaches past it).
pub fn show(app: &mut App, ctx: &egui::Context, view: Rect, stage_bottom: f32, topbar_right: f32) -> Rect {
    if dock::compact(view) {
        return strip(app, ctx, view, stage_bottom);
    }
    let rail = app.layout.tools_dock;
    let res = dock::reserved(app, view);
    let vertical = rail.is_some() || app.layout.toolbar.orientation == Orientation::Vertical;
    let all = items(app);
    let n = button_count(&all);
    let mut cols = app.layout.toolbar.cols.unwrap_or(if vertical { 2 } else { n }).min(n);
    let pos = app.layout.toolbar.pos;
    // Keep the default bar clear of the top-left bar.
    let room = if rail.is_none() && pos.is_none() && !vertical {
        view.right() - res.right - M - topbar_right - 8.0 - GRIP
    } else {
        view.width() - res.left - res.right - 2.0 * M
    };
    cols = cols.min(layout::toolbar_cols(room.max(layout::toolbar_width(1)))).max(1);
    let rows = rows_for(&all, cols, vertical);
    let groups = if vertical { rows.iter().skip(1).filter(|r| r.first).count() as f32 * GROUP_GAP } else { 0.0 };
    let grid = vec2(cols as f32 * layout::TOOL_CELL - GAP, rows.len() as f32 * layout::TOOL_CELL - GAP + groups);
    let size = grid + Vec2::splat(2.0 * PAD + 2.0) + if vertical { vec2(0.0, GRIP) } else { vec2(GRIP, 0.0) };
    let (at, pivot) = match (rail, pos) {
        // The rail sits at the window edge, outside any dock.
        (Some(DockSide::Left), _) => (pos2(view.left(), view.top() + dock::TOP), Align2::LEFT_TOP),
        (Some(DockSide::Right), _) => (pos2(view.right(), view.top() + dock::TOP), Align2::RIGHT_TOP),
        (None, Some(p)) => (clamp(pos2(p[0], p[1]), size, view, stage_bottom), Align2::LEFT_TOP),
        (None, None) => {
            let y = view.top() + M;
            (pos2(view.right() - res.right - M, y), Align2::RIGHT_TOP)
        }
    };
    let rail_h = stage_bottom - view.top() - dock::TOP;
    let t = Tokens::get(ctx);
    let r = Area::new(Id::new("toolbar")).order(Order::Middle).pivot(pivot).fixed_pos(at).show(ctx, |ui| {
        let mut frame = glass_frame(ui).inner_margin(PAD);
        if rail.is_some() {
            frame = frame.corner_radius(0.0);
        }
        frame.show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            ui.spacing_mut().interact_size.y = BTN;
            if rail.is_some() {
                ui.set_min_height(rail_h - 2.0 * PAD);
                ui.set_width(rail_width(app) - 2.0 * PAD - 2.0);
            }
            let body = |ui: &mut Ui, app: &mut App| {
                for (i, row) in rows.iter().enumerate() {
                    if vertical && row.first && i > 0 {
                        ui.add_space(GROUP_GAP);
                    }
                    if row.items == [Item::Kind] {
                        kind_heading(app, ui, grid.x);
                        continue;
                    }
                    ui.horizontal(|ui| {
                        for it in &row.items {
                            if *it == Item::Sep {
                                widgets::vline(ui, 24.0);
                            } else {
                                item(app, ui, *it, view);
                            }
                        }
                    });
                }
            };
            // "With the tools": the size and opacity sliders ride in the bar.
            let sliders = app.settings.side_sliders && app.settings.side_sliders_mode == crate::side_sliders::Mode::Tools;
            if vertical {
                ui.vertical(|ui| {
                    grip(app, ui, vec2(grid.x, GRIP), "grip-horizontal");
                    body(ui, app);
                    if sliders {
                        widgets::hairline(ui);
                        ui.vertical_centered(|ui| crate::side_sliders::body(app, ui, true));
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    grip(app, ui, vec2(GRIP, grid.y.max(BTN)), "grip-vertical");
                    ui.vertical(|ui| body(ui, app));
                    if sliders {
                        widgets::vline(ui, 24.0);
                        crate::side_sliders::body(app, ui, false);
                    }
                });
            }
        });
    });
    let rect = r.response.rect;
    if app.settings.side_sliders && app.settings.side_sliders_mode == crate::side_sliders::Mode::Tools {
        crate::side_sliders::entry_popover(app, ctx, vertical);
    }
    tool_flyout::show(app, ctx, !vertical);
    resize_handle(app, ctx, rect, rail.is_some());
    drag_tick(app, ctx, rect, view, stage_bottom);
    let _ = t;
    app.toolbar.rect = Some(rect);
    rect
}

#[derive(Debug, Default, PartialEq)]
struct Row {
    /// It starts a group.
    first: bool,
    items: Vec<Item>,
}

/// Rows of items: `cols` per row; a vertical bar starts each group on a
/// new row, and a one-row bar keeps its separators.
fn rows_for(items: &[Item], cols: usize, vertical: bool) -> Vec<Row> {
    let one_row = !vertical && cols >= button_count(items);
    let mut rows = vec![Row::default()];
    let mut n = 0;
    for &it in items {
        let fresh = match it {
            Item::Sep if one_row => {
                rows[0].items.push(it);
                continue;
            }
            Item::Sep if !vertical => continue,
            Item::Kind if !vertical => continue,
            Item::Sep => true,
            _ => n >= cols,
        };
        if fresh {
            rows.push(Row { first: it == Item::Sep, items: Vec::new() });
            n = 0;
        }
        if it == Item::Sep {
            continue;
        }
        if let Some(row) = rows.last_mut() {
            row.items.push(it);
        }
        n += 1;
        if it == Item::Kind {
            rows.push(Row::default());
            n = 0;
        }
    }
    rows.retain(|r| !r.items.is_empty());
    rows
}

fn clamp(p: Pos2, size: Vec2, view: Rect, stage_bottom: f32) -> Pos2 {
    let x = p.x.clamp(view.left() + 4.0, (view.right() - size.x - 4.0).max(view.left() + 4.0));
    let y = p.y.clamp(view.top() + 4.0, (stage_bottom - size.y - 4.0).max(view.top() + 4.0));
    pos2(x, y)
}

fn grip(app: &mut App, ui: &mut Ui, size: Vec2, icon: &str) {
    let t = Tokens::get(ui.ctx());
    let (rect, r) = ui.allocate_exact_size(size, Sense::click_and_drag());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, GRIP_LABEL));
    let r = r.on_hover_text(GRIP_LABEL).on_hover_cursor(egui::CursorIcon::Grab);
    icons::paint(
        ui,
        Rect::from_center_size(rect.center(), vec2(14.0, 14.0)),
        icon,
        14.0,
        if r.hovered() { t.fg_muted } else { t.fg_faint },
    );
    if r.double_clicked() && app.layout.tools_dock.is_none() {
        let o = &mut app.layout.toolbar.orientation;
        *o = if *o == Orientation::Vertical { Orientation::Horizontal } else { Orientation::Vertical };
        app.layout.save();
    }
    if r.drag_started()
        && let (Some(p), Some(bar)) = (r.interact_pointer_pos(), app.toolbar.rect)
    {
        // Tear a rail off where it stands.
        if app.layout.tools_dock.take().is_some() {
            app.layout.toolbar.orientation = Orientation::Vertical;
        }
        app.layout.toolbar.pos = Some([bar.left(), bar.top()]);
        app.toolbar.drag = Some(p - bar.min);
    }
}

fn drag_tick(app: &mut App, ctx: &egui::Context, rect: Rect, view: Rect, stage_bottom: f32) {
    let Some(grab) = app.toolbar.drag else { return };
    let (pointer, down) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
    let Some(p) = pointer else { return };
    let local = pos2(p.x - view.left(), p.y - view.top());
    let side = layout::drop_dock_side(local, Some(rect.translate(-view.min.to_vec2())), view.size());
    if down {
        let at = clamp(p - grab, rect.size(), view, stage_bottom);
        app.layout.toolbar.pos = Some([at.x, at.y]);
        if let Some(side) = side {
            dock::rail_preview(ctx, side, view, stage_bottom);
        }
        ctx.request_repaint();
    } else {
        app.layout.tools_dock = side;
        app.toolbar.drag = None;
        app.layout.save();
    }
}

/// The grip on the trailing edge: drag to set whole columns; double-click
/// for the automatic width.
fn resize_handle(app: &mut App, ctx: &egui::Context, rect: Rect, rail: bool) {
    let t = Tokens::get(ctx);
    let x = if rail && app.layout.tools_dock == Some(DockSide::Right) { rect.left() } else { rect.right() - 6.0 };
    let h = if rail { 60.0 } else { rect.height().min(42.0) };
    let handle = Rect::from_center_size(pos2(x + 3.0, rect.center().y), vec2(6.0, h));
    Area::new(Id::new("toolbar-resize")).order(Order::Middle).fixed_pos(handle.min).show(ctx, |ui| {
        let r = ui
            .interact(handle, Id::new("toolbar-resize-grip"), Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, "Resize the tool bar"));
        if r.hovered() || r.dragged() {
            ui.painter().rect_filled(handle.shrink2(vec2(1.5, 8.0)), 2.0, t.accent);
        }
        if r.dragged()
            && let Some(p) = r.interact_pointer_pos()
        {
            let w = if app.layout.tools_dock == Some(DockSide::Right) { rect.right() - p.x } else { p.x - rect.left() };
            let cols = layout::toolbar_cols(w).min(button_count(&items(app)));
            app.layout.toolbar.cols = Some(cols);
        }
        if r.drag_stopped() {
            app.layout.save();
        }
        if r.double_clicked() {
            app.layout.toolbar.cols = None;
            app.layout.save();
        }
    });
}

/// Narrow windows: one scrolling row above the status bar.
fn strip(app: &mut App, ctx: &egui::Context, view: Rect, stage_bottom: f32) -> Rect {
    let at = pos2(view.left(), stage_bottom);
    let r = Area::new(Id::new("toolbar")).order(Order::Middle).pivot(Align2::LEFT_BOTTOM).fixed_pos(at).show(ctx, |ui| {
        glass_frame(ui).corner_radius(0.0).inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
            // The frame adds its margin and a 1 px stroke on each side.
            ui.set_width(view.width() - 18.0);
            ui.set_height(STRIP_H - 12.0);
            egui::ScrollArea::horizontal().id_salt("toolbar-strip").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    // The ink well stands in for the gauge here.
                    for it in items(app).iter().filter(|i| !matches!(i, Item::Ink | Item::Kind)) {
                        if *it == Item::Sep {
                            widgets::vline(ui, 24.0);
                        } else {
                            item(app, ui, *it, view);
                        }
                    }
                });
            });
        });
    });
    app.toolbar.rect = Some(r.response.rect);
    tool_flyout::show(app, ctx, true);
    r.response.rect
}

/// Where popovers open: beside the tool bar, on the canvas side.
pub fn popover_anchor(app: &App, view: Rect) -> (Pos2, Align2) {
    let Some(r) = app.toolbar.rect else {
        return (pos2(view.right() - M, view.top() + 64.0), Align2::RIGHT_TOP);
    };
    let wide = r.width() >= r.height();
    let right_half = r.center().x > view.center().x;
    if dock::compact(view) {
        return (pos2(view.right() - 8.0, r.top() - 8.0), Align2::RIGHT_BOTTOM);
    }
    match (wide, right_half) {
        (true, true) => (pos2(r.right(), r.bottom() + 8.0), Align2::RIGHT_TOP),
        (true, false) => (pos2(r.left(), r.bottom() + 8.0), Align2::LEFT_TOP),
        (false, true) => (pos2(r.left() - 8.0, r.top()), Align2::RIGHT_TOP),
        (false, false) => (pos2(r.right() + 8.0, r.top()), Align2::LEFT_TOP),
    }
}

fn item(app: &mut App, ui: &mut Ui, it: Item, view: Rect) {
    let tool = app.session.tool();
    match it {
        Item::Tool(t, icon, label) => {
            let on = tool == t;
            if button(ui, icon, on, label).clicked() {
                // Again on the brush or eraser: the brushes. Other tools'
                // options are in the options row (spec 65).
                if tool == t && matches!(t, Tool::Brush | Tool::Eraser) {
                    dock::toggle(app, Popover::Brushes, view);
                }
                app.set_tool(t);
                if t == Tool::SelectShape {
                    crate::vtools::set_mode(&mut app.canvas.vector, crate::vtools::Mode::Select);
                }
            }
        }
        Item::Undo => {
            if button(ui, "undo-2", false, "Undo (Ctrl+Z)").clicked() {
                let _ = app.session.execute(onepaint_engine::Command::Undo);
            }
        }
        Item::Redo => {
            if button(ui, "redo-2", false, "Redo (Ctrl+Shift+Z)").clicked() {
                let _ = app.session.execute(onepaint_engine::Command::Redo);
            }
        }
        Item::ClearLayer => {
            if button(ui, "brush-cleaning", false, "Clear layer").clicked() {
                let _ = app.session.execute(onepaint_engine::Command::ClearSelected);
            }
        }
        Item::Zen => {
            if button(ui, "eye-off", app.hide_ui, "Zen mode (Tab)").clicked() {
                app.hide_ui = !app.hide_ui;
            }
        }
        Item::Ink => crate::dip_ink_ui::button(app, ui, BTN),
        Item::Fly(f) => tool_flyout::button(app, ui, f, BTN, ICON),
        Item::Connector => {
            let c = Pick::Shape(onepaint_stroke::shape::ShapeKind::Connector);
            if button(ui, "route", tool_flyout::active(app, c), CONNECTOR_LABEL).clicked() {
                tool_flyout::choose(app, c, ui.input(|i| i.time));
            }
        }
        Item::Sep | Item::Kind => {}
    }
}

fn button(ui: &mut Ui, icon: &str, on: bool, label: &str) -> egui::Response {
    icons::sized_button(ui, icon, BTN, ICON, on, label, label)
}

/// VECTOR over the vector toolbox: opens Customise toolbar.
fn kind_heading(app: &mut App, ui: &mut Ui, width: f32) {
    let t = Tokens::get(ui.ctx());
    let (rect, r) = ui.allocate_exact_size(vec2(width, KIND_H), Sense::click());
    if r.hovered() {
        ui.painter().rect_filled(rect, t.radius_sm, t.hover);
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, "VECTOR", onepaint_ui_kit::theme::semibold(9.0), t.accent);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Vector tools"));
    let tip = "The active layer is a vector layer: these are the vector tools. Click to choose which ones show";
    if r.on_hover_text(tip).clicked() {
        app.customise_dock = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_a_button_or_a_written_exemption() {
        let buttons = tool_buttons();
        for t in Tool::ALL {
            let has = buttons.iter().any(|(b, _)| *b == t);
            let exempt = NO_BUTTON.iter().find(|(e, _)| *e == t);
            assert!(has ^ exempt.is_some(), "{t:?}: a button or an exemption, not both or neither");
            if let Some((_, why)) = exempt {
                assert!(why.len() > 20, "{t:?}: say how it is reached");
            }
        }
        assert!(buttons.iter().any(|(t, _)| *t == Tool::Panel) && buttons.iter().any(|(t, _)| *t == Tool::Hand));
    }

    #[test]
    fn rows_wrap_by_columns_and_groups() {
        let n = button_count(ITEMS);
        assert_eq!(rows_for(ITEMS, n, false).len(), 1, "one row keeps everything");
        assert!(rows_for(ITEMS, n, false)[0].items.contains(&Item::Sep));
        let two = rows_for(ITEMS, 2, true);
        assert!(two.iter().all(|r| r.items.len() <= 2 && !r.items.contains(&Item::Sep)));
        let total: usize = two.iter().map(|r| r.items.len()).sum();
        assert_eq!(total, n, "nothing lost");
        // The vertical bar starts the selection tools on a fresh row.
        assert!(
            two.iter().any(|r| r.first && r.items.first() == Some(&Item::Tool(Tool::SelectRect, "square-dashed", "Rectangle select (M)")))
        );
        // happypaint's groups, in its order.
        let starts: Vec<Item> = two.iter().filter(|r| r.first).filter_map(|r| r.items.first().copied()).collect();
        assert_eq!(starts.len(), 6, "{starts:?}");
        // The vector toolbox: its heading alone on the first row, no paint-only tool.
        let v = rows_for(VECTOR_ITEMS, 2, true);
        assert_eq!(v[0].items, [Item::Kind]);
        assert!(VECTOR_ITEMS.iter().all(|i| !matches!(i, Item::Tool(t, ..) if crate::tool_dock::is_paint_only(*t))));
        assert!(rows_for(VECTOR_ITEMS, 2, false).iter().all(|r| !r.items.contains(&Item::Kind)));
    }
}
