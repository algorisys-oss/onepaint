# Parity delta: happypaint v0.253.11 → v0.258.4

Checked against onepaint on 2026-12-26 (24 happypaint commits,
6f2ed43f..20255ca1, then 42b2555b). Ticked items are ported.

## A. Files and bugs that affect onepaint now

- [x] **A1. v0.256.4: a Border layer per manga panel.** New happypaint pages
  put a locked path layer named "Border" (`panelBorder: true`) inside each
  panel group. happypaint draws it *under* the group's clipped art and
  *outside* the clip. onepaint does not know the flag:
  `compose::composite_nodes` clips every child of the group, so the outer
  half of each frame is cut off. The first panel edit would also add a
  shared "Panel borders" layer on top of the Borders already there. Port:
  the flag, the draw order (CPU, `compose::program`, and the GPU if it needs
  an op), new panels with their own Border, and the shared-layer conversion
  on open, which runs only when nothing would look different
  (`convertSharedBorders`, `ringClearsPolygon`). Also: panels inside other
  groups count (`panelGroups` at any depth; `rebuild_panel_borders` looks
  only at the root), Move on a panel moves frame, Border and art together,
  and "Panel N" uses the highest number + 1.
  Pages from before v0.256.4 are fine: happypaint's three new fixtures
  (`manga-panels`, `manga-panels-legacy`, `manga-split`) render in onepaint
  within 1/255. Add them to `render_compat.rs`. None of them has a
  `panelBorder` layer, so A1 needs a fixture of its own.
  The split and undo bug fixed in the same release came from shared JS
  objects. Rust values are copied, so it does not apply.
- [x] **A2. v0.255.2: Merge Down onto a vector layer loses work.** Worse in
  onepaint, and confirmed with a test: `merge_down` bakes the upper layer
  into the lower one's pixels but leaves the lower layer's `paths`. The
  result still counts as a vector layer with only its own shapes, so the next
  shape edit redraws it and the merged art disappears. Text layers keep
  `texts` the same way (from reading the code, not tested). Port
  `canMergeAsVectors` / `merge-vectors.ts` (two plain vector layers merge as
  shapes); every other merge must drop `paths`, `vectorTree` and `texts`, and
  say that the layer became pixels.
- [x] **A3. v0.256.5: wet brushes leave thick paint's relief lit.** Same bug.
  `smudge_ops` opens a height edit only for impasto and blending brushes, so
  Acrylic, Gouache, Block-in, Flat Brush, Watercolor and the Mixer leave the
  ridges. This is the wet-brush gap noted in the 2026-12-23 delta. Port: each
  wet dab levels the field by `opacity × (1 − mix) × deposit`. Replays of
  recordings without `coversRelief` keep the old result.
- [x] **A4. v0.255.6: turned first dab.** Same bug. `StrokeEngine` starts with
  `dir = (1, 0)`, so a flat or chisel tip that follows the stroke draws its
  first dab at 0° whatever the direction, then eases round. Port
  `seedDirection` (hold the stamps until one has moved; a tap draws at 0°).
- [x] **A5. v0.256.3: watercolour beads.** Same bug. `smudge_ops` passes
  `spacing: None` for wet presets, which means a dab every 0.25 of the size.
  Port `wet.dabSpacing = 0.1` for Watercolor, Wet Wash and Watercolor Wet,
  with coverage scaled per pixel by `1 − (1 − a)^k`, and paint drain and
  colour drift scaled to match.
- [x] **A6. v0.255.3: soft brushes band on 8-bit drawings.** Half applies.
  onepaint's stroke buffer is already f16, so faint dabs do build up. The
  flatten rounds with no dither (`raster::tile::byte`), so the haze still
  ends in steps. Port the seeded ±½-level dither at the flatten. (happypaint
  does not dither the live preview, so neither does onepaint.)
- [x] **A7. v0.258.3: Soft Skin.** Same bug: `presets.json` has scatter 1.9994
  and spacing 0.237. Drop the scatter, use spacing 0.08, and fade the tip's
  rim to zero.
- [x] **A8. v0.258.3: pen ring size.** Same behaviour: the hover ring is sized
  at the last stroke's median pressure (`typical_pen_pressure`). Show the
  full brush size, with a dashed inner ring at a pressure averaged over
  strokes, 6 px minimum.
- [x] **A9. v0.255.2: Delete with the Text tool.** Worse in onepaint: outside
  the text editor, Delete runs `ClearSelected`, which rasterizes the text
  layer and clears all of it. Port: Delete removes the selected text only,
  plus a trash button in the options row.
