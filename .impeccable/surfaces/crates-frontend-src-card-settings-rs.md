---
version: 1
slug: "crates-frontend-src-card-settings-rs"
primary_target: "crates/frontend/src/card_settings.rs"
related_targets: ["crates/frontend/src/app.rs","crates/frontend/src/model.rs","crates/frontend/src/url_config.rs","crates/frontend/src/card_export.rs","crates/frontend/src/cutout_model.rs","crates/frontend/style.css"]
---

# Surface Brief: Settings and app state — image-look geometry with shareable URL configuration

Scope: crates/frontend/src/card_settings.rs, app.rs, model.rs, url_config.rs,
card_export.rs, cutout_model.rs and the existing rules in
crates/frontend/style.css. Mode: Operate — keep the incumbent Apple-HIG DOM,
NumberField pattern, native controls and German UI copy. No visual redesign.

## Direction contract

- **THESIS:** The settings make the physical image look controllable:
  output size (width × height in mm, 100–1000 per axis, with common
  picture-frame presets 300×200/400×300/500×400/700×500 that set both
  values), excerpt width in meters (presets 1000/2000/5000, max 5000 m;
  the excerpt height derives from the output aspect and is shown as a
  read-only hint), class-based road widths with one global factor, frame
  width and an optional cut-out place name whose plaque font is
  selectable. The same valid configuration is shareable through the
  address bar and restorable from a URL. Refused: per-road-class dialogs,
  new widget types, a new color world, engraving modes, a share dialog,
  a copy button, UI-only state in the URL, OSM snapshots, bed-size
  presets or over-bed warnings (the user knows their printer; slicers
  split oversized models).
- **OWN-WORLD:** Apple-HIG materials, existing fill/separator tokens,
  Inter, 9px control radii, the existing width-row/segmented rhythm and
  quiet inline status copy. New since the STL initiative: an optional
  visible label on NumberField (`.field-label`, used for "Breite"/"Höhe"
  so the two output fields are distinguishable) and `.segmented.wrap`
  for the frame-preset row; no new tokens, controls, overlays or motion.
- **STORY:** The user adjusts output size (width and height fields with
  visible labels plus frame-size pair presets), excerpt width, layers,
  road-width factor, frame, optional place name and its plaque font. The
  excerpt height derives from the output aspect at a uniform scale (no
  distortion, no cropping); the hint under the excerpt field shows the
  derived height in meters. Every valid change canonically replaces the
  query string without adding a history entry. Opening a shared URL
  restores place and settings, then fetches current OSM data. Invalid
  known values produce an actionable German error (including a derived
  excerpt height above 5000 m); unrelated query parameters survive
  updates.
- **FIRST VIEWPORT:** No layout change beyond the settings card: one
  excerpt-width field instead of two, an "Ausgabegröße" section with
  labeled width/height fields and the frame-preset row. The font select
  stays in the Stadtname section below its checkbox; URL errors appear
  in the existing preview error state.
- **FORM:** Pinned Apple-HIG direction plus the explicitly approved
  dimension-model and STL specification (grilling rounds 2026-12-28).
  Local refinement without a visual roll. seed: none (pinned).
- **FINISH:** Unreviewed and undocumented is unfinished; finish with
  craft-floor self-review, fresh renders where tooling permits, detect,
  tests and clippy.

## Approved URL behavior

- Versioned readable query parameters; defaults omitted and canonical
  values emitted in stable order. Coordinates rounded to six decimals,
  trailing zeros omitted. Schema version is now **v=2** with parameters
  `span_width`, `width_mm`, `height_mm` (the old `span_height` parameter
  is removed); **no backward compatibility**: v=1 links are rejected
  with the existing German "wird nicht unterstützt" error (explicit user
  decision, 2026-12-28).
- Only map/export configuration is serialized: place lat/lon/display_name,
  excerpt width, output width and height, layers, width factor, frame
  width, city-name toggle, plaque font slug (`font`, omitted when
  default) and effective material ID. Search text, export format,
  preview mode, 3D controls, camera and derived values (excerpt height)
  stay out.

