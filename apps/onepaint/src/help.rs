//! Help (happypaint `components/help-dialog`): the shortcut and gesture
//! reference, and a guide to the tool bar, panels and features that need
//! more than a key to explain.

use crate::App;
use egui::{Id, RichText, Ui};
use onepaint_ui_kit::{Tokens, theme, widgets};

/// Guide topics: a title and (gesture or control, what it does) rows.
pub const GUIDE: &[(&str, &[(&str, &str)])] = &[
    (
        "Tool bar",
        &[
            ("Grip (dotted handle)", "Drag to move the bar anywhere"),
            ("Double-click the grip", "Switch between a horizontal bar and a vertical one"),
            ("Drop it at a window edge", "Docks it as a full-height rail; the canvas makes room. Drag the grip again to tear it off"),
            ("Its trailing edge", "Drag to set how many button columns it has; double-click for the automatic width"),
            ("Click the active tool again", "Opens that tool's options"),
            ("Narrow window", "Below 900 px the bar becomes a strip above the status bar, and docked panels open as popovers"),
        ],
    ),
    (
        "Status bar",
        &[
            ("Left", "Saved state, the tool, brush and size, your colour, the layer and the cursor position"),
            ("Colour swatch", "Drag it onto the canvas for ColorDrop (below)"),
            ("Fill tool", "Threshold and Grow sliders appear next to the colour (and Close gaps, in a wide window)"),
            (
                "Fill ▸ Lasso Fill / Lasso Erase",
                "Draw a freehand shape; on release its inside fills with the colour, or is erased. Esc cancels; it stays inside a selection",
            ),
            (
                "Brushes ▸ Large, Compact, List",
                "The size of the brush tiles; they also shrink as the panel narrows, down to previews with the name as a tooltip",
            ),
            ("Fill ▸ Tone", "Each fill adds a screentone layer masked to the area, its dots at the next angle"),
            ("Document", "Size, DPI and bit depth; click for the paper and document settings"),
            ("Dial and degrees", "Drag the dial to rotate the view; click it, or double-click the degrees, to reset"),
            ("− 100% +", "Zoom out, back to 100%, zoom in"),
            ("Mirror buttons", "Vertical and horizontal symmetry; both on gives four-way"),
            (
                "Crosshair (symmetry on)",
                "Move axis: drag on the canvas to place the mirror centre (also Shift+Y); click it again when done",
            ),
            ("Curve (perspective on)", "Edit the vanishing points on the canvas (Shift+P)"),
            ("Bucket / contrast", "Fill mode (brush strokes fill their outline, F) and the grayscale value check (Ctrl+Y)"),
        ],
    ),
    (
        "ColorDrop",
        &[
            ("Drag the status-bar swatch onto the canvas", "Fills the area under the pointer with that colour, live, as you move"),
            ("Hold still for a moment", "Locks the spot; now slide left or right to lower or raise the threshold (shown at the top)"),
            ("Release", "Keeps the fill, as one undo step"),
            ("Esc, or leave the canvas", "Cancels it"),
            ("What it fills", "The active layer, like the bucket: inside the selection, respecting alpha lock"),
        ],
    ),
    (
        "Panels & docking",
        &[
            ("Grip at the top of a popover", "Layers, Brushes, Colour, Guides and tool options: drag it to float the panel"),
            ("Drop a panel at a window edge", "Docks it to that side; the drop height picks its slot"),
            ("Drop it on a docked panel's header", "Joins that side as tabs"),
            (
                "Drop it on a floating panel's title",
                "The two share one floating window with a tab each; drag a tab out to split them again",
            ),
            ("Drag a docked header or a floating title", "Tears the panel off again"),
            ("Splitter between docked panels", "Drag to share the height; drag a dock's inner edge to set its width"),
            ("Chevron", "Collapses a docked panel to its header, or folds a floating one to its title (double-click works too)"),
            ("Stack / tabs icon", "Shows a side's panels as tabs, or stacks them again"),
            ("Floating window edges", "Drag to resize"),
            ("Menu ▸ Panels", "Opens Align, Properties, Tool options, Palettes, Navigator and Undo History, and resets the layout"),
            ("Saved", "Where everything lives is remembered between sessions"),
        ],
    ),
    (
        "Workspaces",
        &[
            ("View ▸ Workspace: Paint", "The default: floating panels and side sliders, the canvas first"),
            (
                "View ▸ Workspace: Pro",
                "Krita-style: Navigator, Colour, Brushes, Layers and Undo History docked right; Size and Opacity in the options bar",
            ),
            ("Status bar chip", "Shows the workspace; click it for the other one"),
            ("Each workspace", "Keeps its own panel layout; Reset panel layout resets only the one you are in"),
            ("Narrow windows", "Pro needs 1024 px; below that the app falls back to Paint and returns when the window widens"),
            ("Number fields", "Take arithmetic: *2, /3, 50% or 120+16, applied on Enter"),
            ("Transform fields", "The 3 × 3 grid picks the point X and Y measure, which also stays put when W or H change"),
            ("Navigator", "The whole drawing small with the view outlined: press or drag on it to move the view"),
            ("Undo History", "Every step by name; click one to go back (or forward) to it; Ctrl+Z walks the same list"),
        ],
    ),
    (
        "Panel (manga)",
        &[
            ("Pick the Panel tool", "Its options open: ready-made page layouts (1×2 … 4×2), gutter, border and page margin"),
            ("Drag on bare page", "Draws a panel: a group with an empty Art layer inside, plus its border"),
            ("Drag inside a panel", "Cuts it in two along the line; the panel keeps its art and one half"),
            ("Drag a corner handle", "Reshapes that corner; the handles show whenever the tool is active"),
            ("Drag the frame line", "Moves the whole frame. The art stays put, so this re-crops what you drew"),
            ("While dragging", "A new frame previews as a rectangle, a cut as a line across the panel"),
            ("A very short drag", "Does nothing, so a stray tap never leaves a stray frame"),
            ("Art is clipped", "Anything painted on a panel's layers stops at its frame"),
            ("Gutter and Border", "Apply to every panel on the page at once; one undo step per slider drag"),
            ("Borders", "One editable path layer for the page, redrawn whenever panels change"),
            ("Undo", "One step per frame, cut, reshape or move"),
        ],
    ),
    (
        "Manga & comics",
        &[
            ("Manga brushes", "A Manga category in the brush library: G-pen, Maru pen, Millipen, Tone Scraper, Tone Fade"),
            ("Screentone", "Adjustments ▸ Pixelate ▸ Screentone, as a live layer: LPI, density, angle and dot shape"),
            ("Focus / speed lines", "Adjustments ▸ Effect lines: drawn with your current brush as editable path layers"),
            ("Balloons", "Text tool: speech, rounded, shout and thought shapes with a tail"),
            ("Books", "Open several pages as tabs and save them together as a .happypaint-book"),
        ],
    ),
    (
        "Vector shapes",
        &[
            (
                "Vector toolbox",
                "On a vector layer the tool dock shows the vector tools and hides the ones that only paint pixels; a paint layer brings them back. Settings ▸ Interface ▸ Tool dock follows the layer turns it off",
            ),
            (
                "Tool groups (corner mark)",
                "Click to use the tool shown; click again, right-click, or press and hold with a finger or pen to pick another",
            ),
            (
                "Painting shortcut on a vector layer",
                "B, E, G… offer New paint layer above or Convert to paint; the current tool stays until you choose",
            ),
            (
                "V, A and Ctrl+T",
                "On a vector layer V is Select Shape and A is Direct Select (one click shows a shape's points); Ctrl/⌘+T moves the whole layer",
            ),
            (
                "Rotate, Reflect, Scale",
                "Modify group: click to set the reference point, then drag. Free Transform also shears: drag the middle of a side along it",
            ),
            (
                "Smooth, Path Eraser, Join",
                "Draw group: drag along an outline to smooth it, across it to remove that part, or from one open end to another to join them",
            ),
            (
                "Properties",
                "The sliders button on the task bar: typed position, size and turn, opacity and blend of each shape, fill, stroke and corners",
            ),
            ("Customise toolbar", "Click the VECTOR heading to choose which tools the vector toolbar shows"),
            (
                "Task bar",
                "Under selected shapes: Unite, Minus Front, Group, Clipping mask and Compound path (two or more); Edit points and Ungroup (one); Join, Delete and More",
            ),
            (
                "Curvature",
                "Pen ▸ Curvature: click through points for a smooth curve; click the first point to close it, double-click or Enter to end it open",
            ),
            ("New vector layer", "Layer ▸ New vector layer. On it the Shape tool (U) and the Pen (P) add shapes that stay editable"),
            (
                "Style",
                "Brush or Plain stroke; Plain has a width, ends, corners and dashes. The fill comes from the foreground or background swatch",
            ),
            (
                "Select Shape (V)",
                "Click a shape to pick it, Shift-click to add or remove, drag on empty canvas to pick what the box touches",
            ),
            ("Move, copy", "Drag a picked shape; Alt-drag moves a copy. Ctrl/⌘+J duplicates, Ctrl/⌘+C / X / V copy, cut and paste shapes"),
            (
                "Scale, rotate",
                "Drag a corner or edge handle (Shift keeps the aspect, Alt scales from the centre), or the knob above (Shift: 15° steps)",
            ),
            (
                "Edit points",
                "Enter or double-click. Drag a point or handle; Alt-click a point: corner ⇄ smooth; Alt-click the outline: add a point; Ctrl/⌘-click: delete it. Esc steps out",
            ),
            ("Arrange, group", "The Arrange menu restacks; Ctrl/⌘+G groups, Ctrl/⌘+Shift+G ungroups. Delete removes the picked shapes"),
            (
                "Gradients",
                "Fill: Linear or Radial runs foreground → background across the shape; the blend button aims it — drag on the canvas, or drag its ends (Shift: 45°)",
            ),
            ("Pathfinder", "Two or more shapes: Unite, Minus Front, Intersect, Exclude, Divide"),
            (
                "Transform Again (Ctrl+D)",
                "Repeats the last move, scale, turn or Transform Each on the selection; after an Alt+drag copy it copies again, so Ctrl+D makes a row of evenly spaced copies",
            ),
            (
                "Select Same",
                "Path ▾ ▸ Select Same: every shape on the layer with the same fill colour, stroke colour, stroke weight, fill and stroke, appearance or symbol as the selection",
            ),
            (
                "Blob Brush",
                "Shape tool ▸ Blob Brush (vector layer): paint filled shapes at the brush size; a stroke over a shape of the same colour merges into it. Pressure tapers it",
            ),
            (
                "Connector",
                "Shape tool ▸ Connector (vector layer): drag from one shape to another to join them; the line follows when they move. Straight, Elbow (around the shapes in the way) or Curved. Alt+click an outline to add a glue point, or take one away",
            ),
            (
                "Connector label and jumps",
                "Select a connector: type a Label and drag it along the line; Jumps draws a small arc where it crosses a connector below. Drag a connector away to let go of its shapes",
            ),
            (
                "Arrowheads",
                "Plain stroke ▸ Arrows ▸ Start and End: an arrow, triangle, diamond, dot, circle or bar, and its size; ⋯ has the offset along the line and Flip",
            ),
            (
                "Blend (Ctrl+Alt+B)",
                "Modify tools ▸ Blend: click one shape, then another; in-between shapes go from one to the other and follow when you edit an end. Spacing, spine, Release and Expand are in the options row",
            ),
            (
                "Puppet Warp",
                "Modify tools ▸ Puppet Warp: select shapes, click on them to add pins, drag a pin to bend them; pins left alone hold their part. Alt+click or Delete removes a pin",
            ),
            (
                "Repeat",
                "Modify tools ▸ Repeat: select shapes, then Radial, Grid or Mirror. The copies are live: edit a shape and they follow. Count, radius and gaps, Release and Expand are in the options row",
            ),
            (
                "Art, scatter and pattern brushes",
                "With a Plain stroke, pick one in the Brush list: Art stretches along the line, Scatter places copies along it, Pattern repeats a tile. The width sets the size; ⋯ has the options. Path ▾ ▸ New Art, Scatter or Pattern Brush makes one from the selected shapes",
            ),
            ("Shape Builder (Shift+M)", "Drag across the pieces the shapes make to merge them; Alt+drag deletes pieces; Esc to finish"),
            (
                "Path ▾",
                "Group and ungroup, clipping masks, compound paths; Offset Path… makes a new shape outside (or inside) each one; Outline Stroke turns strokes into filled shapes",
            ),
            (
                "Smart guides (Ctrl+U)",
                "Moved, resized and turned shapes, dragged points and new shapes line up with the other shapes and the page (pink lines, equal gaps); Ctrl/⌘ while dragging turns them off for that drag",
            ),
            ("Double-click a grouped shape", "Work inside its group (isolation): select and move its shapes one by one; Esc leaves"),
            (
                "Symbols",
                "Path ▾ ▸ New Symbol saves the selection once; duplicate, copy or Place it; double-click a copy to edit it — every copy updates when you leave; Redefine Symbol updates them from a copy; Break Link makes plain shapes; View ▸ Symbols lists them",
            ),
            (
                "Artboard (Shift+C)",
                "Drag to draw an artboard; drag one to move it (with the shapes on it), Alt+drag to duplicate, drag a handle to resize; File ▸ Export artboards saves one file each",
            ),
            ("Ctrl+7 / Ctrl+Alt+7", "Make / release a clipping mask: the topmost selected shape clips the rest"),
            ("Ctrl+8 / Ctrl+Alt+Shift+8", "Make / release a compound path: one shape, overlaps cut out as holes"),
            (
                "Shapes in Layers",
                "The chevron on a vector layer lists its shapes and groups: click to select, eye and lock each, drag to restack, double-click a group to rename it",
            ),
        ],
    ),
    (
        "Properties",
        &[
            ("What it shows", "The selected adjustment or fill layer's settings"),
            ("Where it lives", "Docked on the right; it opens on its own when you add or pick an adjustment layer"),
            ("Other layers", "It says so; pick an adjustment layer to edit it"),
        ],
    ),
    (
        "Transform & align",
        &[
            ("Open it", "Menu ▸ Panels ▸ Transform & align; it floats, docks and tabs like any panel"),
            ("Transform", "Type X / Y (top-left on the canvas), W / H in px and an angle about the box centre"),
            ("Typing", "Arms the Move tool; Enter or Apply commits, Esc or Cancel drops it; the numbers follow handle drags"),
            ("Link", "The chain button keeps the aspect ratio when you change W or H"),
            ("Distort, Warp", "Have no numbers; the fields grey out until you apply them"),
            ("Pick layers", "In the Layers panel: Ctrl/⌘-click adds or removes a layer, Shift-click picks a range, a plain click clears"),
            (
                "Picked layers",
                "A bar over the list: Group, Merge (even when not next to each other), Duplicate, Lock, Hide, a colour label and Delete, each one undo step",
            ),
            ("Move them", "The Move tool moves every picked layer under one box; with none picked, an active group moves its children"),
            ("What moves", "The picked layers; hidden and locked ones sit it out, a picked group means its children"),
            ("Measured by", "Each layer's artwork: the tight box around its painted pixels"),
            ("Align (six buttons)", "Left, centre, right, then top, middle, bottom"),
            ("Distribute centres", "Spaces the centres evenly, keeping the two outermost layers (3+ layers)"),
            ("Even gaps", "Equal space between the layers instead; differs when they are different sizes (3+ layers)"),
            ("Align to", "The canvas, or the selection; with no selection, the picked layers themselves"),
            ("Text and paths", "Stay editable; one undo step for the whole move"),
        ],
    ),
];

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Shortcuts,
    Guide,
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    ui.set_width(600.0);
    let id = Id::new("help-tab");
    let mut tab: Tab = ui.ctx().data(|d| d.get_temp(id)).unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Help").font(theme::semibold(15.0)).color(t.fg));
        ui.add_space(12.0);
        if let Some(i) = crate::chrome::segmented(ui, &["Shortcuts", "Guide"], usize::from(tab == Tab::Guide)) {
            tab = if i == 1 { Tab::Guide } else { Tab::Shortcuts };
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(id, tab));
    ui.add_space(6.0);
    match tab {
        Tab::Shortcuts => shortcuts(ui, &app.settings.keybindings),
        Tab::Guide => guide(ui),
    }
}

