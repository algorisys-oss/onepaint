//! The tool dock follows the active layer (happypaint v0.259.0,
//! `state/tool-dock.ts`). On a vector layer the dock shows a vector toolbox
//! and hides the tools that only lay down pixels; a paint layer brings them
//! back. A tool that works on both kinds stays picked; only a paint-only
//! tool is swapped out on a vector layer (for that kind's last tool, else
//! Select Shape), and coming back to a paint layer restores the paint tool
//! only if the dock made that swap and its pick was kept.

use crate::App;
use onepaint_engine::{Command, Tool};
use onepaint_licence::features::Feature;

/// Tools that only put pixels on a paint layer: hidden from the vector dock.
const PAINT_ONLY: [Tool; 7] = [Tool::Brush, Tool::Eraser, Tool::Smudge, Tool::Mixer, Tool::Fill, Tool::Gradient, Tool::Liquify];

/// How long the offer of a paint layer stays up (s).
const OFFER_SECS: f64 = 6.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Paint,
    Vector,
}

/// What the dock remembers between layers.
#[derive(Clone, Copy, Debug, Default)]
pub struct Follow {
    /// The kind shown last frame.
    kind: Option<Kind>,
    last_paint: Option<Tool>,
    last_vector: Option<Tool>,
    /// The tool the dock itself chose on the last swap to a vector layer.
    pick: Option<Tool>,
}

/// What a notice offers: a paint layer for the tool, or a vector one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    Paint,
    Vector,
}

/// A notice that offers a layer for `tool`. It shows its buttons for
/// as long as `msg` is the notice on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub msg: String,
    pub tool: Tool,
    pub layer: String,
    pub want: Want,
}

pub fn is_paint_only(tool: Tool) -> bool {
    PAINT_ONLY.contains(&tool)
}

/// The tool to land on when the dock switches to `kind`, or `None` to keep
/// the current one (`toolForDock`).
fn tool_for(kind: Kind, current: Tool, remembered: Option<Tool>, dock_pick: Option<Tool>) -> Option<Tool> {
    match kind {
        Kind::Vector if !is_paint_only(current) => None,
        Kind::Vector => Some(remembered.filter(|t| !is_paint_only(*t)).unwrap_or(Tool::SelectShape)),
        Kind::Paint => remembered.filter(|r| dock_pick == Some(current) && *r != current),
    }
}

fn on_vector_layer(app: &App) -> bool {
    app.session.is_path_layer(app.session.active())
}

/// Does the dock show the vector toolbox now?
pub fn vector(app: &App) -> bool {
    app.settings.dock_follows_layer && on_vector_layer(app)
}

/// Switch tools when the dock changes kind. Called once a frame.
pub fn follow(app: &mut App) {
    let kind = if vector(app) { Kind::Vector } else { Kind::Paint };
    let Some(prev) = app.dock_follow.kind.replace(kind) else { return };
    if prev == kind {
        return;
    }
    let current = app.session.tool();
    let f = &mut app.dock_follow;
    match prev {
        Kind::Paint => f.last_paint = Some(current),
        Kind::Vector => f.last_vector = Some(current),
    }
    let remembered = if kind == Kind::Vector { f.last_vector } else { f.last_paint };
    let mut want = tool_for(kind, current, remembered, f.pick);
    // Without a licence Select Shape is locked; the Pen is not.
    if want == Some(Tool::SelectShape) && !crate::gating::access(app).enabled(Feature::VectorSelect) {
        want = Some(Tool::Pen);
    }
    if let Some(t) = want {
        app.set_tool(t);
    }
    app.dock_follow.pick = want.filter(|_| kind == Kind::Vector);
}

fn tool_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Brush => "The Brush",
        Tool::Eraser => "The Eraser",
        Tool::Smudge => "Smudge",
        Tool::Mixer => "The Mixer brush",
        Tool::Fill => "Fill",
        Tool::Gradient => "The Gradient tool",
        Tool::Liquify => "Liquify",
        _ => "That tool",
    }
}

/// A paint-only tool asked for on a vector layer (a shortcut, the command
/// palette, or a press on the canvas): keep the current tool and offer a
/// paint layer to use it on.
pub fn offer(app: &mut App, tool: Tool, now: f64) {
    let msg = format!("Vector layer — {} paints on a paint layer", tool_name(tool));
    app.toast = Some((msg.clone(), now + OFFER_SECS));
    app.dock_offer = Some(Offer { msg, tool, layer: app.session.active().to_string(), want: Want::Paint });
}

