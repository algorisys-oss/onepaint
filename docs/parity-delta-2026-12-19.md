# Parity delta: happypaint v0.241.36 → v0.252.7

Checked against onepaint on 2026-12-19 (43 happypaint commits, 92055162..bf919a94).
The user asked for the relevant changes, with performance first.

## A. Performance and memory

- [x] **v0.252.4: an empty layer holds no texture until drawn on.** Already
  true in onepaint. Layers are sparse CPU tiles, the GPU only holds the tiles
  it composites, and `compose::program` emits no op for a layer with no
  tile. A new empty layer costs nothing on the GPU or the CPU.
- [x] **v0.252.5: smaller undo budget on small devices.** happypaint keeps
  192 MB of undo, 96 MB under 4 GB of RAM, 64 MB at 1 GB or less (and 96 MB on
  iPads, which report no memory). onepaint now does the same by total RAM
  (`memory::history_budget_bytes`, `Session::set_history_budget`). An unknown
  size keeps 192 MB, because the iPad rule does not apply on desktop.
- [x] **v0.252.7: WebGL contexts counted and released.** Does not apply.
  onepaint has one wgpu device. The brush preview and the try pad draw
  through the same device, and they make no context per mount.
- [x] **v0.252.2: browser suite load-gating.** Does not apply (test-runner
  work for the web suite). The lesson still holds for our GPU tests: count
  readbacks instead of timing them on a busy machine.
- [ ] **v0.252.8 (in progress in happypaint, not committed): the layer
  limit is enforced only on small devices.** Review this when it lands.

## B. Bugs that also affect onepaint

- [x] **v0.252.6: a long straight segment was cut at 4096 stamps.**
  `stroke::Sampler` had the same cap. At the 0.5 px spacing floor it cut a
  path segment (a manga panel edge) at 2048 px. The cap is now 65536, which
  is room for a 16384² diagonal (`tests/segment_cap.rs`).
- [x] **v0.252.6: panel borders drift from their panels.** onepaint already
  rebuilds the border layer inside each panel edit's undo step. Two gaps
  remained, and both are now fixed:
  - The border layer is created locked, so Move can't shift it.
  - Deleting a panel group with Delete Layer rebuilds the borders in the
    same undo step.

  Tests: `the_border_layer_is_locked` and
  `deleting_a_panel_group_redraws_the_borders`.
- [x] **v0.252.1: every export asks where to save.** Already true. onepaint's
  exports go through `rfd` save dialogs, so it has no Downloads fallback.
- [x] **v0.241.37 web fonts, v0.252.3 stuck-route reload.** Do not apply
  (web only).

## C. File format (vector, v0.245–v0.252)

All the new fields are optional and additive, and happypaint did not bump
the format version for them. Before this change, onepaint **lost one of
them on re-save**: `PathAnchor` had no catch-all, so a live corner's
`radius` was dropped. `PathAnchor.radius` is now a real field. The other
fields already survived through the `extra` maps on `PathSpec`, `PathFill`
and `PathStroke`, and in `doc.extra` for the document. The test
`newer_path_fields_round_trip` covers all of them:

| Key | Where | Drawn by onepaint? |
|---|---|---|
| `radius` | anchor | not yet (drawn sharp) |
| `swatch` | fill and stroke | n/a (render reads `color`) |
| `widths` | plain stroke | not yet (drawn even) |
| `appearance` | PathSpec | not yet (only the own fill and stroke) |
| `effects` | PathSpec | not yet (no roughen or shadow) |
| `swatches` | doc | kept, no UI |
| `guides.units` `pt` and `mm` | doc | kept; rulers show px |

## D. Vector features (v0.242–v0.252.0), not ported yet

In priority order. Rendering parity comes first, so that files from
happypaint look the same in onepaint:

1. [x] Live corners render. `crates/stroke/src/corners.rs` ports
   `round-corners.ts` and `live-corners.ts`. `geometry_of` is read by the
   renderer, bounds, hit-test, SVG, PDF, Pathfinder, Offset, Outline Stroke,
   the vector mask and Stroke Path. `affine` scales the radius by √|det|.
   happypaint caches the rounded outline in a WeakMap. Here a shape without
   radii is borrowed after one scan, and others are rebuilt per call (O(anchors)).
   Tests: `crates/stroke/tests/corners.rs` (17) and
   `a_live_corner_draws_and_hits_rounded`.
