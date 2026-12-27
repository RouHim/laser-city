# DESIGN.md — laser-city Frontend

Design system of the laser-city web UI. Pinned world: **Apple Human Interface
Guidelines** (user quote: "für den style folge einfach:
https://developer.apple.com/design/human-interface-guidelines/materials und
https://developer.apple.com/design/"). Mode: Operate. Light and dark follow the
system (`prefers-color-scheme`). Source of truth for tokens: `crates/frontend/style.css`.

## Typography

- Face: **Inter Variable** (self-hosted `InterVariable.woff2`, OFL, embedded via
  trunk `copy-file` + rust-embed). Rationale: the pinned world demands SF
  metrics; SF Pro is not redistributable, Inter is the OFL-licensed standard
  match. The detector rule `overused-font` is ignored with this justification
  in `.impeccable/config.json` (pinned brief overrides pattern warnings).
- Scale: card title 19px / 650 / -0.015em; section label 12px / 600 / uppercase
  / 0.06em (secondary); body 15px / 1.45; hints 13px; footer 12px. The page has
  no Large Title / wordmark header (removed on explicit user request); product
  and repository naming remains `laser-city`.
- Numerals: `font-variant-numeric: tabular-nums` on inputs, units, segments.

## Color tokens

| Token | Light | Dark |
| --- | --- | --- |
| `--accent` | `#007aff` | `#0a84ff` |
| `--text` | `#1d1d1f` | `#f5f5f7` |
| `--text-secondary` | `#6e6e73` | `#98989d` |
| `--fill` / `--fill-hover` | `rgba(120,120,128,.12)` / `.2` | `.24` / `.36` |
| `--material` (cards) | `rgba(255,255,255,.66)` | `rgba(28,28,30,.65)` |
| `--material-edge` | `rgba(0,0,0,.06)` | `rgba(255,255,255,.09)` |
| `--separator` | `rgba(60,60,67,.12)` | `rgba(84,84,88,.65)` |
| `--danger` / `--success` | `#d70015` / `#248a3d` | `#ff453a` / `#30d158` |
| `--preview-surface` (paper) | `#ffffff` | `#f5f1e8` |
| `--preview-ink` | `#6e6e73` | `#6e6e73` |
| `--mesh-base` | `#f5f5f7` | `#000000` |

The preview stays light "paper" in both modes on purpose: WYSIWYG with the
laser result. Overlay ink on paper is a fixed dark gray in both modes
(contrast fix).

## Materials and background

- Cards: `backdrop-filter: blur(30px) saturate(180%)`, 1px `--material-edge`,
  radius 16px, shadow `0 1px 2px rgba(0,0,0,.05), 0 12px 32px -8px rgba(0,0,0,.12)`
  (dark: stronger).
- Ambient mesh behind everything (`body::before`): four radial color blobs
  (blue/purple/orange/green, low alpha) on `--mesh-base`; this is what the
  glass refracts. Signature motion: 60s ease-in-out drift, disabled under
  `prefers-reduced-motion`.

## Components

- Inputs/selects: `--fill` background, radius 9px, focus ring
  `0 0 0 3.5px var(--focus-ring)`; placeholders secondary. The material select
  uses flex containment (`min-width: 0`, `flex: 1 1 0`) and ellipsis so long
  catalog names stay inside the export card.
- Buttons: primary filled accent (white text, 550), secondary `--fill`;
  radius 9px; active `scale(0.97)` 0.1s; disabled opacity .4.
- Segmented control: `--fill` track, 2px padding, thumb `--segment-thumb`
  (`#ffffff` light / `#636366` dark) with small shadow, radius 7px.
- Check rows / result rows: radius 8px, hover `--fill`, selected result
  accent tint + accent text (macOS System Settings manner, no hard dividers).
- Preview: sticky card; paper surface with inset hairline + soft inner shadow.
  The existing segmented control switches between 2D and 3D. The 3D stage uses
  a 4:3 aspect ratio with a 260px minimum height; its controls wrap on narrow
  cards and stack below 600px. Below 400px, the stage becomes square and the
  exploded-view label occupies its own row above the range and percentage.
  Hints and warnings use `#69696e`
  (5.46:1 on white, 4.84:1 on dark-mode paper), while the percentage uses
  `--text` (5.19:1 on dark controls). The canvas and range input reuse the
  standard 3.5px focus ring; camera reset remains a native button. The
  mouse-only canvas preserves native touch scrolling and pinch zoom.
- Layer dots: 12px circles with `--dot-ring` inset ring (light/dark adapted so
  near-black road color stays visible on dark material).

## Export colors (generated cutout sheets)

The generated cut paths use `#ff0000` with a 0.1 mm stroke and `VectorCut`;
the optional city name uses `#000000` and vector engraving. The top and
backing are independent documents, so the backing contains only the cut
layer. In XCS/XS one Studio layer is emitted per stroke color.

## 3D preview

The 3D mode is a direct-manipulation inspection view, not a second export
path. Shared Rust code triangulates and extrudes the same `CutoutGeometry` used
by 2D and export; `three-d` renders it through WebGL2. Top and backing retain
their selected physical thicknesses and real cut-through holes. The two
schematic material colors are `#3a3a3e` (top) and `#b8976b` (backing), with
lighting and shadows when the required browser extensions are available. An
unsupported shadow setup produces an explicit fallback warning while geometry
remains visible. There are no textures, feature-specific heights, engraving,
or laser-power simulation, and no new design tokens.

## Motion grammar

One authored moment (mesh drift) plus micro-interactions: 0.15s background/
box-shadow transitions, 0.1s button press. Spinner 0.8s (2s under
reduced-motion). No scattered section fades.

## Decisions log

- Inter instead of SF Pro: licensing, see Typography. Detector ignore
  justified in `.impeccable/config.json`.
- Wordmark **Laser City** was chosen through impeccable live accept `68befadb`;
  the lowercase hyphenated rendering was rejected by the user. Superseded: the
  whole header (wordmark included) was later removed on explicit user request.
- Paper preview in dark mode: WYSIWYG beats dark-mode purity.
- City-name cap height starts at 2% of canvas width (clamped 1–4 mm), then
  uses measured ink bounds: long names shrink proportionally to the 1 mm
  physical minimum; names that still do not fit, or need more than the 10 mm
  frame maximum, are omitted with a preview warning instead of clipped.
- Native `<select>` for the material picker (platform-standard control,
  Operate mode); popup stays native like Apple pickers. Flex containment with
  ellipsis was chosen through live accept `856b4ffc`.
- The header subtitle was removed through the manual UI apply workflow; the
  entire header was later removed on explicit user request — the app starts
  directly with the two-column layout.
- Full-width desktop layout on explicit user request: no max-width container,
  the preview column takes all remaining width next to the fixed 380px controls,
  and 2D SVG / 3D stage are height-capped to the viewport on desktop
  (min-width 901px) so the preview stays fully visible. Card titles carry no
  section numbers (removed on user request; the craft floor bans them).

## Process notes (disclosed substitutions)

The Vibe harness has no `impeccable-finish-reviewer`/`impeccable-documenter`
agent configs; this document was written by the main agent from the built
system instead of the documenter subagent. Surface briefs live in
`.impeccable/surfaces/`; captures in `.impeccable/review/` are local runtime
state and never committed.

For the cutout extension, `impeccable shot` captured the initial desktop and
mobile surfaces; CDP captures recorded the loaded map, responsive layouts and
Studio imports after the WASM mount. `impeccable detect --json --changed`
returned no findings during the UI work. The final contrast and reactive-state
changes were verified with fresh light/dark/mobile CDP captures and console
monitoring; the detector was not run a second time.
