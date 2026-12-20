//! Global swatches (happypaint v0.245.0): the drawing's named colours.
//! Select Shape ▸ Path ▾ ▸ Global Swatches… opens the panel: New (the
//! foreground colour; links the selection), click a swatch to paint the
//! selection's fill or stroke, change a swatch and every linked shape on
//! every layer follows in one undo step. Delete keeps colours, unlinked;
//! shapes on locked layers keep theirs.

use crate::App;
use egui::{RichText, Ui};
use onepaint_color::Rgba;
use onepaint_engine::Command;
use onepaint_engine::Tool;
use onepaint_engine::vector::swatches::{self, GlobalSwatch, Rgb, SwatchPart};
use onepaint_licence::features::Feature;
use onepaint_stroke::bezier::PathSpec;
use onepaint_ui_kit::widgets::Hsv;
use onepaint_ui_kit::{Tokens, inline, theme, widgets};

#[derive(Debug, Default)]
pub struct PanelState {
    /// What a click on a swatch paints.
    pub stroke: bool,
    /// (id, name being typed).
    pub rename: Option<(String, String)>,
    /// (id, colour being picked): Apply recolours.
    pub edit: Option<(String, Hsv)>,
}

impl PanelState {
    fn part(&self) -> SwatchPart {
        if self.stroke { SwatchPart::Stroke } else { SwatchPart::Fill }
    }
}

/// Path ▾ ▸ Global Swatches….
pub fn open(app: &mut App) {
    if app.require(Feature::VectorSwatches) {
        crate::menus::open_panel(app, crate::layout::PanelId::Swatches);
    }
}

fn new_id() -> String {
    format!("sw-{}", crate::symbols_ui::fresh_id())
}

fn set_lib(lib: Vec<GlobalSwatch>) -> Command {
    Command::SetGlobalSwatches { swatches: lib }
}

/// The active layer and its selection when they can take a swatch.
fn editable_selection(app: &App) -> Option<(String, Vec<usize>)> {
    let layer = app.session.active().to_string();
    let sel = app.canvas.vector.sel.clone();
    (app.session.is_editable_vector_layer(&layer) && !sel.is_empty() && app.canvas.vector.layer() == Some(layer.as_str()))
        .then_some((layer, sel))
}

/// The selection painted with `sw`: the command, or None when nothing changes.
fn paint_selection(app: &App, layer: &str, sel: &[usize], part: SwatchPart, sw: &GlobalSwatch) -> Option<Command> {
    let specs = app.session.paths(layer);
    let mut changed = false;
    let next: Vec<PathSpec> = specs
        .iter()
        .enumerate()
        .map(|(i, s)| match sel.contains(&i).then(|| swatches::apply_swatch(s, part, sw)).flatten() {
            Some(n) => {
                changed = true;
                n
            }
            None => s.clone(),
        })
        .collect();
    changed.then(|| Command::SetPathObjects { id: layer.to_string(), specs: next, tree: None, live: false })
}

fn run_keeping_selection(app: &mut App, commands: Vec<Command>) {
    let keep = (app.canvas.vector.layer().map(str::to_string), app.canvas.vector.sel.clone());
    let _ = app.session.execute(Command::Batch { commands });
    if let (Some(layer), sel) = keep {
        app.canvas.vector.select(&layer, sel);
    }
}

/// New: a swatch in the foreground colour; the selection (if any) is
/// painted with it and linked, as the panel's Fill / Stroke says.
pub fn new_swatch(app: &mut App, now: f64) -> Option<String> {
    if !app.require(Feature::VectorSwatches) {
        return None;
    }
    let mut lib = app.session.global_swatches();
    let c = app.session.color();
    let sw = GlobalSwatch { id: new_id(), name: swatches::next_swatch_name(&lib), color: [c.r, c.g, c.b] };
    lib.push(sw.clone());
    let mut commands = vec![set_lib(lib)];
    if let Some((layer, sel)) = editable_selection(app)
        && let Some(c) = paint_selection(app, &layer, &sel, app.swatches.part(), &sw)
    {
        commands.push(c);
    }
    run_keeping_selection(app, commands);
    app.notify(format!("{} added", sw.name), now);
    Some(sw.id)
}

