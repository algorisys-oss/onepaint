//! The text tool's floating editor (specs 14 and 28): live text, per-run
//! styling of the selection, whole-object style controls and the balloon.

use crate::App;
use crate::layout::PanelId;
use egui::text::LayoutJob;
use egui::{Align2, Area, Color32, Id, Order, RichText, Stroke, TextFormat, pos2};
use onepaint_color::Rgba;
use onepaint_engine::{Command, Tool};
use onepaint_text::balloon::{BalloonShape, default_balloon, tail_angle, tail_from_angle};
use onepaint_text::runs::{StyleEdit, apply_style, apply_to_object, normalize_color, replace_text, spec_runs, style_at};
use onepaint_text::{Align, Renderer, TextSpec, font_stacks};
use onepaint_ui_kit::{Tokens, theme, widgets};
use std::ops::Range;

/// Balloon shapes as the menu names them (TP:300-304).
const SHAPES: [(Option<BalloonShape>, &str); 5] = [
    (None, "None"),
    (Some(BalloonShape::Oval), "Speech"),
    (Some(BalloonShape::Rounded), "Rounded"),
    (Some(BalloonShape::Burst), "Shout"),
    (Some(BalloonShape::Cloud), "Thought"),
];

/// Push the edited spec to the document (creating the object on first text).
pub fn apply(app: &mut App) {
    let Some(te) = app.canvas.text_edit.clone() else { return };
    app.canvas.text_style = TextSpec { text: String::new(), x: 0.0, y: 0.0, rotation: 0.0, box_width: None, runs: None, ..te.spec.clone() };
    match te.target {
        Some((id, i)) => {
            let _ = app.session.execute(Command::UpdateText { id: id.clone(), index: i, spec: te.spec });
            // A text on a shape re-derives its path (font size, a moved
            // shape): keep the editor's copy in step.
            let synced = app.session.texts(&id).get(i).map(|t| t.on_path.clone());
            if let (Some(on_path), Some(t)) = (synced, app.canvas.text_edit.as_mut()) {
                t.spec.on_path = on_path;
            }
        }
        None if !te.spec.text.is_empty() => {
            let _ = app.session.execute(Command::AddText { spec: te.spec });
            let id = app.session.active().to_string();
            let n = app.session.texts(&id).len();
            if let Some(t) = app.canvas.text_edit.as_mut() {
                t.target = (n > 0).then(|| (id, n - 1));
            }
        }
        None => {}
    }
}

pub fn finish(app: &mut App) {
    let Some(te) = app.canvas.text_edit.take() else { return };
    let empty = te.spec.text.trim().is_empty();
    match te.target {
        Some((id, i)) if empty => delete_text(app, &id, i),
        target => app.canvas.last_text = target.filter(|_| !empty),
    }
}

/// Remove one text object; its layer goes with the last one (happypaint
/// v0.255.2). One undo brings it back.
fn delete_text(app: &mut App, id: &str, index: usize) {
    app.canvas.last_text = None;
    let last = app.session.texts(id).len() == 1;
    // The only layer of a drawing can't go: then just the text does.
    if !last || app.session.execute(Command::DeleteLayer { id: id.to_string() }).is_err() {
        let _ = app.session.execute(Command::DeleteText { id: id.to_string(), index });
    }
}

/// Delete or Backspace with the Text tool, outside the editor: the text
/// last edited goes. False when the active layer isn't a text layer, so the
/// key keeps its usual meaning.
pub fn delete_selected(app: &mut App, now: f64) -> bool {
    let active = app.session.active().to_string();
    if app.session.tool() != Tool::Text || app.session.texts(&active).is_empty() {
        return false;
    }
    let picked = app.canvas.last_text.clone().filter(|(id, i)| *id == active && *i < app.session.texts(id).len());
    let locked = app.session.doc().layer(&active).is_some_and(|l| l.locked);
    match picked {
        _ if locked => app.notify("Layer is locked", now),
        Some((id, i)) => delete_text(app, &id, i),
        None => app.notify("Click a text to select it, then delete it", now),
    }
    true
}

