//! Reine Fachlogik und UI-Zustände des Frontends.
//!
//! Alle Funktionen hier sind frei von Framework- und I/O-Abhängigkeiten
//! und deshalb nativ testbar. Die wasm-spezifischen Teile (HTTP, Download)
//! liegen in `api`, `download` und `export`.

use std::collections::HashSet;

use laser_city_shared::bbox::LatLonBbox;
use laser_city_shared::error::GeoError;
use laser_city_shared::geometry::project_path;
use laser_city_shared::layer::{Layer, LayerStyle};
use laser_city_shared::layer_paths::LayerPaths;
use laser_city_shared::material::{XcsMaterial, find_material};
use laser_city_shared::mm_canvas::{MmCanvas, MmPoint};
use laser_city_shared::osm_model::LatLon;
use laser_city_shared::svg_generator::{SvgOptions, generate_svg};
use laser_city_shared::text_paths::{TextAlign, TextPathError, mm_to_projected, render_text};

use crate::dto::{BboxDto, GeocodeResult, MapResponse};

/// Zustand der Ortssuche.
#[derive(Clone, Debug, PartialEq)]
pub enum SearchState {
    Idle,
    Loading,
    Results(Vec<GeocodeResult>),
    Error(String),
}

/// Zustand der Kartendaten (`POST /api/map`).
#[derive(Clone, Debug, PartialEq)]
pub enum MapState {
    /// Kein Ort gewählt oder keine Layer aktiviert.
    Idle,
    Loading,
    Ready(MapResponse),
    Error(String),
}

/// Fertig gerenderte Vorschau-Daten.
#[derive(Clone, Debug, PartialEq)]
pub struct PreviewData {
    pub svg: String,
    pub width_mm: f64,
    pub height_mm: f64,
    pub way_count: usize,
}

/// Zustand der Live-Vorschau.
#[derive(Clone, Debug, PartialEq)]
pub enum PreviewState {
    /// Noch kein Ort ausgewählt.
    Empty,
    Loading,
    Error(String),
    Ready(PreviewData),
}

/// Rückmeldung nach einem Export-Klick.
#[derive(Clone, Debug, PartialEq)]
pub enum ExportStatus {
    Success(String),
    Error(String),
}

/// Alle Eingaben, die ein Export braucht (aus den UI-Signalen gelesen).
#[derive(Clone, Debug, PartialEq)]
pub struct ExportInput {
    pub place_name: String,
    pub bbox: BboxDto,
    pub width_mm: f64,
    pub response: MapResponse,
    pub enabled: HashSet<Layer>,
    pub show_frame: bool,
    pub text_lines: Vec<String>,
    /// Gewähltes Material für den XCS/XS-Export; `None` exportiert wie
    /// bisher ohne Material („Unknown Material“ in xTool Studio).
    pub material: Option<XcsMaterial>,
}

/// Sammelt die Export-Eingaben aus dem aktuellen UI-Zustand.
///
/// Die Bounding Box wird aus Orts-Zentrum und Ausschnitt-Größe abgeleitet
/// (nicht aus der rohen Nominatim-BBox). Fehler sind actionable deutsch
/// formuliert, damit sie direkt in der UI angezeigt werden können.
#[allow(clippy::too_many_arguments)] // flache Parameterliste wie handle_export
pub fn collect_export_input(
    place: Option<&GeocodeResult>,
    width_raw: &str,
    span_raw: &str,
    map_state: &MapState,
    enabled: &HashSet<Layer>,
    show_frame: bool,
    text_enabled: bool,
    material_id: Option<u32>,
) -> Result<ExportInput, String> {
    let place = place.ok_or_else(|| "Bitte zuerst einen Ort auswählen.".to_string())?;
    let width_mm = parse_width_mm(width_raw)?;
    let span_m = parse_span_m(span_raw)?;
    let bbox = build_bbox_around(place, span_m)?;
    if enabled.is_empty() {
        return Err("Bitte mindestens einen Layer aktivieren.".to_string());
    }
    let response = match map_state {
        MapState::Ready(response) => response.clone(),
        MapState::Loading => {
            return Err("Die Karte wird noch geladen – bitte einen Moment warten.".to_string());
        }
        MapState::Error(message) => return Err(message.clone()),
        MapState::Idle => return Err("Bitte zuerst einen Ort auswählen.".to_string()),
    };
    // Erst auflösen, wenn alle anderen Eingaben gültig sind, damit die
    // bisherigen Fehlermeldungen ihre Priorität behalten.
    let material = resolve_material(material_id)?;
    Ok(ExportInput {
        place_name: place.display_name.clone(),
        bbox,
        width_mm,
        response,
        enabled: enabled.clone(),
        show_frame,
        text_lines: if text_enabled {
            text_block_lines(place)
        } else {
            Vec::new()
        },
        material,
    })
}

