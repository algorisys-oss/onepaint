# Parity delta: happypaint v0.241.32 → v0.241.36

Checked against onepaint on 2026-12-13.

- [x] **v0.241.33: files from before the depth selector open as 8-bit.**
  A file whose `doc` names no `depth` and whose `app` is a version below
  0.47.0 opens as 8-bit (`formats::depth_before_selector`); later ones and
  `dev` keep the default.
- [x] **v0.241.33: the format corpus (R10).** One drawing per container
  generation 1–12, the current one and two books, with what each version
  wrote and how it looked, are in
  `crates/engine/tests/fixtures/format-corpus` (`tests/format_corpus.rs`).
  This found that format-v3 text layers (a single `text` object, before
  happypaint 0.64) opened as paint layers; they now read as text, as
  happypaint lifts `text` into `texts`. The book render-compat fixture is in
  `render_compat.rs` too.
- [x] **v0.241.33: New book and opening a book after a drawing.** Does not
  apply: onepaint opens a book's pages as tabs, with no router in between.
- [x] **v0.241.34: relief survives reopen-and-save.** Heights pack rounded
  to nearest (`formats::pack_height`); every half-float in range round-trips
  (`tests/relief_depth.rs`, and `relief_survives_reopen_and_save` on the
  impasto fixture). File ▸ Save already wrote relief as tiles.
- [x] **v0.241.35: one pen stroke is one undo step.** happypaint's
  router began a stroke on Chromium's tip-down move and began another on
  the late pointerdown (two undo steps; for the Gradient, a full-canvas
  fill). onepaint has no move-begins-a-stroke path: the Wayland tablet
  backend sends one press per contact, and a second press mid-stroke (a
  platform that also emulates a mouse press) continues the stroke.
  `a_doubled_press_is_one_stroke_and_one_undo_step` checks Brush, Eraser
  and Gradient. No code change needed.
- [x] **v0.241.36: a failed route load reloads at the destination.** Does
  not apply: it is the web app's lazy-loaded route chunks; onepaint is one
  native binary with no router.
