# Format corpus (review R10)

Real `.happypaint` files from every container generation, written by the
app releases themselves, so the current reader is tested against what
users' files actually contain, not against files it wrote itself.

| File | Written by | Generation | What it holds |
|---|---|---|---|
| gen01 – gen12 | the last release of each generation (`make-corpus.sh` lists the commits) | 1 – 12 | 320 × 240; three paint layers (normal, multiply at 80 %, hidden) and, where the version had them: DPI, a mask, a text layer, a pen path, an impasto stroke, 16-bit float |
| current | 0.241.32 | 12 | as above, plus off-canvas pixels (`overflow-tiles`) and the full-size picture |
| book-gen09, book-gen12 | 0.206.0, 0.241.22 | book | a one-page book |

Each file has a `.json` (generation, app version, layers as that version
listed them) and a `.png` (the composite as that version showed it).
`gen11` is encoded from browser storage, as book export does: v0.208.0 –
v0.241.21 wrote tiled relief (the only generation-11 feature) on that path
only.

`test-format-corpus.mjs` (in the browser suite) opens each through the
gallery and checks the header, layers, depth, DPI, picture and off-canvas
parts.

**Never regenerate a file to make the test pass.** A failure means today's
reader opens an old drawing differently: fix the reader. `make-corpus.sh
<gen>` exists to add a generation or replace a file that was wrong when
made; say why in the commit.
