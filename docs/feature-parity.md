# Feature parity with happypaint

onepaint must ship **every** happypaint feature. This file is the checklist.
Tick an item only when it works in the app, its tests pass, and its output
matches happypaint. If a feature changes in happypaint, update its item here.

Legend: `[x]` done, `[~]` partly done (the note says what is missing), `[ ]`
not started.

This list covers happypaint up to v0.188. What v0.188–v0.201.7 added (layer
styles, 8 blend modes and Pass Through, six adjustments, the new PSD codec,
absorbing paper, the menu bar and more) is in
`docs/parity-delta-2026-10-10.md`; fold it in here as each item lands.

Sources, all under `../happypaint/frontend/src/`:

- `state/tool-store.ts` (tools)
- `engine/layer.ts` (blend modes)
- `engine/adjustments/adjustment-renderer.ts` (adjustments)
- `engine/brush/brush-presets.ts` (presets)
- `../happypaint/todo.md` (the full history)

## Tools (19)
- [x] brush
- [x] eraser
- [x] fill (flood fill) (tolerance, grow, confined to the selection, alpha lock;
  Close gaps for Fill, Tone, Wash and ColorDrop; happypaint v0.253.12)
- [x] Fill ▸ Tone: a screentone layer masked to the area
- [x] Dip ink: a nib that runs dry, ink bottle, ink well, Q (happypaint v0.256.0)
- [x] Drawing sounds: pencil (a recording), charcoal, nibs, markers, airbrush;
  off by default (happypaint v0.256.1, v0.256.2)
- [x] Arrowheads on plain strokes, in SVG and PDF too (happypaint v0.253.13)
- [x] Connectors: straight, elbow and curved, glue points, labels, line jumps
  (happypaint v0.254.0, v0.255.0)
- [x] Brush library tiles that follow the panel; Large, Compact, List (happypaint v0.258.4)
- [x] Lasso Fill and Lasso Erase, as Fill tool methods (happypaint v0.258.0)
- [ ] Tone fill: a bucket tap that makes a masked screentone layer (`toneBucket`)
- [x] eyedropper (the tool, Alt-click and Alt-drag sample the composite, a point or a 3×3 / 5×5 / 11×11 average, happypaint v0.240.4; touch-and-hold comes with gestures)
- [x] move/transform (scale, rotate, warp, quad homography)
- [x] pan (the Pan button, H, space-drag, middle-drag, two-finger scroll)
- [x] smudge
- [x] mixer (Wet/Load/Mix, the 12 Photoshop combinations, Keep colour, Clean, Alt-click loads a patch from the canvas; spec 63)
- [x] gradient, with output to pixels or a fill layer (5 shapes, colour→clear or →BG, reverse, selection-aware)
- [x] liquify (push, twirl left/right, pinch, expand, reconstruct)
- [x] text (create, edit, move, style, wrap, outline, background, rasterise)
- [x] pen: path layers (stroke/fill; a stroke keeps the brush it was drawn with, happypaint v0.241.26), anchor/handle editing, path menu (selection, fill, stroke with simulated pressure, mask, free transform, rasterize); Move keeps path layers vector under any affine map and text layers under rotate + uniform scale
- [x] shape (line, rect, ellipse and 3–12-sided polygon, stroked with the brush, optional fill)
- [x] panel (comic panels): draw a frame, cut along a line, drag corners to reshape and frame lines to move, with live gutter and border width
- [x] select-rect
- [x] select-ellipse
- [x] select-lasso
- [x] select-poly
- [x] select-wand
- [x] Every tool reachable from the toolbar, guarded by a test (happypaint's
  `components/toolbar/tool-reachability.test.ts`; the five selection shapes
  share the Select button, with written exemptions)

- [x] Compact tool dock in short groups, icons per row kept as a column count
  (happypaint v0.258.5; touch-sized buttons: divergence 126)
