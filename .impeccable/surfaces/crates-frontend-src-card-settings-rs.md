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
  frame width and an optional cut-out place name. The same valid configuration
  is shareable through the address bar and restorable from a URL. Refused:
  per-road-class dialogs, new widget types, a new color world, engraving modes,
  a share dialog, a copy button, UI-only state in the URL, or OSM snapshots.
- **OWN-WORLD:** Apple-HIG materials, existing fill/separator tokens, Inter,
  9px control radii, the existing width-row/segmented rhythm and quiet inline
  status copy. URL errors reuse the existing preview overlay with role="alert".
  No new tokens, controls, overlays or motion.
- **STORY:** The user adjusts excerpt, output width, layers, road-width factor,
  frame and optional place name. The factor accepts 0.25–2.0 while effective
  web and bridge widths retain the physical 0.5 mm minimum. Presets intentionally
  remain 0.5/1/2; lower values are entered manually or restored from a URL.
  Every valid change canonically replaces the query string without adding a
  history entry. Opening a shared URL restores the selected place and settings,
  then fetches current OSM data through the existing automatic map flow. Invalid
  known values produce an actionable German error; unrelated query parameters
  survive updates.
- **FIRST VIEWPORT:** No layout change. The existing controls remain in their
  current order; a URL error appears in the existing preview error state.
- **FORM:** Pinned Apple-HIG direction plus the explicitly approved URL-sharing
  specification. Local refinement without a visual roll. seed: none (pinned).
- **FINISH:** Unreviewed and undocumented is unfinished; finish with craft-floor
  self-review, fresh renders where tooling permits, detect, tests and clippy.

## Approved URL behavior

- Versioned readable query parameters; defaults omitted and canonical values
  emitted in stable order. Coordinates are rounded to six decimal places,
  with trailing zeros omitted. Version-less known keys are read as the current
  version and canonicalized to v=1; explicit unsupported versions are errors.
- The 0.25 range widening remains on v=1; no version bump is introduced.
  Older frontends can reject newly shared factors below 0.5.
- Only map/export configuration is serialized: place lat/lon/display_name,
  spans, output width, layers, width factor, frame width, city-name toggle and
  effective material ID. Search text, export format, preview mode, 3D controls,
  camera and derived values stay out.
- Updates begin after the first valid user change, even before place selection.
  An unchanged startup without configuration does not rewrite the address bar.
- Valid shared URLs are canonicalized immediately and restored without a second
  geocode request. Partial URLs without a place restore settings but fetch no map.
- Invalid known values, duplicate known keys and explicit unsupported versions
  fail atomically with a visible German message. Unknown foreign parameters are
  ignored when reading and preserved as raw segments when writing. Invalid URLs
  and their visible error remain unchanged until the next valid change.

## Verification

- Latest 0.25-range verification: 305 workspace tests passed (80 frontend,
  45 server, 180 shared), none failed. fmt, native workspace clippy with
  warnings denied, the trunk 0.22.3 frontend build and the server build succeed.
  Web and bridge physical-floor tests pass at factor 0.25.
- Latest browser/craft-floor check: `?v=1&width_factor=0.25` was accepted
  without an alert; `width_factor=0.24` showed the German range error. Fresh
  1440px desktop and 390px mobile captures showed the new hint without overflow.
  `impeccable detect --json --changed` returned no findings. `impeccable shot`
  again captured only the background, so Chromium virtual-time captures were
  used as the disclosed fallback.

### Earlier URL-sharing baseline

- Eighteen native behavior tests at the confirmed url_config seam. Full workspace
  suite on the review-fix stand: 287 passed (70 frontend, 45 server, 172 shared),
  none failed. fmt, native workspace clippy and wasm32 frontend clippy are green
  with warnings denied. Trunk 0.22.3 and server builds succeed.
- Browser acceptance at the real location/history seam passed: unchanged clean
  startup, first-change update, invalid intermediate edit with stable last valid
  URL, partial restore without a map request, full restore with current OSM data
  and no second geocode, invalid and unsupported URLs with atomic German alerts,
  URL errors persisting through invalid edits until a valid change, version-less
  canonicalization, raw foreign-segment preservation, five edits without history
  growth, Back/Forward between documents, and excluded search/2D/3D state.
  Detailed evidence is recorded in the session's url-browser-results.md.
- craft-floor.md self-review covered clean, restored, loading and invalid states.
  Loading was captured on desktop against a deterministic ten-second local
  upstream; clean, restored and invalid desktop renders plus the invalid mobile
  render were also checked. Restored content renders the real map and export
  controls; the mobile error wraps without horizontal overflow. No tokens or
  visual components changed, so DESIGN.md needs no update.
- `impeccable shot` produced early blank frames and exposes no wait option.
  Disclosed fallback: Chromium virtual-time captures for clean/invalid/restored
  desktop states and CamoFox full-page capture for mobile layout. CamoFox's
  screenshot font substitutes some glyphs; Chromium renders the same copy
  correctly. `impeccable detect --json --changed` returned no findings.
