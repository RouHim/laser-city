---
version: 1
slug: "crates-frontend-src-card-settings-rs"
primary_target: "crates-frontend-src-card-settings-rs"
related_targets: []
---

---
version: 1
slug: "crates-frontend-src-card-settings-rs"
primary_target: "crates/frontend/src/card_settings.rs"
related_targets: ["crates/frontend/src/app.rs","crates/frontend/src/model.rs","crates/frontend/src/cutout_model.rs","crates/frontend/style.css"]
---

# Surface Brief: Einstellungen (2–6) — Bild-Look-Schneidegeometrie

Scope: crates/frontend/src/card_settings.rs, app.rs, model.rs, cutout_model.rs
und die zugehörigen Regeln in crates/frontend/style.css. Mode: Operate —
bestehendes Apple-HIG-DOM, NumberField-Muster und deutsche Copy bleiben
erhalten; die freigegebenen Bild-Look-Parameter ersetzen die alten
Stegbreiten-Felder.

## Direction contract

- **THESIS:** Die Einstellungen machen den physischen Bild-Look steuerbar:
  rechteckiger Kartenausschnitt (Breite × Höhe), Straßenbreiten nach
  Straßenklasse mit einem globalen Breitenfaktor, 6-mm-Standardrahmen und
  ein ausgestanztes Namensschild. Refused: Konfigurationsdialoge pro
  Straßenklasse, neue Widget-Typen, eine neue Farbwelt, Gravur-Modi.
- **OWN-WORLD:** Apple-HIG-Materialien, vorhandene Fill-/Separator-Tokens,
  Inter, 9px Control-Radien, bestehender width-row-/segmented-Rhythmus und
  ruhige Inline-Hinweistexte. Native Inputs bleiben tastaturbedienbar.
- **STORY:** Nutzer stellt Ausschnitt Breite/Höhe in Metern ein (Presets
  1000/2000/5000), wählt die Ausgabebreite, schaltet Layer (Gewässer und
  Parks werden als Aussparung geführt), skaliert alle Stegbreiten mit dem
  Breitenfaktor (0,5–2,0, Standard 1), setzt die Rahmenbreite (Standard
  6 mm) und stanzt optional den kurzen Ortsnamen als Schild in den unteren
  Rahmen. Fehlermeldungen nennen Problem und Recovery auf Deutsch.
- **FIRST VIEWPORT:** In der linken Kontrollspalte stehen die beiden
  Ausschnitt-Felder übereinander über der Ausgabebreite; der Breitenfaktor
  ersetzt das alte Stegbreiten-Feld an derselben Position in Sektion 5.
- **FORM:** Gepinnte Apple-HIG-Richtung und ausdrücklicher User-Accept für
  den Bild-Look (Grilling-Runden, „Passt"); lokale Erweiterung ohne Roll.
  seed: none (pinned).
- **FINISH:** "unreviewed and undocumented is unfinished; this build ends
  with the finish review, the verdict, DESIGN.md, and every shipping raster
  carrying its provenance"

## Verification

- craft-floor.md self-review durch den umsetzenden Agenten (Copy: deutsche,
  knappe Texte, Fehler mit Recovery; Controls: eigene aria-labels je
  Ausschnitt-Feld; States: ungültige Eingaben bleiben im Feld sichtbar).
- Frische Renders via `impeccable shot` waren in dieser Session nicht
  möglich (trunk nicht installiert, kein Frontend-Build); Substitution
  disclosed im Session-Abschluss. Nachholen, sobald trunk verfügbar ist.
- `cargo test -p laser-city-frontend` (50 Tests) und Clippy grün.