/// A toolbar command on the selection, or on the whole object when nothing is selected.
fn style(spec: &TextSpec, sel: Option<Range<usize>>, edit: StyleEdit) -> TextSpec {
    match sel.filter(|r| r.start < r.end) {
        Some(r) => apply_style(spec, r, &edit),
        None => apply_to_object(spec, &edit),
    }
}

/// The field's rich preview of the runs, kept in step with the typed `text`.
fn rich_job(spec: &TextSpec, text: &str, fg: Color32, wrap: f32) -> LayoutJob {
    let s = replace_text(spec, text);
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    let base = s.font_size_px.max(1.0);
    for r in spec_runs(&s) {
        let size = (15.0 * r.font_size_px.unwrap_or(base) / base).clamp(9.0, 30.0) as f32;
        let font_id = if r.bold.unwrap_or(s.bold) { theme::semibold(size) } else { egui::FontId::proportional(size) };
        let color = r.color.as_deref().and_then(|c| Rgba::from_hex(&normalize_color(c))).map_or(fg, widgets::to_color32);
        let line = |on: Option<bool>| if on == Some(true) { Stroke::new(1.0, color) } else { Stroke::NONE };
        let format = TextFormat {
            font_id,
            color,
            italics: r.italic.unwrap_or(s.italic),
            underline: line(r.underline),
            strikethrough: line(r.strikethrough),
            ..Default::default()
        };
        job.append(&r.text, 0.0, format);
    }
    job
}

/// The editor's size, roughly, for placing it.
const EDITOR_SIZE: egui::Vec2 = egui::vec2(360.0, 470.0);
/// Kept clear of the window's top and left edges (menus, tool bar).
const EDGE: f32 = 70.0;

/// Where the editor goes so it doesn't hide the text (`text`, window px):
/// below it, else above, else to its right, else to its left, else as far
/// down as fits.
fn place_beside(text: egui::Rect, screen: egui::Rect) -> egui::Pos2 {
    let gap = 14.0;
    let x = text.left().clamp(EDGE, screen.right() - EDITOR_SIZE.x);
    let y = text.top().clamp(EDGE, screen.bottom() - EDITOR_SIZE.y);
    if text.bottom() + gap + EDITOR_SIZE.y <= screen.bottom() {
        pos2(x, text.bottom() + gap)
    } else if text.top() - gap - EDITOR_SIZE.y >= EDGE {
        pos2(x, text.top() - gap - EDITOR_SIZE.y)
    } else if text.right() + gap + EDITOR_SIZE.x <= screen.right() {
        pos2(text.right() + gap, y)
    } else if text.left() - gap - EDITOR_SIZE.x >= EDGE {
        pos2(text.left() - gap - EDITOR_SIZE.x, y)
    } else {
        pos2(x, (text.bottom() + gap).clamp(EDGE, screen.bottom() - EDITOR_SIZE.y))
    }
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    if app.session.tool() != Tool::Text {
        if app.canvas.text_edit.is_some() {
            finish(app);
        }
        return;
    }
    // While the Text panel is open the editor lives there (`panel`).
    if crate::dock::panel_open(app, PanelId::Text) {
        return;
    }
    let Some(te) = app.canvas.text_edit.clone() else { return };
    // Anchor under the text block, clamped on screen.
    let spec = if te.spec.text.is_empty() { TextSpec { text: " ".into(), ..te.spec.clone() } } else { te.spec.clone() };
    let quad = Renderer::new().quad(&spec).unwrap_or([[te.spec.x, te.spec.y]; 4]);
    // Path text: keep its start and end handles clear too.
    let handles = onepaint_text::outline::path_handles(&spec).map(|(a, b)| [a, b]).unwrap_or_default();
    let pts: Vec<[f64; 2]> =
        quad.iter().chain(handles.iter().filter(|_| spec.on_path.is_some())).map(|p| app.canvas.doc_to_win(*p)).collect();
    let (lo, hi) = pts.iter().fold(([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]), |(lo, hi), p| {
        ([lo[0].min(p[0] as f32), lo[1].min(p[1] as f32)], [hi[0].max(p[0] as f32), hi[1].max(p[1] as f32)])
    });
    let pos = place_beside(egui::Rect::from_min_max(lo.into(), hi.into()), ctx.content_rect());
    let sel_id = Id::new(("text-editor-selection", te.target.clone()));
    let current = app.session.color().to_hex();
    let mut out = (false, false, None);
    Area::new(Id::new("text-editor")).order(Order::Foreground).pivot(Align2::LEFT_TOP).fixed_pos(pos).show(ctx, |ui| {
        widgets::popover_frame(ui).show(ui, |ui| {
            ui.set_width(330.0);
            out = editor(app, ui, sel_id, &current);
        });
    });
    settle(app, out, ctx.input(|i| i.time));
}

