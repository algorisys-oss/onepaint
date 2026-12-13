//! A vector layer's shapes and groups as rows under it in the Layers panel
//! (happypaint `layer-panel/vector-rows.tsx`, spec 66 V4): top first, each
//! with an eye and a lock; a click selects the shape (Shift adds or
//! removes), a group's name renames on a double-click, and a drag restacks,
//! or moves a row into a group. Every edit is one undo step.

use crate::App;
use egui::{Color32, RichText, Sense, Ui, pos2, vec2};
use onepaint_engine::vector::edit::{self, Place};
use onepaint_engine::vector::tree::{self, VectorNode};
use onepaint_engine::{Command, Tool};
use onepaint_stroke::bezier::PathSpec;
use onepaint_ui_kit::{Tokens, icons, theme};
use std::collections::HashSet;

const ROW_H: f32 = 26.0;
/// The longest group name kept (`renameVectorGroup`).
const NAME_MAX: usize = 80;

/// The row-list state: which layers show their shapes, which groups are
/// folded, the group being renamed and the row being dragged. UI only.
#[derive(Default)]
pub struct Rows {
    pub open: HashSet<String>,
    pub folded: HashSet<String>,
    pub renaming: Option<(String, String)>,
    pub drag: Option<(String, String)>,
}

/// The chevron on a vector layer's row that shows or hides its shapes.
pub fn twirl(app: &mut App, ui: &mut Ui, layer: &str) {
    let n = app.session.paths(layer).len();
    let open = app.vector_rows.open.contains(layer);
    let tip = if open { "Hide the shapes".to_string() } else { format!("Show the shapes ({n})") };
    if icons::button(ui, if open { "chevron-down" } else { "chevron-right" }, 22.0, false, &tip).clicked() {
        if open {
            app.vector_rows.open.remove(layer);
        } else {
            app.vector_rows.open.insert(layer.to_string());
        }
    }
}

/// A shape's row label (`shapeLabel`).
fn shape_label(s: &PathSpec) -> &'static str {
    if s.subpaths.len() > 1 { "Compound Path" } else { "Path" }
}

enum Row {
    Shape { index: usize, id: String },
    Group { group: tree::Group, members: Vec<usize> },
}

struct Line {
    row: Row,
    depth: usize,
}

fn lines(nodes: &[VectorNode], specs: &[PathSpec], folded: &HashSet<String>, depth: usize, out: &mut Vec<Line>) {
    for n in nodes.iter().rev() {
        match n {
            VectorNode::Shape { id } => {
                if let Some(index) = specs.iter().position(|s| s.id.as_deref() == Some(id)) {
                    out.push(Line { row: Row::Shape { index, id: id.clone() }, depth });
                }
            }
            VectorNode::Group { group, children } => {
                let ids: HashSet<String> = tree::flatten_ids(children).into_iter().collect();
                let members = (0..specs.len()).filter(|&i| specs[i].id.as_ref().is_some_and(|s| ids.contains(s))).collect();
                out.push(Line { row: Row::Group { group: group.clone(), members }, depth });
                if !folded.contains(&group.id) {
                    lines(children, specs, folded, depth + 1, out);
                }
            }
        }
    }
}

/// Write the layer's shapes and tree (one undo step); refused on a locked
/// layer.
fn commit(app: &mut App, layer: &str, specs: Vec<PathSpec>, tree: Option<Vec<VectorNode>>) {
    let _ = app.session.execute(Command::SetPathObjects { id: layer.to_string(), specs, tree, live: false });
}

/// Pick rows' shapes: the layer becomes active and Select Shape the tool;
/// Shift adds them, or takes them away when all are picked already.
fn pick(app: &mut App, layer: &str, indices: &[usize], shift: bool) {
    if app.session.active() != layer {
        let _ = app.session.execute(Command::SetActiveLayer { id: layer.to_string() });
        app.canvas.vector.sel.clear();
    }
    if app.session.tool() != Tool::SelectShape {
        app.set_tool(Tool::SelectShape);
    }
    // Take in the new layer and tool now, so the pick below survives.
    app.canvas.vector.sync(&app.session);
    let vs = &mut app.canvas.vector;
    let next = if !shift {
        indices.to_vec()
    } else if indices.iter().all(|i| vs.sel.contains(i)) {
        vs.sel.iter().copied().filter(|i| !indices.contains(i)).collect()
    } else {
        let mut all = vs.sel.clone();
        all.extend(indices.iter().filter(|i| !vs.sel.contains(i)));
        all.sort_unstable();
        all
    };
    vs.select(layer, next);
}

