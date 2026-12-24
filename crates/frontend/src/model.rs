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
use laser_city_shared::mm_canvas::MmCanvas;
use laser_city_shared::osm_model::LatLon;
use laser_city_shared::svg_generator::{SvgOptions, generate_svg};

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
}

/// Sammelt die Export-Eingaben aus dem aktuellen UI-Zustand.
///
/// Die Bounding Box wird aus Orts-Zentrum und Ausschnitt-Größe abgeleitet
/// (nicht aus der rohen Nominatim-BBox). Fehler sind actionable deutsch
/// formuliert, damit sie direkt in der UI angezeigt werden können.
pub fn collect_export_input(
    place: Option<&GeocodeResult>,
    width_raw: &str,
    span_raw: &str,
    map_state: &MapState,
    enabled: &HashSet<Layer>,
    show_frame: bool,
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
    Ok(ExportInput {
        place_name: place.display_name.clone(),
        bbox,
        width_mm,
        response,
        enabled: enabled.clone(),
        show_frame,
    })
}

/// Deutsche Anzeigenamen der Layer in der Display-Reihenfolge.
pub fn layer_label(layer: Layer) -> &'static str {
    match layer {
        Layer::Roads => "Straßen",
        Layer::Water => "Gewässer",
        Layer::Buildings => "Gebäude",
        Layer::Parks => "Parks",
        Layer::Railways => "Bahnlinien",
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
/// größere Ausschnitte mit HTTP 400 ab („map extent too large“); die
/// Prüfung hier gibt sofort Feedback, ohne einen Request zu verbrennen.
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

/// Erzeugt die SVG-Vorschau aus Canvas, Layern und Rahmen-Option.
pub fn build_preview(
    bbox: &BboxDto,
    width_mm: f64,
    response: &MapResponse,
    enabled: &HashSet<Layer>,
    show_frame: bool,
) -> Result<PreviewData, String> {
    let canvas = build_canvas(bbox, width_mm)?;
    let layers = build_layer_paths(response, enabled);
    let way_count = layers.iter().map(|layer| layer.paths.len()).sum();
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

        let preview = build_preview(&sample_bbox(), 200.0, &sample_response(), &enabled, true)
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

        let preview = build_preview(&sample_bbox(), 200.0, &sample_response(), &enabled, false)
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
        )
        .expect("Export-Eingaben");

        assert_eq!(input.place_name, "Berlin, Deutschland");
        assert_eq!(input.width_mm, 200.0);
        assert!(input.show_frame);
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
        );

        assert!(
            result
                .expect_err("Fehler")
                .contains("mindestens einen Layer")
        );
    }
}