/// The Text panel (happypaint v0.210.0): the same editor, docked, grouped
/// or floating. Docked or grouped it stays shown under every tool; floating
/// it shows with the Text tool (`dock::shown`).
pub fn panel(app: &mut App, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    crate::dock::fit_width(ui, 330.0);
    let target = app.canvas.text_edit.as_ref().map(|te| te.target.clone());
    let Some(target) = target.filter(|_| app.session.tool() == Tool::Text) else {
        ui.label(
            RichText::new("Click the canvas with the Text tool to add text, or click a text object to edit it.")
                .font(theme::medium(11.0))
                .color(t.fg_faint),
        );
        return;
    };
    let sel_id = Id::new(("text-editor-selection", target));
    let current = app.session.color().to_hex();
    let out = editor(app, ui, sel_id, &current);
    settle(app, out, ui.input(|i| i.time));
}

/// Act on what the editor did.
fn settle(app: &mut App, (changed, done, action): Outcome, now: f64) {
    if let Some(cmd) = action {
        match cmd {
            Command::CreateOutlines { id, indices } => crate::text_shapes::create_outlines(app, &id, indices, now),
            Command::DeleteText { id, index } => delete_text(app, &id, index),
            cmd => {
                let _ = app.session.execute(cmd);
            }
        }
        app.canvas.text_edit = None;
        return;
    }
    if changed {
        apply(app);
    }
    if done {
        finish(app);
    }
}

/// What the editor did this frame: an edit, Done, or a command to run.
type Outcome = (bool, bool, Option<Command>);

