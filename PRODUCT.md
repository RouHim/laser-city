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

Workflow: Ortssuche → Ausgabegröße (Breite × Höhe in mm) und Ausschnitt-Breite in m → Layer und physische Schneidegeometrie einstellen → Live-Vorschau → Zweiblatt-Export (Laser) oder STL-Einzeldatei-Export (3D-Druck) → Import in xTool Studio bzw. Slicer → Holz → Laser bzw. Filament → Druck. Stilreferenz (vom User als verbindlich genannt): Etsy-"Wood City"-Produkte — minimalistische Straßenkarten auf Holz, oft mit Stadtname; konkret freigegeben ist der Bild-Look des Walthamstow-Referenzbildes aus dem User-Chat (schwarze Oberseite, Straßen als Material-Stege mit Klassenbreiten, ausgesparte Blöcke/Gewässer, breiter Rahmen, Namensschild mit Serife). Der freigegebene private Export enthält optional nur den Kurznamen, keine GPS-Daten und keine ODbL-Attribution; der HTML-Footer und die Resources weisen weiterhin auf OpenStreetMap/ODbL hin.

## Capabilities and Constraints

- Fünf Layer (Straßen, Gewässer, Gebäude, Parks, Bahnlinien), einzeln schaltbar; Standard-Ansicht: nur Straßen + Wasser (minimalistischer Etsy-Look)
- Oberseite mit einer manuellen, positiven endlichen Materialdicke in mm (Standard 3 mm); die Materialauswahl (standardmäßig ID 1, 3 mm Lindensperrholz) liefert nur ein sichtbar überschreibbares Preset und warnt bei Abweichungen. Separate, nur schneidende Rückseite aus Wellpappe (ID 1424, 3,5 mm), je Seite 1 mm kleiner
- Bild-Look (verbindlich seit Grilling-Runde zum Walthamstow-Referenzbild): Straßen werden zu Stegen, deren Breite der OSM-Straßenklasse folgt (Hauptstraßen 2,4 mm, tertiary 1,8 mm, Wohnstraßen 1,4 mm, Service/Feldwege 1,0 mm bei Faktor 1), global skaliert mit genau einem Breitenfaktor 0,25–2,0 (Standard 1; effektive Steg- und Brückenbreiten mindestens 0,5 mm); Bahnlinien erhalten fest 1,0 mm (sie tragen kein highway-Tag); geschlossene Gebäude bleiben solide Inseln; Gewässer und Parks werden als Negativfläche ausgeschnitten (fallen heraus, helle Rückseite scheint durch) — offene Flussmittellinien (waterway) werden im Bild-Look bewusst nicht gezeichnet, und die Negativflächen schneiden nur Gebäude-Inseln (bei ausgeschalteten Gebäuden ändern die Gewässer/Parks-Schalter die Geometrie nicht)
- Rahmen 2–10 mm (Standard 6 mm) direkt an der Schnittkante, ohne Schraffur oder Rahmen gravieren; Lücken bis 3 mm werden überbrückt, nicht erreichbare Komponenten mit Preview-Warnung weggelassen
- Optionaler Stadtname ausschließlich als kurze Ortsbezeichnung mittig am unteren Rahmen: integrierte Schild-Verbreiterung des Rahmens nach innen mit optionalem, nichtnegativem Offset nach oben; das Schild bleibt durchgehend unten mit dem Rahmen verbunden und warnt beim Eintritt in den Kartenbereich. Buchstaben bleiben Kontur-Ausschnitte der vorhandenen Schriften (Stencil standardmäßig; DejaVu Serif klassisch mit 0,6-mm-Stegbrücken für Zähler); kleine Cap-Höhen erhalten einen nichtblockierenden 3D-Druck-Hinweis (0,4-mm-Düsenannahme, etwa 0,8 mm Strichstärke); kein GPS und keine ODbL-Attribution in den privaten Exportdateien
- Exportformate in dieser Reihenfolge: .xcs zuerst, dann .xs, dann SVG, dann STL; .xcs/.xs/SVG jeweils als eigenes Oberseiten-/Rückseitenpaar mit unterschiedlichen Dateinamen, STL als einzelne Datei `{stem}-top.stl` nur der Oberseite, optional horizontal gespiegelt als `{stem}-top-mirrored.stl` (Binary STL, mm, watertight, für den 3D-Druck in einen Bilderrahmen — die Rahmen-Rückwand liefert den Kontrast, es gibt kein gedrucktes Rückblatt); mm-genau; Ausgabegröße (Breite × Höhe) frei einstellbar 100–1000 mm je Achse plus Rahmenformate-Presets (300×200, 400×300, 500×400, 700×500 mm); Kartenausschnitt: Breite in Metern frei einstellbar (Presets 1000/2000/5000, max. 5000 m), die Ausschnitt-Höhe ergibt sich aus dem Ausgabeformat (ebenfalls max. 5000 m) — gleichmäßiger Maßstab, keine Verzerrung; STL-Extrusionsstärke folgt der manuellen Materialdicke (Standard 3 mm); die Spiegelung verändert weder Preview noch Laser-Exporte. Share-URL-Schema v=2 (Parameter span_width/width_mm/height_mm sowie optional thickness_mm, plaque_offset_y_mm und mirror_stl, ohne Rückwärtskompatibilität zu v=1)
- Live-Vorschau rendert aus denselben Vektordaten wie der Export (WYSIWYG, kein Tile-Server)
- Interactive `2D | 3D` layer preview, with 2D remaining the default: the 3D view extrudes the exact same `CutoutGeometry` as the export into the selected real sheet thicknesses, including cut-through holes and the centered 1 mm backing inset. Independent top/backing visibility, an exploded-view slider, left-drag rotate, right-drag/Shift-drag pan, wheel zoom, and a keyboard-accessible reset button are included. Updates are debounced without geometry simplification. Materials are schematic two-color lighting/shadow previews only: no textures, invented road/water/building heights, engraving, or laser-power simulation. The first version has mouse-only camera gestures.
- Kein Login, keine Datenbank, lokaler Betrieb als ein Binary; Backend proxyt OSM-APIs mit In-Memory-Cache und Rate-Limit (Nominatim-Policy: Proxy + Caching Pflicht, max. 1 Anfrage/s pro Anwendung)
- Technische Spec des Users: Rust only, wenige Crates (jeweils latest stable), alle statischen Dateien ins Binary eingebettet, RustTLS statt OpenSSL, `tracing` statt `println!`, kein `unwrap`/`expect` in Nicht-Test-Code, actionable Fehler in der UI, kleine fokussierte Dateien ohne tiefe Modul-Verschachtelung, SOLID, YAGNI, TDD/BDD, `cargo fmt` + `cargo clippy` Pflicht am Ende

