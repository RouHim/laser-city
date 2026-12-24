---
version: 1
slug: "crates-frontend-style-css"
primary_target: "crates/frontend/style.css"
related_targets: ["crates/frontend/src/app.rs"]
---

# Surface Brief: laser-city Frontend

Scope: crates/frontend (style.css, index.html, app.rs) — Optik nach Apple HIG,
DOM/Funktion bleiben unverändert. Mode: Operate.
Audience/Scene: User an seinem Desktop, Abend-Werkstatt, lange Sessions
→ Light/Dark folgt dem System (prefers-color-scheme), beide voll ausgearbeitet.

## Direction contract

- **THESIS:** Die App soll sich wie eine native macOS-App anfühlen — Apple HIG mit echten
  Materials, SF-artiger Typografie, ruhiger Dichte. Refused: generischer Dashboard-Look
  (flache Weißkarten, harte Border, System-Font-Fallback auf Linux) und eine plump
  wirkende kleingeschriebene Wortmarke mit Bindestrich.
- **OWN-WORLD:** Apple-Systempalette (Label/Secondary-Grau, Systemblau #007aff / #0a84ff,
  systemFills rgba(120,120,128,…)), transluzente Karten mit blur(30px) saturate(180%) über
  einem farbigen Ambient-Mesh (macOS-Wallpaper-Art), gruppierte Listen mit runden Hover-Zeilen
  (macOS System Settings), Pill-Segmented-Control, Large-Title-Hierarchie. Inter als selbst
  gehosteter SF-Pro-Ersatz (OFL, Variable Font) — Grund: gepinntes World verlangt SF-Metrics,
  SF Pro ist nicht redistributable, Inter ist der OFL-lizenzierte Standard-Match.
- **STORY:** Ort suchen → Ausschnitt/Breite/Layer einstellen → optional Textblock und
  Material wählen → Live-Vorschau auf "Papier" → .xcs/.xs/.svg exportieren. Alles in einem
  Fenster; die Glas-Karten lassen den Arbeitsbereich als schwebende Ebene über dem Desktop
  spürbar werden.
- **FIRST VIEWPORT:** Header nur mit Large Title (Subtitle durch manuellen UI-Apply entfernt); zweispaltig: links 380px-Kontrollspalte
  (Suchen, Einstellungen, Export als gruppierte Material-Karten), rechts sticky Vorschau-Karte
  mit Papier-Fläche; Primary Action "Suchen" am Suchfeld. Die angezeigte Wortmarke ist nach
  Live-Accept 68befadb **Laser City** (Title Case mit Leerzeichen), Inter 600, -0.015em,
  line-height 1.15, nowrap und text-wrap balance; Produkt- und Repository-Name bleibt laser-city.
- **FORM:** Gepinnte Richtung, kein Roll. User-Worte: "für den style folge einfach:
  https://developer.apple.com/design/human-interface-guidelines/materials und
  https://developer.apple.com/design/" (PRODUCT.md Brand Commitments), im Chat bestätigt:
  "Optik (Apple-Look)". Wortmarken-Richtung durch User-Prompt und Accept entschieden.
  seed: none (pinned).
- **SIGNATURE MOVE:** Lebendige Materials — langsam driftender Ambient-Mesh (60s,
  prefers-reduced-motion respektiert), den die Glas-Karten sichtbar brechen; Mikro-Interaktion
  Button-active scale(0.97).
- **FINISH:** "unreviewed and undocumented is unfinished; this build ends with the finish
  review, the verdict, DESIGN.md, and every shipping raster carrying its provenance"

## Harness-Hinweise (disclosed)

- finish-reviewer/documenter-Agenten existieren in diesem Harness (Vibe) nicht →
  pragmatisches Selbst-Review gegen reference/craft-floor.md, DESIGN.md manuell am Ende.
- `impeccable shot` feuert bei WASM-Apps vor dem Mount (nur CSS-Hintergrund im Bild);
  Captures liefen deshalb über die CDP-Pipeline mit explizitem Wait (Light/Dark via
  Emulation.setEmulatedMedia), Ablage in .impeccable/review/ (runtime state, nicht committed).
- Detektor-Fund "overused-font: Inter" ist per begründeter Ignore-Regel in
  .impeccable/config.json entschärft: Gepinnter Apple-HIG-Brief verlangt SF-Metrics,
  SF Pro ist nicht redistributable, Inter ist der OFL-Standard-Match (Brief schlägt
  Pattern-Warning laut new-work.md/craft-floor.md).
- Leptos rendert Komponenten zur Laufzeit; Live-Fallbacks erfolgen über separate
  HTML-Preview-Dateien unter .impeccable/live/. Der mechanische Accept konnte deren
  Marker nicht auflösen; Accepts 68befadb und 856b4ffc wurden deshalb manuell in
  app.rs/style.css gemergt. Der manuelle Applier lief inline, da dieser Harness
  keinen dedikierten Applier-Agenten bereitstellt.
