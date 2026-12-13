# Parity delta: happypaint v0.215.0 → v0.241.32

What happypaint shipped after `parity-delta-2026-11-30.md` (203 commits,
v0.215.1–v0.241.32), checked against onepaint on 2026-12-12. Order agreed
with the user: file-format compatibility first, then the rest.

## A. File format (open current happypaint files)

- [x] **1. Generation-12 layout (0.241.22):** `requires` list, header CRC,
      salvage of files cut short. `crates/formats/src/container.rs`; every
      save is generation 12; 1–11 still read. `doc.pixels`, colour space and
      depth are checked. A ref past the end reads as a blank part, not an
      error. Found on the way: `psd` records and `doc.assets` were kept as
      JSON with stale chunk offsets, so re-saving a happypaint PSD import
      wrote broken refs. They now round-trip byte-exact (`blobs.rs`,
      `HappySource` in `Document::source`).
- [x] **2. `writtenBy` stamp (0.241.23):** `app` is written as
      `onepaint X.Y.Z`; opening refuses a later onepaint's file before
      decoding (divergence 69). happypaint's bare stamps aren't compared.
- [x] **3. Off-canvas pixels as signed-grid 256² tiles (0.241.29).**
      `overflow.rs`; writes `requires: ["overflow-tiles"]`; the single-image
      form still reads.
- [x] **4. Full-size picture in the file (0.241.28).** Saves (not
      auto-saves) carry it; Settings ▸ Documents ▸ "Save a full-size
      picture". A drawing this version refuses opens its picture as a new
      drawing (divergence 70).
- [x] **5. Brush path keeps its brush; file carries tip and grain (0.241.26).**
      `PathStroke::brush` (a settings copy) and `engine::path_brush`: strokes
      draw with their copy; strokes from older files are frozen to their
      brush on open; saves carry the custom tips and grains the copies (and
      the paper) use, and opening registers a drawing's tips and grains for
      the run only (`brush::register_drawing_asset`).
- [x] **6. Drawings carry their fonts (0.241.27).** The seven app fonts are
      bundled under happypaint's names (`crates/text/fonts`, OFL/Apache;
      the user chose to bundle) and new text uses "happypaint Sans"; the
      picker lists them, then the six system stacks. A drawing's font assets
      register under their CSS names (WOFF unwrapped; a taken name gets
      `--<sha8>` and the text is renamed); divergences 72–74.
- [x] **7. Compact Photoshop data (0.241.24/25).** Records keep their
      `compact`/`slim` flags and bytes, and the file requires `psd-compact`
      when any is compact. Not ported: slimming, compacting, the "Keep
      Photoshop data" setting and Image ▸ Remove Photoshop data. onepaint's
      PSD import reads layers natively and keeps its records only in memory
      (`psd_source.rs`, for PSD re-export), never in `.happypaint`, so there
      is nothing of its own to compact or remove.

## B. Small features and fixes