## Brand Commitments

Name: **laser-city**. Code-Lizenz: MIT. OSM-Daten stehen unter ODbL; die Attribution bleibt im HTML-Footer und in den Resources erhalten, nicht im freigegebenen privaten Export. Verbindliche Stilreferenz für die Export-Ergebnisse: Etsy-"Wood City"-Holzkarten (vom User genannt), konkret der Bild-Look des Walthamstow-Referenzbildes (User-Chat, in Grilling-Runden freigegeben). **UI-Stil gepinnt** (User-Worte: "für den style folge einfach"): Apple Human Interface Guidelines — https://developer.apple.com/design/human-interface-guidelines/materials und https://developer.apple.com/design/ — inkl. Materials (Glas/Blur), System-Font-Space und Apple-Designsprache für die Web-UI.

## Evidence on Hand

- Marktrecherche-Chat: https://chat.mistral.ai/work/20733992-ab14-4c98-a76e-606ac56047de (CityPlot AGPL-3.0, VectorCity MIT, City Roads MIT, QGIS + QuickOSM + Inkscape)
- xTool Studio unterstützt laut FAQ sowohl .xcs als auch .xs: https://www.xtool.com/pages/software
- .xcs-Format-Doku der Community: https://kerfview.com/xcs-file-format/ ; Python-Referenz-Writer: github.com/whodafloater/xtool_xcs, github.com/RichardMcQuiston01/unofficial-xcs-writer-py
- Etsy-Suche "wood city" als Stilreferenz (automatisierter Abruf blockiert; Beschreibung stammt vom User)
- Walthamstow-Referenzbild (User-Chat) als konkreter Bild-Look: klassenbasierte Straßenbreiten, Negativflächen für Wasser/Parks, 6-mm-Rahmen, integrierte Namensschild-Verbreiterung mit ausgestanzter Serife

## Product Principles

1. Fertige Datei statt Bastel-Workflow: Der Export muss ohne Nachbearbeitung in xTool Studio laserbereit sein.
2. Minimalistischer Default (Etsy-Look), volle Layer-Kontrolle auf Wunsch.
3. OSM-Infrastruktur sparsam und policy-konform nutzen (Proxy, Cache, Rate-Limit, eigener User-Agent).
4. YAGNI: nur das bauen, was der Laser-Workflow wirklich braucht.

## Accessibility & Inclusion

Deutschsprachige UI mit klaren Labels und verständlichen Fehlermeldungen (Spec: Fehler müssen in der UI actionable sein). Tastaturbedienbarkeit der Formulareals Selbstverständlichkeit.
