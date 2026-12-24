# Bericht: Material-Repräsentation in .xcs (xTool Studio 36.2.0 / App 1.11.9, M1 10W)

Read-only-Recherche. Alle Probe-Artefakte liegen in `probe/` (gitignored). Quellcode unverändert, keine Commits.

## Ergebnis in Kürze

`material: 0` + leeres `customProjectData` => Studio zeigt "Unknown Material" (id=0 ist ein eingebauter Sentinel).
Damit Studio ein echtes Material anzeigt, muss `generate_xcs` schreiben:

1. `device.data.value[<canvasId>].data.LASER_PLANE.material = <numerische Material-ID>` (z. B. `1`)
2. `device.data.value[<canvasId>].data.LASER_PLANE.thickness = <mm>` (z. B. `3`)
3. `device.customProjectData.materialNameMap[<canvasId>] = {"id": <id>, "name": {"en": ..., "de": ...}, "thickness": <mm>}`

`device.materialList` und `device.materialTypeList` bleiben `[]` — Studio schreibt sie beim Speichern ebenfalls leer.
Per-Display-Blöcke dürfen auf `materialType: "customize"` mit eigenen power/speed bleiben; das Material etikettiert die Canvas und liefert offizielle Empfehlungen.

**Empirisch verifiziert per CDP:** Handgebautes `probe/probe-mat-test.xcs` (nur die 3 Änderungen oben) in Studio 36.2.0 geöffnet => UI zeigt `Material: 1/8"(3mm) Basswood Plywood` statt "Unknown Material". Ohne `materialNameMap` (nur ID+thickness) wird der Name online/aus Cache ebenfalls aufgelöst; `materialNameMap` ist die offline-sichere Variante und exakt das, was Studio selbst schreibt.

## Exakte JSON-Pfade (Legacy-.xcs)

| Feld | JSON-Pfad | Beispiel (Basswood) |
|---|---|---|
| Material-ID | `device.data.value[<canvasId>][1].data.LASER_PLANE.material` | `1` |
| Dicke | `device.data.value[<canvasId>][1].data.LASER_PLANE.thickness` | `3` |
| Durchmesser | `...LASER_PLANE.diameter` | `null` (flach) |
| Umfang | `...LASER_PLANE.perimeter` | `null`; bei diameter: `round(diameter*π*10)/10` |
| Name-Map | `device.customProjectData.materialNameMap[<canvasId>]` | `{"id":1,"name":{"en":"1/8\"(3mm) Basswood Plywood","de":"3mm Lindensperrholz",...},"thickness":3}` |
| Materialliste | `device.materialList` | immer `[]` |
| Materialtyp-Liste | `device.materialTypeList` | `[]` (füllt sich nur mit nicht-customize/official materialType-IDs der Displays) |
| Pro Display | `device.data.value[<canvasId>][1].displays.value[<displayId>][1].data.<PROCESSING_TYPE>.materialType` | `"customize"` (oder `"official"`) |
| Pro Display Params | `...data.<PROCESSING_TYPE>.parameter.customize` | `{"power":80,"speed":10,"repeat":1,"enableKerf":false,"kerfDistance":0}` |

`device.data.value` ist eine Map als `[[canvasId, {mode, data:{LASER_PLANE:{...}}, displays:{dataType:"Map",value:[[displayId,{...}]]}}]]`.

## Material-IDs für den M1 (deviceCode `MLM`, extId `M1`)

Aus dem IndexedDB-Cache der lokalen Studio-Installation extrahiert (52 Katalogeinträge; 14 mit M1-Parametersets `materialId@MLM`, jeweils für Laserleistung 5W und 10W):

| ID | Name (en) | Dicke mm | M1-Params |
|---|---|---|---|
| 1 | 1/8"(3mm) Basswood Plywood | 3 | ja |
| 8 | 1/8"(3mm) Walnut Plywood | 3 | ja |
| 174 | 1.8mm Round Stainless Steel Dog Tag | 1.5 (dia 38) | ja |
| 970 | 1/8"(3mm) Black Acrylic | 3 | ja |
| 985 | 1/64"(0.2mm) Black Metal Business Card | 0.2 | ja |
| 1022 | Holographic Self-Adhesive | 0 | nur KNIFE_CUT |
| 1119 | Brown to Gold Laserable PU Leather | 0.5 | ja |
| 1122 | 1/8"(3mm) Pine Ponderosa Plywood | 3 | ja |
| 1139 | 1/8"(3mm) Cherry Plywood | 3 | ja |
| 1147 | Kraft Paper-9oz(300g) | 0 | ja |
| 1400 | Rock Stone | 4.5 | ja |
| 1424 | Corrugated Cardboard | 3.5 | ja |
| 1650 | Hexagon White Marble and Wood Coasters | 10 | ja |
| 1657 | A4 Colored Cardboard | 0 | nur KNIFE_CUT |

Weitere Katalog-IDs ohne gecachte M1-Params u. a.: 145 (Round Cork Coasters, 5mm), 1118 (Black->Silver PU Leather), 1135, 1137 (Birch Plywood), 1423 (MDF Board), 2076 (Yellow Felt), 3666/3667 (DTF Film), 3669+ (Metalle für F1/X1)... Vollständige Liste: `probe/m1-material-catalog.json`.