- [x] 8. Mirror canvas view, Shift+H / Shift+V (0.241.0). `View::flip` and `mirror_at` (about the view centre), the present shader, pen tilt, View menu (checked items); rulers hide while mirrored (divergence 75).
- [x] 9. Eyedropper sample size: point, 3×3, 5×5 (default), 11×11 (0.240.4). `Session::sample_color_sized` (alpha-weighted mean, clipped to the canvas); the Eyedropper options row; Alt-pick and adjustment sampling use it too.
- [x] 10. Glitch controls: amount range, direction, bands, colour split, shuffle (0.241.1). CPU glitch in tear space; `glitchDir`, `glitchBands`, `glitchSplit`, `genSeed`; split alone is not the identity (divergence 76).
- [x] 11. Snapped strokes keep pen pressure (0.228.3). `stroke::pressure_profile` (ported tests); QuickShape, its hold-drag and the Hard perspective line take the stroke's pressure by fraction of length; the Shape tool stays at full pressure. The "zoom with an adjustment open" half needs nothing: onepaint never blocked view shortcuts under the adjustment panel.
- [x] 12. Guides follow canvas size / crop / image size (0.228.2). `GuideLine::reframed`; guide lines are part of the canvas-shape undo step.
- [x] 13. No notch at the start of a closed tapering shape (0.217.1). `Session::stroke_begin_closed` (recorded as `closed` on Begin) for Shape-tool and QuickShape loops; closed Pen subpaths render without taper.
- [x] 14. Hidden animation frames skip playback/export; "Track N" names (0.241.19). `flipbook_frames` skips hidden nodes (tracks keep gaps); `Command::StartTracks` behind "+ Track" on the flipbook bar; `next_track_name`.
- [x] 15. Bloom on highlight layers; undo with an adjustment panel open (0.215.12). Bloom/Light Rays combine spills glow into transparent pixels (CPU and `spatial.wgsl`); the filter session keeps its own params undo (a run of edits to the same keys is one step), Undo with none left closes the panel and undoes the document, Redo steps only the panel, `can_undo`/`can_redo` follow it; selecting another layer moves the preview (divergence 77).
- [x] 16. Scrollbars usable below fit (0.241.20). `axis_bar` shows a bar whenever the range passes the view; a held bar already stayed mounted.
- [x] 17. Pinned panels, settings search, Move tap threshold, hover ring at pen pressure (0.241.12). `Layout.pinned` (pin in every panel title; no drag, dock, undock or resize; a floating group stays while any member is pinned); Settings search over rows and shortcuts, "No setting matches", Esc clears then closes; Move body drags past 3 px (mouse) / 6 px (pen); `brush::dab_diameter_at` sizes a hovering pen's ring at the last stroke's median pressure, a ring wider than the view becomes the crosshair; Hue/Saturation `hsMixLight` (Photoshop Lightness on new layers and PSD imports, legacy math kept, "Use new Brightness"; CPU and GPU).
- [x] 18. Interface size; recent canvas sizes; two-column New drawing (0.228.4, 0.215.14). Settings ▸ Interface size 75–200 % (egui zoom factor, applied on release); `recent_sizes` (six, newest first, preset names, ✕ forgets) and the dialog opens on the last size; New canvas in two columns past 760 pt (divergence 79).
- [x] 19. Navigator and Undo History dockers; Pro workspace; typed transform values (0.216–0.217).
  Named undo steps (`History::label_top`, labels from the Command in
  `Session::execute`, happypaint's names), `Session::go_to_history_step`,
  `navigator_job`; app `workspace.rs` (Paint/Pro, per-workspace layouts,
  1024 px fallback, View menu and status chip), `history_ui.rs`,
  `navigator_ui.rs`; `ui_kit::eval_expr` in every `inline_number`;
  `RefPoint` in `transform_numeric`. Divergences 80–82.
- [~] 20. Copy diagnostic report; render-compat golden test (0.241.13).
  Done: Help ▸ Copy diagnostic report (`apps/onepaint/src/diagnostics.rs`:
  version, OS, window, GPU adapter and max texture, health log of GPU loss,
  failed saves and auto-saves, memory warnings and panics; 40 entries in
  `health.json`; no drawing names, save paths redacted, nothing sent).
  Render-compat: `crates/engine/tests/render_compat.rs` opens happypaint's
  own fixtures and holds onepaint to its tolerance; 9 of 10 pass. Open: the
  impasto relief lighting (0.67 % of values off by more than 3; test
  ignored) and the book fixture.
- [x] 21. Saving never stalls frames (0.241.30/31). Checked: happypaint's
  stall was a GPU readback during autosave. onepaint's pixels live on the
  CPU; autosave clones the document (shared copy-on-write tiles) and
  encodes on a thread, and File ▸ Save composites and encodes on a worker
  (`saving.rs`). Left on the UI thread: a Save of a drawing with spatial
  adjustment layers or smart filters renders them before handing off
  (`Session::prepare_save` → `flatten_doc`).

## C. Vector subsystem (spec: `docs/specs/66-vectors.md`)

Progress: V1 (fidelity) done. Every happypaint vector key reads and
writes back (`PathSpec` complete, unknown keys kept); `crates/vector`
holds the group tree, gradients and a tiny-skia renderer drawn per tile in
parallel (bit-identical to a whole render). happypaint's own vector layer
redraws within render-compat tolerance. The group tree follows every
edit (one undo step with the shapes); clip groups clip brush strokes too.

- [x] 22. Vector layers, Select Shape, edit points, copy/paste shapes.
- [~] 23. Shape gradients; Pathfinder, Shape Builder, Offset Path, Outline Stroke, Align. (Done but for the Colour panel's "Shape gradient" stop editor.)
- [ ] 24. Groups, isolation, clipping masks, compound paths; Layers-panel shape rows.
- [ ] 25. Smart guides; symbols; artboards.
- [ ] 26. SVG import/export; vector PDF.
- [ ] 27. Type on a path; Create Outlines.
- [ ] 28. Sharp zoom (screen-resolution vectors/text/styles when zoomed in).
- [ ] 29. Licence gating for vector tools and the free layer limit.

## Not ported

- happypaint's partial-frame / tile-packing / readback work (0.215.1–0.215.13,
  0.241.32): onepaint was built tiled and GPU-resident from the start.
- Web-only fixes: route-chunk reload, WebGL context release, iPad notices.