- [x] The tool dock follows the layer: vector toolbox, tool groups with
  flyouts, the offer of a paint layer, the task bar under selected shapes
  (happypaint v0.259.0; `tool_dock.rs`, `tool_flyout.rs`, `vector_taskbar.rs`)
- [x] Vector toolbar in full: Direct, Group and Lasso select, Rotate, Reflect,
  Scale, Free Transform with shear, Type on a path, Smooth, Path Eraser, Join,
  Arc, Spiral and Rectangular grid, a Zoom tool, Customise toolbar; `V` and `A`
  on a vector layer (happypaint v0.259.1, v0.259.2; `vtools.rs`,
  `customise_dock.rs`)
- [x] Properties for the selected shapes, with opacity and blend mode per
  shape on screen and in SVG and PDF (happypaint v0.260.0; `vprops.rs`)
- [x] Distort: Free, Perspective or a mesh of up to 8 × 8 over the selected shapes, live and editable, with Reset and Expand
  (happypaint v0.261.0; `stroke::envelope`, `vdistort.rs`)
- [x] Blend: live in-between shapes between two or more ends, by steps,
  distance or smooth colour, straight or along a spine; Reverse, Release and
  Expand (happypaint v0.262.0, v0.263.1; `vector::blend`, `vblend.rs`)
- [x] Puppet Warp: pins on the selected shapes bend them, live and
  editable; Stretch, Reset, Remove, Expand (happypaint v0.263.0;
  `stroke::puppet`, `vpuppet.rs`)
- [x] Repeat: live copies of shapes, radial, in a grid or mirrored; Release
  and Expand (happypaint v0.264.0; `vector::repeat`, `vrepeat.rs`)
- [x] Vector symmetry: with the symmetry guides on, a new shape, Pencil or
  Blob stroke or Pen path on a vector layer is added with its copies
  (happypaint v0.264.0; `engine::shape_symmetry`)
- [x] Art, scatter and pattern brushes on plain vector strokes: eight
  built-in, your own from shapes, options per line, in SVG and PDF
  (happypaint v0.265.0; `stroke::art_brush`, `vart.rs`)
- [x] Pen ▸ Curvature: a smooth curve through the clicked points

