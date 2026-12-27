---
version: 1
slug: "crates-frontend-src-card-export-rs"
primary_target: "crates/frontend/src/card_export.rs"
related_targets: ["crates/frontend/src/app.rs","crates/frontend/src/model.rs","crates/frontend/src/export.rs","crates/frontend/style.css"]
---

# Surface Brief: Export-Karte (8 · Export) — physisches Zweiblatt-Set

Scope: crates/frontend/src/card_export.rs, app.rs, model.rs, export.rs und die
zugehörigen Regeln in crates/frontend/style.css. Mode: Operate — bestehendes
Apple-HIG-DOM, deutsche Copy und native Controls bleiben erhalten; die alte
Gravur-Exportauswahl wird durch den freigegebenen Schnitt-Export ersetzt.

## Direction contract

- **THESIS:** Die Export-Karte macht das physische Ergebnis verständlich: eine
  Oberseite mit Stegen, Inseln und Rahmen plus eine separate, nur schneidende
  Rückseite. Refused: ein zweiter Gravurmodus, GPS-/ODbL-Text im Export,
  eigene Dropdown-Widgets oder eine neue Farbwelt.
- **OWN-WORLD:** Apple-HIG-Materialien, vorhandene Fill-/Separator-Tokens,
  Inter, 9px Control-Radien und der bestehende width-row-Rhythmus. Native
  Selects und Buttons bleiben tastaturbedienbar; Warnungen nutzen die
  vorhandene ruhige Inline-Status-Sprache statt neuer Overlays.
- **STORY:** Nutzer stellt Steg- und Rahmenbreite ein, wählt optional den
  Ortsnamen und das Oberseitenmaterial und lädt danach .xcs, .xs oder SVG als
  Paar herunter. Die Rückseite ist fest als Wellpappe ID 1424 mit 1 mm
  Randversatz ausgewiesen; Browser-Hinweise und Geometrie-Warnungen bleiben
  vor dem Export sichtbar. Ein ruhiger Hint unter den Format-Buttons erklaert,
  dass die 3D-Vorschau in xTool Studio Material-Tiefenschnitte
  (Oben/Mitte/Unten) zeigt und laut xTool vom Endergebnis abweichen kann,
  waehrend unsere Vorschau das beabsichtigte Produkt aus denselben
  Schnittdaten wie der Export zeigt.
- **FIRST VIEWPORT:** In der linken Kontrollspalte stehen die neuen Felder in
  den Einstellungen über der Vorschau; in der Export-Karte stehen Material
  und die drei Format-Buttons in der bisherigen Reihenfolge .xcs → .xs → SVG.
  Erfolgsstatus nennt beide Dateinamen, Warnungen stehen als eigene Liste.
- **FORM:** Gepinnte Apple-HIG-Richtung und ausdrücklicher User-Accept für den
  Ersatz des bisherigen Modus; lokale Erweiterung ohne Roll.
  seed: none (pinned).
- **FINISH:** "unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance"

## Verification

- Preview und Export verwenden denselben `ExportInput` und dieselbe
  Cutout-Geometrie; keine alte Textblock- oder Frame-Checkbox bleibt auswählbar.
- Beide Downloads haben eigene Namen und MIME-Types; ein Fehler beim zweiten
  Download wird nicht als vollständiger Erfolg dargestellt.
- Desktop/mobile, Fehler-, Leer-, Lade- und Warnzustände werden gerendert und
  gegen craft-floor.md geprüft; `.impeccable/review/` bleibt uncommitted.
- Der xTool-Vorschau-Hint steht als `p.hint` unter den Format-Buttons, in der
  vorhandenen ruhigen Inline-Sprache, ohne neue Tokens oder Overlays.
