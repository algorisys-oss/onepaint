# Handoff

NOW (2026-12-30): v0.1.15 is published; packages, site and update feed say
0.1.15. Next, if the user says "continue": art, scatter and pattern brushes
(happypaint v0.265.0).
Done on `dev`, not released (2026-12-30; user: "continue"): art, scatter and
pattern brushes (happypaint v0.265.0): `stroke::art_brush`,
`stroke::art_presets`, `PathStroke::art`, `VectorStyle::art`,
`Command::SetArtBrushes`, `vart.rs`, `ONEPAINT_VECTOR=art` scene, divergences
143-145. `ui_kit` dropdown lists now use the window's height (they stopped at
400 px). 2,057 tests, clippy, fmt and format-compat pass; seen in both themes,
not tried by hand with mouse, pen or touch. Next: v0.1.16 when the user says
"ship it"; then pattern fills (happypaint v0.266.0).
Released in v0.1.15 (2026-12-30; user: "ship it"): vector symmetry
(happypaint v0.264.0): `engine::shape_symmetry` (`DrawPath`, `with_symmetry`),
`blob_brush::add_blobs`, `vsymmetry.rs`, `ONEPAINT_VECTOR=symmetry` scene. A
brush stroke's copies preview as plain lines while dragging (24 brushed copies
took about 40 times one shape per frame); not timed in a release build. 2,039
tests, clippy, fmt and format-compat pass; seen in both themes, not tried by
hand.
If a macOS job gets no GitHub runner: `gh run rerun ID --failed`.
Released in v0.1.14 (2026-12-30; user: "ship it"): Puppet Warp and Repeat.
Repeat (happypaint v0.264.0): `vector::repeat` (goldens from happypaint),
settled after blends in `path_ops::write_settled`, `repeatOp` replay,
`vrepeat.rs`, menu, palette, `ONEPAINT_VECTOR=repeat` scene. Also fixed: a
blend made after expanding and ungrouping another took over its ids
(`edit::fresh_group_id`), and Pathfinder on a whole blend or repeat (v0.1.13:
Divide on a blend left 19 shapes, not 9; `repeat::replace_shapes`). 2,034
tests, clippy, fmt and format-compat pass; seen in both themes, not tried by
hand.
Also in v0.1.14 (2026-12-30; user: "continue"): Puppet Warp
(happypaint v0.263.0): `stroke::puppet` (goldens from happypaint),
`vpuppet.rs`, menu, palette, Appearance, `ONEPAINT_VECTOR=puppet` scene. 2,014
tests, clippy, fmt and format-compat pass; seen in both themes, not tried by
hand. Not started: art,
scatter and pattern brushes, pattern fills, happypaint 0.268-0.271.
Bug found in happypaint (not changed there): `puppet.ts` `unwarp` runs away
once a shape is bent by 60° or more (divergence 137).
Released in v0.1.13 (2026-12-29; user: "ship it"): Blend (happypaint v0.262.0 +
the blend parts of v0.263.1 and v0.264.0): `vector::blend` (goldens from
happypaint), settled in `path_ops::write_settled` and `Session::seal_history`,
`blendOp` replay, `vblend.rs`. Also fixed: merging layers renames connector
ends and labels; vector commands in recordings are no longer reported as
skipped. 2,002 tests, clippy, fmt and format-compat pass. Not tried by hand.
With the desktop locked, screenshots need a virtual display: unset
WAYLAND_DISPLAY and run under `xvfb-run -a -s "-screen 0 1440x900x24"`.
Open: v0.1.8 to v0.1.10 were checked in test programs, not tried in the real
window, and the bench gate was not run; nobody has listened to the drawing
sounds; dragging a layer's opacity on 8192 x 100 layers took 30-32 ms a frame
in v0.1.7, over the 16.7 ms target.

Released in v0.1.10 (2026-12-29; user: "fix it", then "ship it"): effects this build can't draw
(`envelope` = Distort, `puppet`, `repeat`, or newer) are kept as
`ShapeEffect::Other`, and they and pattern fills move with their shape
(`effects::carry_map`, `carry_other`). Before, the first edit to a vector
layer (or a stroke brush frozen on opening) dropped them from every shape on
it; a plain open and save did not. Tests: `stroke/tests/effects.rs`,
`engine/tests/paths.rs`, the Appearance panel test. Not tried
with a real file saved by happypaint v0.261 or later.

Fixes from the review of happypaint v0.267.2 (2026-12-29; user: "yes" to
fixing all four, meant for v0.1.11, before Distort). Done, all gates
green (1,967 tests); in v0.1.11:
`vector::duplicate_tree` + `vselect::{copies_of, add_copies}` (1),
`engine::panel_target` + `Canvas::follow_panel` + the setting (2),
`crates/sound` (3), `bezier::affine` (4). Divergence 132. What was found:
1. Duplicating or pasting shapes puts the copies in the source's group
   (`vselect::add_and_select` passes no tree, `reconcile_tree` puts them beside
   their neighbour). Copying a clip group whole makes the copy's mask clip
   both, and the original vanishes. Port `duplicate-tree.ts` + tests (v0.264.0).
2. A stroke in another manga panel is clipped away whole but is an undo step.
   Port `panel-target.ts` + tests and its setting (v0.267.2).
