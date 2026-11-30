# Parity delta: happypaint v0.212.0 → v0.215.0

What happypaint shipped after `parity-delta-2026-11-27.md` (2026-11-27 →
11-29, release notes 0.212.1–0.215.0, 8 commits), checked against onepaint
on 2026-11-30.

## Performance

- [x] **1. No brush lag while a selection is active (0.212.1).** happypaint
      re-composited every layer on every frame to crawl the marching ants;
      now an ants-only frame re-presents the last stage. **onepaint already
      worked this way**: `gpu.composite` returns at once when no tile is
      dirty (`crates/gpu/src/lib.rs`), and the selection mask uploads only
      when it changes (`canvas.rs`, `uploaded_selection`). An ants-only frame
      runs the present pass alone. Nothing to port.

## Port: new features

- [x] **2. Licence screen and activation (0.213.0, 0.215.0).** New pure crate
      `crates/licence` (key format, 30-day offline grace, daily re-check,
      the Algorisys licence API's wire format, the activate / re-check /
      remove flows) with happypaint's three test files ported. App:
      `net.rs` (ureq + rustls, worker threads), `licence_ui.rs` (Help ▸
      Licence…, record and seat id in the config dir, hourly tick, online
      indicator). Nothing is gated yet; `Licence::is_premium` is the seam.
      The desktop app calls the server directly, so happypaint's Tauri
      `licence_request` CORS workaround has no counterpart.
      Decided with the user: onepaint is its own product (divergence 65).
- [x] **3. The desktop app updates itself (0.214.0, 0.215.0).** `update.rs`
      (feed, minisign check, unpack, swap, relaunch) and `update_ui.rs`
      (check ~10 s after start and every 6 h in release builds; card with
      Install and restart / Later; progress, indeterminate until the size is
      known, which is 0.215.0's fix; Help ▸ Check for updates). The release
      job signs every download and writes `latest.json`
      (`scripts/update_feed.py`). Divergences 66 and 67.
- [x] **4. Storage failure (0.213.2).** happypaint's crash (a failed
      IndexedDB open) and the AppImage data folder have no counterpart:
      onepaint has no database and ships no AppImage. The user-facing half is
      ported: a failed auto-save write now says so once per session instead
      of only logging it (divergence 68).

## Not applicable

- **Desktop release builds (0.213.1)**: onepaint has had its own since
  v0.1.0 (`.github/workflows/build.yml`).
- **WebView cache cleanup, `fake-indexeddb`**: no webview.

## Open (needs the user)

- **Licence server set-up** (the user is adding it, 2026-11-30).
  `product: "onepaint"` must exist on the
  Algorisys licence server, and its keys must use the `OP-` prefix, or every
  activation is refused. A live `/check` with a made-up key answers
  `algo_license_invalid` for both products (the key is looked up first), so
  the product cannot be confirmed from here. Change `KEY_PREFIX`,
  `DEVICE_URL_PREFIX` or `PRODUCT` in `crates/licence/src/lib.rs` if the
  server says otherwise.
- [x] **Update signing key** (made 2026-11-30 with rsign2 0.6.7):
  `packaging/update-key.pub` is committed, the secret is the
  `ONEPAINT_UPDATE_KEY` Actions secret, with a backup in
  `~/.config/onepaint-release/update.key` on the maintainer's machine. The
  next release carries the first feed; builds from before it (v0.1.0) need
  one manual download.
