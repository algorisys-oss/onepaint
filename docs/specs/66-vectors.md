# Spec 66: the vector subsystem (happypaint v0.218.0–v0.241.17)

Status: V1–V7 done (2026-12-13). V8 (sharp zoom) is next.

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

## V6 notes: happypaint's PDF writers (read-through, 2026-12-13)

Paths are relative to `../happypaint/frontend/src/`.

### Vector PDF: `utils/pdf-vector.ts`

**Page and file structure**
- Page size is `widthPt = (W/dpi)*72`. Whole document: `savePdf`, `editor.tsx:1049`. Artboards: one page each, all pages sharing the same node tree, saved as `{doc}-artboards.pdf` or the board name when exporting one board.
- Header: `%PDF-1.4\n%\xE2\xE3\xCF\xD3\n`.
- Object numbers: catalog = 1, pages = 2, info = 3, then allocated as needed. The xref uses `%010d 00000 n `.
- Every stream is Flate-compressed. Number formatting `pdfNum`: round to 4 decimals, no exponent, `-0` becomes `0`.
- Page coordinates are computed directly, with no `cm` for paths:
  - `m = {a:s, d:-t, e:-rect.x*s, f:heightPt+rect.y*t}`
  - `s = widthPt/rect.width`, `t = heightPt/rect.height`
- Page object: `/MediaBox [0 0 w h] … /Group << /S /Transparency /CS /DeviceRGB >>`.
- Catalog carries an sRGB `/OutputIntents` (GTS_PDFA1, ICC stream `/N 3 /Alternate /DeviceRGB`).
- Info: `/Title (…) /Producer (happypaint)`, with `\` and parentheses escaped and non-ASCII replaced by `?`.

**Paths (`pathOps`)**
- `x y m`, `x y l`, `c1 c2 p c`, `h`, one operator per line.
- Fill uses closed subpaths with ≥3 anchors only; stroke uses all subpaths.

**Fill (`drawSpec`)**
- Sequence: `q` [gs] then `r g b rg` or `/Pattern cs /Pn scn`, then path, then `f` (nonzero) or `f*` (default), then `Q`.
- Uniform alpha becomes `/ca`.
- If stop opacities differ, the gradient is drawn in grey into a luminosity SMask form (`/CS /DeviceGray`).
- A gradient with a singular transform falls back to its solid colour.

**Stroke**
- Sequence: `q` [`/CA` gs], then `RG`, `{size*scale} w`, `{cap} J`, `{join} j`, `{max(1,ml)} M`, `[dash*scale] 0 d`, path, `S`, `Q`.
- Cap codes: butt 0, round 1, square 2. Join codes: miter 0, round 1, bevel 2.

**Gradients as shadings**
- ShadingType 2 (linear, Coords `0 0 1 0`) or 3 (radial, `fx fy 0 0 0 1`), with `/Extend [true true]`.
- Function: type 2 for one segment, type 3 with Bounds and Encode for several.
- Stops go through `linearStops`, so midpoints are baked.
- Repeat/reflect: `periodicStops` over 32 periods with coords `-16 0 16 0`. Radial periodic coords are `fx fy 0 fx(1-32) fy(1-32) 32`.
- Pattern: `/PatternType 2 /Matrix [page∘gradient]`.

**Clips:** `q` + clip path + `W n` (nonzero) or `W* n`, then the shape, then `Q`, per clipped shape.

**Rasters**
- Uncompressed RGB is Flate-compressed (lossless). Alpha becomes a DeviceGray `/SMask` image, written only if some pixel is not opaque.
- Drawn as `q a b c d e f cm /In Do Q`.

**Layer opacity, blend and mask**
- When opacity < 1, there is a blend mode or a mask: a transparency-group form XObject plus an ExtGState `/ca x /CA x [/BM /Multiply…] [/SMask luminosity]`.
- Hidden layers and opacity ≤ 0 are skipped.

**Text**
- Text is live when every font can be embedded and the layer has no filters or styles (`paint-canvas.tsx:2575`, `state/pdf-text.ts`).
- Fonts are Type0/Identity-H subsets: CIDFontType2 with FontFile2, or CFF as FontFile3. They include ToUnicode. Font names are `/T1…`.
- Content sequence: `rg`, `BT`, `/T1 1 Tf`, then per glyph `a b c d e f Tm <hex> Tj`, then `ET`.
- Otherwise the text layer goes in as pixels.

**PDF dialog note (:1625)**
> "PDF (full size, page size from the drawing's DPI) — vector layers drawn with Plain strokes and fills become real paths, with their gradients; every other layer (paint, text, Brush strokes) goes in as its pixels. Keeps opacity, blend modes and masks. For print, a logo hand-off or Illustrator. Text stays pixels unless you Create outlines first."

This is stale: text can be live now. The save call is `'.pdf','PDF document','application/pdf'`. There is no feature id for PDF.

**Flattened variant: `utils/pdf-writer.ts` `buildPdf`**
- Each artboard is composited onto white (`#ffffff`), scaled ×k (1–3).
- One RGB Flate image per page. The content stream is uncompressed: `q {w} 0 0 {h} 0 0 cm /Im{i} Do Q\n`.
- Fixed object numbering: 1 catalog, 2 pages, 3 info, then page / contents / image as 4+3i, 5+3i, 6+3i.
- Numbers are rounded to 3 decimals.
- Saved as `{doc}-artboards{@kx}.pdf`.