/// The editor's controls, for the popover or the Text panel.
fn editor(app: &mut App, ui: &mut egui::Ui, sel_id: Id, current: &str) -> Outcome {
    let t = Tokens::get(ui.ctx());
    let mut changed = false;
    let mut done = false;
    let mut action: Option<Command> = None;
    let current = current.to_string();
    let Some(ed) = app.canvas.text_edit.as_mut() else { return (false, false, None) };
    let before = ed.spec.clone();
    let mut text = ed.spec.text.clone();
    let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
        let job = rich_job(&before, buf.as_str(), t.fg, wrap);
        ui.ctx().fonts_mut(|f| f.layout_job(job))
    };
    let out = egui::TextEdit::multiline(&mut text)
        .desired_rows(3)
        .desired_width(f32::INFINITY)
        .hint_text("Type here…")
        .layouter(&mut layouter)
        .show(ui);
    let field = out.response.clone();
    if ed.target.is_none() && text.is_empty() {
        field.request_focus();
    }
    if field.changed() {
        ed.spec = replace_text(&before, &text);
        changed = true;
    }
    if field.has_focus()
        && let Some(cr) = out.cursor_range
    {
        let r = cr.as_sorted_char_range();
        ui.data_mut(|d| d.insert_temp(sel_id, r.start.0..r.end.0));
    }
    let sel: Option<Range<usize>> = ui.data(|d| d.get_temp(sel_id)).filter(|r: &Range<usize>| r.start < r.end);
    let state = style_at(&ed.spec, sel.clone().unwrap_or(0..usize::MAX));
    // B / I / U / S, A− / A+ and the font act on the selection, else on the object.
    let mut edit: Option<StyleEdit> = None;
    ui.horizontal(|ui| {
        let toggles = [
            (state.bold, RichText::new("B").strong(), StyleEdit::Bold, "Bold"),
            (state.italic, RichText::new("I").italics(), StyleEdit::Italic, "Italic"),
            (state.underline, RichText::new("U").underline(), StyleEdit::Underline, "Underline"),
            (state.strikethrough, RichText::new("S").strikethrough(), StyleEdit::Strikethrough, "Strikethrough"),
        ];
        for (on, label, e, tip) in toggles {
            if ui.selectable_label(on, label).on_hover_text(tip).clicked() {
                edit = Some(e);
            }
        }
        if ui.button("A−").on_hover_text("Smaller").clicked() {
            edit = Some(StyleEdit::ScaleSize(1.0 / 1.1));
        }
        if ui.button("A+").on_hover_text("Larger").clicked() {
            edit = Some(StyleEdit::ScaleSize(1.1));
        }
        let family = state.family.as_deref().unwrap_or("");
        let name = match font_stacks().find(|f| f.1 == family) {
            Some(f) => f.0,
            None if state.family.is_none() => "Mixed",
            None => "Custom",
        };
        egui::ComboBox::from_id_salt("font").selected_text(name).width(96.0).show_ui(ui, |ui| {
            for (name, stack) in font_stacks() {
                if ui.selectable_label(family == stack, name).clicked() {
                    edit = Some(StyleEdit::Font(stack.to_string()));
                }
            }
        });
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("Size").color(t.fg_muted));
        changed |= ui.add(egui::DragValue::new(&mut ed.spec.font_size_px).range(4.0..=1000.0).suffix(" px").speed(0.5)).changed();
        for (a, l) in [(Align::Left, "Left"), (Align::Center, "Centre"), (Align::Right, "Right")] {
            if ui.selectable_label(ed.spec.align == a, l).clicked() {
                ed.spec.align = a;
                changed = true;
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("Line").color(t.fg_muted));
        changed |= ui.add(egui::DragValue::new(&mut ed.spec.line_height).range(0.5..=3.0).speed(0.01)).changed();
        ui.label(RichText::new("Spacing").color(t.fg_muted));
        changed |= ui
            .add(egui::DragValue::new(&mut ed.spec.letter_spacing).range(-20.0..=80.0).speed(0.2).suffix(" px"))
            .on_hover_text("Letter spacing")
            .changed();
        let mut wrap = ed.spec.box_width.is_some();
        if widgets::toggle(ui, &mut wrap, "Wrap").changed() {
            ed.spec.box_width = wrap.then_some(300.0);
            changed = true;
        }
        if let Some(w) = ed.spec.box_width.as_mut() {
            changed |= ui.add(egui::DragValue::new(w).range(8.0..=10000.0).suffix(" px")).changed();
        }
    });
    ui.horizontal(|ui| {
        let mut ow = ed.spec.outline_width.unwrap_or(0.0);
        ui.label(RichText::new("Outline").color(t.fg_muted));
        if ui.add(egui::DragValue::new(&mut ow).range(0.0..=40.0).suffix(" px")).changed() {
            ed.spec.outline_width = (ow > 0.0).then_some(ow);
            changed = true;
        }
        let mut bg = ed.spec.bg_color.is_some();
        if widgets::toggle(ui, &mut bg, "Background").changed() {
            ed.spec.bg_color = bg.then(|| "#ffffff".to_string());
            if bg {
                ed.spec.balloon = None; // a balloon is a background with a shape
            }
            changed = true;
        }
    });
    // Speech balloon (TP:285-344).
    ui.horizontal(|ui| {
        let shape = ed.spec.balloon.as_ref().map(|b| b.shape);
        let name = SHAPES.iter().find(|s| s.0 == shape).map_or("None", |s| s.1);
        egui::ComboBox::from_label("Balloon").selected_text(name).width(90.0).show_ui(ui, |ui| {
            for (s, label) in SHAPES {
                if ui.selectable_label(shape == s, label).clicked() && shape != s {
                    match s {
                        None => ed.spec.balloon = None,
                        Some(s) => {
                            ed.spec.bg_color = None;
                            let b = ed.spec.balloon.get_or_insert_with(|| default_balloon(s));
                            b.shape = s;
                        }
                    }
                    changed = true;
                }
            }
        });
        if let Some(b) = ed.spec.balloon.as_mut() {
            let mut sw = b.stroke_width.unwrap_or(2.0);
            if ui.add(egui::DragValue::new(&mut sw).range(0.0..=40.0).suffix(" px")).on_hover_text("Balloon outline width").changed() {
                b.stroke_width = Some(sw);
                changed = true;
            }
        }
    });
    if let Some(b) = ed.spec.balloon.as_mut() {
        let size = ed.spec.font_size_px;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Tail").color(t.fg_muted));
            let mut deg = tail_angle(b.tail.as_ref()) as f32;
            ui.scope(|ui| {
                ui.set_width(150.0);
                if widgets::slider(ui, &mut deg, 0.0..=360.0, None).on_hover_text("Point the balloon at whoever is speaking").changed() {
                    b.tail = Some(tail_from_angle(size, deg.round() as f64));
                    changed = true;
                }
            });
            if ui.selectable_label(b.tail.is_none(), "No tail").clicked() {
                b.tail = None;
                changed = true;
            }
        });
    }
    if crate::text_shapes::path_rows(ui, &mut ed.spec) {
        changed = true;
    }
    ui.label(RichText::new("Colour buttons take the current colour:").font(theme::medium(10.5)).color(t.fg_faint));
    ui.horizontal_wrapped(|ui| {
        if widgets::secondary_button(ui, "Text", 0.0).on_hover_text("Colour the selection, or all the text").clicked() {
            edit = Some(StyleEdit::Color(current.clone()));
        }
        if widgets::secondary_button(ui, "Outline", 0.0).on_hover_text("Glyph outline colour").clicked() {
            ed.spec.outline_color = Some(current.clone());
            changed = true;
        }
        if ed.spec.bg_color.is_some() && widgets::secondary_button(ui, "Background", 0.0).clicked() {
            ed.spec.bg_color = Some(current.clone());
            changed = true;
        }
        if let Some(b) = ed.spec.balloon.as_mut() {
            if widgets::secondary_button(ui, "Fill", 0.0).on_hover_text("Balloon fill").clicked() {
                b.fill = current.clone();
                changed = true;
            }
            if widgets::secondary_button(ui, "Rim", 0.0).on_hover_text("Balloon outline colour").clicked() {
                b.stroke = Some(current.clone());
                changed = true;
            }
        }
    });
    if let Some(e) = edit {
        ed.spec = style(&ed.spec, sel, e);
        changed = true;
        field.request_focus(); // keep editing the same selection
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if widgets::primary_button(ui, "Done", 80.0).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            done = true;
        }
        if let Some((id, i)) = ed.target.clone()
            && widgets::secondary_button(ui, "Delete", 70.0).clicked()
        {
            action = Some(Command::DeleteText { id, index: i });
        }
        if let Some((id, _)) = ed.target.clone()
            && widgets::secondary_button(ui, "Rasterise", 80.0).on_hover_text("Turn the text layer into pixels").clicked()
        {
            action = Some(Command::RasterizeText { id });
        }
        if let Some((id, i)) = ed.target.clone()
            && widgets::secondary_button(ui, "Create outlines", 0.0)
                .on_hover_text("Turn the text into vector shapes, one per letter. One undo brings the text back")
                .clicked()
        {
            action = Some(Command::CreateOutlines { id, indices: Some(vec![i]) });
        }
    });
    (changed, done, action)
}

#[cfg(test)]
mod place_tests {
    use super::*;

    #[test]
    fn the_editor_goes_where_it_hides_no_text() {
        let screen = egui::Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(1360.0, 768.0));
        let r = |x0: f32, y0: f32, x1: f32, y1: f32| egui::Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
        // Room below.
        assert_eq!(place_beside(r(200.0, 100.0, 400.0, 150.0), screen), pos2(200.0, 164.0));
        // Low on screen: above.
        assert_eq!(place_beside(r(200.0, 600.0, 400.0, 650.0), screen), pos2(200.0, 116.0));
        // Tall text in the middle: to its right.
        let p = place_beside(r(300.0, 300.0, 600.0, 560.0), screen);
        assert_eq!(p.x, 614.0);
        assert!(!r(300.0, 300.0, 600.0, 560.0).intersects(egui::Rect::from_min_size(p, EDITOR_SIZE)));
    }
}
