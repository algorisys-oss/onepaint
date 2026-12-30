//! The vector style controls: the options bar for the Pen, Shape and
//! Select Shape tools, and the Properties panel's Stroke section.

use crate::App;
use crate::vselect::{arrange, recolor, restyle};
use egui::Ui;
use onepaint_engine::Tool;
use onepaint_engine::vector::{edit, style};

/// The arrowhead controls, folded behind Arrows ▾ (the bar is one full
/// row): each end's kind, swap, the size of both, and ⋯
/// for each end's own size, offset and flip.
fn heads(ui: &mut Ui, next: &mut style::VectorStyle) {
    use onepaint_stroke::arrowheads::{ArrowHeadKind, HEAD_OFFSET_MAX};
    use onepaint_ui_kit::inline::{chip, dropdown_shown, inline_number};
    use style::{HEAD_PCT_MAX, HEAD_PCT_MIN};
    let id = ui.id().with("heads");
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if onepaint_ui_kit::inline::menu_chip(ui, "Arrows", open).on_hover_text("Arrowheads at the line's start and end").clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    if !open {
        return;
    }
    let names: Vec<&str> = std::iter::once("None").chain(ArrowHeadKind::ALL.iter().map(|k| k.label())).collect();
    let pick = |ui: &mut Ui, label: &str, kind: &mut Option<ArrowHeadKind>| {
        let at = kind.and_then(|k| ArrowHeadKind::ALL.iter().position(|x| *x == k)).map_or(0, |i| i + 1);
        if let Some(i) = dropdown_shown(ui, label, names[at], &names, Some(at), true) {
            *kind = i.checked_sub(1).map(|i| ArrowHeadKind::ALL[i]);
        }
    };
    pick(ui, "Start", &mut next.start.kind);
    ui.add_enabled_ui(next.start != next.end, |ui| {
        if onepaint_ui_kit::icons::button(ui, "arrow-left-right", 24.0, false, "Swap the start and end arrowheads").clicked() {
            std::mem::swap(&mut next.start, &mut next.end);
        }
    });
    pick(ui, "End", &mut next.end.kind);
    if next.start.kind.is_none() && next.end.kind.is_none() {
        return;
    }
    let mut pct = next.head_scale();
    if inline_number(ui, "Head", &mut pct, HEAD_PCT_MIN..=HEAD_PCT_MAX, "%", 0)
        .on_hover_text("Arrowhead size: 100% is 4 × the line width long")
        .changed()
    {
        (next.start.scale, next.end.scale) = (pct, pct);
    }
    let id = ui.id().with("head-options");
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if onepaint_ui_kit::icons::button(ui, "ellipsis", 24.0, open, "Arrowhead options: each end's size, offset along the line, and flip")
        .clicked()
    {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    if !open {
        return;
    }
    for (name, h) in [("Start", &mut next.start), ("End", &mut next.end)] {
        let Some(kind) = h.kind else { continue };
        inline_number(ui, &format!("{name} size"), &mut h.scale, HEAD_PCT_MIN..=HEAD_PCT_MAX, "%", 0);
        inline_number(ui, &format!("{name} offset"), &mut h.offset, -HEAD_OFFSET_MAX..=HEAD_OFFSET_MAX, "px", 0)
            .on_hover_text("Move the head along the line: + out past the end, − back over the line");
        ui.add_enabled_ui(kind.flips(), |ui| {
            if chip(ui, &format!("Flip {}", name.to_lowercase()), h.flip).on_hover_text("Point the head back into the line").clicked() {
                h.flip = !h.flip;
            }
        });
    }
}

/// The bar went from `shown` to `next`: that is now the style for new
/// shapes, and Select Shape restyles its selection.
fn apply_style(app: &mut App, shown: style::VectorStyle, next: style::VectorStyle) {
    if next != shown {
        let restyles = next.stroke != shown.stroke
            || next.width != shown.width
            || next.cap != shown.cap
            || next.join != shown.join
            || next.dash != shown.dash
            || next.start != shown.start
            || next.end != shown.end
            || next.art != shown.art;
        app.settings.vector_style = next.sane();
        app.settings.save();
        app.canvas.vector.style = app.settings.vector_style.clone();
        if app.session.tool() == Tool::SelectShape && restyles {
            restyle(app);
        }
    }
}

// ── The style bar ───────────────────────────────────────────────────────

/// The first selected shape's style, or the one for new shapes.
fn shown_style(app: &App) -> style::VectorStyle {
    let saved = app.settings.vector_style.clone().sane();
    if app.session.tool() != Tool::SelectShape {
        return saved;
    }
    let specs = app.session.paths(app.session.active());
    let first = app.canvas.vector.sel.first().and_then(|&i| specs.get(i));
    first.and_then(|s| style::style_from_spec(s, &saved)).unwrap_or(saved)
}

/// Brush or Plain, and a plain stroke's width.
fn stroke_kind(ui: &mut Ui, shown: &style::VectorStyle, next: &mut style::VectorStyle) {
    use onepaint_ui_kit::inline::inline_number;
    use style::StrokeStyle;
    let kinds = ["Brush", "Plain"];
    let cur = usize::from(shown.stroke == StrokeStyle::Plain);
    if let Some(i) = crate::chrome::segmented(ui, &kinds, cur) {
        next.stroke = if i == 1 { StrokeStyle::Plain } else { StrokeStyle::Brush };
    }
    if next.stroke == StrokeStyle::Plain {
        let mut w = next.width;
        if inline_number(ui, "W", &mut w, style::WIDTH_MIN..=style::WIDTH_MAX, "px", 1).changed() {
            next.width = w;
        }
    }
}

/// A plain stroke's ends and corners.
fn stroke_ends(ui: &mut Ui, next: &mut style::VectorStyle) {
    use onepaint_stroke::bezier::{LineCap, LineJoin};
    use onepaint_ui_kit::inline::dropdown;
    let caps = [LineCap::Butt, LineCap::Round, LineCap::Square];
    let at = caps.iter().position(|c| *c == next.cap).unwrap_or(1);
    if let Some(i) = dropdown(ui, "Ends", &["Butt", "Round", "Square"], at, true) {
        next.cap = caps[i];
    }
    let joins = [LineJoin::Miter, LineJoin::Round, LineJoin::Bevel];
    let at = joins.iter().position(|j| *j == next.join).unwrap_or(1);
    if let Some(i) = dropdown(ui, "Corners", &["Miter", "Round", "Bevel"], at, true) {
        next.join = joins[i];
    }
}

/// A plain stroke's dashes.
fn stroke_dash(ui: &mut Ui, next: &mut style::VectorStyle) {
    use style::DashPreset;
    let dashes = [DashPreset::Solid, DashPreset::Dash, DashPreset::Dot];
    let at = dashes.iter().position(|d| *d == next.dash).unwrap_or(0);
    if let Some(i) = onepaint_ui_kit::inline::dropdown(ui, "Line", &["Solid", "Dashed", "Dotted"], at, true) {
        next.dash = dashes[i];
    }
}

/// The Properties panel's Stroke section: the bar's own stroke controls.
pub fn stroke_panel(app: &mut App, ui: &mut Ui) {
    let shown = shown_style(app);
    let mut next = shown.clone();
    // Set rows, so that no label parts from its control.
    ui.horizontal(|ui| stroke_kind(ui, &shown, &mut next));
    if next.stroke == style::StrokeStyle::Plain {
        ui.horizontal(|ui| stroke_ends(ui, &mut next));
        ui.horizontal_wrapped(|ui| {
            stroke_dash(ui, &mut next);
            crate::vart::picker(app, ui, &mut next);
            heads(ui, &mut next);
        });
    }
    apply_style(app, shown, next);
}

/// The vector style controls (Pen, Shape and Select Shape), and Select
/// Shape's Fill, Recolour, Edit points, Arrange, Pathfinder and Path. With a selection the
/// bar shows the first selected shape's style; an edit becomes the style
/// for new shapes and restyles the selection (one undo step).
pub fn style_bar(app: &mut App, ui: &mut Ui) -> Option<egui::Rect> {
    use onepaint_ui_kit::inline::chip;
    use style::{FillFrom, StrokeStyle};
    let selecting = app.session.tool() == Tool::SelectShape;
    if selecting {
        crate::vdistort::bar(app, ui);
        crate::vpuppet::bar(app, ui);
        crate::vblend::bar(app, ui);
        crate::vrepeat::bar(app, ui);
    }
    let shown = shown_style(app);
    let mut next = shown.clone();
    stroke_kind(ui, &shown, &mut next);
    if next.stroke == StrokeStyle::Plain {
        stroke_ends(ui, &mut next);
        stroke_dash(ui, &mut next);
    }
    let at = usize::from(next.fill_from == FillFrom::Bg);
    let from_label = if at == 1 { "Fill BG" } else { "Fill FG" };
    if let Some(i) = onepaint_ui_kit::inline::menu_dropdown(ui, from_label, &["Fill from foreground", "Fill from background"], Some(at)) {
        next.fill_from = if i == 1 { FillFrom::Bg } else { FillFrom::Fg };
    }
    apply_style(app, shown, next.clone());
    // Brushes and arrowheads come after the older controls, so those keep their places.
    let arrows = |app: &mut App, ui: &mut Ui| {
        let mut with = next.clone();
        if next.stroke == StrokeStyle::Plain {
            crate::vart::picker(app, ui, &mut with);
            heads(ui, &mut with);
        }
        apply_style(app, next.clone(), with);
    };
    if !selecting {
        arrows(app, ui);
        return None;
    }
    crate::vcut::bar(app, ui);
    crate::vwidth::bar(app, ui);
    let has = !app.canvas.vector.sel.is_empty();
    if !has {
        arrows(app, ui);
        return None;
    }
    crate::connector_ui::bar(app, ui);
    let colours = crate::vops::fill_picker(app, ui);
    arrows(app, ui);
    if onepaint_ui_kit::icons::button(
        ui,
        "palette",
        26.0,
        false,
        "Recolour: stroke in the foreground colour; fills from the chosen swatch (a gradient runs foreground → background)",
    )
    .clicked()
    {
        recolor(app);
    }
    if app.canvas.vector.sel.len() == 1
        && chip(ui, "Edit points", app.canvas.vector.nodes).on_hover_text("Edit points (Enter, or double-click)").clicked()
    {
        app.canvas.vector.nodes = !app.canvas.vector.nodes;
    }
    crate::vcut::average_menu(app, ui);
    let dirs = [edit::Arrange::Front, edit::Arrange::Forward, edit::Arrange::Backward, edit::Arrange::Back];
    let names = ["Bring to front", "Bring forward", "Send backward", "Send to back"];
    if let Some(i) = onepaint_ui_kit::inline::menu_dropdown(ui, "Arrange", &names, None) {
        arrange(app, dirs[i]);
    }
    crate::vops::shape_ops(app, ui);
    colours
}