- [x] **A10. v0.258.1: QuickShape settings.** The hold is fixed at 600 ms with
  no way to turn it off. Add on/off, hold time 0.4–2 s, and "Also with a
  mouse or trackpad".

## B. Drawing format and colour

- [x] **B1. v0.257.0: spectral pigment mixing (model 2).** New happypaint
  drawings are stamped `pigmentModel: 2`; onepaint mixes them with model 1,
  so new wet strokes, Smudge and Pigment Glaze layers come out in other
  colours (50/50 blue and yellow: `#3ac128` instead of `#669b3f`). An
  existing Pigment Glaze layer changes as soon as the file opens. Port
  `pigment-spectral.ts` to `color`, `pigment.wgsl` and its users (`blend`,
  `styles` and `wet` shaders, `brush::smudge`, `brush::fluid`,
  `compose::blend`), stamp new drawings, add the Spectral/Classic switch in
  Document properties, replay the `pigmentModel` command, and add the Mix
  grid's Pigment space. Based on spectral.js (MIT): add the notice.
- [x] **B2. v0.253.13 – v0.255.0: arrowheads.** `startHead` / `endHead` on a
  plain stroke (kind, scale, offset, flip). onepaint keeps the fields but
  draws no heads. Port `arrowheads.ts` through `stroke::appearance`, so
  canvas, SVG, PDF and Outline Stroke all get them; heads and a translucent
  line paint as one group. SVG markers import as heads.
- [x] **B3. v0.254.0 – v0.255.0: connectors.** `PathSpec.connector`,
  `labelFor` and `glue`. In onepaint a connector shows as a plain line at
  its last route and does not follow its shapes. Line jumps are worked out
  when drawing, so they are missing too. Port `connectors.ts` (attach
  points, A* elbow routes, settling inside the edit's undo step, labels,
  lanes, glue points) and `connector-jumps.ts`. The largest item; needs B2.

## C. New tools and brushes

- [x] **C1. v0.258.0: Lasso Fill and Lasso Erase.** Methods of the Fill tool.
  Builds on `FillShape`, which needs `erase` and `antialias`; replay must
  read both, or a recorded Lasso Erase paints instead of erasing.
- [x] **C2. v0.253.12: Close gaps** for Fill, Tone, Wash and ColorDrop
  (`close-gaps.ts`, a pure function; add `gap` to the command and replay).
  Done for all four, with Tone fill (`toneBucket`), which onepaint lacked.
- [x] **C3. v0.255.6: side-of-lead shading** (`tiltShade`: from 0.5, size 3×,
  flow 0.45×) on Pencil, 6B Pencil, Graphite, Charcoal, Chalk, Soft Pastel
  and Pastel C.
- [x] **C4. New presets:** Crowquill (v0.255.1), Lost & Found Edge with its
  wedge tip (v0.255.6; needs A4).
- [x] **C5. Preset changes:** Soft Airbrush flow 0.35 → 0.20 (v0.255.4); RGBA
  Oil paints the picked colour, with Tip colour off by default (v0.255.2).
- [x] **C6. v0.256.0: Dip ink.** An ink nib that runs dry; dip from the
  toolbar bottle, Q, or an ink well on the canvas (`dip-ink.ts`).

- [x] **C7. v0.258.4: brush tiles that fit the panel** (`brush-lib-stage.ts`),
  with View: Large, Compact or List. The brush ring already had a dark halo
  in onepaint, so it shows on any colour; no change there.

## D. Optional

- [ ] **v0.256.1, v0.256.2: drawing sounds.** Off by default in happypaint.
  Needs an audio output dependency (such as `cpal`) and a synthesiser. The
  pencil recording is CC0. Decide first whether onepaint wants this.

## E. Not applicable or already fine

- v0.255.0 Save on big drawings: onepaint asks for the file first, builds it
  on a worker with a chunk cache, and holds the window open for unsaved work.
- v0.253.13 empty undo step from the stroke bar: `style_bar` restyles only
  when a value changed.
- v0.255.5 (IndexedDB Blobs), v0.257.1 (stalled routes), v0.256.5's colour
  panel at 601–900 px, v0.255.0 storage estimates: browser only.
- v0.258.2 touch-sized options: iPad and coarse pointers. Revisit if onepaint
  targets touch laptops.
- 0b254e58 MSI version numbers past 0.255: onepaint is at 0.1.x.
- 798d3a1a: test only.

## Suggested order

A1 and A2 first (files look wrong or lose work), then B1, because every new
happypaint drawing carries it. Then A3–A10, which are small. Then C1–C5,
B2, B3 and C6.
