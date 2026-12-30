//! Art, scatter and pattern brushes for plain vector strokes (happypaint
//! v0.265.0): the bar's Brush list and its options, and New Art, Scatter and
//! Pattern Brush from the selected shapes. The drawing keeps its own brushes;
//! a line keeps a copy of the brush it is drawn with.

use crate::App;
use crate::vselect::{active_editable, commit};
use egui::Ui;
use onepaint_engine::vector::style::{StrokeStyle, VectorStyle};
use onepaint_engine::{Command, Tool};
use onepaint_stroke::appearance::paints_of;
use onepaint_stroke::art_brush::{
    ArtChange, ArtKind, Colorize, SCATTER_MAX, SPACING_MAX, SPACING_MIN, StrokeArt, TURN_MAX, art_from_shapes, art_of,
};
use onepaint_stroke::art_presets::art_presets;
use onepaint_stroke::bezier::{PathSpec, PathStroke};
use onepaint_ui_kit::{icons, inline};
use std::sync::Arc;

/// The brush with the first selected shape's stroke, on Select Shape.
fn selected(app: &App) -> Option<StrokeArt> {
    let (vs, id) = (&app.canvas.vector, app.session.active());
    if app.session.tool() != Tool::SelectShape || vs.layer() != Some(id) {
        return None;
    }
    let specs = app.session.paths(id);
    art_of(specs.get(*vs.sel.first()?)?.stroke.as_ref()).cloned()
}

/// The brush `style` names, for a restyle: a listed one, else the first
/// selected line's own copy (its brush was deleted, or it was pasted here).
pub fn picked(app: &App, style: &VectorStyle) -> Option<Arc<StrokeArt>> {
    let id = style.art.as_deref()?;
    app.session.art_brush(id).or_else(|| selected(app).filter(|a| a.id == id)).map(Arc::new)
}

fn label(b: &StrokeArt) -> String {
    format!("{}: {}", b.kind.label(), b.name)
}

/// The Brush list, and ⋯ for the options of the brush in it.
pub fn picker(app: &mut App, ui: &mut Ui, next: &mut VectorStyle) {
    if next.stroke != StrokeStyle::Plain {
        return;
    }
    let mine = selected(app);
    let own = app.session.art_brushes();
    let mut ids: Vec<Option<String>> = vec![None];
    let mut names = vec!["None".to_string()];
    for b in art_presets().iter().chain(&own) {
        ids.push(Some(b.id.clone()));
        names.push(label(b));
    }
    let listed = |id: &str, ids: &[Option<String>]| ids.iter().any(|i| i.as_deref() == Some(id));
    if let Some(b) = mine.as_ref().filter(|b| !listed(&b.id, &ids)) {
        ids.push(Some(b.id.clone()));
        names.push(format!("{} (this line’s)", label(b)));
    }
    let at = ids.iter().position(|i| *i == next.art).unwrap_or(0);
    let shown = if at == 0 { "Brush: None" } else { names[at].as_str() };
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    if let Some(i) = inline::menu_dropdown(ui, shown, &names, Some(at)) {
        next.art = ids[i].clone();
    }
    if next.art.is_none() {
        return;
    }
    // The options are the selected line's, else those of the drawing's brush
    // picked for new lines: a built-in changes only on a line.
    let edited =
        mine.or_else(|| own.iter().find(|b| Some(&b.id) == next.art.as_ref()).cloned()).filter(|b| Some(&b.id) == next.art.as_ref());
    let id = ui.id().with("art-options");
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let tip = if edited.is_some() {
        "Brush options: colours, flip, and a scatter brush’s spacing, scatter, size and turn"
    } else {
        "Brush options: select a line drawn with this brush (a built-in brush changes only on a line)"
    };
    ui.add_enabled_ui(edited.is_some(), |ui| {
        if icons::button(ui, "ellipsis", 24.0, open, tip).clicked() {
            open = !open;
            ui.data_mut(|d| d.insert_temp(id, open));
        }
    });
    if let Some(b) = edited.filter(|_| open) {
        let in_list = own.iter().any(|o| o.id == b.id);
        options(app, ui, &b, in_list);
    }
}

