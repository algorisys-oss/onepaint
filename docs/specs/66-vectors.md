# Spec 66: the vector subsystem (happypaint v0.218.0–v0.241.17)

Status: V1 done (2026-12-13). V2 in progress: vector layers, Select
Shape (pick, Shift-toggle, marquee, move, Alt-copy, scale and rotate
handles, point editing, delete, duplicate, copy/paste, arrange, group),
the Shape tool on vector layers, the vector style bar. Left in V2: the
notice for paint tools on a vector layer, drag labels (Δx/Δy, W×H, angle).

happypaint grew an Illustrator-style vector layer on top of the Pen tool's
path layers. onepaint already has the Pen tool, path layers
(`Layer.extra["paths"]`, `onepaint_stroke::bezier::PathSpec`), brush-stroked
paths and solid fills. This spec covers the rest.

Sources: `../happypaint/docs/pro-vector-roadmap.md`,
`vector-groups-spec.md`, `vector-layers-panel-spec.md`, `vector-pdf-spec.md`;
the TS under `frontend/src/engine/vector/`, `engine/artboards.ts`,
`engine/text/text-on-path.ts`, `engine/text/text-outlines.ts`,
`storage/svg-import.ts`, `storage/svg-export.ts`, `utils/pdf-vector.ts`,
`state/features.ts`; the Select Shape block of
`components/canvas/paint-canvas.tsx` (about lines 4600–6050).

## Contract

1. **Files first.** Every happypaint vector key opens, renders as happypaint
   draws it, and saves back unchanged. Vectors add no `requires` flag; every
   key is additive JSON:
   - layer: `paths` (any array, even empty, makes a vector layer) and
     `vectorTree`;
   - `manifest.doc`: `artboards`, `symbols`;
   - `PathSpec`: `subpaths`, `stroke` (`kind` brush|plain, `brushId`,
     `brush`, `size`, `cap`, `join`, `miterLimit`, `dash`, `color`,
     `opacity`, `seed`), `fill` (`color`, `opacity`, `gradient`),
     `fillRule` (absent = even-odd), `hidden`, `locked`, `symbol`, `id`;
   - text: `onPath`.
   Unknown keys inside a `PathSpec`, its stroke or fill survive an edit
   (`#[serde(flatten)] extra`).
2. **Rendering matches Canvas 2D.** happypaint rasterises vectors with the
   browser's Canvas 2D in sRGB 8-bit, then uploads. onepaint uses
   **tiny-skia**, the same model (non-zero/even-odd fills, caps, joins,
   miter limit, dashes, linear/radial gradients with focal point and
   pad/reflect/repeat, anti-aliasing), into an RGBA8 pixmap converted to
   the document space. Brush strokes keep going through the brush engine,
   as now. Edits redraw only the damaged rectangle (old ∪ new bounds), and
   a region redraw equals a full one.
3. **One undo step per action.** Every structural change replaces the
   layer's `paths` and `vectorTree` together as one `Change` (happypaint's
   `mutatePathLayer`, labelled "Edit paths"). Drags preview without history
   and commit once.
4. **Pure geometry in a new crate, `crates/vector/`**: the tree, hit
   testing, selection transforms, node editing, gradients, Pathfinder,
   offset, compound paths, smart snapping, symbols, artboard geometry, SVG
   in and out, the PDF writer. No egui, no wgpu. Each module ports its
   `*.test.ts` first.
5. **Selection is UI state** (as in happypaint's `vector-selection-store`):
   picked shape ids and the isolation scope live in the app, not in the
   document or the history.
6. **Licence gating** follows `state/features.ts`: making and editing
   vectors needs a licence; opening, saving and exporting never do. The
   free tier keeps 10 layers (groups don't count). Free: text, Pen, SVG
   export.

## Dependencies

- `tiny-skia`: Canvas-2D-equivalent rasteriser (item 2 of the contract).
- `i_overlay`: polygon booleans for Pathfinder, Shape Builder, Offset Path
  and Outline Stroke (happypaint uses polygon-clipping 0.15.7 with a 0.25 px
  flattening tolerance and a 1e-6 snap-grid retry; keep both).
- `usvg`: SVG parsing for import (resolves `use`, transforms, gradients,
  clip paths). happypaint skips text, images, masks, filters and
  stylesheets; so do we.
- `pdf-writer`: the vector PDF (PDF 1.4: paths, shadings with stitching
  functions, soft-mask opacity, transparency groups, sRGB output intent).

## Phases

- **V1, fidelity (items 22 model, 24 model, 28 groundwork).** Complete
  `PathSpec`; `vector::tree` (`reconcile_tree`, ids); tiny-skia renderer
  with hidden shapes, fill rules, plain strokes, gradients and clip groups;
  damaged-rect redraw; the `paths`/`vectorTree` undo change. Tests: the
  `vector-paths.test.ts` cases; a happypaint vector file renders within
  the render-compat tolerance and round-trips byte-equal JSON.
- **V2, Select Shape (22).** New vector layer, the Shape tool on a vector
  layer, Select Shape (A): hit test, marquee, move, Alt-copy,
  scale/rotate handles, arrange, delete, restyle (style bar); node edit;
  copy/paste/duplicate of shapes.
- **V3, shape operations (23).** Gradients with on-canvas aiming;
  Pathfinder (union, minus front, intersect, exclude, divide), Shape
  Builder, Offset Path, Outline Stroke; Align for shapes.
- **V4, structure (24).** Groups, isolation mode, clipping masks, compound
  paths, Layers-panel shape rows (hide, lock, rename, drag).
- **V5, layout (25).** Smart guides (6 screen px, equal spacing, rotation
  snap); symbols and the library; artboards with the Artboard tool and
  per-board export.
- **V6, exchange (26).** SVG import (groups, clip groups, symbols) and
  export; vector PDF with live text.
- **V7, text (27).** Type on a path (linked to a shape id); Create Outlines.
- **V8, sharp zoom (28).** Above 1.25 device px per doc px, object layers
  re-rasterise the visible rectangle at screen resolution once the view is
  still (120 ms), within the max texture size.
- **Licence gating (29)** lands with each phase's actions.

## Not in scope

- System-clipboard SVG exchange with Illustrator/Inkscape (happypaint has
  none).