/// The rows under vector layer `layer`, indented past `depth` layer levels.
pub fn show(app: &mut App, ui: &mut Ui, layer: &str, depth: usize) {
    let t = Tokens::get(ui.ctx());
    let specs = crate::vselect::with_ids(app.session.paths(layer));
    let stored = app.session.vector_tree(layer);
    let whole = edit::tree_of(stored.as_deref(), &specs);
    let editable = app.session.is_editable_vector_layer(layer);
    let mut list = Vec::new();
    lines(&whole, &specs, &app.vector_rows.folded, 0, &mut list);
    let x_base = 6.0 + (depth as f32 + 1.0) * 14.0 + 8.0;
    if list.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(x_base);
            ui.label(RichText::new("No shapes yet").font(theme::medium(11.0)).color(t.fg_faint));
        });
        return;
    }
    let clips = tree::clip_info(Some(&whole)).map(|c| c.clip_ids).unwrap_or_default();
    let selected: HashSet<usize> =
        if app.canvas.vector.layer() == Some(layer) { app.canvas.vector.sel.iter().copied().collect() } else { HashSet::new() };
    let mut rects: Vec<(String, bool, egui::Rect)> = Vec::new();
    let mut dropped = false;
    for line in &list {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click_and_drag());
        let (key, is_group, picked, members) = match &line.row {
            Row::Shape { index, id } => (id.clone(), false, selected.contains(index), vec![*index]),
            Row::Group { group, members } => {
                (group.id.clone(), true, !members.is_empty() && members.iter().all(|i| selected.contains(i)), members.clone())
            }
        };
        rects.push((key.clone(), is_group, rect));
        if picked {
            ui.painter().rect_filled(rect, t.radius_sm, t.accent_soft);
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, t.radius_sm, t.hover);
        }
        if resp.drag_started() && editable {
            app.vector_rows.drag = Some((layer.to_string(), key.clone()));
        }
        if resp.drag_stopped() {
            dropped = true;
        }
        let x0 = rect.left() + x_base + line.depth as f32 * 12.0;
        let mut row = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(egui::Rect::from_min_max(pos2(x0, rect.top()), rect.max))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let (grip, _) = row.allocate_exact_size(vec2(12.0, ROW_H), Sense::hover());
        icons::paint(&row, grip, "grip-vertical", 12.0, t.fg_faint);
        match &line.row {
            Row::Shape { index, .. } => {
                let Some(spec) = specs.get(*index) else { continue };
                let (hidden, locked) = (spec.hidden, spec.locked);
                let eye = if hidden { "Show the shape" } else { "Hide the shape" };
                let lock = if locked { "Unlock the shape" } else { "Lock the shape (not selectable on the canvas)" };
                let flip_eye = icons::button(&mut row, if hidden { "eye-off" } else { "eye" }, 22.0, false, eye).clicked();
                let flip_lock = icons::button(&mut row, if locked { "lock" } else { "lock-open" }, 22.0, false, lock).clicked();
                if (flip_eye || flip_lock) && editable {
                    let mut next = specs.clone();
                    next[*index].hidden ^= flip_eye;
                    next[*index].locked ^= flip_lock;
                    commit(app, layer, next, None);
                }
                let colour = spec.fill.as_ref().map(|f| f.color).or(spec.stroke.as_ref().map(|s| s.color));
                let (sw, _) = row.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                match colour {
                    Some(c) => {
                        let rgb = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
                        row.painter().rect_filled(sw, 3.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
                    }
                    None => onepaint_ui_kit::widgets::checker(row.painter(), sw, 3.0),
                }
                row.painter().rect_stroke(sw, 3.0, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
                let clip = spec.id.as_ref().is_some_and(|i| clips.contains(i));
                let name = format!("{}{}", shape_label(spec), if clip { " (clip)" } else { "" });
                row.add(
                    egui::Label::new(RichText::new(name).font(theme::medium(12.0)).color(if hidden { t.fg_faint } else { t.fg }))
                        .selectable(false),
                );
            }
            Row::Group { group, .. } => {
                let folded = app.vector_rows.folded.contains(&group.id);
                let fold_tip = if folded { "Expand group" } else { "Collapse group" };
                if icons::button(&mut row, if folded { "chevron-right" } else { "chevron-down" }, 20.0, false, fold_tip).clicked() {
                    if folded {
                        app.vector_rows.folded.remove(&group.id);
                    } else {
                        app.vector_rows.folded.insert(group.id.clone());
                    }
                }
                let eye = if group.hidden { "Show the group" } else { "Hide the group" };
                let lock = if group.locked {
                    "Unlock the group (selectable on the canvas)"
                } else {
                    "Lock the group (not selectable on the canvas)"
                };
                let flip_eye = icons::button(&mut row, if group.hidden { "eye-off" } else { "eye" }, 22.0, false, eye).clicked();
                let flip_lock = icons::button(&mut row, if group.locked { "lock" } else { "lock-open" }, 22.0, false, lock).clicked();
                if (flip_eye || flip_lock)
                    && editable
                    && let Some(next) = edit::patch_group(&whole, &group.id, &|g| {
                        g.hidden ^= flip_eye;
                        g.locked ^= flip_lock;
                    })
                {
                    commit(app, layer, specs.clone(), Some(next));
                }
                let (ir, _) = row.allocate_exact_size(vec2(16.0, ROW_H), Sense::hover());
                icons::paint(&row, ir, if group.clip { "crop" } else { "folder" }, 14.0, t.fg_muted);
                let renaming = app.vector_rows.renaming.as_ref().is_some_and(|(g, _)| *g == group.id);
                if renaming {
                    let mut buf = app.vector_rows.renaming.as_ref().map(|r| r.1.clone()).unwrap_or_default();
                    let r = row.add(egui::TextEdit::singleline(&mut buf).desired_width(f32::INFINITY).font(theme::medium(12.0)));
                    if !r.has_focus() && !r.lost_focus() {
                        r.request_focus();
                    }
                    let esc = row.input(|i| i.key_pressed(egui::Key::Escape));
                    if r.lost_focus() {
                        app.vector_rows.renaming = None;
                        let name: String = buf.trim().chars().take(NAME_MAX).collect();
                        if !esc
                            && editable
                            && !name.is_empty()
                            && name != group.name
                            && let Some(next) = edit::patch_group(&whole, &group.id, &|g| g.name.clone_from(&name))
                        {
                            commit(app, layer, specs.clone(), Some(next));
                        }
                    } else {
                        app.vector_rows.renaming = Some((group.id.clone(), buf));
                    }
                } else {
                    let colour = if group.hidden { t.fg_faint } else { t.fg };
                    row.add(egui::Label::new(RichText::new(&group.name).font(theme::medium(12.0)).color(colour)).selectable(false));
                }
            }
        }
        let resp = resp.on_hover_text(match &line.row {
            Row::Shape { .. } => "Select this shape (Shift: add / remove)",
            Row::Group { .. } => "Select the group (Shift: add / remove) · double-click to rename",
        });
        if resp.double_clicked()
            && let Row::Group { group, .. } = &line.row
            && editable
        {
            app.vector_rows.renaming = Some((group.id.clone(), group.name.clone()));
        } else if resp.clicked() {
            let shift = ui.input(|i| i.modifiers.shift);
            pick(app, layer, &members, shift);
        }
    }
    drop_rows(app, ui, layer, &t, &rects, dropped, &whole, specs);
}