/// Paint the selection's fill or stroke with swatch `id`, linked.
pub fn apply(app: &mut App, id: &str, part: SwatchPart, now: f64) {
    let Some(sw) = app.session.global_swatches().into_iter().find(|s| s.id == id) else { return };
    let layer = app.session.active().to_string();
    if app.canvas.vector.sel.is_empty() || !app.session.is_path_layer(&layer) {
        app.notify("Select shapes with Select Shape (A) to paint them with a swatch", now);
        return;
    }
    let Some((layer, sel)) = editable_selection(app) else {
        app.notify("Layer is locked", now);
        return;
    };
    let specs = app.session.paths(&layer);
    if part == SwatchPart::Stroke && !sel.iter().any(|&i| specs.get(i).is_some_and(|s| s.stroke.is_some())) {
        app.notify("The selection has no stroke — pick Fill, or give it a stroke first", now);
        return;
    }
    if let Some(c) = paint_selection(app, &layer, &sel, part, &sw) {
        run_keeping_selection(app, vec![c]);
    }
}

/// The commands that move every shape and symbol master linked to `id`
/// from `from` to `to` (None: unlink); shapes on locked layers stay, and
/// are counted.
fn follow(app: &App, id: &str, from: Rgb, to: Option<Rgb>) -> (Vec<Command>, usize) {
    let mut out = Vec::new();
    let mut locked = 0;
    for (layer, specs) in app.session.vector_layers() {
        let Some(next) = swatches::recolor_linked(&specs, id, from, to) else { continue };
        if app.session.is_editable_vector_layer(&layer) {
            out.push(Command::SetPathObjects { id: layer, specs: next, tree: None, live: false });
        } else {
            locked += 1;
        }
    }
    // Symbol masters too, so a symbol's copies and master agree.
    let syms = app.session.symbol_library();
    let mut changed = false;
    let next: Vec<_> = syms
        .into_iter()
        .map(|mut d| {
            if let Some(m) = swatches::recolor_linked(&d.master, id, from, to) {
                d.master = m;
                changed = true;
            }
            d
        })
        .collect();
    if changed {
        out.push(Command::SetSymbolLibrary { symbols: next });
    }
    (out, locked)
}

/// Change swatch `id`'s colour: every linked shape follows (one step).
pub fn recolor(app: &mut App, id: &str, to: Rgb, now: f64) {
    let lib = app.session.global_swatches();
    let Some(at) = lib.iter().position(|s| s.id == id) else { return };
    let from = lib[at].color;
    if swatches::same_color(from, to) {
        return;
    }
    let mut next = lib;
    next[at].color = to;
    let (follow, locked) = follow(app, id, from, Some(to));
    let commands = std::iter::once(set_lib(next)).chain(follow).collect();
    run_keeping_selection(app, commands);
    if locked > 0 {
        let s = if locked == 1 { "" } else { "s" };
        app.notify(format!("Shapes on {locked} locked layer{s} kept their colour and are no longer linked"), now);
    }
}

pub fn rename(app: &mut App, id: &str, name: &str) {
    let clean: String = name.trim().chars().take(60).collect();
    let mut lib = app.session.global_swatches();
    let Some(sw) = lib.iter_mut().find(|s| s.id == id).filter(|_| !clean.is_empty()) else { return };
    sw.name = clean;
    let _ = app.session.execute(set_lib(lib));
}

/// Delete swatch `id`: linked shapes keep their colour, unlinked. A locked
/// layer keeps a link to nothing, which reads as no link.
pub fn delete(app: &mut App, id: &str) {
    let lib = app.session.global_swatches();
    let Some(sw) = lib.iter().find(|s| s.id == id).cloned() else { return };
    let (follow, _) = follow(app, id, sw.color, None);
    let next = lib.into_iter().filter(|s| s.id != id).collect();
    let commands = std::iter::once(set_lib(next)).chain(follow).collect();
    run_keeping_selection(app, commands);
}

/// Select the active layer's shapes that use swatch `id`.
pub fn select_users(app: &mut App, id: &str, now: f64) {
    let layer = app.session.active().to_string();
    if !app.session.is_path_layer(&layer) {
        app.notify("Pick a vector layer to select its shapes", now);
        return;
    }
    let lib = app.session.global_swatches();
    let specs = app.session.paths(&layer);
    let uses = |s: &PathSpec, p| swatches::linked_swatch(s, p, &lib).is_some_and(|w| w.id == id);
    let hits: Vec<usize> = (0..specs.len()).filter(|&i| uses(&specs[i], SwatchPart::Fill) || uses(&specs[i], SwatchPart::Stroke)).collect();
    if hits.is_empty() {
        app.notify("No shape on this layer uses that swatch", now);
        return;
    }
    if app.session.tool() != Tool::SelectShape {
        app.set_tool(Tool::SelectShape);
    }
    app.canvas.vector.sync(&app.session);
    app.canvas.vector.select(&layer, hits);
}

fn rgba(c: Rgb) -> Rgba {
    Rgba { r: c[0], g: c[1], b: c[2], a: 1.0 }
}

