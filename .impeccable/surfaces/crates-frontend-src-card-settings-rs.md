---
version: 1
slug: "crates-frontend-src-card-settings-rs"
primary_target: "crates/frontend/src/card_settings.rs"
related_targets: []
---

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
  rectangular map excerpt, class-based road widths with one global factor,
  frame width and an optional cut-out place name whose plaque font is
  selectable (stencil fonts keep letter counters connected by design; the
  classic serif needs thin stencil bridges). The same valid configuration
  is shareable through the address bar and restorable from a URL. Refused:
  per-road-class dialogs, new widget types, a new color world, engraving modes,
  a share dialog, a copy button, UI-only state in the URL, or OSM snapshots.
- **OWN-WORLD:** Apple-HIG materials, existing fill/separator tokens, Inter,
  9px control radii, the existing width-row/segmented rhythm and quiet inline
  status copy. The plaque-font select reuses the existing material-row /
  material-select pattern; no new tokens, controls, overlays or motion.
  URL errors reuse the existing preview overlay with role="alert".
- **STORY:** The user adjusts excerpt, output width, layers, road-width factor,
  frame, optional place name and its plaque font. Every valid change canonically
  replaces the query string without adding a history entry. Opening a shared
  URL restores the selected place and settings (including the font slug),
  then fetches current OSM data through the existing automatic map flow.
  Invalid known values produce an actionable German error; unrelated query
  parameters survive updates.
- **FIRST VIEWPORT:** No layout change. The existing controls remain in their
  current order; the font select joins the Stadtname section below its
  checkbox; a URL error appears in the existing preview error state.
- **FORM:** Pinned Apple-HIG direction plus the explicitly approved URL-sharing
  specification and the plaque-font selection. Local refinement without a
  visual roll. seed: none (pinned).
- **FINISH:** Unreviewed and undocumented is unfinished; finish with craft-floor
  self-review, fresh renders where tooling permits, detect, tests and clippy.

## Approved URL behavior

- Versioned readable query parameters; defaults omitted and canonical values
  emitted in stable order. Coordinates are rounded to six decimal places,
  with trailing zeros omitted. Version-less known keys are read as the current
  version and canonicalized to v=1; explicit unsupported versions are errors.
- Only map/export configuration is serialized: place lat/lon/display_name,
  spans, output width, layers, width factor, frame width, city-name toggle,
  plaque font slug (`font`, omitted when default) and effective material ID.
  Search text, export format, preview mode, 3D controls, camera and derived
  values stay out.
- Updates begin after the first valid user change, even before place selection.
  An unchanged startup without configuration does not rewrite the address bar.
- Valid shared URLs are canonicalized immediately and restored without a second
  geocode request. Partial URLs without a place restore settings but fetch no map.
- Invalid known values, duplicate known keys and explicit unsupported versions
  fail atomically with a visible German message. Unknown foreign parameters are
  ignored when reading and preserved as raw segments when writing. Invalid URLs
  and their visible error remain unchanged until the next valid change.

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

- Native behavior tests at the confirmed url_config seam incl. font slug
  round-trip and unknown-slug rejection; shared-crate regression tests:
  stencil fonts render counter glyphs without holes and build cutouts with
  0 bridges at the 100x100 mm bug scenario, DejaVu keeps bridged counters.
  Full workspace suite green; fmt, native workspace clippy and wasm32
  frontend clippy clean. Trunk 0.22.3 and server builds succeed.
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