fn options(app: &mut App, ui: &mut Ui, b: &StrokeArt, in_list: bool) {
    // What a drag shows until it is let go.
    let draft = app.canvas.vector.art_draft.clone();
    let b = &draft.map_or_else(|| b.clone(), |c| b.with(&c));
    if in_list {
        let id = ui.id().with(("art-name", &b.id));
        let mut name = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| b.name.clone());
        let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(110.0)).on_hover_text("The brush’s name in this drawing");
        if r.lost_focus() {
            ui.data_mut(|d| d.remove::<String>(id));
            if !ui.input(|i| i.key_pressed(egui::Key::Escape)) && name.trim() != b.name && !name.trim().is_empty() {
                change(app, ArtChange::Name(name));
            }
        } else if r.has_focus() {
            ui.data_mut(|d| d.insert_temp(id, name));
        }
    }
    let tinted = b.colorize == Some(Colorize::Tint);
    let shown = if tinted { "Colours: Tints" } else { "Colours: Own" };
    let list = ["Own: the artwork’s colours", "Tints: of the stroke colour"];
    if let Some(i) = inline::menu_dropdown(ui, shown, &list, Some(usize::from(tinted))) {
        change(app, ArtChange::Tint(i == 1));
    }
    if inline::chip(ui, "Flip", b.flip).on_hover_text("Mirror the artwork across the line").clicked() {
        change(app, ArtChange::Flip(!b.flip));
    }
    if b.kind == ArtKind::Scatter {
        type Field = (&'static str, f64, std::ops::RangeInclusive<f64>, &'static str, &'static str, fn(f64) -> ArtChange);
        let fields: [Field; 4] = [
            (
                "Spacing",
                b.spacing.unwrap_or(1.0) * 100.0,
                SPACING_MIN * 100.0..=SPACING_MAX * 100.0,
                "%",
                "From one copy to the next: 100% has them touching",
                |v| ArtChange::Spacing(v / 100.0),
            ),
            (
                "Scatter",
                b.scatter.unwrap_or(0.0) * 100.0,
                0.0..=SCATTER_MAX * 100.0,
                "%",
                "Copies stray off the line at random, up to this much of the width",
                |v| ArtChange::Scatter(v / 100.0),
            ),
            ("Size ±", b.size_jitter.unwrap_or(0.0) * 100.0, 0.0..=100.0, "%", "Each copy is up to this much bigger or smaller", |v| {
                ArtChange::SizeJitter(v / 100.0)
            }),
            ("Turn ±", b.turn.unwrap_or(0.0), 0.0..=TURN_MAX, "°", "Each copy turns up to this far either way", ArtChange::Turn),
        ];
        for (name, mut v, range, unit, tip, make) in fields {
            let r = inline::inline_number(ui, name, &mut v, range, unit, 0).on_hover_text(tip);
            if r.dragged() {
                if r.changed() {
                    preview(app, make(v));
                }
            } else if r.changed() {
                change(app, make(v));
            }
            if r.drag_stopped() {
                settle(app);
            }
        }
        if inline::chip(ui, "Upright", b.upright).on_hover_text("Copies stay upright instead of turning with the line").clicked() {
            change(app, ArtChange::Upright(!b.upright));
        }
    }
    if in_list
        && inline::chip(ui, "Delete brush", false)
            .on_hover_text("Take this brush out of the drawing’s list. Lines drawn with it keep their copy")
            .clicked()
    {
        delete(app, &b.id, ui.input(|i| i.time));
    }
}

/// The active layer's shapes with the selected ones' brushes changed, and the
/// ids of those brushes.
fn changed_shapes(app: &App, c: &ArtChange) -> Option<(String, Vec<PathSpec>, Vec<String>)> {
    if app.session.tool() != Tool::SelectShape {
        return None;
    }
    let id = active_editable(app)?;
    let mut specs = app.session.paths(&id);
    let mut ids = Vec::new();
    for &i in &app.canvas.vector.sel {
        let Some(s) = specs.get_mut(i).and_then(|s| s.stroke.as_mut()) else { continue };
        if let Some(a) = art_of(Some(s)).map(|a| a.with(c)) {
            ids.push(a.id.clone());
            *s = PathStroke { art: Some(Arc::new(a)), ..s.clone() };
        }
    }
    (!ids.is_empty()).then_some((id, specs, ids))
}

