---
version: 1
slug: "crates-frontend-style-css"
primary_target: "crates/frontend/style.css"
related_targets: ["crates/frontend/src/app.rs","crates/frontend/src/card_settings.rs","crates/frontend/src/card_preview.rs","crates/frontend/src/card_export.rs","crates/frontend/src/preview_3d.rs"]
---

# Surface Brief: laser-city Frontend

Scope: crates/frontend (style.css, index.html, app.rs, settings/preview/export
cards) — Optik nach Apple HIG, bestehendes DOM und Funktion bleiben erhalten,
soweit der freigegebene Cutout-Workflow und die 3D-Vorschau sie erweitern. Mode: Operate.
Audience/Scene: User an seinem Desktop, Abend-Werkstatt, lange Sessions
→ Light/Dark folgt dem System (prefers-color-scheme), beide voll ausgearbeitet.

## Direction contract

- **THESIS:** Die App soll sich wie eine native macOS-App anfühlen — Apple HIG mit echten
  Materials, SF-artiger Typografie, ruhiger Dichte. Die 3D-Vorschau macht das physische
  Zweiblatt-Produkt unmittelbar prüfbar, ohne einen generischen 3D-Editor oder eine
  vorgetäuschte Lasersimulation zu werden.
- **OWN-WORLD:** Apple-Systempalette (Label/Secondary-Grau, Systemblau #007aff / #0a84ff,
  systemFills rgba(120,120,128,…)), transluzente Karten mit blur(30px) saturate(180%) über
  einem farbigen Ambient-Mesh, gruppierte Listen mit runden Hover-Zeilen, Pill-Segmented-Control,
  klare Überschriften-Hierarchie in den Karten. Inter als selbst gehosteter SF-Pro-Ersatz (OFL).
  Die 3D-Fläche nutzt eine ruhige neutrale Bühne, schematische Materialfarben, weiches Licht
  und dieselben Segmented-Control-, Checkbox- und Slider-Patterns wie der Rest der App.
- **STORY:** Ort suchen → Ausschnitt/Breite/Layer und physische Steg-/Rahmenbreite
  einstellen → optional Stadtname und Material wählen → in der Live-Vorschau zwischen 2D und 3D
  wechseln → im 3D-Modus Oberseite/Rückseite schalten, das Teil drehen und bei Bedarf
  auseinanderziehen → Warnungen prüfen → .xcs/.xs/.svg als Oberseiten-/Rückseitenpaar exportieren.
  Alles in einem Fenster; 2D und Export bleiben unverändert.
- **FIRST VIEWPORT:** Volle Bildschirmbreite ohne Max-Width (vorher: 1120px zentriert) —
  die Preview ist das Produkt und soll so groß wie möglich sein. Zweispaltig: links 380px-
  Kontrollspalte (Suchen, Einstellungen, Export als gruppierte Material-Karten), rechts sticky
  Vorschau-Karte, die die komplette Restbreite einnimmt. Auf Desktop (ab 901px) sind 2D-SVG und
  3D-Bühne über max-height auf die Viewport-Höhe begrenzt, damit die Vorschau vollständig
  sichtbar ist; mobil (<901px) bleibt alles unverändert einspaltig ohne Höhenkappe. Über der
  Preview-Fläche sitzt ein kompakter „2D | 3D“-Umschalter; 2D bleibt Standard und zeigt
  weiterhin die Papier-Fläche. 3D füllt denselben Rahmen mit dem zentrierten Zweiblatt-Modell;
  darunter liegen zwei kleine Layer-Schalter, der Explosionsregler, ein Reset-Knopf und der
  Hinweis „Schematische Materialvorschau“. Die Wortmarke „Laser City“ wurde auf ausdrücklichen
  Nutzerwunsch entfernt (vorher: Header mit Large Title); nicht wieder einführen. Die
  Section-Nummern („1 ·“ bis „8 ·“) vor den Karten-Titeln wurden ebenfalls auf Nutzerwunsch
  entfernt (craft-floor verbietet Section-Nummern ohne Informationsgehalt); nicht wieder
  einführen.
- **FORM:** Gepinnte Richtung und lokal erweiterte Preview, kein Roll. User-Worte: "für den style
  folge einfach: https://developer.apple.com/design/human-interface-guidelines/materials und
  https://developer.apple.com/design/"; 3D-Umfang in Grilling-Runden bestätigt: "passt alles".
  seed: none (pinned).
- **SIGNATURE MOVE:** Lebendige Materials — langsam driftender Ambient-Mesh (60s,
  prefers-reduced-motion respektiert), den die Glas-Karten sichtbar brechen; in 3D ist die
  direkte Manipulation des physischen Teils die Signature Interaction: links drehen, rechts/Shift
  verschieben, Rad zoomen, Explosionsregler trennt die beiden Materialien ohne Transition-Overkill.
- **FINISH:** "unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance"

## Harness-Hinweise (disclosed)

- finish-reviewer/documenter-Agenten existieren in diesem Harness (Vibe) nicht →
  pragmatisches Selbst-Review gegen reference/craft-floor.md, DESIGN.md manuell am Ende.
- `impeccable shot` feuert bei WASM-Apps vor dem Mount (nur CSS-Hintergrund im Bild);
  Captures laufen deshalb über die CDP-Pipeline mit explizitem Wait (Light/Dark via
  Emulation.setEmulatedMedia), Ablage in .impeccable/review/ (runtime state, nicht committed).
- Detektor-Fund "overused-font: Inter" ist per begründeter Ignore-Regel in
  .impeccable/config.json entschärft: Gepinnter Apple-HIG-Brief verlangt SF-Metrics,
  SF Pro ist nicht redistributable, Inter ist der OFL-Standard-Match.
- Leptos rendert Komponenten zur Laufzeit; Live-Fallbacks erfolgen über separate
  HTML-Preview-Dateien unter .impeccable/live/. Frühere Accepts wurden manuell gemergt.
