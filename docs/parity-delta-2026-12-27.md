# Parity delta: happypaint v0.258.4 → v0.259.0

Checked on 2026-12-27 (f7a59793, bdb2f2d9). Both are ported.

- [x] **v0.258.5: compact tool dock.** 28 px buttons with 18 px icons, 2 px
  apart, in groups (paint, transform, vector and text, layout, selection,
  canvas); the layout file keeps a column count (`toolbar.cols`), and an old
  `size` converts once.
- [x] **v0.259.0: vector toolbox.** The dock follows the layer, flyouts, the
  painting-shortcut offer, the task bar, and the Settings switch.
- [x] **Curvature pen.** Older than this delta: the Draw flyout lists it and
  onepaint never had it.

happypaint's `todo.md` ("Vector toolbar") plans phases 1b (Direct Select,
Smooth, Arc, Rotate and more as tools, a customisable toolbar), 2 (Properties
follows the selection) and 3 (Live Paint, Blend, Envelope and more).

# v0.259.0 → v0.260.0

Checked on 2026-12-27 (bdb2f2d9..2ca4b405).

- [x] **v0.259.1 shapes:** Arc, Spiral, Rectangular Grid.
- [x] **v0.259.1 Select modes:** Direct, Group, Lasso, Rotate, Reflect, Scale,
  Free Transform, Type on a path, Smooth, Path Eraser, Join; a finger's
  double-tap may land 24 px apart.
- [x] **v0.259.1 Zoom tool**, with Pan in a Navigate group.
- [x] **v0.259.1 Customise the vector toolbar.**
- [x] **v0.259.2 V selects shapes on a vector layer**, A is Direct Select.
- [x] **v0.260.0 Properties follows the selected shapes** (typed transform,
  fill, stroke, corners, connector, symbol, operations).
- [x] **v0.260.0 opacity and blend per shape** (screen, SVG, PDF).
