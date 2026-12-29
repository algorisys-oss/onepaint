//! The task bar under selected shapes (happypaint v0.259.0,
//! `vector-taskbar.tsx`): the next likely steps, so the common ones need no
//! menu. Two or more shapes: Unite, Minus Front, Group, Clipping mask,
//! Compound path. One: Edit points, Ungroup. Always: Join, Delete, More.

use crate::App;
use egui::{Align2, Area, Id, Order, Rect, pos2};
use onepaint_engine::Tool;
use onepaint_engine::vector::pathfinder::PathfinderOp;
use onepaint_ui_kit::{icons, widgets};

const BTN: f32 = 30.0;
/// Room between the shapes and the bar.
const GAP: f32 = 12.0;
const HEIGHT: f32 = 40.0;

/// Is the bar up? Not while dragging on the canvas, nor while a mode
/// (points, cut, width, aiming, Shape Builder) owns the canvas.
pub fn shown(app: &App) -> bool {
    let v = &app.canvas.vector;
    app.session.tool() == Tool::SelectShape
        && v.layer() == Some(app.session.active())
        && !v.sel.is_empty()
        && !(v.nodes || v.aiming)
        && crate::tool_flyout::no_mode(app)
        && !app.canvas.dragging()
        && app.session.is_path_layer(app.session.active())
}

/// Centred under the selection's box on screen, or above it when there is
/// no room below; always inside the stage. Returns the bar's top centre.
fn place(sel: Rect, stage: Rect, gap: f32) -> egui::Pos2 {
    let mut top = sel.bottom() + gap;
    if top + HEIGHT > stage.bottom() - 4.0 {
        top = sel.top() - gap - HEIGHT;
    }
    let low = stage.top() + 4.0;
    pos2(sel.center().x.clamp(stage.left() + 8.0, stage.right() - 8.0), top.clamp(low, (stage.bottom() - HEIGHT - 4.0).max(low)))
}

fn distorting(app: &App) -> bool {
    app.canvas.vector.mode == crate::vtools::Mode::Distort
}

/// The selection's box in window points.
fn selection_box(app: &App) -> Option<Rect> {
    let specs = app.session.paths(app.session.active());
    let picked: Vec<_> = app.canvas.vector.sel.iter().filter_map(|&i| specs.get(i).cloned()).collect();
    let [x, y, w, h] = onepaint_stroke::bezier::bounds(&picked)?;
    // Distort's points can sit outside the outline.
    let grid = if distorting(app) { crate::vdistort::points(&picked) } else { Vec::new() };
    let at = |x: f64, y: f64| {
        let p = app.canvas.doc_to_win([x, y]);
        pos2(p[0] as f32, p[1] as f32)
    };
    let mut pts = vec![at(x, y), at(x + w, y), at(x, y + h), at(x + w, y + h)];
    pts.extend(grid.into_iter().map(|p| at(p[0], p[1])));
    Some(Rect::from_points(&pts))
}

pub fn show(app: &mut App, ctx: &egui::Context, stage: Rect) {
    if !shown(app) {
        return;
    }
    let Some(sel) = selection_box(app) else { return };
    // Clear of a finger aimed at a point of Distort's grid or a pin.
    let points = distorting(app) || app.canvas.vector.mode == crate::vtools::Mode::Puppet;
    let gap = match (points, app.canvas.vector.touch) {
        (false, _) => GAP,
        (true, false) => GAP + 10.0,
        (true, true) => GAP + 20.0,
    };
    let now = ctx.input(|i| i.time);
    let many = app.canvas.vector.sel.len() > 1;
    let r = Area::new(Id::new("vector-taskbar"))
        .order(Order::Middle)
        .pivot(Align2::CENTER_TOP)
        .fixed_pos(place(sel, stage, gap))
        .constrain_to(stage)
        .show(ctx, |ui| {
            widgets::popover_frame(ui).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.horizontal(|ui| {
                    let hit = |ui: &mut egui::Ui, icon, label, tip| icons::sized_button(ui, icon, BTN, 16.0, false, label, tip).clicked();
                    if many {
                        if hit(ui, "squares-unite", "Unite", "Unite — merge the selected shapes into one") {
                            crate::vops::run_pathfinder(app, PathfinderOp::Union, now);
                        }
                        if hit(ui, "squares-subtract", "Minus front", "Minus Front — cut the shapes in front out of the backmost one") {
                            crate::vops::run_pathfinder(app, PathfinderOp::Subtract, now);
                        }
                        if hit(ui, "group", "Group shapes", "Group (Ctrl+G)") {
                            crate::vops::group(app, false, now);
                        }
                        if hit(ui, "crop", "Clipping mask", "Clipping mask (Ctrl+7) — the top shape clips the others") {
                            crate::vops::make_clip(app, now);
                        }
                        if hit(ui, "combine", "Compound path", "Compound path (Ctrl+8) — overlaps become holes") {
                            crate::vops::make_compound_path(app, now);
                        }
                        widgets::vline(ui, 18.0);
                    } else {
                        let tip = "Edit points — move anchors and handles (or double-click the shape)";
                        if hit(ui, "spline-pointer", "Edit shape points", tip) {
                            app.canvas.vector.nodes = true;
                        }
                        if hit(ui, "ungroup", "Ungroup shapes", "Ungroup (Ctrl+Shift+G)") {
                            crate::vops::group(app, true, now);
                        }
                    }
                    if hit(ui, "spline", "Join paths", "Join (Ctrl+Alt+J) — close an open path, or join two at their nearest ends") {
                        crate::vops::join(app, now);
                    }
                    if hit(ui, "trash-2", "Delete shapes", "Delete the selected shapes (Delete)") {
                        crate::vselect::delete(app);
                    }
                    let tip = "Properties — position and size, opacity, fill, stroke and corners of the selected shapes";
                    if hit(ui, "sliders-horizontal", "Shape properties", tip) {
                        crate::menus::open_panel(app, crate::layout::PanelId::Properties);
                    }
                    crate::vops::more_menu(app, ui, BTN);
                });
            });
        });
    // egui centres an area by its last size: draw again when that changes,
    // or the bar would jump when the pointer reaches it.
    let (id, size) = (Id::new("vector-taskbar-size"), r.response.rect.size());
    if ctx.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default::<egui::Vec2>(id), size)) != size {
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_sits_below_the_shapes_or_above_them_and_stays_on_the_stage() {
        let stage = Rect::from_min_max(pos2(60.0, 80.0), pos2(900.0, 700.0));
        let sel = Rect::from_min_max(pos2(200.0, 200.0), pos2(400.0, 300.0));
        assert_eq!(place(sel, stage, GAP), pos2(300.0, 312.0));
        let low = Rect::from_min_max(pos2(200.0, 500.0), pos2(400.0, 680.0));
        assert_eq!(place(low, stage, GAP), pos2(300.0, 500.0 - GAP - HEIGHT));
        // Shapes larger than the stage: inside it, at the bottom or the top.
        let all = Rect::from_min_max(pos2(-500.0, -500.0), pos2(0.0, 5000.0));
        let p = place(all, stage, GAP);
        assert!(p.x >= stage.left() && p.y >= stage.top() && p.y + HEIGHT <= stage.bottom());
    }
}