2. [x] Appearance stack render. `PathSpec.appearance` is typed
   (`AppearanceEntry`; an entry that doesn't read is dropped).
   `crates/stroke/src/appearance.rs` has `paints_of` and the helpers. It is
   read by the renderer, bounds, hit-test, `affine`, SVG (`<g>`), PDF and
   Outline Stroke. Tests: `crates/vector/tests/appearance.rs` (12).
3. [x] Width profiles render. `PathStroke.widths` is typed (`WidthPoint`).
   `stroke::width_profile` holds the maths and `vector::widths` the
   geometry: rings filled nonzero on the canvas, a real union for Outline
   Stroke, SVG and PDF, hit-testing, and the edit helpers for the Width tool.
   A golden from happypaint's `widthRings` matches vertex for vertex.
   Tests: `crates/vector/tests/widths.rs` (14) and `effects_render.rs`.
4. [x] Live effects render. `PathSpec.effects` is typed (`ShapeEffect`).
   `stroke::effects` handles Roughen: mulberry32, applied in
   `geometry_of` after live corners, and baked by `bake_corners`. The edge
   matches happypaint's goldens bit for bit. `vector::shadow` draws the drop
   shadow: every paint offscreen, coverage blurred with three box passes
   (≈ Gaussian σ = blur/2), tinted, and composited under the shape inside
   its clip. Bounds cover the shadow (offset + 1.5·blur + 1). SVG writes
   `feDropShadow`; PDF writes a sharp offset copy, as happypaint does.
   Pathfinder results drop the donor's roughen. Tests:
   `crates/stroke/tests/effects.rs` (11) and
   `crates/vector/tests/effects_render.rs` (5).
   Divergence: the blur is three box passes, not canvas's exact Gaussian
   (within a few % of it).

Then the editing tools and UI:

5. [x] Star, Simplify, Round Corners and Join (v0.242.0). Star is a
   `ShapeKind` (2n points, inner ratio 0.1–0.95, Shape tool "Points" and
   "Inner %"). `crates/vector/src/simplify.rs` ports the Schneider fit
   (`fit_cubics`, reused by Pencil and Image Trace) and
   `crates/vector/src/join.rs` ports close/join. Path ▾ has Simplify…,
   Round Corners… (amounts remembered in settings) and Join, Ctrl+Alt+J.
   Tests: `crates/vector/tests/{simplify,join}.rs` (13 + 9), star in
   `crates/stroke/tests/shape.rs` (4), two app UI tests.
6. [x] Cut mode (Scissors and Knife), point selection, Average, and Join on
   end points (v0.243.0). `crates/vector/src/cut.rs` (locate, Scissors,
   Knife band subtract, RDP thin) and `points.rs` (box, toggle, move,
   delete, average, join ends); app `vcut.rs` (C toggles, Cut chip, one undo
   step per cut, Average… menu, Delete and Ctrl+Alt+J on picked points),
   `vselect.rs` (AnchorBox, several points move together). The three fixes
   came too: `closest_segment` golden-section refine, Alt+click on a
   straight side lands under the pointer (3t² − 2t³), and the refit fits
   corner-to-corner runs with `fit_cubics` (a knifed circle no longer sags).
   Tests: `crates/vector/tests/{cut,points}.rs` (18 + 9), two UI tests.
7. [x] Pencil (v0.244.0). `crates/vector/src/pencil.rs` ports `fitFreehand`
   (windowed corners, arc-length smoothing, quadratic tangents, split
   tangents into `fit_cubics`). `ShapeKind::Pencil` with Smooth (screen px),
   Shift+N; the raw stroke shows while drawing, release fits it (ends within
   10 screen px close it), one undo step; on a paint layer it says why.
   Tests: `crates/vector/tests/pencil.rs` (8, the jitter in JS doubles),
   one UI test.
8. [x] Global swatches UI (v0.245.0). `crates/vector/src/swatches.rs` ports
   `global-swatches.ts` (sanitize, apply, unlink, recolour linked, usage);
   `swatch` links on fill and stroke; `Command::SetGlobalSwatches` keeps the
   list in `doc.swatches` (one undo step). Path ▾ ▸ Global Swatches… opens a
   dock panel: Fill/Stroke target, New (foreground colour, links the
   selection), click to paint, Colour (recolours every linked shape and
   symbol master, one step; locked layers keep theirs and say so), Select,
   Rename, Delete (colours stay, unlinked). A new stroke colour unlinks.
   Tests: `crates/vector/tests/swatches.rs` (13), one UI test.
9. [x] Recolour Artwork (v0.246.0). `crates/vector/src/recolor.rs` ports
   `recolor-artwork.ts` (8-bit colour rows over fills, strokes, gradient
   stops and appearance paints; remap; HSL shift; planned map). Path ▾ ▸
   Recolour Artwork… opens a modal: a new colour per row, Hue / Saturation /
   Lightness for all, a live preview on the canvas, OK one undo step, Cancel
   or Esc restores. Tests: `crates/vector/tests/recolor.rs` (11), one UI test.
10. [x] Width tool UI (v0.248.0). `apps/onepaint/src/vwidth.rs`: Width
   mode (Shift+W, Path ▾ ▸ Width, or the Width chip in Select Shape's bar;
   divergence 115) over the selection
   or every plain stroke: drag on a stroke to set a width point there (2 ×
   the distance from the path ÷ the size, up to ×20, one undo step), drag a
   point's dot or ends to change it, Alt+click to remove it, Esc to finish;
   Profile… gives the selected strokes Taper / Bulge / Pinch, or Uniform.
   Also fixed: the Alt eyedropper took Alt presses that Select Shape owns
   (Alt+drag duplicate, Alt on handles, point editing, Cut, Width, Shape
   Builder), as happypaint's Alt-pick test leaves them alone. Tests: two UI
   tests (each fails without the Alt fix).
11. [x] Image Trace (v0.249.0). `crates/vector/src/image_trace.rs` ports
   `image-trace.ts` with glyph-trace's `fitLoop` and `tracedToSubpaths`
   (downsample, median-cut palette and 15-bit lookup, stacked masks,
   marching squares, [1 2 1] smoothing, cubic fit); the colour layers trace
   in parallel (2048² six colours: about 0.2 s on two threads, happypaint
   measured 1.8 s). `Session::layer_straight_srgb8` and
   `Command::TraceToLayer` (a new vector layer "… (traced)" above the
   source, one undo step). Layer ▸ Image Trace… opens a dialog with a
   preview traced on a background thread (640² working size), Show
   original, Colour / Black and white, Colours, Threshold, Ignore white,
   Fit, Corners, Noise; the options are remembered in settings. Also: the
   toast no longer takes clicks (happypaint's `.notice` has
   `pointer-events: none`). Tests: `crates/vector/tests/image_trace.rs`
   (14), `crates/engine/tests/image_trace.rs` (2), one UI test.
12. [x] Appearance and Effects panels (v0.250–v0.251).
   `apps/onepaint/src/appearance_ui.rs`: the stack front first (+ Fill,
   + Stroke, Expand; per row Hide/Show, colour, width, opacity, Up, Down,
   Delete; the shape's own paint is one row), with several shapes selected
   each change goes to every shape that has that row; Effects (+ Shadow
   with X, Y, Blur, Opacity and colour; + Roughen with Size, Detail,
   Smooth and New edge). Each change is one undo step; Expand selects the
   parts and says when it drops a shadow. Licence feature
   `vector-appearance`. Divergence 116. Test: one UI test.
13. [x] Units (mm, pt) and Transform Each (v0.252.0).
   Units: `guide_lines` has `GUIDE_UNITS` (px, pt, mm, cm, in),
   `unit_factor`, `unit_decimals` and `unit_spoken`; rulers, the measure
   readout and the transform X / Y / W / H fields use the ruler unit at the
   drawing's DPI (Transform & Align's unit menu, View ▸ Units, the Guides
   panel). `eval_expr::evaluate_with_units` and `inline::inline_length`
   take `10mm`, `2in`, `72pt + 10mm`. The unit is saved with the drawing.
   Transform Each: `vector::transform_each` and `edit::units_of`; Path ▾ ▸
   Transform Each… (scale, move in the ruler unit, rotate, reflect, Random
   with New amounts, reference point; Reset / Cancel / Copy / OK; the
   options are remembered). Tests: `crates/vector/tests/transform_each.rs`
   (9), 4 in `crates/stroke/tests/guide_lines.rs`, 3 in `eval_expr`, two UI
   tests.

happypaint's performance notes for these features:

- Schneider fitting with a 4096 refine band.
- Nonzero fill as a free union for width strokes.
- Cache the roughen and corner geometry per outline.
- Recolour previews are throttled to one per frame and flushed on OK.
- Image Trace runs off the UI thread at 640² for the preview.