fn guide(ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    egui::ScrollArea::vertical().max_height(ui.ctx().content_rect().height() - 140.0).show(ui, |ui| {
        for (title, rows) in GUIDE {
            widgets::section_label(ui, title);
            egui::Grid::new(("guide", *title)).num_columns(2).spacing([14.0, 5.0]).min_col_width(170.0).show(ui, |ui| {
                for (what, how) in rows.iter() {
                    ui.add(egui::Label::new(RichText::new(*what).font(theme::medium(11.5)).color(t.fg)).wrap());
                    ui.add(egui::Label::new(RichText::new(*how).color(t.fg_muted)).wrap());
                    ui.end_row();
                }
            });
            ui.add_space(10.0);
        }
    });
}

fn shortcuts(ui: &mut Ui, keys: &crate::keymap::Overrides) {
    let t = Tokens::get(ui.ctx());
    let groups: [(&str, &[(&str, &str)]); 6] = [
        (
            "Tools",
            &[
                ("B / E", "Brush / eraser"),
                ("Shift+B", "Mixer brush"),
                ("S", "Smudge"),
                ("G", "Fill"),
                ("I or Alt-click", "Eyedropper"),
                ("V or Ctrl+T", "Move / transform"),
                ("H or hold Space", "Pan"),
                ("T / P / U", "Text / pen / shape"),
                ("M / L / W", "Rectangle / lasso / wand select"),
            ],
        ),
        (
            "Brush & colour",
            &[
                ("[ / ]", "Brush size"),
                ("Shift+click", "Straight line from the last stroke's end (chains)"),
                ("X", "Swap colours"),
                ("Q", "Dip the pen (dip-ink mode): full ink again. Also the ink bottle in the tool bar, or the ink well on the canvas"),
                ("D", "Black & white"),
                ("Alt+Backspace", "Fill with colour"),
                ("Ctrl+Backspace", "Fill with background"),
            ],
        ),
        (
            "View",
            &[
                ("= / −, Ctrl+= / Ctrl+−", "Zoom in / out (tablet zoom keys too)"),
                ("0 / 1, Ctrl+0 / Ctrl+1", "Fit / 100%"),
                ("Ctrl+scroll", "Zoom (a tablet's zoom ring), anywhere in the window"),
                ("Ctrl+[ / ]", "Rotate 15°"),
                ("R-drag, 5", "Rotate / reset rotation"),
                ("Y, Shift+Y", "Symmetry, move axis"),
                ("Symmetry on a vector layer", "New shapes, Pencil and Blob strokes and Pen paths get their copies, one undo step"),
                ("Shift+R / G / P / D", "Rulers, guides, perspective, measure"),
                ("Alt+L / Alt+B / Alt+R", "Layers / brushes / reference"),
                ("Ctrl+Y", "Grayscale value check"),
                ("Ctrl+Shift+Y", "Outline view: vector shapes as thin lines (on screen only)"),
                ("Ctrl+K", "Command palette: search every tool and command"),
                ("Tab", "Hide the interface"),
            ],
        ),
        (
            "Touch",
            &[
                ("Pinch / two fingers", "Zoom, rotate, pan"),
                ("Two-finger tap", "Undo"),
                ("Three-finger tap", "Redo"),
                ("Three-finger swipe down", "Copy & paste"),
                ("Four-finger tap", "Hide the interface"),
            ],
        ),
        (
            "Animation",
            &[
                ("Shift+A", "Animation mode"),
                ("K", "Play / pause"),
                (", / .", "Previous / next frame"),
                ("< / >", "First / last frame"),
                ("N", "Add frame"),
                ("O", "Onion skins"),
            ],
        ),
        (
            "Edit",
            &[
                ("Ctrl+Z / Ctrl+Shift+Z", "Undo / redo"),
                ("Ctrl+C / X / V", "Copy / cut / paste"),
                ("Ctrl+J", "Layer via copy"),
                ("Ctrl+A / D / Shift+I", "Select all / deselect / invert"),
                ("Ctrl+S / O / N", "Save / open / new"),
                ("Ctrl+Shift+E", "Export"),
            ],
        ),
    ];
    egui::ScrollArea::vertical().max_height(ui.ctx().content_rect().height() - 120.0).show(ui, |ui| {
        ui.columns(2, |cols| {
            for (i, (title, rows)) in groups.iter().enumerate() {
                let ui = &mut cols[usize::from(i >= 3)];
                ui.label(RichText::new(*title).font(theme::semibold(12.5)).color(t.fg));
                egui::Grid::new(*title).num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                    for (k, what) in rows.iter() {
                        ui.label(RichText::new(*k).font(theme::mono(11.0)).color(t.accent));
                        ui.label(RichText::new(*what).color(t.fg_muted));
                        ui.end_row();
                    }
                });
                ui.add_space(8.0);
            }
            // The list above shows the defaults; changed shortcuts are listed here.
            if !keys.is_empty() {
                let ui = &mut cols[1];
                ui.label(RichText::new("Your shortcuts").font(theme::semibold(12.5)).color(t.fg));
                egui::Grid::new("your-keys").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                    for (id, combo) in keys {
                        let Some(a) = crate::keymap::Action::from_id(id) else { continue };
                        ui.label(RichText::new(crate::keymap::format_combo(combo)).font(theme::mono(11.0)).color(t.accent));
                        ui.label(RichText::new(a.label()).color(t.fg_muted));
                        ui.end_row();
                    }
                });
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::GUIDE;

    #[test]
    fn the_guide_covers_the_panel_tool_and_docking() {
        let titles: Vec<&str> = GUIDE.iter().map(|(t, _)| *t).collect();
        for want in ["Panel (manga)", "Panels & docking", "Transform & align", "ColorDrop", "Status bar", "Tool bar"] {
            assert!(titles.contains(&want), "{want}");
        }
        assert!(GUIDE.iter().all(|(_, rows)| !rows.is_empty()));
    }
}