## Plaque font selection (added with the bottom-text artifact fix)

- The plaque font is a first-class setting: native select in the Stadtname
  section, options from `PlaqueFont::ALL` (Stardos Stencil Bold = default,
  Stardos Stencil Regular, Allerta Stencil, DejaVu Serif classic), German
  labels via `plaque_font_label`.
- Default is a stencil font: counters stay connected by design, so the second
  connect pass finds no counter islands (0 text bridges) at any cap height.
  This fixes the bottom-text artifacts at small output widths (cap 2.8 mm at
  width_mm=100) where fixed 0.6 mm bridges used to tear letters apart.
- DejaVu Serif remains selectable and keeps the legacy bridged-counter
  behavior (second connect pass with TEXT_BRIDGE_WIDTH_MM) as a safety net.
- The font flows through ExportInput -> CutoutInput.plaque_font ->
  layout_plaque -> render_outline_text; the shared-URL `font` parameter
  round-trips the slug and rejects unknown slugs with a German error.

## Verification

### Integrated merge

- Integrated 0.25 + plaque-font stand: 315 workspace tests passed (81 frontend,
  46 server, 188 shared), none failed. fmt and native workspace clippy with
  warnings denied pass. `impeccable detect --json --changed` returned no findings.

### 0.25 range

- 0.25-range verification: 305 workspace tests passed (80 frontend, 45 server,
  180 shared), none failed. fmt, native workspace clippy with warnings denied,
  the trunk 0.22.3 frontend build and the server build succeed. Web and bridge
  physical-floor tests pass at factor 0.25.
- Browser/craft-floor check: `?v=1&width_factor=0.25` was accepted without an
  alert; `width_factor=0.24` showed the German range error. Fresh 1440px desktop
  and 390px mobile captures showed the new hint without overflow.
  `impeccable detect --json --changed` returned no findings. `impeccable shot`
  captured only the background, so Chromium virtual-time captures were used as
  the disclosed fallback.

### Plaque font selection

- Native behavior tests at the confirmed url_config seam incl. font slug
  round-trip and unknown-slug rejection; shared-crate regression tests:
  stencil fonts render counter glyphs without holes and build cutouts with
  0 bridges at the 100x100 mm bug scenario, DejaVu keeps bridged counters.
  Full workspace suite green at the font-change stand; fmt, native workspace
  clippy and wasm32 frontend clippy clean. Trunk 0.22.3 and server builds succeed.
- Browser acceptance at the real location/history seam re-verified for the
  font param: default URL renders the stencil plaque with "0 Brücken" in the
  preview status; `font=dejavu-serif` restores "Serif (klassisch)" in the
  select and the legacy bridged preview ("4 Brücken").
- craft-floor.md self-review covered the new select row (contrast, spacing
  rhythm with material-row, native states). `impeccable shot` produced early
  blank frames (known limitation, no wait option); disclosed fallback:
  Chromium virtual-time-budget captures for desktop renders.
  `impeccable detect --json --changed` returned no findings. No tokens or
  visual components changed, so DESIGN.md needs no update.

### Dimension model and URL v2 (STL initiative)

- Dimension-model stand: 336 workspace tests passed (87 frontend, 46 server,
  203 shared), none failed. fmt and clippy clean (native + wasm32);
  `impeccable detect --json --changed` returned no findings.
- Browser acceptance: `?v=2&lat=52.52&lon=13.405&name=Berlin` restores place
  and settings; the derived-height hint, the labeled Breite/Höhe fields and
  the frame-preset row render on desktop and mobile without overflow; v=1
  URLs show the German "wird nicht unterstützt" error. Review fixes on top:
  derived-height validation now also covers place-less URLs, the removed
  `span_height` parameter is rejected instead of silently preserved, and
  invalid output height reports "Höhe" instead of "Breite".
