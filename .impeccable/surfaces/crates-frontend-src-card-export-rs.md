---
version: 1
slug: "crates-frontend-src-card-export-rs"
primary_target: "crates/frontend/src/card_export.rs"
related_targets: ["crates/frontend/src/app.rs","crates/frontend/src/model.rs","crates/frontend/src/export.rs","crates/frontend/style.css"]
---

# Surface Brief: Export-Karte (8 · Export) — Material-Picker

Scope: crates/frontend/src/card_export.rs und die zugehörigen Regeln in
crates/frontend/style.css. Mode: Operate — bestehendes DOM, deutsche Copy,
natives Select und Exportfunktion bleiben erhalten.

## Direction contract

- **THESIS:** Die Export-Karte bleibt ein ruhiges macOS-artiges Werkzeug. Das
  Material-Select soll lange Katalognamen ohne Overflow darstellen. Refused:
  eigene Dropdown-Widgets, Icon-Decoration oder eine neue Farbwelt.
- **OWN-WORLD:** Apple-HIG-Materialien, vorhandene Fill-/Separator-Tokens,
  Inter, 9px Control-Radien und der bestehende width-row-Rhythmus. Das native
  Select bleibt tastaturbedienbar und sein Popup plattformkonform.
- **STORY:** Nutzer wählt optional ein Material und exportiert danach .xcs,
  .xs oder SVG. Lange Materialnamen dürfen die Export-Section nicht verbreitern.
- **FIRST VIEWPORT:** Label "Material" und Select stehen über den drei Export-
  Buttons. Nach Live-Accept 856b4ffc bleibt die Zeile erhalten: Label flex-fixed,
  Select `flex: 1 1 0`, `min-width: 0`, `width: 0`, `max-width: 100%` und
  Ellipsis bei Overflow.
- **FORM:** Gepinnte Apple-HIG-Richtung und ausdrücklicher User-Accept für
  "Flex + Ellipsis"; keine neue World und kein Roll. seed: none (pinned).
- **FINISH:** "unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance"

## Verification

- Select und Label bleiben innerhalb der 380px-Kontrollspalte und ihrer Card.
- Katalog mit 44 Optionen, Default "— kein Material —" und Disabled-Zustände
  bleiben unverändert; keine Änderung an card_export.rs oder Exportlogik.
- Mechanischer Accept scheiterte an Source-Markern; Variante 1 wurde manuell
  aus der gelesenen Preview in style.css gemergt.