/// Parst den Wert des Material-Selects: leer → kein Material,
/// numerisch → Material-ID, alles andere → kein Material (robust,
/// der Wert kommt aus den Katalog-Optionen).
pub fn parse_material_id(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed.parse::<u32>().ok()
}

/// Anzeige-Text einer Material-Option („Name · Dicke mm“).
pub fn material_option_label(material: &XcsMaterial) -> String {
    format!(
        "{} · {} mm",
        material.name_de,
        format_thickness_mm(material.thickness_mm)
    )
}

/// Formatiert eine Materialdicke für die Auswahlliste: ganze Millimeter
/// ohne Nachkommastelle, sonst mit deutschem Dezimalkomma.
fn format_thickness_mm(thickness_mm: f64) -> String {
    if thickness_mm.fract() == 0.0 {
        format!("{}", thickness_mm as i64)
    } else {
        format!("{thickness_mm}").replace('.', ",")
    }
}

/// Löst die gewählte Material-ID gegen den eingebetteten Katalog auf.
/// Unbekannte IDs werden als actionable Fehler gemeldet, damit nie
/// still ohne Material exportiert wird.
pub fn resolve_material(material_id: Option<u32>) -> Result<Option<XcsMaterial>, String> {
    match material_id {
        None => Ok(None),
        Some(id) => find_material(id).map(Some).ok_or_else(|| {
            format!(
                "Das gewählte Material (ID {id}) ist nicht im Katalog. \
                 Bitte ein anderes Material auswählen."
            )
        }),
    }
}

/// Deutsche Anzeigenamen der Layer in der Display-Reihenfolge.
pub fn layer_label(layer: Layer) -> &'static str {
    match layer {
        Layer::Roads => "Straßen",
        Layer::Water => "Gewässer",
        Layer::Buildings => "Gebäude",
        Layer::Parks => "Parks",
        Layer::Railways => "Bahnlinien",
        // Text ist kein Karten-Layer (keine Checkbox-Liste), aber für
        // exhaustive Matches und ggf. spätere Anzeigen benötigt.
        Layer::Text => "Textblock",
    }
}

/// Die standardmäßig aktivierten Layer (Straßen + Wasser).
pub fn default_enabled_layers() -> HashSet<Layer> {
    Layer::ALL
        .iter()
        .copied()
        .filter(Layer::is_enabled_by_default)
        .collect()
}

/// Parst die Breiten-Eingabe (akzeptiert auch deutsches Dezimalkomma)
/// und validiert sie als positive, endliche Millimeter-Angabe.
pub fn parse_width_mm(input: &str) -> Result<f64, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Bitte eine Ausgabebreite in mm eingeben.".to_string());
    }
    let normalized = trimmed.replace(',', ".");
    let value: f64 = normalized
        .parse()
        .map_err(|_| format!("„{trimmed}“ ist keine gültige Zahl. Bitte z. B. 200 eingeben."))?;
    if !value.is_finite() || value <= 0.0 {
        return Err(format!(
            "Breite {trimmed} mm ist ungültig: bitte eine positive Zahl eingeben."
        ));
    }
    Ok(value)
}

/// Maximales Ausschnitt-Maß pro Seite in Metern. Das Backend lehnt
/// größere Ausschnitte mit HTTP 400 ab („Der Kartenausschnitt ist zu
/// groß …: maximal sind 5 km × 5 km erlaubt“); die Prüfung hier gibt
/// sofort Feedback, ohne einen Request zu verbrennen.
pub const MAX_SPAN_M: f64 = 5000.0;

/// Parst die Ausschnitt-Eingabe (Kantenlänge in Metern, dezimales
/// Komma möglich) und validiert sie gegen das Backend-Limit.
pub fn parse_span_m(input: &str) -> Result<f64, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Bitte eine Ausschnitt-Größe in Metern eingeben.".to_string());
    }
    let normalized = trimmed.replace(',', ".");
    let value: f64 = normalized
        .parse()
        .map_err(|_| format!("„{trimmed}“ ist keine gültige Zahl. Bitte z. B. 2000 eingeben."))?;
    if !value.is_finite() || value <= 0.0 {
        return Err(format!(
            "Ausschnitt {trimmed} m ist ungültig: bitte eine positive Zahl eingeben."
        ));
    }
    if value > MAX_SPAN_M {
        return Err(format!(
            "Ausschnitt {trimmed} m ist zu groß: maximal {} m pro Seite.",
            MAX_SPAN_M as i64
        ));
    }
    Ok(value)
}

/// Baut den Karten-Ausschnitt um das Zentrum des gewählten Ortes.
///
/// Die rohe Nominatim-BBox des Suchergebnisses ist für den Laser viel
/// zu groß (z. B. Berlin ~44×54 km); stattdessen wird ein quadratischer
/// Ausschnitt mit Kantenlänge `span_m` um `lat`/`lon` gelegt
/// (Shared-API `LatLonBbox::around_center`, Lon-Spanne cos-korrigiert).
pub fn build_bbox_around(place: &GeocodeResult, span_m: f64) -> Result<BboxDto, String> {
    let bbox = LatLonBbox::around_center(place.lat, place.lon, span_m)
        .map_err(|e| geo_error_message(&e))?;
    Ok(BboxDto {
        south: bbox.south,
        west: bbox.west,
        north: bbox.north,
        east: bbox.east,
    })
}