/// A field is being dragged: show it on the selected lines.
fn preview(app: &mut App, c: ArtChange) {
    if let Some((id, specs, _)) = changed_shapes(app, &c) {
        commit(&mut app.session, &id, specs, true);
        app.canvas.vector.art_previewed = true;
    }
    app.canvas.vector.art_draft = Some(c);
}

/// The drag ended: its last value as one undo step.
fn settle(app: &mut App) {
    let Some(c) = app.canvas.vector.art_draft.take() else { return };
    if std::mem::take(&mut app.canvas.vector.art_previewed) {
        let _ = app.session.execute(Command::SealHistory);
        let _ = app.session.execute(Command::Undo);
    }
    change(app, c);
}

/// Change an option on the selected lines' brushes and on the drawing's
/// brushes of the same ids (so new lines have it too), as one undo step.
fn change(app: &mut App, c: ArtChange) {
    let shapes = changed_shapes(app, &c);
    let ids = match &shapes {
        Some((_, _, ids)) => ids.clone(),
        None => app.canvas.vector.style.art.clone().into_iter().collect(),
    };
    let lib = app.session.art_brushes();
    let next: Vec<StrokeArt> = lib.iter().map(|b| if ids.contains(&b.id) { b.with(&c) } else { b.clone() }).collect();
    let mut commands = Vec::new();
    if next != lib {
        commands.push(Command::SetArtBrushes { brushes: next });
    }
    if let Some((id, specs, _)) = shapes.filter(|(id, specs, _)| *specs != app.session.paths(id)) {
        commands.push(Command::SetPathObjects { id, specs, tree: None, live: false });
    }
    run(app, commands);
}

/// Commands as one undo step, the selection kept.
fn run(app: &mut App, commands: Vec<Command>) {
    if commands.is_empty() {
        return;
    }
    let keep = (app.canvas.vector.layer().map(str::to_string), app.canvas.vector.sel.clone());
    let _ = app.session.execute(Command::Batch { commands });
    if let (Some(layer), sel) = keep {
        app.canvas.vector.select(&layer, sel);
    }
}

fn set_style(app: &mut App, f: impl FnOnce(&mut VectorStyle)) {
    f(&mut app.settings.vector_style);
    app.settings.save();
    app.canvas.vector.style = app.settings.vector_style.clone().sane();
}

/// New Art, Scatter or Pattern Brush: the selected shapes become a brush in
/// the drawing's list, picked for the next lines.
pub fn make(app: &mut App, kind: ArtKind, now: f64) {
    if app.canvas.vector.sel.is_empty() {
        app.notify("Select the artwork for the brush first", now);
        return;
    }
    let specs = app.session.paths(app.session.active());
    // The shapes as drawn, each paint its own part. Textured Brush strokes
    // are left out: a brush's artwork is vector.
    let shown = app.canvas.vector.sel.iter().filter_map(|&i| specs.get(i)).filter(|s| !s.hidden);
    let parts: Vec<PathSpec> = shown
        .flat_map(|s| paints_of(&onepaint_stroke::corners::bake_corners(s)).into_owned())
        .filter(|p| p.fill.is_some() || p.stroke.as_ref().is_some_and(PathStroke::is_plain))
        .collect();
    let mut lib = app.session.art_brushes();
    let name = (1..).map(|n| format!("{} Brush {n}", kind.label())).find(|n| lib.iter().all(|b| b.name != *n)).unwrap_or_default();
    let Some(art) = art_from_shapes(&parts, kind, &name, &format!("b-{}", crate::symbols_ui::fresh_id())) else {
        app.notify("A brush needs shapes with a fill or a plain stroke", now);
        return;
    };
    let id = art.id.clone();
    lib.push(art);
    run(app, vec![Command::SetArtBrushes { brushes: lib }]);
    set_style(app, |s| (s.stroke, s.art) = (StrokeStyle::Plain, Some(id)));
    app.notify(format!("Made “{name}”: draw a line with it, or pick it in Brush for a selected line"), now);
}

fn delete(app: &mut App, id: &str, now: f64) {
    let lib: Vec<StrokeArt> = app.session.art_brushes().into_iter().filter(|b| b.id != id).collect();
    run(app, vec![Command::SetArtBrushes { brushes: lib }]);
    if app.settings.vector_style.art.as_deref() == Some(id) {
        set_style(app, |s| s.art = None);
    }
    app.notify("Brush deleted. Lines drawn with it keep their copy", now);
}
