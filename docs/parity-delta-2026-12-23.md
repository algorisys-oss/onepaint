# Parity delta: happypaint v0.252.7 → v0.253.11

Checked against onepaint on 2026-12-23 (19 happypaint commits,
bf919a94..6f2ed43f). Ten of them are iPad fixes. iPad is a non-goal for
onepaint, so for each one this file asks whether the cause also exists on
desktop or in wgpu.

## A. Bugs that also affect onepaint

- [x] **v0.252.9: paint laid over impasto does not cover the relief.**
  Same bug in onepaint. `begin_stroke` (`crates/engine/src/lib.rs:1143`)
  takes a height edit only for impasto brushes and for erasers. A Normal
  paint stroke over RGBA Oil changes the colour, but the ridges and their
  highlights stay. Fix: a paint stroke with `impasto_body() == 0`, Normal
  blend, not to a mask, on a layer with a field, carves the field by its
  coverage × opacity at stroke end (`height_carve`, the eraser's path) in
  the same undo step. Multiply, Darken etc. tint without carving. The Oil
  Blender keeps its own smoothing. Bevel relief is carved the same way.
  Wet mixing brushes do not carve yet (happypaint has the same gap). Port
  the browser test's checks: opaque cover, thin glaze partial, undo
  restores, impasto still piles, Darken keeps relief.
  Done: `covers` in `stroke_begin`, carve at stroke end; test
  `normal_paint_over_impasto_covers_the_relief`.
- [x] **v0.253.4: panel borders cross the artwork.** onepaint pushes the
  "Panel borders" layer to the top of the root
  (`panel_ops.rs::rebuild_panel_borders`), so it is drawn over every art
  layer above the panels. happypaint now puts it at the top level directly
  *below the lowest panel group*. Panels and the art above them cover it.
  Also port `adoptLegacyBorderLayer`: happypaint grid pages saved before
  v0.253.4 named the border layer "Path". When a "Path" layer at the top
  level draws exactly the current frames, rename it "Panel borders" and
  lock it on load. Without this, the first panel edit in onepaint adds a
  second border layer. A layer that no longer matches is left alone.
  Done: `rebuild_panel_borders` inserts below the lowest panel,
  `adopt_legacy_border_layer` runs in `Session::from_document`; tests
  `art_above_the_panels_covers_the_frames` and
  `a_legacy_path_border_layer_is_adopted_on_open`. An existing border
  layer stays where it is (happypaint does the same).
- [x] **v0.253.9: Pencil Tooth grain and grain Fill.** The grain floor is a
  fixed 0.12 in onepaint (`tips.rs:242`, `GrainSampler::factor`). Port:
  - `Grain.fill: Option<f64>` (absent = 0.12, saved only when it differs),
    used by the stamp grain and the GPU stamp path when it lands.
  - A `pencil-tooth` grain. It is the same value noise as `paper`
    (`noiseTip(grid = size/4)`) on a 1024² tile. Generate it with
    happypaint's hash, and check it is byte-identical against a dump from
    happypaint, as `paper.png` was.
  - Pencil preset: `pencil-tooth`, scale 240, strength 0.4, fill 0.35.
  - `PRESETS_BEFORE`: a Brush path saved before v0.241.26 has no brush copy
    and freezes to its preset when it opens. It must freeze to the *old*
    Pencil (paper, 60, no fill), or old drawings change how they look.
  - Brush settings ▸ Grain: a Fill slider.

  Done: `Grain.fill` and `GRAIN_FILL_DEFAULT`, `GrainSampler` floor,
  `brush/src/noise_grain.rs` (its test regenerates `paper` and matches
  `paper.png` byte for byte, so the port of the generator is exact),
  `preset_as_before` in `path_brush::freeze`, `Param::GrainFill`. There is
  no GPU stamp path for grain yet, so nothing on the GPU side changed.
- [x] **v0.253.0 (format): `stroke.pressure` on Brush paths.** This is a
  new optional array on Brush-kind path strokes: points along the path,
  0..1. `rasterizePathSpec` feeds it to the brush engine. onepaint keeps it
  through `PathStroke.extra`, but draws the path at full pressure. A
  happypaint v0.253 drawing with a vector-Pencil Brush stroke therefore
  renders differently in onepaint. Make it a real field and feed it to the
  stroke sampler. Paths without it draw as before.
  Done: `PathStroke.pressure` (bad entries dropped),
  `width_profile::{clean_pressure, pressure_at}`, used by
  `path_ops::render_paths`; test `a_brush_path_draws_with_its_recorded_pressure`.
- [x] **v0.253.6: autosave after a failed write.** onepaint does not have
  happypaint's cause (re-writing the bytes it read at open): `ChunkCache`
  only holds bytes from its own encodes. But a failed write leaves the
  cache in place, and the next try reuses it. Clear `Autosave::chunks`
  when a write fails, so the retry encodes every tile fresh. The failure
  reason is already logged (`take_failure`).
- [x] **v0.253.7: gallery thumbnails stuck blank.** `Gallery::thumb` caches
  `None` when a read fails, for example while the autosave is replacing
  that file, and keeps it until the gallery is rebuilt. Retry a failed
  thumbnail (twice, as happypaint does), and drop a card's thumbnail when
  the autosave writes that file.
  Done: three reads, 0.5 s apart (`Gallery::failed`). The second half
  already held: the gallery lists only files you saved, never autosaves,
  and `Gallery::touch` drops a card's thumbnail on each save.
- [x] **v0.253.8: docked panels cut off on a narrow dock.** onepaint has the
  same minimum dock width, 190 px (`layout.rs::DOCK_MIN_W`). Check by eye
  (`ONEPAINT_SCREENSHOT`) whether the Layers panel's ⋯ buttons and Opacity
  slider clip at 190 px. If they do, port `renderedDockWidth`: draw the
  dock at max(stored width, widest docked panel's minimum) and keep the
  stored width unchanged.
  Checked: it applied. At 190 px Brushes lost Export, its chips and the
  list's right edge; Layers its colour row (it even clipped 7 px at the
  280 px default); Properties its buttons. Ported as happypaint does it:
  `PanelId::dock_min_width` (a table measured in onepaint, so the values
  differ from happypaint's) and `dock::rendered_width` = max(stored, the
  widest open panel's minimum); the stored width is kept, and the width
  drag starts from the drawn width. A first try measured overflow live,
  but a dock that widens as content grows moves the canvas under the
  pointer (it broke a double-click in a UI test), so the table stays and
  the live measure is a test guard: `dock_fits_every_panel` docks each
  panel at 190 px and fails if anything runs past the edge. Also
  `a_narrow_dock_is_drawn_wide_enough_for_its_panels`; by eye with
  `ONEPAINT_DOCK=narrow`. A default right dock is now drawn at 296 px, not
  280.

## B. Vector features, not ported yet

1. [x] **Transform Again (Ctrl+D) and Select Same (v0.252.11).** In Select
   Shape with shapes picked, Ctrl+D repeats the last move, Alt-drag copy
   (as a copy), handle scale, turn or Transform Each. A scale or turn
   repeats about the same point of the new selection. Otherwise Ctrl+D
   still deselects. Select Same compares fill colour, stroke colour,
   weight, fill+stroke, appearance or symbol at 8 bits a channel, ignoring
   opacity. None matches None. Hidden and locked shapes are skipped, and a
   match in a group picks the group. Port
   `vector/transform-again.ts` and `select-same.ts` and their 14 tests. The
   Path ▾ menu scrolls when it is taller than the window.
   Done: `vector::{transform_again, select_same}` (their 9 tests ported),
   app `vagain.rs`; Select Shape's drags and Transform Each record the
   step (`VectorState::again`); Ctrl+D in `main.rs`; Path ▾ items
   "Transform Again (Ctrl+D)" and "Select Same: …"; dropdowns taller than
   the window scroll (`ui_kit::inline`); Help entries. UI test
   `transform_again_repeats_an_alt_drag_copy_and_select_same_finds_the_fills`.
2. [x] **Outline view, Ctrl+Shift+Y (v0.252.12).** On screen only: path
   layers draw as thin lines without fill, stroke or effects. Exports,
   saves and thumbnails are unchanged, and the mode is not saved. Select
   Shape still picks by the shape's inside. In onepaint this is a
   view-only flag for `render_paths`, plus an overlay of outlines.
   Done: `Session::set_outline_view` hides path layers in the screen
   composite only (`display_doc`); `outline_view.rs` draws the lines
   (tokens `outline_ink`/`outline_halo`); View menu, Ctrl+Shift+Y, Help.
   `ONEPAINT_VIEW=outline` for screenshots.
3. [x] **Image Trace ▸ Centre line (v0.252.13).** Distance transform,
   Zhang–Suen thinning with staircase clean-up, skeleton graph, spur
   pruning and joins at crossings. The fit is `fitOpen`. Strokes take the
   ink width as a width profile, the ink colour and round caps. Port
   `centerline-trace.ts` (554 lines) and its 10 tests into `crates/vector`,
   and add the mode to `trace_ui.rs`.
   Done: `vector::centerline_trace` (its 10 tests ported) and
   `image_trace::fit_open`; `TraceMode::Centerline` with a "Centre line"
   chip in the dialog. UI test
   `image_trace_centre_line_turns_a_drawn_bar_into_one_stroke`.
4. [x] **Blob Brush, and pen pressure on the vector Pencil (v0.253.0).**
   Blob Brush: filled round-capped shapes at the brush size, tapered by
   pressure. A blob merges with a flat fill of the same colour and opacity
   (no stroke, no effects, not in a group). A shape of another colour on
   top stops the merge below it. One undo step per stroke. Pencil pressure:
   a Plain stroke stores it as a width profile (up to 2× width). A Brush
   stroke stores `stroke.pressure` (see A). There is a Pressure toggle, and
   a mouse always draws even. Port `blob-brush.ts` and its 17 tests. The
   merge uses the existing `pathfinder` union.
   Done: `vector::blob_brush` (its 17 tests ported; 4 of them cover A's
   `clean_pressure`/`pressure_at`); `ShapeKind::Blob`; the Pencil drag
   records pressure from the tablet sample at each point (0.5 for a mouse)
   and a Pressure toggle (`CanvasOptions::pencil_pressure`). Blobs merge via
   `select::replace_objects(.., front)`. UI test
   `the_blob_brush_paints_filled_shapes_that_merge`. The Pressure toggle
   is not saved in settings (happypaint keeps it in tool state).

## C. Already true, or does not apply

- [x] **v0.252.8: layer limit on iPad and iPhone.** Does not apply. On
  computers happypaint shows an estimate and sets no limit, and onepaint
  does the same. `layer_limit.rs` holds only the licence limit.
- [x] **v0.252.10: no depth or stencil buffer.** Already true. eframe's
  `NativeOptions` default to `depth_buffer: 0`, `stencil_buffer: 0` and
  `multisampling: 0`, and the compose pass has `depth_stencil: None`.
- [x] **v0.253.4: GPU memory churn.** Already true by design. Tile atlases
  are resident and grow in place, undo lives in CPU COW tiles, and no
  texture is made per stroke. The rotated-canvas antialias saving is
  iPad-only.
- [x] **v0.253.5: layer caches dropped on pan or zoom.** Does not apply.
  onepaint's split cache is per tile in document space
  (`gpu::compose::split_cache`), so a view change does not touch it.
- [x] **v0.253.8: zoomed-out live stroke previews darker.** Already true.
  The live stroke is merged into its layer per tile at document resolution
  (`compose::program`'s `StrokeOverlay`), and only then mipped, which is
  "merge, then average", the same as the landed stroke. A test that checks
  the preview against the landed pixels at 25 % zoom would be useful.
- [x] **v0.253.10: every Apple Pencil sample.** The iPad part does not
  apply. On desktop, winit and the tablet backends (`tablet.rs`) already
  pass every sample to the router.
- [x] **v0.252.14, v0.253.1, v0.253.2, v0.253.3: WebGL context loss,
  recovery screen, loss trail, half-float reads.** Do not apply. These are
  Safari/WebGL issues. onepaint logs wgpu device loss
  (`gpu/src/health.rs`) and has Help ▸ Copy diagnostic report. CPU tiles
  are the source of truth, so a save never reads from the GPU.

## D. Optional (diagnostics, desktop value only)

- [x] **v0.253.11: freezes in the diagnostic report.** A frame gap over
  333 ms while the window is visible, logged with what was running (save,
  stroke begin/move/end) and the drawing's size, depth and layers, plus
  the session's count and longest. On desktop this would help with slow
  filters and big saves. It is cheap: time each `update()` and tag the
  busy sections.
- [x] **v0.253.1: merge repeated log lines.** `diagnostics::push` keeps the
  newest 40. happypaint pins the first of a kind and merges repeats into
  one line with a count, so a burst of retries cannot push the cause out.
  Done (both): `stall.rs` times each frame (divergence 117) and logs
  `stall` lines with the drawing's size, bit depth and layer count; the
  report has a "Stalls this session" line. `diagnostics::with_event`
  merges repeats (×n, last …) and pins the first GPU loss. File dialogs
  go through `stall::file_dialog()`.

## Suggested order

A first: impasto cover, border placement and adoption, grain Fill and
Pencil Tooth, `stroke.pressure`. These change how drawings look or how
happypaint files render. Then the two small fixes (autosave cache,
gallery retry) and the dock check. Then B1–B4.