/// Übersetzt einen [`GeoError`] in eine actionable deutsche Meldung.
pub fn geo_error_message(error: &GeoError) -> String {
    match error {
        GeoError::LatitudeOutOfRange(lat) => format!(
            "Breitengrad {lat} liegt außerhalb des Web-Mercator-Bereichs (±85,0511°). Bitte einen anderen Ausschnitt wählen."
        ),
        GeoError::InvalidBoundingBox => concat!(
            "Der Kartenausschnitt ist ungültig (Süden muss unter Norden und Westen links von ",
            "Osten liegen). Bitte einen anderen Ort wählen."
        )
        .to_string(),
        GeoError::InvalidWidthMm(width) => {
            format!("Breite {width} mm ist ungültig: bitte eine positive Zahl eingeben.")
        }
        GeoError::NoLayersSelected => {
            "Keine Layer ausgewählt: bitte mindestens einen Layer aktivieren.".to_string()
        }
        GeoError::ExportFailed(reason) => format!("Export fehlgeschlagen: {reason}"),
        GeoError::InvalidSpanM(span) => {
            format!("Ausschnitt-Größe {span} m ist ungültig: bitte eine positive Zahl eingeben.")
        }
    }
}

/// Baut die mm-Canvas aus Bounding Box und Wunschbreite.
pub fn build_canvas(bbox: &BboxDto, width_mm: f64) -> Result<MmCanvas, String> {
    let validated = LatLonBbox::new(bbox.south, bbox.west, bbox.north, bbox.east)
        .map_err(|e| geo_error_message(&e))?;
    MmCanvas::new(validated.to_extent(), width_mm).map_err(|e| geo_error_message(&e))
}

/// Wandelt die API-Antwort in projizierte Layer-Pfade um.
///
/// Berücksichtigt nur aktivierte Layer und verwirft Ways mit weniger als
/// zwei Koordinaten (für den Laser nicht verwertbar).
pub fn build_layer_paths(response: &MapResponse, enabled: &HashSet<Layer>) -> Vec<LayerPaths> {
    response
        .layers
        .iter()
        .filter(|layer_data| enabled.contains(&layer_data.layer))
        .map(|layer_data| LayerPaths {
            style: LayerStyle::defaults(layer_data.layer),
            paths: layer_data
                .ways
                .iter()
                .filter(|way| way.geometry.len() >= 2)
                .map(|way| {
                    let coordinates: Vec<LatLon> = way
                        .geometry
                        .iter()
                        .map(|point| LatLon {
                            lat: point.lat,
                            lon: point.lon,
                        })
                        .collect();
                    project_path(&coordinates)
                })
                .collect(),
        })
        .collect()
}

/// Minimale/maximale Schrifthöhe (Cap-Height) des Textblocks in mm.
pub const TEXT_CAP_HEIGHT_MIN_MM: f64 = 1.0;
pub const TEXT_CAP_HEIGHT_MAX_MM: f64 = 4.0;
/// Abstand der letzten Text-Basislinie von der Unterkante der Canvas.
pub const TEXT_BOTTOM_MARGIN_MM: f64 = 6.0;

/// Schrifthöhe proportional zur Canvas-Breite (2 % der Breite),
/// begrenzt auf [TEXT_CAP_HEIGHT_MIN_MM, TEXT_CAP_HEIGHT_MAX_MM].
///
/// Grund: Die Attributionszeile ist bei 4 mm Cap-Height ca. 151 mm
/// breit und würde am 100-mm-Preset links/rechts abgeschnitten.
/// Mit 2 % der Breite passt sie bei jeder Canvas-Größe hinein
/// (0,755 × Breite); nur bei sehr kleinen Breiten unter ~40 mm
/// greift das Clipping weiterhin.
pub fn text_cap_height_mm(canvas: &MmCanvas) -> f64 {
    (canvas.width_mm() * 0.02).clamp(TEXT_CAP_HEIGHT_MIN_MM, TEXT_CAP_HEIGHT_MAX_MM)
}

/// Baut die drei Zeilen des optionalen Textblocks aus dem gewählten Ort:
/// Kurzname (erster Abschnitt des Anzeigenamens vor dem Komma),
/// Koordinaten ASCII-only ohne Grad-Zeichen (die Hershey-Schrift hat
/// keins) und der ODbL-Hinweis.
pub fn text_block_lines(place: &GeocodeResult) -> Vec<String> {
    let short_name = place
        .display_name
        .split(',')
        .next()
        .unwrap_or(place.display_name.as_str())
        .trim();
    vec![
        short_name.to_string(),
        format!("{:.4} N  {:.4} O", place.lat, place.lon),
        "Kartendaten © OpenStreetMap contributors (ODbL)".to_string(),
    ]
}

