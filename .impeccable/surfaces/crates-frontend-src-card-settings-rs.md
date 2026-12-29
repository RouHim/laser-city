---
version: 1
slug: "crates-frontend-src-card-settings-rs"
primary_target: "crates/frontend/src/card_settings.rs"
related_targets: ["crates/frontend/src/app.rs","crates/frontend/src/model.rs","crates/frontend/src/url_config.rs","crates/frontend/src/card_export.rs","crates/frontend/src/card_preview.rs","crates/frontend/src/cutout_model.rs","crates/frontend/style.css","crates/shared/src/plaque_layout.rs","crates/shared/src/cutout_geometry.rs","crates/shared/src/print_mesh.rs","crates/shared/src/preview_mesh.rs","crates/server/src/error_text.rs"]
---

# Surface Brief: Settings and app state — image-look geometry with shareable URL configuration

Scope: crates/frontend/src/card_settings.rs, app.rs, model.rs, url_config.rs,
card_export.rs, cutout_model.rs and the existing rules in
crates/frontend/style.css. Mode: Operate — keep the incumbent Apple-HIG DOM,
NumberField pattern, native controls and German UI copy. No visual redesign.

## Direction contract

- **THESIS:** The existing settings make the physical image look controllable; the approved extension adds one manual top-sheet thickness, an upward city-plaque offset with a continuous equal-width connection to the bottom frame, and an STL-only horizontal mirror checkbox. The same valid configuration remains shareable through the address bar. Refused: a separate print mode, a new visual world, new widget families, automatic frame-lip detection, a new plaque font in this slice, and any mirrored preview.
- **OWN-WORLD:** Apple-HIG materials, existing fill/separator tokens, Inter, 9px control radii, native inputs/selects/checkboxes, the existing NumberField and width-row/segmented rhythm, and quiet inline German status copy. No new tokens, overlays, motion, or visual redesign.
- **STORY:** The user adjusts the existing map and cutout settings, then sets top thickness near Material/Export, moves the whole city plaque upward under Stadtname, and optionally mirrors only the downloaded STL for a build-plate-side front. Material selection offers a visible overridable thickness preset and warns on mismatch. Offset and thickness changes appear in preview and every export; the mirror checkbox never changes preview or laser files. Warnings explain map overlap, small print geometry, and material mismatch without blocking valid exports.
- **FIRST VIEWPORT:** Preserve the incumbent cards and reading order. Add the offset NumberField below the existing Stadtname font select, the thickness NumberField beside Material Oberseite, and the native mirror checkbox directly beside the STL action. Keep the existing preview unmirrored and show the offset geometry in it. URL errors and warnings use the existing inline states.
- **FORM:** Pinned Apple-HIG direction plus the explicitly approved mirror/thickness/font/frame specification from the grilling rounds. Local code-led Operate extension without a visual roll. seed: none (pinned).
- **FINISH:** Unreviewed and undocumented is unfinished; finish with craft-floor self-review, fresh renders where tooling permits, detect, tests and clippy.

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

## Approved print/export extension (current implementation scope)

- **Thickness:** one positive finite manual mm value (default 3 mm) drives the top sheet in 2D/3D preview, STL, and laser top exports. Backing remains separate (ID 1424, 3.5 mm). Catalog values are visible overridable presets, not a hard restriction; zero/negative/non-finite values are rejected. Material mismatch is warned, not silently corrected. With no selected material, ID 1 laser parameters remain the default.
- **STL mirror:** default off; horizontal X mirror only in `build_stl_export`, after shared geometry is built and before/during watertight mesh generation so normals and manifoldness remain valid. No mirror in either preview or SVG/XCS/XS. Mirrored filenames/export status are explicit.
- **Plaque offset:** default 0 mm, nonnegative upward Y offset in the final front view; whole plaque and ink move together and the offset is visible in preview and all exports. The plaque grows as a continuous equal-width extension to the bottom canvas edge, preserving one retained connection to the lower frame. Dynamic geometric maximum; invalid values produce actionable German errors rather than silent clamping. Entering the inner map is allowed but warned immediately and shown in preview.
- **Print warnings:** retain the existing bold stencil font and through-cut letter geometry. Add non-blocking warnings with the actual post-shrink cap height below the chosen 5.0 mm threshold; the 0.4 mm-nozzle / approximately 0.8 mm stroke guidance is an explicit assumption, not a measured font property; preserve existing absolute geometric minimum and shrink/omission behavior. The nozzle assumption is explicit in UI copy, not represented as a universal guarantee.
- **URL:** remain at schema v=2; add optional `thickness_mm`, `plaque_offset_y_mm`, and `mirror_stl` values with defaults omitted, stable canonical ordering, validation, duplicate rejection, and old-URL compatibility.
- **Confirmed TDD seams:** shared `build_cutout(&CutoutInput)`; frontend `build_cutout_preview(&ExportInput)`, `build_export_pair(...)`, and `build_stl_export(&ExportInput)`; `parse_query`/`serialize_query`/`config_from_raw`; browser verification for native German Operate controls and intentionally unmirrored preview.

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

### Print and frame controls (this branch)
- Verified with `cargo fmt --all -- --check`, native workspace clippy and wasm32 frontend clippy with warnings denied, `cargo test --workspace` (366 tests: 110 frontend, 46 server, 210 shared), trunk 0.22.3 and the server build. `scripts/check-surface-briefs.py` and `git diff --check` pass.
- Browser acceptance used the own Chromium CDP endpoint with a mocked `/api/map` response because the public Overpass request returned HTTP 504. Desktop and 390 px mobile captures cover mirror-on, offset/map-warning, material preset plus manual override, default-material mismatch, small-print advisory, invalid offset and loaded mobile states. The mirror checkbox leaves the SVG unchanged; no console warnings or exceptions remain; no horizontal overflow was found.
- `impeccable detect --json --changed` returned `[]`. Craft-floor self-review covered the incumbent Apple-HIG Operate patterns, native controls, German copy, states, spacing and responsive renders; no visual tokens changed, so DESIGN.md is unchanged. The unavailable specialist reviewer/documenter was replaced by this disclosed pragmatic self-review.
- `scripts/verify-stl.sh` passed the default OrcaSlicer gate (200 x 150 x 3 mm, one manifold part). Manual-thickness and mirrored STL variants are covered by native export/mesh tests, including bounds, winding and watertightness.

- Review follow-up: default-material mismatch warnings now use effective ID 1 in both UI and exports; the duplicate substring-gated preview recommendation was removed, mapper coverage was added, and the debounced reactive read is documented. The final CDP run reports zero console events and no horizontal overflow.