/// The Global Swatches panel.
pub fn panel(app: &mut App, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    crate::dock::fit_width(ui, 260.0);
    let now = ui.input(|i| i.time);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Paint").font(theme::medium(12.0)).color(t.fg_muted));
        if inline::chip(ui, "Fill", !app.swatches.stroke).on_hover_text("A click on a swatch paints the selected shapes’ fill").clicked()
        {
            app.swatches.stroke = false;
        }
        if inline::chip(ui, "Stroke", app.swatches.stroke).on_hover_text("A click on a swatch paints the selected shapes’ stroke").clicked()
        {
            app.swatches.stroke = true;
        }
        if inline::chip(ui, "New", false)
            .on_hover_text(
                "New global swatch in the foreground colour; selected shapes are painted with it and linked (Fill or Stroke, as chosen)",
            )
            .clicked()
        {
            new_swatch(app, now);
        }
    });
    widgets::hairline(ui);
    let lib = app.session.global_swatches();
    if lib.is_empty() {
        ui.label(
            RichText::new(
                "No global swatches yet. New makes one from the foreground colour; shapes painted with it follow when you change it.",
            )
            .font(theme::medium(12.0))
            .color(t.fg_muted),
        );
        return;
    }
    let (_, layers): (Vec<String>, Vec<Vec<PathSpec>>) = app.session.vector_layers().into_iter().unzip();
    let usage = swatches::swatch_usage(layers.iter().map(Vec::as_slice), &lib);
    let part = app.swatches.part();
    for sw in lib {
        let id = sw.id.clone();
        ui.horizontal(|ui| {
            let what = if part == SwatchPart::Fill { "fill" } else { "stroke" };
            if widgets::swatch(ui, rgba(sw.color), 22.0, false)
                .on_hover_text(format!("Paint the selected shapes’ {what} with {}, linked", sw.name))
                .clicked()
            {
                apply(app, &id, part, now);
            }
            let renaming = app.swatches.rename.as_ref().is_some_and(|(i, _)| *i == id);
            if renaming {
                let mut buf = app.swatches.rename.as_ref().map(|r| r.1.clone()).unwrap_or_default();
                let r = ui.add(egui::TextEdit::singleline(&mut buf).desired_width(120.0));
                if !r.has_focus() && !r.lost_focus() {
                    r.request_focus();
                }
                if r.lost_focus() {
                    app.swatches.rename = None;
                    if !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        rename(app, &id, &buf);
                    }
                } else {
                    app.swatches.rename = Some((id.clone(), buf));
                }
            } else {
                ui.label(RichText::new(&sw.name).font(theme::medium(12.5)).color(t.fg));
                let n = usage.get(&id).copied().unwrap_or(0);
                ui.label(RichText::new(format!("×{n}")).font(theme::medium(11.0)).color(t.fg_faint))
                    .on_hover_text("Shape fills and strokes linked to it");
            }
        });
        ui.horizontal(|ui| {
            let editing = app.swatches.edit.as_ref().is_some_and(|(i, _)| *i == id);
            if inline::chip(ui, "Colour", editing)
                .on_hover_text(format!("Change the colour of {} — every shape linked to it follows (one undo step)", sw.name))
                .clicked()
            {
                app.swatches.edit = if editing { None } else { Some((id.clone(), Hsv::from_rgba(rgba(sw.color)))) };
            }
            if inline::chip(ui, "Select", false).on_hover_text(format!("Select shapes using {} on this layer", sw.name)).clicked() {
                select_users(app, &id, now);
            }
            if inline::chip(ui, "Rename", false).on_hover_text(format!("Rename {}", sw.name)).clicked() {
                app.swatches.rename = Some((id.clone(), sw.name.clone()));
            }
            if inline::chip(ui, "Delete", false)
                .on_hover_text(format!("Delete {} — shapes using it keep their colour, unlinked", sw.name))
                .clicked()
            {
                delete(app, &id);
                if editing {
                    app.swatches.edit = None;
                }
            }
        });
        if let Some((_, hsv)) = app.swatches.edit.as_mut().filter(|(i, _)| *i == id) {
            widgets::color_picker(ui, hsv, 160.0);
            let c = hsv.to_rgba();
            ui.horizontal(|ui| {
                if widgets::primary_button(ui, "Apply", 64.0).clicked() {
                    app.swatches.edit = None;
                    recolor(app, &id, [c.r, c.g, c.b], now);
                }
                if widgets::secondary_button(ui, "Cancel", 64.0).clicked() {
                    app.swatches.edit = None;
                }
            });
        }
        widgets::hairline(ui);
    }
}