/// Baut den optionalen Textblock als gravierbaren Layer (`Layer::Text`).
///
/// `None` bei leeren `lines`. Sonst wird der Block unten zentriert auf
/// der Canvas platziert: Die letzte Basislinie liegt
/// `TEXT_BOTTOM_MARGIN_MM` über der Unterkante, die Zeilen davor im
/// Abstand 1,5 × Schrifthöhe (wie in `render_text`). Alle Punkte werden
/// über `mm_to_projected` zurück in projizierte Meter gerechnet, damit
/// der Layer durch die normale Export-Pipeline (Clipping, SVG, XCS, XS)
/// läuft wie jeder andere Layer.
pub fn build_text_layer(canvas: &MmCanvas, lines: &[String]) -> Result<Option<LayerPaths>, String> {
    if lines.is_empty() {
        return Ok(None);
    }
    let line_refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let cap_height = text_cap_height_mm(canvas);
    let origin = MmPoint {
        x: canvas.width_mm() / 2.0,
        y: canvas.height_mm() - TEXT_BOTTOM_MARGIN_MM - (lines.len() - 1) as f64 * 1.5 * cap_height,
    };
    let subpaths = render_text(&line_refs, cap_height, origin, TextAlign::Center).map_err(
        |error| match error {
            TextPathError::InvalidCapHeight(height) => format!(
                "Textblock konnte nicht erzeugt werden: Schrifthöhe {height} mm ist ungültig."
            ),
        },
    )?;
    let paths = subpaths
        .iter()
        .map(|subpath| {
            subpath
                .iter()
                .map(|point| mm_to_projected(canvas, *point))
                .collect()
        })
        .collect();
    Ok(Some(LayerPaths {
        style: LayerStyle::defaults(Layer::Text),
        paths,
    }))
}

/// Erzeugt die SVG-Vorschau aus Canvas, Layern, Rahmen-Option und
/// optionalem Textblock.
pub fn build_preview(
    bbox: &BboxDto,
    width_mm: f64,
    response: &MapResponse,
    enabled: &HashSet<Layer>,
    show_frame: bool,
    text_lines: &[String],
) -> Result<PreviewData, String> {
    let canvas = build_canvas(bbox, width_mm)?;
    let mut layers = build_layer_paths(response, enabled);
    // way_count zählt nur Karten-Wege, nicht den Textblock.
    let way_count = layers.iter().map(|layer| layer.paths.len()).sum();
    if let Some(text_layer) = build_text_layer(&canvas, text_lines)? {
        layers.push(text_layer);
    }
    let svg = generate_svg(&canvas, &layers, &SvgOptions { show_frame });
    Ok(PreviewData {
        svg,
        width_mm: canvas.width_mm(),
        height_mm: canvas.height_mm(),
        way_count,
    })
}

