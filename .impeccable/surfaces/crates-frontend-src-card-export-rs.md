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
related_targets: ["crates/frontend/src/app.rs", "crates/frontend/src/model.rs", "crates/frontend/src/export.rs", "crates/frontend/style.css"]
---

# Surface Brief: Export-Karte (8 · Export) — Material-Picker

Scope: crates/frontend/src/card_export.rs (DOM-Erweiterung der bestehenden
Export-Karte). Mode: Operate — bestehendes DOM, Copy und Funktion bleiben,
es kommt genau ein natives Control hinzu. Style-System (Apple HIG, gepinnt
in .impeccable/surfaces/crates-frontend-style-css.md) bleibt unverändert;
style.css ist nicht Teil dieses Scopes, vorhandene Klassen werden wiederverwendet.

## Direction contract

- **THESIS:** Die Export-Karte bleibt ein ruhiges Werkzeug der macOS-artigen
  App: ein beschriftetes natives Select über den Export-Buttons, das sich
  nahtlos in die bestehende Formularsprache (width-row-Rhythmus, hint-Text)
  einfügt. Refused: eigene Dropdown-Widgets, Icon-Decoration, farbliche
  Hervorhebung des neuen Controls.
- **Control:** natives `<select>` (Platform-Standard, tastaturbedienbar),
  Label "Material", erste Option "— kein Material —" (Default), danach
  Katalogeinträge als "name_de · Dicke mm". Deutsche UI-Copy.
- **States:** disabled wie die Export-Buttons koppeln (nur bei bereiter
  Vorschau exportierbar — Select selbst bleibt immer bedienbar), Fokusring
  erbt vom System; keine neuen Farben.
- **Copy:** Label nennt die Domäne ("Material"), Hint erklärt die Wirkung
  auf xTool Studio ("Unknown Material" ohne Auswahl).
