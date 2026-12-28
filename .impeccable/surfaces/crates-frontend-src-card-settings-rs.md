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