/// Leitet einen dateisystemfreundlichen Dateinamen-Stamm aus dem
/// Anzeigenamen ab (erster Abschnitt vor dem Komma, ASCII-gefaltet).
pub fn file_stem(display_name: &str) -> String {
    let first_segment = display_name.split(',').next().unwrap_or(display_name);
    let folded = first_segment
        .trim()
        .to_lowercase()
        .replace('ä', "a")
        .replace('ö', "o")
        .replace('ü', "u")
        .replace('ß', "ss");
    let mut stem = String::new();
    let mut last_was_dash = false;
    for character in folded.chars() {
        if character.is_ascii_alphanumeric() {
            stem.push(character);
            last_was_dash = false;
        } else if !last_was_dash && !stem.is_empty() {
            stem.push('-');
            last_was_dash = true;
        }
    }
    let trimmed = stem.trim_end_matches('-');
    if trimmed.is_empty() {
        "laser-city".to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::{LatLonDto, LayerDataDto, WayDto};
    use laser_city_shared::mercator::project_web_mercator;

    fn sample_bbox() -> BboxDto {
        BboxDto {
            south: 52.0,
            west: 13.0,
            north: 53.0,
            east: 14.0,
        }
    }

    fn sample_response() -> MapResponse {
        MapResponse {
            layers: vec![
                LayerDataDto {
                    layer: Layer::Roads,
                    ways: vec![
                        WayDto {
                            id: 1,
                            geometry: vec![
                                LatLonDto {
                                    lat: 52.5,
                                    lon: 13.4,
                                },
                                LatLonDto {
                                    lat: 52.6,
                                    lon: 13.5,
                                },
                            ],
                        },
                        // Way mit nur einem Punkt: wird verworfen.
                        WayDto {
                            id: 2,
                            geometry: vec![LatLonDto {
                                lat: 52.5,
                                lon: 13.4,
                            }],
                        },
                    ],
                },
                LayerDataDto {
                    layer: Layer::Water,
                    ways: vec![WayDto {
                        id: 3,
                        geometry: vec![
                            LatLonDto {
                                lat: 52.2,
                                lon: 13.2,
                            },
                            LatLonDto {
                                lat: 52.3,
                                lon: 13.3,
                            },
                        ],
                    }],
                },
            ],
        }
    }

    #[test]
    fn given_valid_input_when_parsing_width_then_returns_value() {
        assert_eq!(parse_width_mm("200").expect("gueltig"), 200.0);
        assert_eq!(parse_width_mm(" 200,5 ").expect("Komma"), 200.5);
    }

    #[test]
    fn given_invalid_input_when_parsing_width_then_actionable_error() {
        assert!(parse_width_mm("").is_err());
        assert!(parse_width_mm("abc").is_err());
        assert!(parse_width_mm("-5").is_err());
        assert!(parse_width_mm("0").is_err());
        let message = parse_width_mm("abc").expect_err("Fehler");
        assert!(message.contains("abc"));
    }

    #[test]
    fn given_geo_error_when_translating_then_german_actionable_message() {
        assert!(geo_error_message(&GeoError::NoLayersSelected).contains("mindestens einen Layer"));
        assert!(geo_error_message(&GeoError::InvalidWidthMm(0.0)).contains("positive Zahl"));
        assert!(geo_error_message(&GeoError::LatitudeOutOfRange(90.0)).contains("85,0511"));
        assert!(geo_error_message(&GeoError::InvalidBoundingBox).contains("ungültig"));
        assert!(geo_error_message(&GeoError::ExportFailed("xyz".to_string())).contains("xyz"));
        assert!(geo_error_message(&GeoError::InvalidSpanM(0.0)).contains("Ausschnitt-Größe 0 m"));
    }

    #[test]
    fn given_valid_bbox_and_width_when_building_canvas_then_dimensions_match() {
        let canvas = build_canvas(&sample_bbox(), 200.0).expect("gueltige Canvas");

        assert_eq!(canvas.width_mm(), 200.0);
        assert!(canvas.height_mm() > 0.0);
    }

    #[test]
    fn given_inverted_bbox_when_building_canvas_then_error_is_actionable() {
        let inverted = BboxDto {
            south: 53.0,
            west: 13.0,
            north: 52.0,
            east: 14.0,
        };

        let result = build_canvas(&inverted, 200.0);

        assert!(result.is_err());
    }

    #[test]
    fn given_response_when_building_layer_paths_then_only_enabled_layers_with_valid_ways() {
        let response = sample_response();
        let enabled: HashSet<Layer> = [Layer::Roads].into_iter().collect();

        let layers = build_layer_paths(&response, &enabled);

        assert_eq!(layers.len(), 1);
        assert_eq!(layers[0].style.layer, Layer::Roads);
        // Der Ein-Punkt-Way wurde verworfen.
        assert_eq!(layers[0].paths.len(), 1);
        assert_eq!(layers[0].paths[0][0], project_web_mercator(52.5, 13.4));
    }

    #[test]
    fn given_no_enabled_layers_when_building_layer_paths_then_empty() {
        let layers = build_layer_paths(&sample_response(), &HashSet::new());

        assert!(layers.is_empty());
    }

    #[test]
    fn given_ready_data_when_building_preview_then_svg_contains_layers_and_frame() {
        let enabled = default_enabled_layers();

        let preview = build_preview(
            &sample_bbox(),
            200.0,
            &sample_response(),
            &enabled,
            true,
            &[],
        )
        .expect("Vorschau");

        assert!(preview.svg.contains("layer-roads"));
        assert!(preview.svg.contains("layer-water"));
        assert!(preview.svg.contains("cut-frame"));
        assert_eq!(preview.way_count, 2);
        assert_eq!(preview.width_mm, 200.0);
    }

    #[test]
    fn given_frame_disabled_when_building_preview_then_no_cut_frame() {
        let enabled = default_enabled_layers();

        let preview = build_preview(
            &sample_bbox(),
            200.0,
            &sample_response(),
            &enabled,
            false,
            &[],
        )
        .expect("Vorschau");

        assert!(!preview.svg.contains("cut-frame"));
    }

    #[test]
    fn given_defaults_when_reading_enabled_layers_then_roads_and_water() {
        let enabled = default_enabled_layers();

        assert_eq!(enabled.len(), 2);
        assert!(enabled.contains(&Layer::Roads));
        assert!(enabled.contains(&Layer::Water));
    }

    #[test]
    fn given_display_name_when_deriving_file_stem_then_ascii_slug() {
        assert_eq!(file_stem("Berlin, Deutschland"), "berlin");
        assert_eq!(file_stem("München, Bayern"), "munchen");
        assert_eq!(file_stem("Bad Öynhausen"), "bad-oynhausen");
        assert_eq!(file_stem("!!!"), "laser-city");
    }

    #[test]
    fn given_each_layer_when_reading_label_then_german_name() {
        assert_eq!(layer_label(Layer::Roads), "Straßen");
        assert_eq!(layer_label(Layer::Water), "Gewässer");
        assert_eq!(layer_label(Layer::Buildings), "Gebäude");
        assert_eq!(layer_label(Layer::Parks), "Parks");
        assert_eq!(layer_label(Layer::Railways), "Bahnlinien");
    }

    fn sample_place() -> GeocodeResult {
        GeocodeResult {
            display_name: "Berlin, Deutschland".to_string(),
            lat: 52.52,
            lon: 13.405,
            // Rohe Nominatim-BBox (viel zu groß für den Laser) — wird
            // für den Karten-Ausschnitt nicht mehr verwendet.
            bbox: BboxDto {
                south: 52.3,
                west: 13.1,
                north: 52.7,
                east: 13.8,
            },
        }
    }

    #[test]
    fn given_valid_input_when_parsing_span_then_returns_value() {
        assert_eq!(parse_span_m("2000").expect("gueltig"), 2000.0);
        assert_eq!(parse_span_m(" 2000,5 ").expect("Komma"), 2000.5);
        assert_eq!(parse_span_m("5000").expect("Maximum"), 5000.0);
    }

    #[test]
    fn given_invalid_input_when_parsing_span_then_actionable_error() {
        assert!(parse_span_m("").is_err());
        assert!(parse_span_m("abc").is_err());
        assert!(parse_span_m("-5").is_err());
        assert!(parse_span_m("0").is_err());
        // Über dem Backend-Limit von 5000 m pro Seite.
        let message = parse_span_m("6000").expect_err("zu groß");
        assert!(message.contains("maximal 5000"));
    }

    #[test]
    fn given_place_and_span_when_building_bbox_then_square_centered_on_place() {
        let place = sample_place();

        let bbox = build_bbox_around(&place, 2000.0).expect("gueltige BBox");

        // Zentrum bleibt das Orts-Zentrum.
        assert!(((bbox.south + bbox.north) / 2.0 - place.lat).abs() < 1e-9);
        assert!(((bbox.west + bbox.east) / 2.0 - place.lon).abs() < 1e-9);
        // Beide Kanten sind in Metern gleich lang (cos-korrigiert).
        let lat_span_m = (bbox.north - bbox.south) * 111_320.0;
        let lon_span_m = (bbox.east - bbox.west) * 111_320.0 * place.lat.to_radians().cos();
        assert!((lat_span_m - 2000.0).abs() < 0.5);
        assert!((lon_span_m - 2000.0).abs() < 0.5);
        // Die abgeleitete BBox ist viel kleiner als die rohe Nominatim-BBox.
        assert!(bbox.north - bbox.south < place.bbox.north - place.bbox.south);
    }

    #[test]
    fn given_invalid_span_when_building_bbox_then_actionable_error() {
        let place = sample_place();

        let message = build_bbox_around(&place, 0.0).expect_err("Span 0");
        assert!(message.contains("ungültig"));
    }

    #[test]
    fn given_place_outside_mercator_when_building_bbox_then_latitude_error() {
        let place = GeocodeResult {
            lat: 90.0,
            ..sample_place()
        };

        let message = build_bbox_around(&place, 2000.0).expect_err("Breitengrad");
        assert!(message.contains("85,0511"));
    }

    #[test]
    fn given_ready_state_when_collecting_export_input_then_all_fields_are_set() {
        let place = sample_place();
        let enabled = default_enabled_layers();

        let input = collect_export_input(
            Some(&place),
            "200",
            "2000",
            &MapState::Ready(sample_response()),
            &enabled,
            true,
            true,
            None,
        )
        .expect("Export-Eingaben");

        assert_eq!(input.place_name, "Berlin, Deutschland");
        assert_eq!(input.width_mm, 200.0);
        assert!(input.show_frame);
        assert!(!input.text_lines.is_empty());
        assert_eq!(input.response.layers.len(), 2);
    }

    #[test]
    fn given_place_when_collecting_export_input_then_bbox_derives_from_center_and_span() {
        let place = sample_place();

        let input = collect_export_input(
            Some(&place),
            "200",
            "2000",
            &MapState::Ready(sample_response()),
            &default_enabled_layers(),
            true,
            false,
            None,
        )
        .expect("Export-Eingaben");

        // Nicht die rohe Nominatim-BBox, sondern ~2 km um das Zentrum.
        assert_ne!(input.bbox, place.bbox);
        let lat_span_m = (input.bbox.north - input.bbox.south) * 111_320.0;
        assert!((lat_span_m - 2000.0).abs() < 0.5);
    }

    #[test]
    fn given_no_place_when_collecting_export_input_then_actionable_error() {
        let result = collect_export_input(
            None,
            "200",
            "2000",
            &MapState::Idle,
            &default_enabled_layers(),
            true,
            false,
            None,
        );

        assert_eq!(
            result.expect_err("Fehler"),
            "Bitte zuerst einen Ort auswählen.".to_string()
        );
    }

    #[test]
    fn given_loading_state_when_collecting_export_input_then_wait_message() {
        let place = sample_place();

        let result = collect_export_input(
            Some(&place),
            "200",
            "2000",
            &MapState::Loading,
            &default_enabled_layers(),
            true,
            false,
            None,
        );

        assert!(result.expect_err("Fehler").contains("noch geladen"));
    }

    #[test]
    fn given_invalid_width_when_collecting_export_input_then_width_error() {
        let place = sample_place();

        let result = collect_export_input(
            Some(&place),
            "abc",
            "2000",
            &MapState::Ready(sample_response()),
            &default_enabled_layers(),
            true,
            false,
            None,
        );

        assert!(result.expect_err("Fehler").contains("keine gültige Zahl"));
    }

    #[test]
    fn given_invalid_span_when_collecting_export_input_then_span_error() {
        let place = sample_place();

        let result = collect_export_input(
            Some(&place),
            "200",
            "6000",
            &MapState::Ready(sample_response()),
            &default_enabled_layers(),
            true,
            false,
            None,
        );

        assert!(result.expect_err("Fehler").contains("maximal 5000"));
    }

    #[test]
    fn given_no_enabled_layers_when_collecting_export_input_then_layer_error() {
        let place = sample_place();

        let result = collect_export_input(
            Some(&place),
            "200",
            "2000",
            &MapState::Ready(sample_response()),
            &HashSet::new(),
            true,
            false,
            None,
        );

        assert!(
            result
                .expect_err("Fehler")
                .contains("mindestens einen Layer")
        );
    }

    #[test]
    fn given_place_with_umlaut_when_building_text_block_lines_then_short_name_keeps_umlaut() {
        let place = GeocodeResult {
            display_name: "München, Bayern".to_string(),
            ..sample_place()
        };

        let lines = text_block_lines(&place);

        assert_eq!(lines[0], "München");
    }

    #[test]
    fn given_long_display_name_when_building_text_block_lines_then_first_segment_before_comma() {
        let place = GeocodeResult {
            display_name: "Frankfurt am Main, Hessen, Deutschland".to_string(),
            ..sample_place()
        };

        let lines = text_block_lines(&place);

        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "Frankfurt am Main");
    }

    #[test]
    fn given_place_when_building_text_block_lines_then_three_lines_with_ascii_coordinates() {
        let place = sample_place(); // 52.52 N, 13.405 O

        let lines = text_block_lines(&place);

        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "Berlin");
        // ASCII-only: kein Grad-Zeichen (die Hershey-Schrift hat keins).
        assert_eq!(lines[1], "52.5200 N  13.4050 O");
        assert!(lines[1].is_ascii());
        assert!(!lines[1].contains('°'));
        assert_eq!(lines[2], "Kartendaten © OpenStreetMap contributors (ODbL)");
    }

    #[test]
    fn given_empty_lines_when_building_text_layer_then_none() {
        let canvas = build_canvas(&sample_bbox(), 200.0).expect("Canvas");

        let layer = build_text_layer(&canvas, &[]).expect("kein Fehler");

        assert!(layer.is_none());
    }

    #[test]
    fn given_canvas_width_when_reading_text_cap_height_then_proportional_and_clamped() {
        // 2 % der Breite, begrenzt auf [1, 4] mm.
        assert_eq!(
            text_cap_height_mm(&build_canvas(&sample_bbox(), 100.0).expect("Canvas")),
            2.0
        );
        assert_eq!(
            text_cap_height_mm(&build_canvas(&sample_bbox(), 200.0).expect("Canvas")),
            4.0
        );
        assert_eq!(
            text_cap_height_mm(&build_canvas(&sample_bbox(), 300.0).expect("Canvas")),
            4.0
        );
        assert_eq!(
            text_cap_height_mm(&build_canvas(&sample_bbox(), 40.0).expect("Canvas")),
            1.0
        );
    }

    #[test]
    fn given_lines_when_building_text_layer_then_text_layer_with_style_and_paths() {
        let canvas = build_canvas(&sample_bbox(), 200.0).expect("Canvas");
        let lines = text_block_lines(&sample_place());

        let layer = build_text_layer(&canvas, &lines)
            .expect("kein Fehler")
            .expect("Text-Layer");

        assert_eq!(layer.style.layer, Layer::Text);
        assert!(!layer.paths.is_empty());
        assert!(layer.paths.iter().all(|path| !path.is_empty()));
    }

    #[test]
    fn given_text_layer_when_reprojecting_then_all_points_inside_canvas() {
        let canvas = build_canvas(&sample_bbox(), 200.0).expect("Canvas");
        let lines = text_block_lines(&sample_place());
        let layer = build_text_layer(&canvas, &lines)
            .expect("kein Fehler")
            .expect("Text-Layer");

        for path in &layer.paths {
            for point in path {
                let mm = canvas.project(*point);
                assert!(
                    mm.x >= -0.01 && mm.x <= canvas.width_mm() + 0.01,
                    "x außerhalb der Canvas: {mm:?}"
                );
                assert!(
                    mm.y >= -0.01 && mm.y <= canvas.height_mm() + 0.01,
                    "y außerhalb der Canvas: {mm:?}"
                );
            }
        }
    }

    #[test]
    fn given_text_lines_when_building_preview_then_layer_text_in_svg_and_way_count_unchanged() {
        let enabled = default_enabled_layers();
        let lines = text_block_lines(&sample_place());

        let preview = build_preview(
            &sample_bbox(),
            200.0,
            &sample_response(),
            &enabled,
            true,
            &lines,
        )
        .expect("Vorschau");

        assert!(preview.svg.contains("layer-text"));
        // way_count zählt weiterhin nur Karten-Wege, nicht den Textblock.
        assert_eq!(preview.way_count, 2);
    }

    #[test]
    fn given_text_enabled_when_collecting_export_input_then_text_lines_match_place() {
        let place = sample_place();

        let input = collect_export_input(
            Some(&place),
            "200",
            "2000",
            &MapState::Ready(sample_response()),
            &default_enabled_layers(),
            true,
            true,
            None,
        )
        .expect("Export-Eingaben");

        assert_eq!(input.text_lines, text_block_lines(&place));
    }

    #[test]
    fn given_text_disabled_when_collecting_export_input_then_empty_text_lines() {
        let place = sample_place();

        let input = collect_export_input(
            Some(&place),
            "200",
            "2000",
            &MapState::Ready(sample_response()),
            &default_enabled_layers(),
            true,
            false,
            None,
        )
        .expect("Export-Eingaben");

        assert!(input.text_lines.is_empty());
    }

    #[test]
    fn given_empty_select_value_when_parsing_material_id_then_none() {
        assert_eq!(parse_material_id(""), None);
        assert_eq!(parse_material_id("   "), None);
    }

    #[test]
    fn given_numeric_select_value_when_parsing_material_id_then_id() {
        assert_eq!(parse_material_id("1"), Some(1));
        assert_eq!(parse_material_id("174"), Some(174));
    }

    #[test]
    fn given_garbage_select_value_when_parsing_material_id_then_none() {
        assert_eq!(parse_material_id("abc"), None);
        assert_eq!(parse_material_id("-1"), None);
        assert_eq!(parse_material_id("1.5"), None);
    }

    #[test]
    fn given_material_when_building_option_label_then_german_name_and_thickness() {
        let basswood = find_material(1).expect("Basswood im Katalog");
        assert_eq!(
            material_option_label(&basswood),
            "3mm Lindensperrholz · 3 mm"
        );

        // 0,2 mm mit deutschem Dezimalkomma, ganze Millimeter ohne Nachkommastelle.
        let business_card = find_material(985).expect("Business Card im Katalog");
        assert_eq!(
            material_option_label(&business_card),
            "0,2 mm Aluminiumlegierung schwarz lackiert · 0,2 mm"
        );
    }

    #[test]
    fn given_no_material_id_when_resolving_then_none() {
        assert_eq!(resolve_material(None).expect("auflösbar"), None);
    }

    #[test]
    fn given_known_material_id_when_resolving_then_catalog_material() {
        let material = resolve_material(Some(1))
            .expect("auflösbar")
            .expect("Material");
        assert_eq!(material.id, 1);
        assert_eq!(material.name_de, "3mm Lindensperrholz");
        assert_eq!(material.thickness_mm, 3.0);
    }

    #[test]
    fn given_unknown_material_id_when_resolving_then_actionable_error() {
        let message = resolve_material(Some(999_999)).expect_err("Fehler");
        assert!(message.contains("999999"));
        assert!(message.contains("Material"));
    }

    #[test]
    fn given_material_id_when_collecting_export_input_then_material_is_resolved() {
        let place = sample_place();

        let input = collect_export_input(
            Some(&place),
            "200",
            "2000",
            &MapState::Ready(sample_response()),
            &default_enabled_layers(),
            true,
            false,
            Some(1),
        )
        .expect("Export-Eingaben");

        let material = input.material.expect("Material");
        assert_eq!(material.id, 1);
        assert_eq!(material.name_de, "3mm Lindensperrholz");
    }

    #[test]
    fn given_no_material_id_when_collecting_export_input_then_no_material() {
        let place = sample_place();

        let input = collect_export_input(
            Some(&place),
            "200",
            "2000",
            &MapState::Ready(sample_response()),
            &default_enabled_layers(),
            true,
            false,
            None,
        )
        .expect("Export-Eingaben");

        assert!(input.material.is_none());
    }

    #[test]
    fn given_unknown_material_id_when_collecting_export_input_then_actionable_error() {
        let place = sample_place();

        let result = collect_export_input(
            Some(&place),
            "200",
            "2000",
            &MapState::Ready(sample_response()),
            &default_enabled_layers(),
            true,
            false,
            Some(999_999),
        );

        assert!(result.expect_err("Fehler").contains("Material"));
    }
}
