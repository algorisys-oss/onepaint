# Spec 67: licence gating for vector tools (happypaint state/features.ts)

Status: done (2026-12-13). Parity item 29 in docs/parity-delta-2026-12-12.md.

## onepaint

- `onepaint_licence::features`: the table, `Access` (licensed, dev),
  `layer_room`, the prompt texts; happypaint's four tests ported.
- `engine::layer_limit`: `Session::set_layer_limit`; commands that add
  layers (and paste, place image) check first and fail with
  `EngineError::LayerLimit`, raising `Event::LayerLimit`. Groups don't
  count.
- App `gating.rs`: `App::require(feature)` at the entry points happypaint
  gates (tools in `set_tool`, Path ▾ actions, fills, symbols, Type on Path,
  Create Outlines, New vector layer, paste into a new vector layer, SVG
  import before the picker, the Shape tool on a vector layer); the prompt
  with Enter licence and ×, 6 s; " (licence)" on the two menu items.
- Dev builds (`debug_assertions`) are unlocked; `ONEPAINT_AS_UNLICENSED=1`
  acts unlicensed (happypaint's `happypaint:dev-as-unlicensed`).

Read-through of happypaint (2026-12-13):


**Features table** (`state/features.ts:30-57`). Tiers are `free`, `licence` or `off`:

| id | label | tier |
|---|---|---|
| `text` | "Text" | free |
| `pen` | "The Pen tool" | free |
| `vector-layers` | "Vector layers" | licence |
| `vector-shapes` | "Vector shapes" | licence |
| `vector-select` | "Select Shape" | licence |
| `vector-gradients` | "Shape gradients" | licence |
| `vector-pathfinder` | "Pathfinder and Shape Builder" | licence |
| `vector-path-ops` | "Offset Path and Outline Stroke" | licence |
| `vector-symbols` | "Symbols" | licence |
| `text-outlines` | "Create outlines" | licence |
| `type-on-path` | "Type on a path" | licence |
| `artboards` | "Artboards" | licence |
| `svg-import` | "SVG import as vector shapes" | licence |
| `svg-export` | "SVG and artboard export" | free |

There is **no** vector-pdf or smart-guides entry. There is also `FREE_LIMITS.layers = 10`.

**API:**
- `featureEnabled(id)`: free → true, off → false, otherwise `isPremium() || devBuild`. It is reactive.
- `featureLocked(id)` is true only for licence-tier features that are not enabled.
- `requireFeature(id)` returns a boolean. When it fails it shows the prompt. An `off` feature fails silently.
- `requireLayerRoom(current, adding)` shows `` `Without a licence a drawing can have 10 layers.` ``.
- Dev builds are unlocked unless `localStorage['happypaint:dev-as-unlicensed']='1'`.
- Rule (`:18-21`): opening, viewing, saving and exporting are never gated. Only creating and editing are.

**How a locked feature behaves:**
- **Prompt** (`components/licence-dialog/locked-prompt.tsx`): a non-modal toast with the text `` `${label} needs a happypaint licence.` `` (or "More layers needs…"), an **"Enter licence"** button that calls `openLicence()`, and a × button. It closes itself after 6000 ms.
- **`LockBadge`** (`components/licence-dialog/lock-badge.tsx`): a 9 px lock icon, `aria-label="Needs a licence"`, `data-testid="lock-<id>"`. The control still works; using it shows the prompt.
- **" (licence)" suffix:** only two menu labels use it: `'Import SVG as vector layer… (licence)'` (`menu-model.ts:247`) and `'New vector layer (licence)'` (`:415`).
- **Enforcement points:**
  - Tools: `TOOL_FEATURE` maps `vselect` → vector-select and `artboard` → artboards (`state/tool-store.ts:229-245`). A locked tool keeps the current tool selected.
  - Selection actions: `ACTION_FEATURE` plus a `gated()` wrapper (`state/vector-selection-store.ts:211-242`). It maps `typeOnPath` → type-on-path, symbol actions → vector-symbols, pathfinder and shape builder → vector-pathfinder, offset and outline stroke → vector-path-ops, `toggleGradient` and linear/radial `setFillKind` → vector-gradients.
  - Single call sites: `createVectorLayer` (`state/document-store.ts:495`), the Shape tool (`paint-canvas.tsx:4652`, vector-shapes), SVG import (`state/svg-import-action.ts:17,52`, checked before the file picker), and Create Outlines (`text-outlines-action.ts:34`).
- **Tests** (`state/features.test.ts`):
  - "text and the Pen stay free; the vector tools need a licence" checks text, pen and svg-export are free, and that vector-layers, vector-select, artboards, vector-symbols and type-on-path are licence.
  - "without a licence a licensed feature is locked and says why" checks `lockedPrompt() === 'vector-select'`.
  - "a licence or a dev build unlocks".
  - "the layer limit stops adding past it": `requireLayerRoom(n, 1)` is false and `(n-1, 2)` is false.