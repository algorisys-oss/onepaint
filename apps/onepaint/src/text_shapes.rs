//! Text and shapes (spec 66 V7): Type on Path puts new text on the
//! selected shape; Create Outlines turns text into vector shapes
//! (happypaint `typeOnPath` and `text-outlines-action.ts`).

use crate::App;
use crate::canvas::TextEdit;
use onepaint_engine::{Command, Tool};
use onepaint_licence::features::Feature;
use onepaint_text::TextSpec;
use onepaint_text::on_path::{PathSource, TextPath, VAlign, first_usable, to_text_path};

/// Path ▾ Type on Path: a new text layer running along the one selected
/// shape, following it as it changes.
pub fn type_on_path(app: &mut App, now: f64) {
    if !app.require(Feature::TypeOnPath) {
        return;
    }
    let vs = &app.canvas.vector;
    let active = app.session.active().to_string();
    let layer = app.session.is_editable_vector_layer(&active).then_some(active);
    let specs = layer.as_deref().map(|l| app.session.paths(l)).unwrap_or_default();
    let (Some(layer), [i]) = (layer, vs.sel.as_slice()) else { return app.notify("Select one shape to put type on", now) };
    let Some(shape) = specs.get(*i) else { return app.notify("Select one shape to put type on", now) };
    // The outline as drawn: rounded corners, Roughen and Distort included.
    let outline = onepaint_stroke::corners::geometry_of(shape);
    let Some(sub) = first_usable(&outline) else { return app.notify("That shape has no path to follow", now) };
    let Some(shape_id) = shape.id.clone() else { return app.notify("That shape has no path to follow", now) };
    let origin = [sub.anchors[0].x, sub.anchors[0].y];
    let base = &app.canvas.text_style;
    let spec = TextSpec {
        text: "Type on a path".into(),
        runs: None,
        x: origin[0],
        y: origin[1],
        rotation: 0.0,
        box_width: None,
        bg_color: None,
        balloon: None,
        color: app.session.color().to_hex(),
        on_path: Some(TextPath {
            path: to_text_path(sub, origin, 0.0, base.font_size_px.max(1.0)),
            start: Some(0.0),
            end: None,
            flip: false,
            valign: None,
            source: Some(PathSource { layer, shape: shape_id }),
            extra: Default::default(),
        }),
        ..base.clone()
    };
    if app.session.execute(Command::AddText { spec: spec.clone() }).is_err() {
        return;
    }
    let id = app.session.active().to_string();
    let n = app.session.texts(&id).len();
    app.set_tool(Tool::Text);
    app.canvas.text_edit = Some(TextEdit { target: Some((id, n.saturating_sub(1))), spec });
}

/// Create Outlines on what the Text tool is editing, else on the active
/// text layer.
pub fn create_outlines_here(app: &mut App, now: f64) {
    let active = app.session.active().to_string();
    let (id, indices) = match app.canvas.text_edit.as_ref().and_then(|te| te.target.clone()) {
        Some((id, i)) => (id, Some(vec![i])),
        None if app.session.is_text_layer(&active) => (active, None),
        None => return app.notify("Select a text layer or text object to create outlines", now),
    };
    create_outlines(app, &id, indices, now);
}

pub fn create_outlines(app: &mut App, id: &str, indices: Option<Vec<usize>>, now: f64) {
    if !app.require(Feature::TextOutlines) {
        return;
    }
    let texts = app.session.texts(id);
    let wanted: Vec<usize> = indices.clone().unwrap_or_else(|| (0..texts.len()).collect());
    let balloons = wanted.iter().filter(|&&i| texts.get(i).is_some_and(|t| t.balloon.is_some())).count();
    app.canvas.text_edit = None;
    match app.session.execute(Command::CreateOutlines { id: id.to_string(), indices }) {
        Ok(_) => {
            let n = app.session.paths(app.session.active()).len();
            let mut msg = format!("Created outlines: {n} shape{}", if n == 1 { "" } else { "s" });
            if balloons > 0 {
                msg.push_str(&format!(" · {balloons} balloon text left as text"));
            }
            if app.session.tool() == Tool::Text {
                app.set_tool(Tool::SelectShape);
            }
            app.notify(msg, now);
        }
        Err(onepaint_engine::EngineError::Invalid(why)) if why == "balloon" => {
            app.notify("Text in a balloon stays text — remove the balloon first", now)
        }
        Err(_) => app.notify("No text to outline", now),
    }
}

/// The Text editor's path rows for a text on a path: start and end along
/// the path, align to it, Flip, Release, Unlink. True when it changed.
pub fn path_rows(ui: &mut egui::Ui, spec: &mut TextSpec) -> bool {
    use onepaint_ui_kit::{Tokens, widgets};
    let Some(tp) = spec.on_path.as_mut() else { return false };
    let t = Tokens::get(ui.ctx());
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Path").color(t.fg_muted));
        let mut start = (tp.start.unwrap_or(0.0) * 100.0) as f32;
        ui.scope(|ui| {
            ui.set_width(110.0);
            if widgets::slider(ui, &mut start, 0.0..=100.0, None).on_hover_text("Start along path").changed() {
                tp.start = Some(f64::from(start) / 100.0);
                changed = true;
            }
        });
        if widgets::secondary_button(ui, "Flip", 0.0).on_hover_text("Run the text the other way, on the other side of the path").clicked() {
            tp.flip = !tp.flip;
            changed = true;
        }
        if tp.source.is_some()
            && widgets::secondary_button(ui, "Unlink", 0.0)
                .on_hover_text("The text follows its shape: editing or moving the shape moves the text. Unlink keeps a copy of the path, so the two can be edited apart")
                .clicked()
        {
            tp.source = None;
            changed = true;
        }
    });
    let mut release = false;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("End").color(t.fg_muted));
        let mut end = (tp.end.unwrap_or(1.0) * 100.0) as f32;
        ui.scope(|ui| {
            ui.set_width(110.0);
            if widgets::slider(ui, &mut end, 0.0..=100.0, None).on_hover_text("End along path").changed() {
                tp.end = (end < 100.0).then_some(f64::from(end) / 100.0);
                changed = true;
            }
        });
        let names = ["Baseline", "Ascender", "Descender", "Center"];
        let all = [VAlign::Baseline, VAlign::Ascender, VAlign::Descender, VAlign::Center];
        let cur = all.iter().position(|v| *v == tp.valign.unwrap_or_default()).unwrap_or(0);
        if let Some(k) = onepaint_ui_kit::inline::dropdown(ui, "Align to path", &names, cur, false)
            && k != cur
        {
            tp.valign = (k > 0).then_some(all[k]);
            changed = true;
        }
        if widgets::secondary_button(ui, "Release", 0.0).on_hover_text("Take the text off its path, back to plain text").clicked() {
            release = true;
        }
    });
    if release {
        spec.on_path = None;
        changed = true;
    }
    changed
}