3. Drawing sounds lag: half loud / quiet after a stop, ms (synthetic bank):
   pencil 39/124, charcoal 28/100, ink 24/93, marker 43/154. v0.267.0: HOLD
   0.045, speed smoothing by time (tau 15 ms), faster fades, pencil slices
   already overlapping at the start.
4. v0.268.0 (not released): `fill.field` (freeform, mesh) has a `transform`
   that `bezier::affine` must carry, as it does a pattern's.
Not needed: v0.260.1 and v0.263.1 (`affine` clones the whole shape), Esc keeps
text (it does), the iPad fixes (v0.267.0, v0.267.1).

Proposed next (2026-12-29; offered, not started):
1. Port happypaint v0.260.1 -> v0.267.0: Blend, Puppet Warp, Repeat
   and vector symmetry, art/scatter/pattern brushes, pattern fills, text in
   Properties and sound timing. Its `release-notes/*.md` give the formats.
2. Speed: large and wet brushes, big-layer opacity drags, the first save.

Save time (2026-12-29; user: "ok, continue", after saving was offered as the
next step, then "yes ship it"): released in v0.1.9. Spec 05, "Saving again". 50-layer drawing,
load 7-11: first save 7.5 s, after a stroke 1.6 s, nothing changed 0.4 s.
Before, every save redid the page's flatten (5-10 s) and its PNG (7-12 s).
A first save still composites the page on the CPU (3 s; layer styles are half)
and encodes every tile; reusing the opened file's chunks would skip the latter.
`zlib-rs` was tried: larger files than miniz at the same speed, not kept.

