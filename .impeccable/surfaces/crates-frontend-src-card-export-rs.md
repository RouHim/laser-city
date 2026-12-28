---
version: 1
slug: "crates-frontend-src-card-export-rs"
primary_target: "crates/frontend/src/card_export.rs"
related_targets: []
---

---
version: 1
slug: "crates-frontend-src-card-export-rs"
primary_target: "crates/frontend/src/card_export.rs"
related_targets: ["crates/frontend/src/app.rs","crates/frontend/src/model.rs","crates/frontend/src/export.rs","crates/frontend/style.css"]
---

# Surface Brief: Export-Karte — physisches Zweiblatt-Set plus STL-Druckdatei

Scope: crates/frontend/src/card_export.rs, app.rs, model.rs, export.rs und die
zugehörigen Regeln in crates/frontend/style.css. Mode: Operate — bestehendes
Apple-HIG-DOM, deutsche Copy und native Controls bleiben erhalten.

## Direction contract

- **THESIS:** Die Export-Karte macht das physische Ergebnis verständlich: eine
  Oberseite mit Stegen, Inseln und Rahmen plus eine separate, nur schneidende
  Rückseite als Laser-Paar (.xcs/.xs/SVG) — und seit der STL-Initiative die
  Oberseite allein als Binary-STL-Datei für den 3D-Druck in einen
  Bilderrahmen (die Rahmen-Rückwand liefert den Kontrast, es gibt kein
  gedrucktes Rückblatt). Refused: ein zweiter Gravurmodus, GPS-/ODbL-Text im
  Export, eigene Dropdown-Widgets, eine neue Farbwelt, STEP (Slicer
  triangulieren STEP beim Import ohnehin; kein produktionsreifer
  Pure-Rust/wasm-STEP-Writer), Bettgrößen-Presets oder Kachel-Export.
- **OWN-WORLD:** Apple-HIG-Materialien, vorhandene Fill-/Separator-Tokens,
  Inter, 9px Control-Radien und der bestehende width-row-Rhythmus. Native
  Selects und Buttons bleiben tastaturbedienbar; Warnungen nutzen die
  vorhandene ruhige Inline-Status-Sprache statt neuer Overlays.
- **STORY:** Nutzer stellt Ausgabegröße, Steg- und Rahmenbreite ein, wählt
  optional den Ortsnamen, das Oberseitenmaterial und lädt danach .xcs, .xs
  oder SVG als Paar herunter — oder die Oberseite als einzelne
  `{stem}-top.stl` (Extrusionsstärke = gewähltes Oberseitenmaterial,
  Standard 3 mm). Die Rückseite ist für den Laser fest als Wellpappe ID
  1424 mit 1 mm Randversatz ausgewiesen; für den Druck kommt sie aus dem
  Bilderrahmen. Ein ruhiger Hint unter den Format-Buttons erklärt die
  STL-Semantik; der xTool-3D-Vorschau-Hint bleibt unverändert.
- **FIRST VIEWPORT:** In der Export-Karte stehen Material und vier
  Format-Buttons in der Reihenfolge .xcs → .xs → SVG → STL. Der
  Paar-Erfolgsstatus nennt beide Dateinamen, der STL-Status nur den
  einen Dateinamen (`ExportStatus::Single`); Warnungen stehen als eigene
  Liste. Buttons sind deaktiviert, solange die Vorschau nicht bereit ist.
- **FORM:** Gepinnte Apple-HIG-Richtung und ausdrücklicher User-Accept für
  die STL-Erweiterung (Grilling-Runden 2026-12-28). Lokale Erweiterung
  ohne Roll. seed: none (pinned).
- **FINISH:** "unreviewed and undocumented is unfinished"; dieser Build
  endet mit craft-floor-Selbstreview, frischen Renders (Desktop/mobil,
  Leer-/Fehler-/Bereit-Zustände), `impeccable detect --json --changed`,
  Tests, clippy (nativ + wasm32) und dem OrcaSlicer-Import-Check
  (scripts/verify-stl.sh).

## Verification

- Preview und Export verwenden denselben `ExportInput` und dieselbe
  Cutout-Geometrie; der STL-Pfad extrudiert exakt diese Geometrie
  (`print_mesh::build_print_mesh` + `stl_writer::write_binary_stl`).
- Beide Laser-Downloads haben eigene Namen und MIME-Types; ein Fehler
  beim zweiten Download wird nicht als vollständiger Erfolg dargestellt.
  Der STL-Download ist eine einzelne Datei mit MIME `model/stl`.
- Die STL-Datei ist watertight (Kanten-Paarung + T-Junction-Reparatur in
  `print_mesh.rs`), mm-exakt (200×200×3 mm im Berlin-Lauf verifiziert)
  und wird von OrcaSlicer als `manifold = yes` importiert
  (`orca-slicer --info`, scripts/verify-stl.sh).
- Desktop/mobile, Fehler-, Leer-, Lade- und Warnzustände werden gerendert
  und gegen craft-floor.md geprüft; `.impeccable/review/` bleibt
  uncommitted.