/// Where the dragged row lands: above or below a row, or inside a group
/// (its middle 30–70 %); moved on release.
#[allow(clippy::too_many_arguments)]
fn drop_rows(
    app: &mut App,
    ui: &Ui,
    layer: &str,
    t: &Tokens,
    rects: &[(String, bool, egui::Rect)],
    dropped: bool,
    whole: &[VectorNode],
    specs: Vec<PathSpec>,
) {
    let Some((dl, key)) = app.vector_rows.drag.clone() else { return };
    if dl != layer {
        return;
    }
    let target = ui.input(|i| i.pointer.interact_pos()).and_then(|p| {
        rects.iter().find(|(_, _, r)| r.y_range().contains(p.y)).map(|(k, group, r)| {
            let f = (p.y - r.top()) / r.height();
            let place = if *group && (0.3..=0.7).contains(&f) {
                Place::Inside
            } else if f < 0.5 {
                Place::Above
            } else {
                Place::Below
            };
            (k.clone(), place, *r)
        })
    });
    if let Some((k, place, r)) = &target
        && *k != key
    {
        let stroke = egui::Stroke::new(2.0, t.accent);
        match place {
            Place::Inside => {
                ui.painter().rect_stroke(*r, t.radius_sm, stroke, egui::StrokeKind::Inside);
            }
            Place::Above => {
                ui.painter().hline(r.x_range(), r.top(), stroke);
            }
            Place::Below => {
                ui.painter().hline(r.x_range(), r.bottom(), stroke);
            }
        }
    }
    if dropped || !ui.input(|i| i.pointer.any_down()) {
        app.vector_rows.drag = None;
        if let Some((k, place, _)) = target
            && let Some(next) = edit::move_node(whole, &key, &k, place)
        {
            commit(app, layer, specs, Some(next));
        }
    }
}