50-layer performance test (2026-12-28; user: "create a test drawing with 50
layers ... see how the app is performing", "save the file for me"). Tool:
`crates/gpu/examples/artwork` (`make`, `measure`, `why`). Drawing
and PNG: `~/Pictures/onepaint-test/harbour-50-layers.*` (4096 x 3072, six
Pass Through groups). Iris Xe, load average 8-14, so compare rows, not
absolute times. Found, then fixed (user, 2026-12-28: "yes fix it", then
"ship it": released in v0.1.8):
1. A styled layer in a Pass Through group sent the whole page to the CPU.
   Now styles in Pass Through groups run on the GPU, and a tile out of a
   style's reach ignores it (`Planner::styled_here`, `styles::reads_backdrop`).
2. Styles turned the split cache off. Cached segments may now hold filtered
   tiles (`gpu::compose::plan_spatial` runs stages by filter depth), Pass
   Through groups at 100% split at the layer inside (spec 38), and distance
   fields are kept (`gpu::styles`, 64 MB; spec 56).
3. Every tree edit redrew the page. `engine::damage` works out the tiles for
   property edits, insert, delete, duplicate, move and tree undo/redo; panels,
   transforms and animation still redraw all.
As saved, whole page: 192 -> 0 CPU tiles; big-layer opacity drag 330-510 ->
about 160-230 ms; a small layer's 10 ms; 24 px brush 180-205 -> 24 ms.
Still over 16.7 ms: big-layer drags (75-130 ms even without styles: tiles
under the two adjustment layers run unsplit), large or wet brushes, and a
save (18 s). A style that blends still replans and redraws everything under it
on its own tiles (`Styled::under` could use the split too, but a fill pass
can't read the cache it writes). GPU memory is 2 GB with styles, 1.4 without.
New tests: `engine/tests/damage.rs`, and styled ones in `compose/tests/
{styles,split}.rs` and `gpu/tests/compose.rs`.

Last updated 2026-12-27. Read this first when picking the work back up.

Current run (2026-12-26; user: "check happypaint for latest changes", then
"continue, your pick"): porting happypaint v0.253.11 → v0.258.3 from
`docs/parity-delta-2026-12-26.md`, in its order. Drawing sounds (section D)
are left out.
- Done: A1-A10, B1 (spectral pigment, model 2), C3-C5. The user asked to
  ship them (2026-12-26): committed with all gates green and released as
  v0.1.4 (published, all three platforms; v0.1.3 never was, no macOS runner).
- B1 in short: `Document::pigment_model()` (`extra.pigmentModel`, absent =
  classic) → `BlendMode::for_pigment` for glazes, `Smudge::set_pigment_model`,
  `FluidSim.pigment`, `path_ops::Mix` for shapes; `Command::SetPigmentModel`.
- User then: "keep porting and then ship it" (as v0.1.5). Written after
  v0.1.4: C1 Lasso Fill / Erase, C2 Close gaps, Tone fill
  (`Command::ToneFill`), B2 arrowheads (`stroke::arrowheads`), B3 connectors
  (`stroke::connector`, `vector::{connectors, elbow, connector_jumps}`,
  settled in `engine::path_ops`, UI in `connector_ui.rs`), C6 dip ink
  (`brush::dip_ink`, `dip_ink_ui.rs`), C7 brush tiles (v0.258.4,
  `brush_library::Stage`). `ONEPAINT_VECTOR=connect` shows connectors.
- v0.1.5 is published (2026-12-26, all three platforms, signed update feed).
- Drawing sounds (2026-12-27; user: "ok, keep going"), the last item of the
  delta: done, released in v0.1.6. `crates/sound` (pure synth),
  `apps/onepaint/src/{sound_ui,pencil_rasp}.rs`, `cpal` + `symphonia` behind
  the app's `sound` feature. Linux needs `libasound2-dev` for it (not
  installed here); `build.yml` installs it and turns the feature on for all
  three systems. It built on all three for v0.1.6. Nobody has listened to the sounds yet.
- Settings no longer stretches over the window (long shortcut names wrap).
- Browser build (user asked if it is possible; not started, wait for the
  user). Type-checked for wasm32 in a throwaway copy, 2026-12-27: `engine`,
  `gpu` and `ui_kit` compile once `uuid` has its `js` feature and
  `formats/video.rs` (openh264, C++) is stubbed. It was not run. The app
  itself stops on `arboard` and `getrandom` first; its files, dialogs,
  threads and network code are desktop-only too.
- User, 2026-12-27: happypaint will be sunset in favour of onepaint, which
  may take its name later. No action now.
- First launch hung for over five minutes on Intel (2026-12-27; in v0.1.4 and
  v0.1.5 too): the spectral pigment code was inlined dozens of times into
  `compose.wgsl`, and the driver compiles that before the window opens. Now
  each op loads and blends in one place (guard test
  `the_shader_blends_in_one_place`) and the pigment pipeline is built when
  first used. Time a cold start with a fresh `XDG_CACHE_HOME`; never leave it
  to the warm driver cache.
- Website (user, 2026-12-27: "also when shipping create a gh pages as well"):
  `site/`, `scripts/site.py`, `.github/workflows/pages.yml`, AGENTS.md "Ship
  it" step 4. Screenshots taken with `ONEPAINT_IMPASTO=1` and
  `ONEPAINT_PANELS=1`; both pages looked at in light, dark and phone width.
  Pages is on; it redeploys after each release build.
- User, 2026-12-27: "yes, port both updates and then ship it". Porting
  happypaint v0.258.5 and v0.259.0 (`docs/parity-delta-2026-12-27.md`):
  done (`tool_dock.rs`, `tool_flyout.rs`, `vector_taskbar.rs`, `toolbar.rs`,
  the Curvature pen, docs). All gates green 2026-12-27; new toolbar, flyouts
  and vector dock looked at in both themes. v0.1.6 is
  published (all three platforms, sounds included but still not judged by
  ear) and the site is live: https://algorisys-oss.github.io/onepaint/.
- User, 2026-12-27: "Lets fix that gap" (happypaint has an AppImage and
  installers): in progress on `dev`, then ship as v0.1.7. Plan: AppImage,
  `.deb`, `.rpm`; NSIS `.exe` (per user, no `.msi`); universal `.dmg`; app
  icons, menu entry, `.happypaint` association. `update.rs` finds how the
  copy was installed (`Install`) and asks the feed for that package. The three
  old feed keys and archives must stay, or v0.1.1-v0.1.6 stop updating.
  Written, app tests green. Real updates of the `.deb` and the AppImage were
  run in a container (stand-in `pkexec`, throwaway key), and a dismissed
  password prompt. Next: the trial build on `dev` (`gh workflow run build.yml
  --ref dev`), then ship as v0.1.7.
  Files: `packaging/{linux,windows,macos,icons}`, `scripts/icons.py`,
  `build.yml`, `scripts/update_feed.py`, site, README, manual. Test with a
  `workflow_dispatch` run on `dev` before tagging.
- User, 2026-12-27: "Also once done check if our file format is compatible
  with happypaint, also the app is performance, no unnecessary renderings
  etc.". Files: `scripts/format-compat/run.sh`, all 20 pass (18 of
  happypaint's own from every generation, 2 made with every field).
  Drawing: guard tests `an_idle_window_draws_no_frames`,
  `hovering_does_not_composite_the_drawing_again`; the selection outline now
  rests while another window has the keyboard. These go into v0.1.7.
- Trial build 52094728100 (2026-12-27): passed on macOS, Windows and five Linux
  distributions. It built the packaging commit; the format check and redraw
  commit after it touches no packaging.
- Benches 2026-12-27, busy machine, 8192² × 100 layers: pan and rotate 2 ms;
  dragging a layer's opacity 30-32 ms a frame, over the 16.7 ms target.
- User, 2026-12-27: "happypaint v0.260.0 is released, port it and ship". The
  hold on v0.1.7 is over. Scope: happypaint v0.259.1, v0.259.2, v0.260.0
  (bdb2f2d9..2ca4b405); list and progress in
  `docs/parity-delta-2026-12-27.md`. Then gates, and ship v0.1.7 (packages,
  format check and redraw work included).
- Presets and tips come from `scripts/export-brushes`; Pencil Tooth is
  generated in Rust, so don't copy its PNG.
- `THIRD_PARTY_NOTICES.md` (spectral.js, photocraft) ships in every archive.

Previous run (2026-12-23, part 2; user: "complete section B and D,
commit/push"): working through `docs/parity-delta-2026-12-23.md`.
Section A was committed earlier (c748ec5..76e1e9a). B1 (Transform Again,
Select Same), B2 (Outline view), B3 (Centre-line trace) and B4 (Blob
Brush, Pencil pressure) done and committed. D1 (stall log) and D2 (merged log
lines) done. Gates green (fmt, clippy, vector/stroke/ui-kit/engine/app
tests); pushed to origin/dev. Sections A, B and D of the delta are done;
nothing from it is left.
Release v0.1.3 (2026-12-23): tag and "Release v0.1.3" commit pushed on
main; Linux and Windows built, but GitHub had no macOS runner (cancelled
twice: "job was not acquired by Runner"), so no GitHub Release yet. To
finish: `gh run rerun 51359317488 --failed`, watch it; the release job
publishes on its own once macOS passes. Run the app tests with with_step_dt where a
double-click matters; keep test shapes big (small ones put the press on
a scale handle).

Current run (2026-12-19, unattended, happypaint v0.241.36 → v0.252.7): the
list is in `docs/parity-delta-2026-12-19.md`. Done and committed (not
pushed):
- 936c7a3: sections A–C (stamp cap 65536, locked border layer, borders
  rebuilt on panel delete, undo budget by RAM, `PathAnchor.radius` kept), D1
  live corners (`stroke::corners`), D2 Appearance (`stroke::appearance`).
- 4c466b0: D3 width profiles (`stroke::width_profile`, `vector::widths`), D4
  live effects (`stroke::effects` roughen, `vector::shadow`), and
  render_tiles baking the outline once per render.
Files from happypaint v0.252 now open, render, export and re-save with every
new vector field. Released as v0.1.2 on 2026-12-20.
2026-12-20 (user: "continue"): D5 done (Star, Simplify, Round Corners,
Join; see the delta file; 45f7f85) and D6 (Cut mode, points; see the
delta file; aefd00e), D7 (Pencil; d945889), D8 (global swatches; c3db45a)
D9 (Recolour Artwork; 638a87f), D10 (Width tool, plus the Alt
eyedropper no longer eats Select Shape's Alt presses; 388d382) and D11
(Image Trace; dabdeaf), D12 (the Appearance / Effects panel; b0a6bd1)
and D13 (units and Transform Each). Section D is done. Next: review
happypaint past v0.252.7 (Transform Again is v0.252.11). Remaining: none
in section D (the editing tools and their UI:
Star/Simplify/Round Corners/Join, Cut mode, Pencil, swatches, Recolour, the
Width tool, Image Trace, the Appearance/Effects panels, units and Transform
Each). The engine helpers already exist for Round Corners
(`corners::round_spec_corners`, `set_corner_radius`), widths
(`widths::set_width_point` …) and Appearance (`with_appearance`,
`expand_appearance`). happypaint v0.252.8 (layer limit only on small
devices) was uncommitted there on 2026-12-19; review it when it lands.

Current run (2026-12-12, happypaint v0.215.0 → v0.241.32): the list is in
`docs/parity-delta-2026-12-12.md`. The user asked for the file-format items
(section A) first, then the rest in order. Tick items there as they land.
Done and committed: items 1–21 of section B (item 20's impasto gap and
book fixture open). Section C (vectors) has its spec,
`docs/specs/66-vectors.md`. V1 under way: PathSpec complete, `crates/vector`
(tree, gradient, tiny-skia renderer per tile), engine `render_paths` uses it.
paths + vectorTree change together (reconcile_tree, one undo step); clip
groups clip brush strokes. V1 done. V2 mostly done: Tool::SelectShape
(apps/onepaint/src/vselect.rs), CreateVectorLayer / SetPathObjects, the
vector style (settings.vector_style), Shape tool on vector layers.
ONEPAINT_VECTOR=1|nodes is the visual check (run with WAYLAND_DISPLAY= so
it goes through XWayland; under Wayland the hidden window never paints).
V2 done (paint tools refuse vector layers with a notice; drag labels).
V3 done: crates/vector {pathfinder,
offset, refit}.rs (i_overlay booleans and stroker), gradient aim/fill-kind
helpers; app vops.rs (Fill picker, Aim, Pathfinder and Path menus, Shape
Builder with Shift+M taken before the keymap's Add Marker, Offset Path
dialog via ask.rs, Outline Stroke); Align panel aligns picked shapes
(engine align::*_boxes). ONEPAINT_VECTOR=aim|build are the visual checks.
Shape gradient stops: Colours… opens the Gradient options popover, whose
gradient_ui::tool_panel edits the picked shape first.
V4 done: crates/vector/compound.rs; app vops.rs (scoped group/ungroup,
clipping masks, compound paths; keymap Vectors category ctrl+7/8),
vselect.rs Isolation (double-click a grouped shape, frame + tab in the
overlay, Esc or a click outside leaves), vector_rows.rs (Layers shape
rows; chevron on a vector layer). ONEPAINT_VECTOR=isolate is the visual
check. UI tests that double-click need with_step_dt(1/60) and a pause
after earlier clicks (egui counts a triple click within 0.6 s).
V5 smart guides done: crates/vector/snap.rs (smart-snap.ts port),
app vsnap.rs (targets built on a drag's first move; Ctrl/⌘ off for a
drag; settings.smart_guides, View ▸ Smart guides, Ctrl+U; Tokens
smart_guide colour). Symbols done: crates/vector/symbols.rs, PathSpec.symbol
typed (SymbolLink), engine doc_key_ops.rs (Change::DocKey,
SetSymbolLibrary, symbol_library, vector_layers), app symbols_ui.rs
(Path ▾ items, Symbols panel = PanelId::Symbols; a copy edited in
isolation redefines on leave via VectorState.pending_redefine).
Artboards done: crates/doc/artboards.rs (artboards.ts port), engine
SetArtboards / artboards() / export_artboards (doc_key_ops.rs; DocShape
carries them through canvas resize and image scale), Tool::Artboard,
app artboard_tool.rs (tool, overlay, bar, export). ONEPAINT_VECTOR=artboards
is the visual check. V5 committed (991abc9). V6 SVG done: crates/vector svg_export.rs and
svg_import.rs (roxmltree), engine svg_ops.rs (export_svg,
export_svg_artboards, Command::ImportVectorLayer), app svg_ui.rs (File >
Import SVG, Export dialog SVG, artboards as SVG). happypaint read-through
notes for V6 (PDF too) are summarised in spec 66. PDF done: formats
pdf.rs (vector + flattened writers), engine pdf_ops.rs (export_pdf,
export_pdf_artboards, export_pdf_artboards_flat), app vector_io.rs (was
svg_ui.rs). V7 done: crates/text on_path.rs (text-on-path.ts port) and
outline.rs (glyph outlines → PathSpec; path text renders from them),
TextSpec.on_path; engine text_path_ops.rs (Command::CreateOutlines,
sync_linked_texts in every path edit's tree_edit, moving a linked text
carries its shape); app text_shapes.rs (Path ▾ Type on Path, Layer ▸
Create outlines / Ctrl+Shift+O, the editor's Path rows).
ONEPAINT_VECTOR=textpath is the visual check. V6+V7 committed (cb29994).
V8 done: engine sharp.rs (Session::sharp_job → SharpJob::run → Stage,
eligibility, backdrop + enlarged stack), app sharp_view.rs (settle, worker,
revision), gpu set_sharp + canvas.wgsl binding 5. Visual check:
ONEPAINT_VECTOR=sharp ONEPAINT_SHOT_AT=4 (new: delayed screenshot).
Item 29 done: spec 67 (licence features table, engine layer_limit.rs,
app gating.rs). Parity delta 2026-12-12 is complete.
Committed 23fe2b1. Then happypaint v0.241.33–34 (docs/parity-delta-2026-12-13.md):
relief rounding, pre-0.47 files as 8-bit, v3 `text` lifted to `texts`, the
R10 format corpus as an engine test. Path-text handles done
(text outline.rs path_handles / drag_path_handle, canvas Drag::PathTextHandle);
the Text editor popover now uses window coords and sits beside the text
(text_ui::place_beside). Committed ad9688b. Sharp zoom now takes
layer styles (px sizes scaled; the stage padded by their reach, then
cropped) and paper (sharp::shade_paper at document positions); test
styles_and_paper_are_staged_at_scale; debug ONEPAINT_SHARP_STYLED=1 with
the `sharp` scene. Artboard export at 1×/2×/3×
(Boards.export_scale, scale picker beside Export, @2x names, DPI × k).
The three divergences from the 2026-12-13 plan are done. The gradient fix was
happypaint v0.241.35 (pen undo, fee35de7): reviewed, not a problem in
onepaint; regression test added. happypaint reviewed up to 92055162 (v0.241.36: web-only).
The user mentioned a happypaint gradient fix that wasn't pushed yet (as of
2026-12-13): port it when it lands.

Latest (2026-11-30, happypaint v0.212.0 → v0.215.0, see
`docs/parity-delta-2026-11-30.md`): licence activation (`crates/licence`,
`apps/onepaint/src/{net,licence_ui}.rs`, Help ▸ Licence…, product
"onepaint" by the user's choice) and self-update (`update.rs`,
`update_ui.rs`, signed `latest.json` written by the release job). The
selection-ants speed-up needed nothing (onepaint already skips clean tiles).
A failed auto-save now shows a toast once. Committed in three parts and
pushed to dev. The update signing key is made and its
secret set (backup in `~/.config/onepaint-release/`); the next release
carries the first feed. Open: the user is adding product "onepaint" with
`OP-` keys to the licence server; Windows/macOS install untested.

Latest (2026-11-27, after the v0.212.0 port): save hardening and speed.
Every user-file write goes through `formats::write_atomic` (temp file,
fsync, rename). Save runs in the background (`apps/onepaint/src/saving.rs`,
`Session::prepare_save` → `SaveJob::run`) and reuses a per-session chunk
cache; tiles encode in parallel; the overflow check no longer scans every
pixel. Bench `crates/formats/benches/file_io.rs` (2 threads, 2048², 4
layers): full write 1.34 s → 0.62 s, one-tile save 217 → 47 ms, read
unchanged at ~0.32 s. Save book runs in the background the same way.

Releases: `.github/workflows/build.yml` builds Linux x86_64, Windows x86_64
and a universal macOS app on a `v*` tag (publishing a GitHub Release) or by
hand from the Actions tab. `scripts/release.sh` tags and pushes; run it only
when the user asks (see README "Release"), or when they say "ship it" (see
AGENTS.md). v0.1.0 was released on 2026-11-29 from main at 301bdf0; all three
jobs (Linux, Windows, macOS) passed on the first run.

Then `docs/parity-delta-2026-11-27.md` (happypaint v0.209.0 → v0.212.0, the
2026-11-27 run: all ten items done and committed; still wants a try with a
real tablet for the pen pressure calibration and the post-snap QuickShape
drag), `docs/parity-delta-2026-11-12.md` (happypaint v0.204.17 → v0.209.0:
items 12–15 (v0.209.0: feather everywhere as a Gaussian, anti-aliased
selections, typed transform numbers) done; items 1–11 done and committed — float tiles v10, tiled relief v11, file
budgets, per-tile damage, dip limits, hidden groups, autosave modes with a
tile chunk cache, RAM-based memory estimates, Recent brushes and folds, pinned
Brushes header, stored size; multi-layer and group Move and the picked-layers bar with scattered
merge done 2026-11-13: the delta list is complete),
`docs/parity-delta-2026-11-05.md` (happypaint v0.204.7 → v0.204.17:
all done, the low-priority ones too; dip recovery still wants a real-tablet try), `docs/parity-delta-2026-10-18.md` (the v0.204.7 run's list and
decisions), `todo.md` and `AGENTS.md`. **Keep this file current after every
step**, so a dropped session can resume from it.

## State (2026-10-19, morning) — read this first
Rules: commit **and push** per milestone (the user authorized pushing);
test with `RAYON_NUM_THREADS=2 cargo test -p X -j 2 -- --test-threads=2`,
one crate at a time (the user saw 10 GB / all cores otherwise); build with
`cargo -j 2`; run `cargo clean` when free disk drops under 8 GB.

Overnight (2026-10-18 → 19), all pushed, newest last:
- Spec 52 3b: stacked spatial layers on the GPU (up to three; planning
  grows ninefold per layer). Found on the way: every pass of a submit had
  shared one params/jobs/ops buffer set, so fill passes ran the last pass's
  jobs; each pass now has its own.
- Spec 53: whole-canvas filter layers on the GPU. A lone twirl, pinch,
  polar, chromatic aberration, radial, spin, tilt-shift, iris or field blur
  layer runs live (`gpu::whole`, `whole.wgsl`): changed backdrop tiles fill
  the segment cache and are copied into a backdrop image, one pass filters
  it, composites read the result. Up to 4096² (the gallery 2048²).
  Mid-stroke, refilters over ~8 ms of work (radial 4096²: 173 ms; tilt-shift
  2048²: 56 ms) keep the layer's image until the stroke ends, as the CPU
  path does. Fixed on the way: the image rounded the level size up, so
  clamped taps read a half-off-document texel.
- Spec 54: tiles whose sources can't be resident go to the CPU next frame
  (`take_failed`) instead of drawing with layers missing; a lost GPU device
  writes the autosave at once and asks for a restart (eframe can't make a
  new device).
- Spec 55 (2026-10-19, after "continue"): ghost groups out of their pegs
  composite on the GPU, as a spatial source resampling the group's content
  through the peg's inverse (`SpatialSrc::of_peg`, `blur_out` mode 6).
- Black & White (hue weights, tint) and Color Balance (shadows,
  midtones, highlights, Preserve Luminosity) on happypaint v0.201.3's
  formulas: files from happypaint now look the same here. CPU, GPU, PSD
  both ways, data-driven panels (`filters::ui`, with a `Heading`
  control); `ONEPAINT_ADJUST=<kind>` shows a kind's Properties panel.
- Selective Color, Photoshop's (`cmyk-selective-color`, v0.201.5): nine
  ranges × C/M/Y/K, Relative or Absolute, CPU, GPU (code 23), PSD selc,
  a range-picker panel.
- Color Lookup (`color-lookup`, v0.201.6): `.cube`/`.3dl` tables kept
  whole in the params (`filters::lut3d`, happypaint's parser tests),
  trilinear on the CPU and the GPU (code 24, tables up to 65³), a Load
  LUT… panel. PSD `clrL` is still raw-only.
- Spec 56, layer styles: phases 1–2 built: the model (`doc::styles`) and
  the CPU renderer (`compose::styles`, happypaint's `STYLE_SRC` per tile
  over the tile ± twice the reach, exact distance field). Phase 3: styled
  tiles run on the GPU (`gpu::styles`, `styles.wgsl`, `blend.wgsl` shared
  with compose; `layer_styles_match_the_tree_compositor`). Phase 4 in part: `LayerProps::styles`, built-in
  styles, the editor in Properties (`styles_ui.rs`; `ONEPAINT_STYLES=Gold`
  for screenshots), Global Light across the document, Bake, Merge Down
  baking styles; PSD effects both ways (`psd_effects`, `psd_desc`). User presets
  (`style_presets.rs`, `styles.json`) and `.asl` import (`formats::asl`)
  and gradient-overlay stop editing (`ui_kit::gradient_stops`) done:
  spec 56 is complete.
- Spec 57, procedural papers: done. `brush::paper_field` (matches
  happypaint's tiles byte for byte, one texel aside), `paper-<kind>`
  grains in mm through the DPI, mottle and flecks on CPU and GPU (the GPU
  paper texture is RGBA32F), presets with legacy ids, Apply paper colour
  (`FillLayerSolid`), `ONEPAINT_PAPER=khadi` for screenshots. Next: wet
  physics v0.199, then the workspace UI.
- Spec 58, wet physics v0.195.3–v0.199: phase A done (paper absorbs:
  advection acceptance, wet-only water exchange, bloom, ×4 slope; the
  `fluid.halo`; `wetModel` 2 on new drawings), CPU and GPU, mutations
  caught. B done: tip-shaped live dabs (`fluid::WetTip`,
  `wet_dab_rotation`). C done: wash fill (`fluid::wash`, `fluid::walls`,
  `Command::WashFill`, the Fill tool's Wash options; `ONEPAINT_WASH=1`).
  Spec 58 is complete.
- PSD: locks (`lspf`), colour labels (`lclr`) and guides (1032) both ways.
- Workspace items done: brush angle dial ({ / }), canvas scrollbars,
  brush search and the Eraser's All brushes, in-app asks (palette delete,
  save selection name), the gradient editor and presets (spec 59), and
  on-canvas filter handles (spec 60).
- PSD colour modes and depths read (spec 61): Bitmap … Lab, 1–32 bits.
- happypaint recordings replay (spec 62; `RecEvent::Happy`, id map in
  `Session::happy_ids`).
- PSD fill layers live both ways (`formats::psd_fill`: SoCo, GdFl).
- View bench (`gpu/benches/view.rs`): pan and rotate 2–2.5 ms on 8k × 100
  layers; the GPU frame budget now counts program ops (spec 39).
- Mixer patch load (spec 63): `brush::reservoir`, `Command::LoadMixerPatch`
  and `ClearMixerPatch`, Alt-click and "Load from canvas" in the app.
- Light rays on the GPU (spec 53); imported pattern fills on the GPU
  (spec 46). Spatial layers in Pass Through groups now filter what lies
  below the group too, as happypaint, and plan on the GPU (spec 52).
- Workspace (spec 65, agreed 2026-10-20): phase 1 done — the header row
  with the menu bar (`ui_kit::menu_bar`, `menus.rs`), the panel buttons,
  new engine commands for Group/Ungroup/Merge visible/Flatten/Invert
  mask. Phase 2, the options row, done (`options_row.rs`,
  `ui_kit::inline`). Phase 3, the left rail and Layers docked right by
  default, done. Phase 4, the header as the title bar (no system
  decorations unless Settings says so), done but not yet tried on a live
  desktop. Phase 5, narrow windows, done. Phase 6, Help ▸ Manual
  (`assets/manual.md`, `manual.rs`), done: spec 65 complete.
  Screenshots: a Wayland window gets no frames while the session is
  idle or locked, so `ONEPAINT_SCREENSHOT` runs stall at frame 0 then.
- CPU speedups (bit-identical): wand, bucket, feather and grow 2–3×
  (`hot_paths` `regions 4096²`); dab rasteriser 2–4× (row spans, batched
  f16 rows, parallel tiles for big dabs).
- PSD saves in the file's own mode and depth, PSB past 30000 px, layers
  in `Lr16`/`Lr32` read and written (spec 64; `psd_enc.rs`, writer split
  into `psd_write.rs`). Don't share `target/` with a git worktree: it left
  a stale `onepaint-color` rlib once (touch the file to rebuild).
- Next: Help ▸ Manual waits (an
  onepaint manual to write). The menu-bar workspace waits for the owner. Was: the workspace UI catch-up (menu bar, options
  row, left tool rail…; `docs/parity-delta-2026-10-10.md`).
- `scripts/bench-gate/gate.sh save|check`: the perf-budget gate for
  AGENTS.md's 5% rule, on criterion's saved baselines (checked: the 9
  engine hot-path benches came out within 5% of themselves). A baseline
  saved hours earlier drifts with the machine (2026-10-19: +25–50% on
  untouched composites, −28% on the untouched wet step), so save and
  check in one sitting, or A/B the two commits back to back (a worktree
  with its own `CARGO_TARGET_DIR`). Re-saved at `0af5484`. `check` is
  lenient about benches added since the baseline.

Earlier on 2026-10-18 (pushed): the happypaint v0.204.7 parity items, four
more adjustment kinds, live PSD adjustments and byte-for-byte round trips
(spec 51), 8-bit GPU atlases (spec 49), spec 52 phases 1–3a.

Next, unless you redirect:
1. Imported pattern fills are on the GPU (2026-10-19). Sand screentone
   would need a divergence (its `sin` hash), so it waits for your call.
2. Oil paint on the GPU would need a different quadrant rule (divergence),
   so it waits for your call.

Open decisions for the user: workspace layout (happypaint's menu bar /
title-bar header, divergences 41–42), licence (happypaint is PolyForm NC,
onepaint AGPL), vector support scope.

## Earlier session (2026-10-10, evening, unattended)
Items 1–5 from the earlier list; every step pushed as it landed.

- **Spec 40, composite sheets** (`gpu::sheets`): the canvas composite and
  the selection are texture arrays of sheets.
  - A document within the GPU texture limit is one sheet, and nothing
    changes for it.
  - Past the limit, each axis is cut into 256-aligned sheets.
  - The present pass filters across seams by hand.
  - The app now asks for the adapter's own texture limits. egui asks for
    8192, so documents from 8193 to 16384 px had been blank.
  - `ONEPAINT_MAX_SHEET=256` shows sheets on small documents.
- **Spec 41, opening in the background** (`apps/onepaint/src/loading.rs`):
  - `.happypaint`, PSD and images decode on a worker thread, with a
    progress card and Cancel after 150 ms;
  - `formats::Progress` carries the progress and the cancel flag;
  - `.happypaint` tiles decode in parallel: 10.7 s down to 3.6 s for a
    328 MB file;
  - books still open on the UI thread.
- **GPU fallbacks moved off the CPU**, each checked against the CPU oracle,
  with a mutation that the test catches:
  - spec 42: 13 colour adjustment kinds (`filters::gpu` packs them,
    `Op::Adjust`);
  - spec 43: paper shading (`Op::Paper`, the grain as an R32Float
    texture);
  - spec 44: partial panel clips (`Op::Coverage`, cached across frames in
    the session's `PlanCache`);
  - spec 45: impasto relief (the height tiles of the tile and its four edge
    neighbours);
  - spec 46: noise, screentone (not the "sand" shape), solid, gradient
    and built-in pattern fills. With the session's `PlanCache`, each
    adjustment is prepared once per layer and shared by every tile;
  - spec 48: grayscale, print preview and the gamut warning, applied in the
    present pass with the proof LUT as a 3D texture (as happypaint does).
    They no longer force the CPU path or recomposite when toggled.
  - Spec 46 also adds a rule: a tile with an adjustment layer at or above
    the hot layer is not split. The f16 cached image under it, amplified by
    hue near grey, threshold or levels, was visibly off.
- **Spec 47:** the planner skips layers under a fully opaque normal tile,
  exactly, using an opacity flag cached per tile.
- **Segment cache at 384 MiB** (it was 256): a 205-tile drag had been
  refilling 76 segments a frame. On the quiet machine the split drag frame
  went from 54 to 16.5 ms, and to 14.5 ms back to back (spec 38).
- **Still on the CPU:** imported pattern images, sand screentone, spatial
  adjustment layers and ghost pegs (`todo.md` §2.1). The last two need a
  multi-pass design: a padded backdrop pass, and intermediate images
  resampled through the peg transform.
- **A review of the evening's commits** found four bugs, all fixed with
  tests where possible:
  - warm-up filled relief segments with a 1 × 1 document size;
  - a background load could land on a document opened after it started;
  - the proof LUT and paper grain textures were cached by an address
    that could be reused.
- **8-bit documents (the user chose A, then B):**
  - spec 49 stores them as 8-bit tiles, half the CPU memory;
  - spec 50 makes them composite in gamma space like happypaint, with
    `color::Space` at every boundary;
  - the New Canvas dialog offers 8-bit, 16-bit float (the default) and
    32-bit float;
  - `ONEPAINT_NEW=WxH@8` starts an 8-bit page.
- **Debug hooks:** `ONEPAINT_NEW=WxH` (a blank document of that size;
  16384 × 12000 checked, one sheet and 4 × 3) and
  `ONEPAINT_VIEW=gray|proof|warn`.
- **View bench** (`crates/gpu/benches/view.rs`, 8192² × 100 layers, 1920 × 1080):
  - a pan or rotate re-presents the resident composite in 2.0–2.5 ms;
  - zooming in from fit composites the 63 visible level-0 tiles in 63 ms,
    the frame budget now counts program ops (spec 39), so they refine over
    about seven frames.
- **Item 1, quiet measurements** (specs 38 and 39 have them):
  - the split drag frame was 54 ms against 144 ms unsplit. That exposed a
    segment-cache thrash; with the cache at 384 MiB it is **16.5 ms**,
    under the 60 fps budget even at the low clock;
  - level 3 was 6.2 ms;
  - the iGPU sat at 500–650 MHz, because the governor doesn't raise the
    clock while the bench waits after every frame. So they are relative,
    and the earlier 19.7 ms was taken at a higher clock. Absolute numbers
    need the clock pinned (root) or a bench that keeps the GPU busy.
- **Item 3, 8-bit storage:** waiting for your decision (below).

## Next up (suggested order)
1. **8-bit atlases on the GPU**, so 8-bit documents also halve VRAM.
2. **Spatial adjustment layers on the GPU** (a padded backdrop pass), then
   ghost pegs.
3. **The rest of the photocraft list** (`todo.md` §2.1):
   - working-set checks before a full refresh;
   - bounded submits and device-loss handling;
   - a perf-budget gate;
   - skipping layers under opaque tiles.
4. **Vector support** (`todo.md` §3.1): discuss its scope first, then write
   a spec.

## Open decisions for the user
- The GPU memory budget on integrated GPUs: 1 GiB of source tiles plus
  **384 MiB** of segment cache (raised from 256 MiB tonight), both counted
  with mips. 256 MiB thrashed on a 205-tile drag; 384 MiB took the split
  drag frame from 54 ms to 16.5 ms (spec 38).
- Whether to drop the CPU tile copy once tiles are resident on the GPU.
- Vector support: its scope, and when it comes relative to the rest.

## Gotchas
- The disk is about 96% full (19 GB free after a `cargo clean` on
  2026-10-18; a full build takes ~17 GB). Run `cargo clean` if
  free space drops below 8 GB. RAM is tight: build with `-j 2`.
- GPU tests and benches skip silently when no adapter is present. Check
  for the "skipping" line before trusting a green run.
- **GPU timings are noisy here.** Browsers share the iGPU and its clock
  drops. Compare variants in the same run (the bench trace alternates
  them) and quote medians.
- `PIGMENT_WGSL` (in `gpu::wet`) is shared by the wet and compose shaders.
- **Debug scenes** (`apps/onepaint/src/debug.rs`): `ONEPAINT_DOCK=1|float`
  (docked or floating panels), `ONEPAINT_PANELS=1` (a manga page), plus the
  older hooks. `ONEPAINT_CPU_COMPOSE=1` forces the CPU compositor, which is
  useful for diffing screenshots.
- **A locked screen stalls the app on Wayland:** it gets no frames, so
  screenshot runs hang. Run them with `env -u WAYLAND_DISPLAY` (X11).
- Commit messages carry no AI attribution.