/// Arc, Spiral and Rectangular Grid drawn on a paint layer: offer a vector
/// layer to draw them on.
pub fn offer_vector(app: &mut App, kind: onepaint_stroke::shape::ShapeKind, now: f64) {
    use onepaint_stroke::shape::ShapeKind as K;
    let name = match kind {
        K::Arc => "The Arc",
        K::Spiral => "The Spiral",
        _ => "The Rectangular Grid",
    };
    let msg = format!("Paint layer — {name} draws editable shapes on a vector layer");
    app.toast = Some((msg.clone(), now + OFFER_SECS));
    let layer = app.session.active().to_string();
    app.dock_offer = Some(Offer { msg, tool: Tool::Shape, layer, want: Want::Vector });
}

/// Pick a tool as a person asks for one (shortcut, command palette): a
/// paint-only tool on a vector layer becomes the offer instead. Returns
/// whether the tool was picked.
pub fn pick(app: &mut App, tool: Tool, now: f64) -> bool {
    if is_paint_only(tool) && on_vector_layer(app) {
        offer(app, tool, now);
        return false;
    }
    app.set_tool(tool);
    true
}

/// Take the offer: a new paint layer above, or this one turned into paint.
pub fn accept(app: &mut App, o: &Offer, convert: bool, now: f64) {
    app.toast = None;
    app.dock_offer = None;
    if o.want == Want::Vector && !app.require(Feature::VectorLayers) {
        return;
    }
    let cmd = if o.want == Want::Vector {
        Command::CreateVectorLayer { name: None }
    } else if convert {
        Command::RasterizePath { id: o.layer.clone() }
    } else {
        Command::AddLayer
    };
    if let Err(e) = app.session.execute(cmd) {
        app.notify(e.to_string(), now);
        return;
    }
    // Take the layer change before the tool, so the vector tool in use is
    // the one remembered for vector layers.
    follow(app);
    app.set_tool(o.tool);
}

#[cfg(test)]
mod tests {
    use super::*;

    // happypaint `state/tool-dock.test.ts`.
    #[test]
    fn a_paint_only_tool_becomes_select_shape_or_the_last_vector_tool() {
        assert_eq!(tool_for(Kind::Vector, Tool::Brush, None, None), Some(Tool::SelectShape));
        assert_eq!(tool_for(Kind::Vector, Tool::Liquify, None, None), Some(Tool::SelectShape));
        assert_eq!(tool_for(Kind::Vector, Tool::Brush, Some(Tool::Pen), None), Some(Tool::Pen));
        assert_eq!(tool_for(Kind::Vector, Tool::Fill, Some(Tool::Shape), None), Some(Tool::Shape));
        // A remembered paint-only tool is never restored there.
        assert_eq!(tool_for(Kind::Vector, Tool::Eraser, Some(Tool::Smudge), None), Some(Tool::SelectShape));
    }

    #[test]
    fn a_tool_that_works_on_both_kinds_stays() {
        assert_eq!(tool_for(Kind::Vector, Tool::Move, Some(Tool::Pen), None), None);
        assert_eq!(tool_for(Kind::Vector, Tool::Shape, Some(Tool::Pen), None), None);
        assert_eq!(tool_for(Kind::Paint, Tool::Shape, Some(Tool::Brush), None), None);
        assert_eq!(tool_for(Kind::Paint, Tool::Text, Some(Tool::Brush), Some(Tool::SelectShape)), None);
    }

    #[test]
    fn a_paint_layer_gets_its_tool_back_only_after_the_docks_own_swap() {
        let sel = Some(Tool::SelectShape);
        assert_eq!(tool_for(Kind::Paint, Tool::SelectShape, Some(Tool::Brush), sel), Some(Tool::Brush));
        assert_eq!(tool_for(Kind::Paint, Tool::Pen, Some(Tool::Brush), Some(Tool::Pen)), Some(Tool::Brush));
        assert_eq!(tool_for(Kind::Paint, Tool::Pen, Some(Tool::Brush), sel), None);
        assert_eq!(tool_for(Kind::Paint, Tool::Brush, Some(Tool::Brush), Some(Tool::Brush)), None);
    }
}
