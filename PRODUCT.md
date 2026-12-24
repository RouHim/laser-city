# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Stack

delegated: Vom User in der Anforderungsrunde vorgegeben — Rust-Workspace mit drei Crates: `shared` (OSM-Modell, Geo-Mathe, SVG-/XCS-Generierung, auf nativ und wasm32 kompilierbar), `server` (axum-Backend, nativ), `frontend` (Leptos 0.8 CSR, wasm32, Build via trunk).

## Users

Primärnutzer: der Betreiber selbst — Hobby-Laser-Enthusiast mit xTool-Maschine, der personalisierte Stadtkarten-Wandbilder aus Holz fertigt. Situation: am Rechner zu Hause, direkt vor dem Laser-Workflow in xTool Studio. Deutschsprachig.

## Product Purpose

Aus OpenStreetMap-Daten fertige Laser-Vorlagen für Städte erzeugen: Ort suchen, Kartenausschnitt wählen, Layer schalten, fertige xTool-Projektdatei (.xcs/.xs) oder SVG exportieren — ohne Umwege über QGIS/Inkscape. Erfolg heißt: Der Export lässt sich direkt in xTool Studio öffnen und ohne Nachbearbeitung lasern.

## Positioning

Direkter .xcs/.xs-Export mit pro Layer vorbelegten Laser-Operationen. Bestehende Open-Source-Tools (CityPlot, VectorCity, City Roads) exportieren nur SVG; der QGIS-Workflow erfordert manuelle Nachbearbeitung in Inkscape.

## Operating Context

Workflow: Ortssuche → Ausschnitt und Größe in mm → Layer togglen → Live-Vorschau → Export → Import in xTool Studio → Holz → Laser. Stilreferenz (vom User als verbindlich genannt): Etsy-"Wood City"-Produkte — minimalistische Straßenkarten auf Holz-Quadraten, oft mit Stadtname und Koordinaten. ODbL-Attributionspflicht für OSM-Daten ("© OpenStreetMap contributors") wird über den optionalen Textblock im Export erfüllt.

## Capabilities and Constraints

- Fünf Layer (Straßen, Gewässer, Gebäude, Parks, Bahnlinien), einzeln schaltbar; Standard-Ansicht: nur Straßen + Wasser (minimalistischer Etsy-Look)
- Textblock (Stadtname, Koordinaten, ODbL-Attribution) optional ein-/ausblendbar, als Pfade exportiert (importfest in xTool Studio)
- Exportformate in dieser Reihenfolge: .xcs zuerst, dann .xs, dann SVG; mm-genau; Größe frei einstellbar plus Presets (10×10, 20×20, 30×30 cm)
- Optional zuschaltbarer quadratischer Schneiderahmen; Laser-Operationen pro Layer vorbelegt (in der App umstellbar, in Studio überschreibbar)
- Live-Vorschau rendert aus denselben Vektordaten wie der Export (WYSIWYG, kein Tile-Server)
- Kein Login, keine Datenbank, lokaler Betrieb als ein Binary; Backend proxyt OSM-APIs mit In-Memory-Cache und Rate-Limit (Nominatim-Policy: Proxy + Caching Pflicht, max. 1 Anfrage/s pro Anwendung)
- Technische Spec des Users: Rust only, wenige Crates (jeweils latest stable), alle statischen Dateien ins Binary eingebettet, RustTLS statt OpenSSL, `tracing` statt `println!`, kein `unwrap`/`expect` in Nicht-Test-Code, actionable Fehler in der UI, kleine fokussierte Dateien ohne tiefe Modul-Verschachtelung, SOLID, YAGNI, TDD/BDD, `cargo fmt` + `cargo clippy` Pflicht am Ende
- Explizit unentschieden: konkrete Standard-Operation je Layer (Vorschlag folgt im Plan), Technik der Text-zu-Pfad-Wandlung (Single-Stroke-Schrift vs. eingebettete Open-Font)

## Brand Commitments

Name: **laser-city**. Code-Lizenz: MIT. OSM-Daten stehen unter ODbL (Attribution im Export, siehe oben). Verbindliche Stilreferenz für die Export-Ergebnisse: Etsy-"Wood City"-Holzkarten (vom User genannt). **UI-Stil gepinnt** (User-Worte: "für den style folge einfach"): Apple Human Interface Guidelines — https://developer.apple.com/design/human-interface-guidelines/materials und https://developer.apple.com/design/ — inkl. Materials (Glas/Blur), System-Font-Space und Apple-Designsprache für die Web-UI.

## Evidence on Hand

- Marktrecherche-Chat: https://chat.mistral.ai/work/20733992-ab14-4c98-a76e-606ac56047de (CityPlot AGPL-3.0, VectorCity MIT, City Roads MIT, QGIS + QuickOSM + Inkscape)
- xTool Studio unterstützt laut FAQ sowohl .xcs als auch .xs: https://www.xtool.com/pages/software
- .xcs-Format-Doku der Community: https://kerfview.com/xcs-file-format/ ; Python-Referenz-Writer: github.com/whodafloater/xtool_xcs, github.com/RichardMcQuiston01/unofficial-xcs-writer-py
- Etsy-Suche "wood city" als Stilreferenz (automatisierter Abruf blockiert; Beschreibung stammt vom User)

## Product Principles

1. Fertige Datei statt Bastel-Workflow: Der Export muss ohne Nachbearbeitung in xTool Studio laserbereit sein.
2. Minimalistischer Default (Etsy-Look), volle Layer-Kontrolle auf Wunsch.
3. OSM-Infrastruktur sparsam und policy-konform nutzen (Proxy, Cache, Rate-Limit, eigener User-Agent).
4. YAGNI: nur das bauen, was der Laser-Workflow wirklich braucht.

## Accessibility & Inclusion

Deutschsprachige UI mit klaren Labels und verständlichen Fehlermeldungen (Spec: Fehler müssen in der UI actionable sein). Tastaturbedienbarkeit der Formulareals Selbstverständlichkeit.