## Brushes
- [x] All 118 presets, including Manga and the baked Procreate brushes, with identical parameters (all 124 load with verbatim parameters, tips and grains, and every preset field is painted: wet, impasto, settle, fluid, dual brush, colour tips, grain movement)
- [x] Dynamics: pressure, tilt, twist and velocity mapped to size, opacity and flow (hardware pressure, tilt and twist arrive from the tablet backends, see Input)
- [x] Velocity-synthesized pressure for devices without hardware pressure
- [x] Document paper (specs 36, 57): Smooth, the ten procedural papers in millimetres (Cold Press, Hot Press, Rough, Khadi, Washi, Laid, Canvas, Toned Sand, Kraft, Student) with their sheet colours, mottle and flecks, Linen, and the classic papers for older documents; texture scale; Apply paper colour to Background; dry brushes bite the tooth by their paper response, the canvas and exports show it, wet paint soaks and granulates into it
- [x] Computed and sampled tips (happypaint's generators baked to PNG)
- [x] Grain texture, with movement (spec 37)
- [x] Fill shape mode (F): a brush stroke fills its outline, with symmetry
- [x] Dual brush (mask tip), colour (RGBA) tips with recolour, spacing jitter, hue shift and two-colour load (spec 37)
- [x] Airbrush (time-based ticks)
- [x] Smoothing and the stabilizer (its string measured on screen, the same at every zoom)
- [x] Entry and exit taper; the exit taper's tail is drawn live up to the pen (happypaint v0.204.15)
- [x] Shift+click straight lines from the last stroke's end, chained (Brush and Eraser)
- [x] Symmetry: mirror and radial (angle, centre, 2–24 spokes; Y toggles)
- [x] Wet/oil media (spec 35): wet presets pick up and drag paint; impasto height with relief lighting, blender levelling, eraser carving and `.happypaint` round trip; Bevel & Emboss from alpha; watercolour settle (dried rim, granulation); live watercolour and live oils that bloom, flow, re-wet and dry after the pen lifts, with the tilt pad and Dry beside the tabs (GPU compute, CPU fallback)
- [x] Smudge and mixer brushes
- [x] Kubelka–Munk pigment mixing (mixer reservoir and deposit, and the `pigment` blend mode), by the spectral model in new drawings or the classic one (happypaint v0.257.0; Document properties ▸ Pigment mixing, and the Mix grid's Pigment space)
- [x] Brush studio: an editor with live preview and a try-it pad (spec 27; Wet/Oil, Load/Pigment, Mix, Blender, Fluid and Paper controls; plus dual brush, colour tip, Space·J, Hue→Shift, Tip col and grain Movement, spec 37)
- [x] Import `.abr`, Procreate `.brush` and `.brushset`, and `.happybrush`; export `.happybrush` (spec 23)

## Layers
- [x] Add, delete, reorder, duplicate and merge
- [x] Nested groups (with drag-and-drop into and out of groups)
- [x] Opacity, visibility and color labels
- [x] Layer masks (add, which can come from the selection; paint, enable, apply, delete)
- [x] Mask density and feather, and Blend If on layers, on the GPU, in PSD and in Properties (happypaint v0.202.0)
- [x] Vector masks: live paths with combine/subtract/intersect/exclude, invert and apply, from the Pen's Create Vector Mask, mapped by transforms, on the GPU and in PSD `vmsk` (happypaint v0.202.1)
- [x] Clipping masks (clip families)
- [x] Alpha lock
- [x] Off-canvas pixel overflow (transforms keep off-canvas content; saved as the `overflow` chunk)
- [x] Text layers: multiple rich-text objects and balloons, vector until baked (per-run bold, italic, underline, strikethrough, size, font and colour on a selection; spec 28); the app's seven bundled fonts and a drawing's own fonts (happypaint v0.241.27)
- [x] Vector path layers, plus path ops
- [x] Vector layers (spec 66 V1–V2): every happypaint shape key (plain strokes with caps, joins, dashes; gradient fills; fill rule; hidden, locked; groups and clip groups) drawn as Canvas 2D draws it; Select Shape (pick, marquee, move, Alt-copy, scale, rotate, point editing, duplicate, copy/paste, arrange, group); the Shape tool adds editable shapes; the vector style bar
- [x] Vector shape operations (spec 66 V3): Fill None/Solid/Linear/Radial with on-canvas gradient aiming and the Shape gradient stop editor (Colours…); Pathfinder (Unite, Minus Front, Intersect, Exclude, Divide) and Shape Builder (Shift+M) on `i_overlay` with the corner-keeping curve refit; Offset Path…; Outline Stroke (caps, joins, miter limit, dashes); the Transform & Align panel aligns and spaces picked shapes by their outlines
- [x] Vector layers V4: groups and isolation (double-click a grouped shape; Esc leaves), clipping masks (Ctrl+7 / Ctrl+Alt+7), compound paths (Ctrl+8 / Ctrl+Alt+Shift+8), shape and group rows in Layers (select, eye, lock, rename, drag to restack)
- [x] Vector smart guides (V5): moves, resizes, turns, point drags and new shapes snap to the other shapes on visible vector layers and the page, with equal spacing; View ▸ Smart guides (Ctrl+U); Ctrl/⌘ turns them off for a drag
- [x] Vector symbols (V5): New Symbol, Redefine, Break Link, Place, edit a copy in place (every copy updates), Symbols panel (place, edit, rename, delete); the library saves as `doc.symbols`
- [x] Artboards (V5): the Artboard tool (Shift+C) draws, moves (carrying shapes), duplicates and resizes boards with snapping; the bar names, sizes (presets), orders, deletes and fits the canvas; File ▸ Export artboards as PNG / JPEG; saved as `doc.artboards`; boards follow canvas resizes
- [x] SVG (V6): File ▸ Import SVG as vector layer (paths, basic shapes, transforms, styles, gradients, `<use>`/`<symbol>`, groups, clip paths; scaled to fit); Export dialog SVG (plain vector layers as paths with gradients, groups, clipping masks and symbols; other layers as PNGs; opacity, blend modes, hidden layers, masks); artboards as SVG
- [x] PDF (V6): the Export dialog's PDF (plain vector layers as paths with gradient shadings and soft masks, clipping masks as clip paths, other layers as lossless images, opacity/blend/mask as transparency groups, page size from the DPI, sRGB output intent); artboards as a multi-page vector PDF or a flattened one
- [x] Text and shapes (V7): Path ▾ Type on Path (text follows its shape; start, end, align to path, Flip, Release, Unlink in the Text editor); Create Outlines (Layer menu, Ctrl+Shift+O, the Text editor) turns text into one vector shape per letter, grouped per object
- [x] Sharp zoom (V8): zoomed in past 125 %, text and vector layers are redrawn at screen resolution once the view rests (120 ms), composited on a worker
- [x] Adjustment layers and fill layers (colour, fill and spatial kinds all composite live)
- [x] Per-layer smart-filter stacks (add from any filter, toggle, edit, remove, bake; cached; exported)
- [x] Layer styles on layers and groups: all 10 effects, Fill opacity, Global Light, built-in and user presets, `.asl` import, Bake, on the GPU and in PSD `lfx2`/`lmfx` (happypaint v0.196; spec 56)

## Blend modes (29)
The modes are, in the layer menu's order (`layer-panel/blend-modes.ts`):

- normal, dissolve
- darken, multiply, color-burn, linear-burn, darker-color
- lighten, screen, color-dodge, add (linear dodge), lighter-color
- overlay, soft-light, hard-light, vivid-light, linear-light, pin-light, hard-mix
- difference, exclusion, subtract, divide
- hue, saturation, color, luminosity
- pass-through (groups only)
- pigment (brush only)

- [x] The CPU oracle, `.happypaint` and PSD keys for all 29; Pass Through groups composite their children onto the backdrop and fade with it below 100%, and stay isolated (as Normal) when a panel frame, ghost or clipped layer needs them as one picture (happypaint v0.200.1); Group Layer makes Pass Through groups (v0.211.11)
- [~] All of them on the GPU, matching the CPU oracle (all 28 modes, Pass Through groups, groups, clip families, masks, inherit alpha, ghost tints and strokes in progress composite on the GPU, as do colour adjustment, noise, screentone and fill layers, relief, paper and panel clips (specs 42–46); view modes run in the present pass (spec 48). Tiles with sand screentone or ghost pegs that shrink past 3 × 3 tiles still use the CPU compositor. Spatial adjustment layers run live on the GPU (specs 52–53: the tile kinds, stacked, in isolated and Pass Through groups, and one whole-canvas layer, light rays included); oil paint, wind, glitch and lightning render on the CPU and composite as pixels)
- [x] Knockout None / Shallow / Deep on layers: punches to the group's base, or to the Background at the top level; on the GPU, in PSD (`knko`) and in Properties (happypaint v0.202.2)

## Adjustments and filters (52 kinds)
Each kind works destructively, as an adjustment layer, and as a smart filter.
The exception is fill layers, which only work as layers.

All 52 kinds have CPU references (specs 10 and 18) and are in the sectioned
adjustments menu. The colour kinds work destructively with a live preview,
are selection-aware, and work as live adjustment layers. The spatial kinds
work as destructive filters and as live adjustment layers (rendered over the
whole document before compositing). The generators render into a new layer as one undo step. Fill layers and
screentone are added as live layers.

- [x] brightness-contrast, hue-saturation, black-white, invert, threshold, posterize, levels, curves, color-balance, gradient-map
- [x] exposure, vibrance, photo-filter, channel-mixer (happypaint v0.199): CPU and GPU, panels, PSD `expA`/`vibA`/`phfl`/`mixr` both ways (Photo Filter's colour decoded as in v0.204.7)
- [x] gaussian-blur, motion-blur, sharpen, noise
- [x] color-to-alpha, replace-color, selective-color (pipette samples the target from the canvas; Selective Colour+ ranges can be added and removed)
- [x] radial-blur, tilt-shift, iris-blur, field-blur, spin-blur, with on-canvas handles (centres, the focus band, the ellipse, pins; spec 60)
- [x] **Distort:** twirl, pinch, ripple, polar-coordinates (centre and reach handles; spec 60)
- [x] **Stylize:** bloom, chromatic-aberration, halftone, tone, glitch (direction, bands, colour split, shuffle; happypaint v0.241.1), mosaic, crystallize, emboss, oil-paint, wind, line-art (Sobel/XDoG)
- [x] **Render:** light-rays, lens-flare, clouds, fog, smoke, nebula, starfield, lightning (centre handles for light rays and lens flare; the lightning raster replaces Canvas2D)
- [x] **Fill:** gradient-fill, solid-fill, pattern-fill (built-ins and imported image tiles, stored as PNG data URLs fit within 512 px)
- [x] Smart-filter stacks (`layer.filters`)

## Selection
- [x] Rect, ellipse, lasso, polygon and magic wand; Anti-alias for ellipse,
  lasso and polygon (on by default; happypaint v0.209.0)
- [x] Add, subtract and intersect
- [x] Feather (a Gaussian sigma, 0–1000 px, softening fills, wash, path fill,
  Fill mode, copy and transform as well as painting), grow and smooth
- [x] Saved selections (save, load with replace/add/subtract, delete; kept in the file; follow canvas/image size)
- [x] Marching-ants overlay
- [x] Fill, stroke and adjust within a selection, auto-rasterizing vector layers first (paint, smudge, liquify, fill, gradient, clear and filters rasterize text/path layers; Move keeps them vector). On a vector layer the brush, eraser, smudge, mixer and fill tools refuse with a notice, as happypaint does

## Canvas and guides
- [x] Pan, zoom and rotate at 60fps or better on large documents (`gpu/benches/view.rs`, 8192² × 100 layers: a pan or rotate frame 2–2.5 ms; zooming in refines over frames within the budget, spec 39)
- [x] Grid (size, subdivisions, snap to grid)
- [x] Symmetry guides (axis/spoke overlay)
- [x] 1–5-point perspective with stroke snapping (soft and hard, vanishing-point editing, 5-point fish-eye arcs)
- [x] Horizontal/vertical snap
- [x] Rulers, guide lines (drag from rulers, edit/swing/delete, snapping, undo) and measure
- [x] Quick-shape: hold to straighten a stroke into a line, ellipse or polygon; the pen still down then reshapes it (a line's end follows, a closed shape scales and turns; Shift locks 45° / 15°, at once even under a still pen; happypaint v0.211.5–6)
- [x] Speed lines (focus and speed lines as editable path layers, matching happypaint's geometry)
- [x] Mirror the view left–right (Shift+H) or top–bottom (Shift+V); the drawing is untouched (happypaint v0.241.0)
- [x] Reference window (image or canvas snapshot, pan/zoom, live colour pick; Alt+R)
- [x] Multi-document tabs (New/Open add a tab unless the current drawing is blank; Ctrl+Alt+arrows switch; closing asks when unsaved)

## Input
- [~] Pen pressure, tilt, twist and the eraser end:
  - [ ] Windows Ink/Wintab (pressure through winit's pen input; tilt, twist and the eraser end not yet)
  - [ ] macOS
  - [ ] X11
  - [x] Wayland (tablet protocol: pressure, tilt, twist, eraser end; spec 07)
- [x] Coalesced (high-rate) pen samples (Wayland: every tablet sample is a stroke point)
- [x] Pen dip recovery: a tip that flutters off the surface while tracing slowly doesn't split the stroke (Wayland); opt-in under Settings ▸ Brush ▸ Rejoin broken pen strokes, off by default (happypaint v0.211.7)
- [x] Pen pressure setting: Full pressure at and Curve for every pen, with a graph, a test pad and Calibrate (happypaint v0.212.0)
- [x] Multi-touch gestures with Procreate's vocabulary:
  - pinch to zoom and rotate, two-finger pan
  - two-finger tap to undo (hold two fingers to repeat), three-finger tap to redo
  - touch-and-hold for the eyedropper (400 ms, with a loupe)
  - three-finger swipe down for the copy/paste menu
  - four-finger tap to toggle the UI
- [x] Palm rejection while a pen is active (fingers ignored for 1.5 s after pen input)
- [x] Full keyboard shortcuts (the happypaint keybindings map), rebindable in Settings (spec 34)

## History and recording
- [x] Undo and redo with tile snapshots and pixel deltas (copy-on-write tile snapshots)
- [x] Undo History panel: every step by name (happypaint's names), click to go there (v0.217.0)
- [x] Record a session as a command log, then replay it (own `.onepaint-rec`; exact replay)
- [x] Export a timelapse as video (MP4 or animated GIF)

## Animation
- [x] Animation Assist: flipbook frames, holds, background/foreground, onion skins (tint, front, muted), playback (loop/ping-pong/once), timeline strip; exposure-sheet tracks composite and onion per track, timeline markers and a play range (playback and range export), the exposure-sheet grid (convert, retime, add sheets and tracks), batch timing ops (set duration, split, in-betweens, duplicate, delete) and out of pegs
- [x] Frame export (animated GIF, PNG sequence zip)
- [x] Export dialog preview: a thumbnail in the format's treatment (transparency, on white, CMYK proof; happypaint v0.211.12)

## Color
- [x] Color picker
- [x] Palettes, with import (.swatches, .aco, .ase, .gpl) and export (.swatches)
- [x] Median-cut palette extraction (from the canvas or an image file)
- [x] ICC profiles (sRGB/Display-P3 tags on PNG and JPEG export, embedded RGB profiles converted on import; spec 32)
- [x] CMYK soft-proof and press profiles (built-in coated press or a loaded ICC press, print preview, paper and ink simulation, gamut warning, Ctrl+Y value check; spec 32)
- [x] TIFF CMYK export

## Files
- [x] `.happypaint` generations 1–12: read and write (written as generation 12 with a header CRC, `requires` features, off-canvas tiles, the full-size picture, kept PSD records and assets, and a refusal of later onepaint files, happypaint v0.241.22–29; before that v9, v10 with exact float tiles for 16/32-bit drawings, v11 with tiled impasto relief; size budgets; one bad tile costs only that tile; chunk CRCs, the HPCK manifest trailer and must-understand header flags; happypaint v0.205.2–v0.211.4)
- [x] Autosave and the gallery (crash-recovery autosave when you pause, every 2–15 minutes or Manual, re-encoding only changed tiles; a gallery of recent drawings with thumbnails, shown at launch; happypaint v0.205.0)
- [x] Memory estimates: per-layer cost and layers that fit in New Canvas, memory held in Document Properties, a one-time notice past the budget (half the RAM; happypaint v0.208.1); the saved file's size and the recovery copy's in Document Properties (v0.208.2)
- [x] Brush library: Recent brushes per tool, foldable sections, actions above the list (happypaint v0.205.1)
- [x] `.happypaint-book` (open as tabs; save all tabs as a book)
- [~] `.happypaint-rec`: read and replay, export as a timelapse (spec 62); onepaint records in its own format
- [x] PSD: read and write layers, groups, masks, blend modes, clipping, DPI, fill layers (solid and gradient live, patterns as pixels), and live adjustment layers: invert, posterize, threshold, brightness-contrast, levels, curves, hue-saturation, color-balance (all three ranges, Preserve Luminosity), black-white (weights and tint), gradient map (solid; stop colours in RGB, HSB, Lab or grey), exposure, vibrance, photo filter, channel mixer, selective color and color lookup (`clrL`, its table live; abstract and device-link profiles stay records) (text exported as pixels). An 8-bit RGB PSD saves back byte for byte when untouched, and keeps untouched layers' records (styles, text, smart objects) when edited (spec 51). Locks (`lspf`), colour labels (`lclr`) and guides (resource 1032) both ways; moving a guide rewrites only that resource. Every colour mode (Bitmap, Grayscale, Indexed, CMYK through the file's profile or the press, Multichannel, Duotone, Lab) and depth (1, 8, 16, 32-bit) reads (spec 61). Solid Color and Gradient fill layers both ways as live fills (`SoCo`, `GdFl`; patterns and shape layers stay pixels, as happypaint). Saves keep the file's own mode, depth and version (CMYK through its profile, Lab, grey, 16 and 32 bits; Indexed and Bitmap become RGB once edited), keep alpha and spot channels, and write PSB past 30000 px; 16- and 32-bit files' layers read from and write to `Lr16`/`Lr32` (spec 64). Untouched files of any mode save byte for byte.
- [x] PNG, JPEG, WebP, TIFF and Netpbm, keeping ICC profiles and DPI (import all, converting embedded RGB profiles; export PNG/JPEG/TIFF/PPM with scale, DPI and ICC tags)
- [x] GIF, MP4, WebM and PNG-zip export (GIF, MP4 and PNG-zip; WebM is covered by MP4, divergence 20)
- [x] Clipboard: copy and paste images (in-place paste, the system clipboard, layer via copy/cut)
- [ ] Camera and screen capture as a reference or import

## Cloud
- [ ] Google Drive provider, with desktop OAuth (loopback + PKCE)

## Comics
- [x] Panel layouts and panel tool: the layouts open when the tool is picked; six page presets; panels clip their art to the frame, inset by half the gutter; one Millipen border layer that follows every edit; round-trips in `.happypaint`; a stroke draws in the panel it starts in (happypaint v0.267.2)
- [x] Balloons (in text layers): speech, rounded, shout and thought shapes, tail, fill and rim (spec 28; the tail is aimed by angle, as in happypaint)

## Workspace and panels
Source: `components/toolbar/toolbar.tsx`, `components/dock/`, `state/dock-store.ts`.

- [x] The workspace (spec 65): the header with the menu bar and the
  options row, the tool rail docked left, Layers docked right, the header
  as the title bar, narrow windows
- [x] Workspaces (v0.216.0): Paint and Pro (Krita-style docks, Size and
  Opacity in the options row), each with its own saved layout, View menu
  and status-bar switch, fallback below 1024 px
- [x] Navigator panel: the drawing small with the view outlined; drag to
  move the view; zoom, fit and mirror buttons (v0.217.0)
- [x] Number fields take arithmetic (`*2`, `50%`, `120+16`); Transform
  fields have a 3 × 3 reference point and show in Pro's options row
- [x] Movable toolbar: drag it by its grip, double-click the grip to switch
  between horizontal and vertical, dock it to the left or right edge as a
  rail, resize it by whole columns
- [x] Dockable panels (layers, properties, brushes, reference, colour,
  palettes, align, plus guides and tool options): float, dock left or right,
  stack or tab, collapse, resize, fold, and tab floating windows together;
  a floating group docks whole, and a side's panels float out as one group
  (happypaint v0.211.9); a Text panel that, docked, stays under every tool
  (v0.210.0); the layout persists as `layout.json` (divergences 42, 43)
- [x] Properties panel: the selected adjustment or fill layer's settings in a
  panel of their own, docked right by default
- [x] Picked layers bar in the Layers panel: Group, Merge (scattered picks
  too), Duplicate, Lock, Hide, colour label and Delete, each one undo step
  (happypaint v0.208.3)
- [x] Move several layers at once: the layers picked in the Layers panel, or
  an active group's children, under one box, one undo step (happypaint v0.168,
  v0.205.1)
- [x] Transform & Align panel: typed X / Y / W / H (with an aspect link) and
  angle for the Move tool's box (happypaint v0.209.0)
- [x] Align and distribute layers: align edges and centres to the canvas or
  the selection, distribute centres (3+ layers), equal gaps across and down;
  Ctrl/⌘- and Shift-click pick layers; one undo step; text and paths stay vector
- [x] Toolbars never overlap on narrow windows; below 900 px the tool bar is a
  strip above the status bar and docked panels open as popovers
- [x] Status bar (`components/status-bar`): save state, tool, brush and size,
  colour with ColorDrop, fill threshold and grow, layer, cursor, measure,
  document properties, layer count, rotation dial, zoom −/%/+, undo/redo,
  vertical/horizontal symmetry and move axis, edit vanishing points, fill
  mode, value check, version; narrow windows fold details into "…"
- [x] ColorDrop: drag the colour onto the canvas to fill, with a live preview;
  hold to lock the seed and slide to set the threshold; one undo step

## Help
- [x] Help ▸ Manual: the onepaint manual in the app (spec 65; no screenshots yet)
- [x] Copy diagnostic report: version, OS, GPU and a health log of failures, copied for the user to share (v0.241.13)
- [x] Shortcuts and gestures reference
- [x] Command palette (Ctrl/⌘+K): search and run every tool and menu command
- [x] Guide (happypaint's help sections): tool bar, status bar, ColorDrop,
  panels and docking, Panel (manga), manga and comics, Properties, align and
  distribute
- [x] Help ▸ Licence…: activate with email and key, online/offline status,
  30-day offline grace, daily re-check, Check now, Remove from this device
  (frees the seat) (happypaint v0.213.0/v0.215.0; `crates/licence`,
  divergence 65)
- [x] Licence gating (spec 67): the vector tools (vector layers and shapes,
  Select Shape, shape gradients, Pathfinder, Offset Path / Outline Stroke,
  symbols, Create Outlines, type on a path, artboards, SVG import) need a
  licence, with a prompt that offers Enter licence; without one a drawing
  holds 10 layers. Text, the Pen and every export stay free; development
  builds are unlocked (`ONEPAINT_AS_UNLICENSED=1` to test)
- [x] Self-update: feed check after start and every 6 h, Install and restart
  / Later card, signed downloads, Help ▸ Check for updates (happypaint
  v0.214.0; divergences 66, 67)
- [x] Packages: AppImage, `.deb`, `.rpm`, Windows installer, `.dmg`, with an
  icon, a menu entry and `.happypaint` files opening in onepaint; each copy
  updates with its own kind (no `.msi`; double-clicking a drawing on macOS
  starts the app without opening it yet)

## Settings
- [x] Settings dialog, persisted as `settings.json` in the config dir (spec 34):
  - documents: tab strip on/off, maximum open tabs
  - brush: maximum size (10–10000), size relative to canvas or screen, force pressure for size / opacity
  - cursor: ring, crosshair, both or dot; paint colour; thickness 1–4
  - history: undo steps (5–1000)
- [x] Cursor traced from the tip shape (`cursorTipShape`), square cursor for square tips
- [x] Keyboard shortcut rebinding (spec 34)
- [x] Timeline metric: frames or seconds (spec 34)