Beispiel offizielle M1-10W-Empfehlungen für ID 1 (Basswood 3mm), LASER_PLANE (aus `1@MLM`-machineParas):
- VECTOR_CUTTING: power=100, speed=6, repeat=1
- VECTOR_ENGRAVING: power=60, speed=60, repeat=1
- FILL_VECTOR_ENGRAVING: power=50, speed=200, density=100
- BITMAP_ENGRAVING: power=40, speed=180, density=100

## Woher die Auswahlliste in der App kommen kann

1. **Embedded-Katalog (empfohlen, offline-fähig):** `probe/m1-material-catalog.json` enthält ID, Name (en/de u. a.), thickness, diameter, category und die M1-machineParas. In die App einbetten (z. B. als JSON-Asset in `crates/shared`).
2. **Zur Laufzeit aus Studio übernehmen:** Katalog liegt in `~/.config/xTool Studio/IndexedDB/atomm_renderer_0.indexeddb.leveldb` (LevelDB+Snappy+V8-serialisiert; Extraktor: `probe/extract-idb3.mjs`). Oder xTool-Cloud-API (die Studio-App fetched `materialList`/`machineParas` bei Materialwahl nach).
3. Community-Referenz: `unofficial-xcs-writer-py` `materials.py` (echte Studio-Exporte; bestätigt IDs 1, 970, 1137, 2514 und die materialNameMap-Semantik).

## Konkreter Implementierungsvorschlag `crates/shared/src/xcs_writer.rs`

```rust
pub struct XcsMaterial {
    pub id: u64,                                  // z. B. 1
    pub name: Map<String, Value>,                 // {"en": "...", "de": "..."} (Locale-Map)
    pub thickness_mm: f64,                        // z. B. 3.0
    pub diameter_mm: Option<f64>,                 // nur Rundmaterial
}

pub struct XcsOptions {
    // ...bestehende Felder...
    pub material: Option<XcsMaterial>,
}
```

In `generate_xcs` (aktuelle Stelle: `"LASER_PLANE": {"material": 0, "thickness": null, ...}` und `"customProjectData": {}`):

```rust
let (material_id, thickness, diameter, perimeter) = match &options.material {
    Some(m) => (
        json!(m.id),
        json!(m.thickness_mm),
        json!(m.diameter_mm),
        json!(m.diameter_mm.map(|d| (d * std::f64::consts::PI * 10.0).round() / 10.0)),
    ),
    None => (json!(0), json!(null), json!(null), json!(null)),
};

let custom_project_data = match &options.material {
    Some(m) => json!({"materialNameMap": {canvas_id.clone(): {
        "id": m.id, "name": m.name, "thickness": m.thickness_mm,
    }}}),
    None => json!({}),
};
```

- `materialList: []` und `materialTypeList: []` unverändert leer lassen (Studio-Verhalten).
- Per-Display `operation_block`/`fill_operation_block` dürfen `materialType: "customize"` behalten; optional bei gesetztem Material die offiziellen M1-Werte aus dem Katalog als Defaults für power/speed/density verwenden.
- Dateiformat-Hinweis: Studio 36.2.0 markiert .xcs als "legacy" und speichert beim Speichern als .xs (ZIP: `project.json`, `devices/device-MLM-1.json`, `profiles.json`, `canvases/<id>.json`). Das Lesen von .xcs mit obigen Feldern funktioniert weiterhin einwandfrei (verifiziert).

## CDP-Probe: Durchgeführte Schritte (Nachvollziehbarkeit)

1. `onlineMaterialStore.useMaterial({id: 1, canvasId})` im laufenden probe-Tab => Workspace-Device-Config (`loadDeviceConfig('MLM-1')`) zeigte `material:1, thickness:3`, `customProjectData.materialNameMap`, 5 Patches `source:"material"` mit `materialType:"official"`, `paramSchemeId`, und Overrides in offiziellen M1-10W-Werten.
2. `projectStore.projectSave(false, {needsPathPicker:false})` => schrieb `probe/probe.xs` (ZIP). Entpackt unter `probe/probe-xs-extracted/`; `devices/device-MLM-1.json` = Ground Truth der Studio-Schreibrichtung. `probe/probe.xcs` blieb unverändert.
3. Gegenprobe Leserichtung: `probe/probe-mat-test.xcs` (handgebaut, nur ID+thickness+materialNameMap) in neuem Tab geöffnet => UI zeigt "1/8\"(3mm) Basswood Plywood". `probe/probe-mat-test2.xcs` (ohne materialNameMap) => Name wird ebenfalls aufgelöst (online/Cache).
4. Aufgeräumt: probe-Tab auf `useMaterial({id:0})` zurückgesetzt (UI wieder "Unknown Material"), Test-Tabs geschlossen. Original `probe/probe.xcs` unverändert (Backup: `probe/probe-original-backup.xcs`).

## Artefakte in probe/

- `m1-material-catalog.json` — 52 Materialien + M1-machineParas
- `material-1.json` — voller Katalogeintrag Basswood (ID 1)
- `material-1-MLM.json` — vollständiges M1-Parameterset für ID 1
- `probe-mat-test.xcs` / `probe-mat-test2.xcs` — verifizierte Testdateien
- `probe.xs` + `probe-xs-extracted/` — von Studio selbst geschriebene Referenz (.xs)
- `extract-idb3.mjs` — LevelDB/Snappy/V8-Extraktor für den Studio-IndexedDB-Cache
- `cdp-eval.mjs`, `cdp-open-file.mjs`, `cdp-closetab.mjs`, `expr-*.js` — CDP-Werkzeuge
- `studio-ext/M1/` — extrahierte M1-Extension (index.js, tuner.json)
