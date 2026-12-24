//! Pure domain logic and UI state of the frontend.
//!
//! All functions here are free of framework and I/O dependencies and
//! therefore natively testable. The wasm-specific parts (HTTP, download)
//! live in `api`, `download` and `export`.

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
use laser_city_shared::text_paths::{
    LINE_SPACING_FACTOR, TextAlign, TextPathError, mm_to_projected, render_text,
};

use crate::dto::{BboxDto, GeocodeResult, MapResponse};

/// State of the place search.
#[derive(Clone, Debug, PartialEq)]
pub enum SearchState {
    Idle,
    Loading,
    Results(Vec<GeocodeResult>),
    Error(String),
}

/// State of the map data (`POST /api/map`).
#[derive(Clone, Debug, PartialEq)]
pub enum MapState {
    /// No place chosen or no layers enabled.
    Idle,
    Loading,
    Ready(MapResponse),
    Error(String),
}

/// Fully rendered preview data.
#[derive(Clone, Debug, PartialEq)]
pub struct PreviewData {
    pub svg: String,
    pub width_mm: f64,
    pub height_mm: f64,
    pub way_count: usize,
}

/// State of the live preview.
#[derive(Clone, Debug, PartialEq)]
pub enum PreviewState {
    /// No place selected yet.
    Empty,
    Loading,
    Error(String),
    Ready(PreviewData),
}

/// Feedback after an export click.
#[derive(Clone, Debug, PartialEq)]
pub enum ExportStatus {
    Success(String),
    Error(String),
}

/// All inputs an export needs (read from the UI signals).
#[derive(Clone, Debug, PartialEq)]
pub struct ExportInput {
    pub place_name: String,
    pub bbox: BboxDto,
    pub width_mm: f64,
    pub response: MapResponse,
    pub enabled: HashSet<Layer>,
    pub show_frame: bool,
    pub text_lines: Vec<String>,
    /// Chosen material for the XCS/XS export; `None` exports as before
    /// without material ("Unknown Material" in xTool Studio).
    pub material: Option<XcsMaterial>,
}

/// Collects the export inputs from the current UI state.
///
/// The bounding box is derived from the place center and the excerpt size
/// (not from the raw Nominatim bbox). Errors are phrased as actionable
/// German so they can be shown directly in the UI.
#[allow(clippy::too_many_arguments)] // flat parameter list like handle_export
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
    // Resolve only once all other inputs are valid, so the existing error
    // messages keep their priority.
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

/// Parses the value of the material select: empty → no material,
/// numeric → material id, anything else → actionable German error
/// (invalid input must never silently degrade to "no material").
pub fn parse_material_id(raw: &str) -> Result<Option<u32>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    trimmed.parse::<u32>().map(Some).map_err(|_| {
        format!(
            "„{trimmed}“ ist keine gültige Material-ID. \
             Bitte ein Material aus der Liste auswählen."
        )
    })
}

/// Display text of a material option ("<name> · <thickness> mm").
pub fn material_option_label(material: &XcsMaterial) -> String {
    format!(
        "{} · {} mm",
        material.name_de,
        format_thickness_mm(material.thickness_mm)
    )
}

/// Formats a material thickness for the selection list: whole millimeters
/// without decimals, otherwise with a German decimal comma.
fn format_thickness_mm(thickness_mm: f64) -> String {
    if thickness_mm.fract() == 0.0 {
        format!("{}", thickness_mm as i64)
    } else {
        format!("{thickness_mm}").replace('.', ",")
    }
}

/// Resolves the chosen material id against the embedded catalog.
/// Unknown ids are reported as an actionable error so that an export never
/// silently happens without material.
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

/// German display names of the layers in display order.
pub fn layer_label(layer: Layer) -> &'static str {
    match layer {
        Layer::Roads => "Straßen",
        Layer::Water => "Gewässer",
        Layer::Buildings => "Gebäude",
        Layer::Parks => "Parks",
        Layer::Railways => "Bahnlinien",
        // Text is not a map layer (no checkbox list), but needed for
        // exhaustive matches and possibly later displays.
        Layer::Text => "Textblock",
    }
}

/// The layers enabled by default (roads + water).
pub fn default_enabled_layers() -> HashSet<Layer> {
    Layer::ALL
        .iter()
        .copied()
        .filter(Layer::is_enabled_by_default)
        .collect()
}

/// Parses the width input (also accepts a German decimal comma) and
/// validates it as a positive, finite millimeter value.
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

/// Maximum excerpt size per side in meters. The backend rejects larger
/// excerpts with HTTP 400 (German message: excerpt too large, at most
/// 5 km × 5 km allowed); the check here gives immediate feedback without
/// burning a request.
pub const MAX_SPAN_M: f64 = 5000.0;

/// Parses the excerpt input (edge length in meters, decimal comma
/// possible) and validates it against the backend limit.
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

/// Builds the map excerpt around the center of the chosen place.
///
/// The raw Nominatim bbox of the search result is far too large for the
/// laser (e.g. Berlin ~44×54 km); instead a square excerpt with edge
/// length `span_m` is placed around `lat`/`lon` (shared API
/// `LatLonBbox::around_center`, lon span cos-corrected).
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

/// Translates a [`GeoError`] into an actionable German message.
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

/// Builds the mm canvas from bounding box and desired width.
pub fn build_canvas(bbox: &BboxDto, width_mm: f64) -> Result<MmCanvas, String> {
    let validated = LatLonBbox::new(bbox.south, bbox.west, bbox.north, bbox.east)
        .map_err(|e| geo_error_message(&e))?;
    MmCanvas::new(validated.to_extent(), width_mm).map_err(|e| geo_error_message(&e))
}

/// Converts the API response into projected layer paths.
///
/// Only considers enabled layers and discards ways with fewer than two
/// coordinates (not usable for the laser).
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

/// Minimum/maximum cap height of the text block in mm.
pub const TEXT_CAP_HEIGHT_MIN_MM: f64 = 1.0;
pub const TEXT_CAP_HEIGHT_MAX_MM: f64 = 4.0;
/// Distance of the last text baseline from the bottom edge of the canvas.
pub const TEXT_BOTTOM_MARGIN_MM: f64 = 6.0;

/// Cap height proportional to the canvas width (2 % of the width),
/// clamped to [TEXT_CAP_HEIGHT_MIN_MM, TEXT_CAP_HEIGHT_MAX_MM].
///
/// Reason: the attribution line is about 151 mm wide at 4 mm cap height
/// and would be cut off left/right at the 100 mm preset. At 2 % of the
/// width it fits every canvas size (0.755 × width); only at very small
/// widths below ~40 mm does clipping still apply.
pub fn text_cap_height_mm(canvas: &MmCanvas) -> f64 {
    (canvas.width_mm() * 0.02).clamp(TEXT_CAP_HEIGHT_MIN_MM, TEXT_CAP_HEIGHT_MAX_MM)
}

/// Builds the three lines of the optional text block from the chosen place:
/// short name (first segment of the display name before the comma),
/// coordinates ASCII-only without a degree sign (the Hershey font has
/// none) and the ODbL notice.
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

/// Builds the optional text block as an engravable layer (`Layer::Text`).
///
/// `None` for empty `lines`. Otherwise the block is placed centered at the
/// bottom of the canvas: the last baseline lies `TEXT_BOTTOM_MARGIN_MM`
/// above the bottom edge, the lines before it at a spacing of
/// [`LINE_SPACING_FACTOR`] × cap height (as in `render_text`). All points
/// are mapped back into projected meters via `mm_to_projected`, so the
/// layer flows through the normal export pipeline (clipping, SVG, XCS, XS)
/// like any other layer.
pub fn build_text_layer(canvas: &MmCanvas, lines: &[String]) -> Result<Option<LayerPaths>, String> {
    if lines.is_empty() {
        return Ok(None);
    }
    let line_refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let cap_height = text_cap_height_mm(canvas);
    let origin = MmPoint {
        x: canvas.width_mm() / 2.0,
        y: canvas.height_mm()
            - TEXT_BOTTOM_MARGIN_MM
            - (lines.len() - 1) as f64 * LINE_SPACING_FACTOR * cap_height,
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

/// Assembles the renderable layers for both preview and export: the enabled
/// map layers that carry usable paths, plus the optional text block.
///
/// Shared rule for preview and export: the "no data" error is returned only
/// when neither map paths nor text are present — a text-only result is
/// valid. Layers without any paths are dropped, and a text block that
/// rendered no strokes counts as absent.
pub fn assemble_layers(
    canvas: &MmCanvas,
    response: &MapResponse,
    enabled: &HashSet<Layer>,
    text_lines: &[String],
) -> Result<Vec<LayerPaths>, String> {
    let mut layers: Vec<LayerPaths> = build_layer_paths(response, enabled)
        .into_iter()
        .filter(|layer| !layer.paths.is_empty())
        .collect();
    if let Some(text_layer) = build_text_layer(canvas, text_lines)?
        && !text_layer.paths.is_empty()
    {
        layers.push(text_layer);
    }
    if layers.is_empty() {
        return Err(
            "Keine Daten: die gewählten Layer enthalten für diesen Ausschnitt keine Wege. \
             Bitte anderen Ausschnitt oder andere Layer wählen."
                .to_string(),
        );
    }
    Ok(layers)
}

/// Produces the SVG preview from canvas, layers, frame option and
/// optional text block.
pub fn build_preview(
    bbox: &BboxDto,
    width_mm: f64,
    response: &MapResponse,
    enabled: &HashSet<Layer>,
    show_frame: bool,
    text_lines: &[String],
) -> Result<PreviewData, String> {
    let canvas = build_canvas(bbox, width_mm)?;
    let layers = assemble_layers(&canvas, response, enabled, text_lines)?;
    // way_count counts only map ways, not the text block.
    let way_count = layers
        .iter()
        .filter(|layer| layer.style.layer != Layer::Text)
        .map(|layer| layer.paths.len())
        .sum();
    let svg = generate_svg(&canvas, &layers, &SvgOptions { show_frame });
    Ok(PreviewData {
        svg,
        width_mm: canvas.width_mm(),
        height_mm: canvas.height_mm(),
        way_count,
    })
}

/// Derives a filesystem-friendly file name stem from the display name
/// (first segment before the comma, ASCII-folded).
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
                        // Way with only one point: it is discarded.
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
        assert_eq!(parse_width_mm("200").expect("valid"), 200.0);
        assert_eq!(parse_width_mm(" 200,5 ").expect("comma"), 200.5);
    }

    #[test]
    fn given_invalid_input_when_parsing_width_then_actionable_error() {
        assert!(parse_width_mm("").is_err());
        assert!(parse_width_mm("abc").is_err());
        assert!(parse_width_mm("-5").is_err());
        assert!(parse_width_mm("0").is_err());
        let message = parse_width_mm("abc").expect_err("error");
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
        let canvas = build_canvas(&sample_bbox(), 200.0).expect("valid canvas");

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
        // The single-point way was discarded.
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
        .expect("preview");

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
        .expect("preview");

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
            // Raw Nominatim bbox (far too large for the laser) — no longer
            // used for the map excerpt.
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
        assert_eq!(parse_span_m("2000").expect("valid"), 2000.0);
        assert_eq!(parse_span_m(" 2000,5 ").expect("comma"), 2000.5);
        assert_eq!(parse_span_m("5000").expect("Maximum"), 5000.0);
    }

    #[test]
    fn given_invalid_input_when_parsing_span_then_actionable_error() {
        assert!(parse_span_m("").is_err());
        assert!(parse_span_m("abc").is_err());
        assert!(parse_span_m("-5").is_err());
        assert!(parse_span_m("0").is_err());
        // Above the backend limit of 5000 m per side.
        let message = parse_span_m("6000").expect_err("too large");
        assert!(message.contains("maximal 5000"));
    }

    #[test]
    fn given_place_and_span_when_building_bbox_then_square_centered_on_place() {
        let place = sample_place();

        let bbox = build_bbox_around(&place, 2000.0).expect("valid bbox");

        // The center remains the place center.
        assert!(((bbox.south + bbox.north) / 2.0 - place.lat).abs() < 1e-9);
        assert!(((bbox.west + bbox.east) / 2.0 - place.lon).abs() < 1e-9);
        // Both edges are equally long in meters (cos-corrected).
        let lat_span_m = (bbox.north - bbox.south) * 111_320.0;
        let lon_span_m = (bbox.east - bbox.west) * 111_320.0 * place.lat.to_radians().cos();
        assert!((lat_span_m - 2000.0).abs() < 0.5);
        assert!((lon_span_m - 2000.0).abs() < 0.5);
        // The derived bbox is much smaller than the raw Nominatim bbox.
        assert!(bbox.north - bbox.south < place.bbox.north - place.bbox.south);
    }

    #[test]
    fn given_invalid_span_when_building_bbox_then_actionable_error() {
        let place = sample_place();

        let message = build_bbox_around(&place, 0.0).expect_err("span 0");
        assert!(message.contains("ungültig"));
    }

    #[test]
    fn given_place_outside_mercator_when_building_bbox_then_latitude_error() {
        let place = GeocodeResult {
            lat: 90.0,
            ..sample_place()
        };

        let message = build_bbox_around(&place, 2000.0).expect_err("latitude");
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
        .expect("export input");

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
        .expect("export input");

        // Not the raw Nominatim bbox, but ~2 km around the center.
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
            result.expect_err("error"),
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

        assert!(result.expect_err("error").contains("noch geladen"));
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

        assert!(result.expect_err("error").contains("keine gültige Zahl"));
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

        assert!(result.expect_err("error").contains("maximal 5000"));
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
                .expect_err("error")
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
        let place = sample_place(); // 52.52 N, 13.405 O (German north/east notation)

        let lines = text_block_lines(&place);

        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "Berlin");
        // ASCII-only: no degree sign (the Hershey font has none).
        assert_eq!(lines[1], "52.5200 N  13.4050 O");
        assert!(lines[1].is_ascii());
        assert!(!lines[1].contains('°'));
        assert_eq!(lines[2], "Kartendaten © OpenStreetMap contributors (ODbL)");
    }

    #[test]
    fn given_empty_lines_when_building_text_layer_then_none() {
        let canvas = build_canvas(&sample_bbox(), 200.0).expect("canvas");

        let layer = build_text_layer(&canvas, &[]).expect("no error");

        assert!(layer.is_none());
    }

    #[test]
    fn given_canvas_width_when_reading_text_cap_height_then_proportional_and_clamped() {
        // 2 % of the width, clamped to [1, 4] mm.
        assert_eq!(
            text_cap_height_mm(&build_canvas(&sample_bbox(), 100.0).expect("canvas")),
            2.0
        );
        assert_eq!(
            text_cap_height_mm(&build_canvas(&sample_bbox(), 200.0).expect("canvas")),
            4.0
        );
        assert_eq!(
            text_cap_height_mm(&build_canvas(&sample_bbox(), 300.0).expect("canvas")),
            4.0
        );
        assert_eq!(
            text_cap_height_mm(&build_canvas(&sample_bbox(), 40.0).expect("canvas")),
            1.0
        );
    }

    #[test]
    fn given_lines_when_building_text_layer_then_text_layer_with_style_and_paths() {
        let canvas = build_canvas(&sample_bbox(), 200.0).expect("canvas");
        let lines = text_block_lines(&sample_place());

        let layer = build_text_layer(&canvas, &lines)
            .expect("no error")
            .expect("text layer");

        assert_eq!(layer.style.layer, Layer::Text);
        assert!(!layer.paths.is_empty());
        assert!(layer.paths.iter().all(|path| !path.is_empty()));
    }

    #[test]
    fn given_text_layer_when_reprojecting_then_all_points_inside_canvas() {
        let canvas = build_canvas(&sample_bbox(), 200.0).expect("canvas");
        let lines = text_block_lines(&sample_place());
        let layer = build_text_layer(&canvas, &lines)
            .expect("no error")
            .expect("text layer");

        for path in &layer.paths {
            for point in path {
                let mm = canvas.project(*point);
                assert!(
                    mm.x >= -0.01 && mm.x <= canvas.width_mm() + 0.01,
                    "x outside the canvas: {mm:?}"
                );
                assert!(
                    mm.y >= -0.01 && mm.y <= canvas.height_mm() + 0.01,
                    "y outside the canvas: {mm:?}"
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
        .expect("preview");

        assert!(preview.svg.contains("layer-text"));
        // way_count still counts only map ways, not the text block.
        assert_eq!(preview.way_count, 2);
    }

    #[test]
    fn given_no_map_ways_but_text_lines_when_building_preview_then_text_only_preview() {
        let enabled = default_enabled_layers();
        let lines = text_block_lines(&sample_place());
        let empty_response = MapResponse { layers: Vec::new() };

        let preview = build_preview(
            &sample_bbox(),
            200.0,
            &empty_response,
            &enabled,
            true,
            &lines,
        )
        .expect("text-only preview is renderable");

        assert!(preview.svg.contains("layer-text"));
        assert_eq!(preview.way_count, 0);
    }

    #[test]
    fn given_nothing_renderable_when_building_preview_then_actionable_error() {
        let enabled = default_enabled_layers();
        let empty_response = MapResponse { layers: Vec::new() };

        let result = build_preview(&sample_bbox(), 200.0, &empty_response, &enabled, true, &[]);

        let message = result.expect_err("nothing renderable must be an error");
        assert!(message.contains("Keine Daten"));
        assert!(
            !message.contains("Exportieren"),
            "preview wording must not talk about exporting: {message}"
        );
    }

    #[test]
    fn given_no_map_ways_but_text_lines_when_assembling_layers_then_text_only() {
        let canvas = build_canvas(&sample_bbox(), 200.0).expect("canvas");
        let enabled = default_enabled_layers();
        let lines = text_block_lines(&sample_place());
        let empty_response = MapResponse { layers: Vec::new() };

        let layers = assemble_layers(&canvas, &empty_response, &enabled, &lines)
            .expect("text-only is allowed");

        assert_eq!(layers.len(), 1);
        assert_eq!(layers[0].style.layer, Layer::Text);
        assert!(!layers[0].paths.is_empty());
    }

    #[test]
    fn given_no_map_ways_and_no_text_when_assembling_layers_then_actionable_error() {
        let canvas = build_canvas(&sample_bbox(), 200.0).expect("canvas");
        let enabled = default_enabled_layers();
        let empty_response = MapResponse { layers: Vec::new() };

        let message = match assemble_layers(&canvas, &empty_response, &enabled, &[]) {
            Err(message) => message,
            Ok(_) => panic!("nothing renderable must be an error"),
        };

        assert!(message.contains("Keine Daten"));
    }

    #[test]
    fn given_map_ways_and_text_when_assembling_layers_then_map_layers_plus_text() {
        let canvas = build_canvas(&sample_bbox(), 200.0).expect("canvas");
        let enabled = default_enabled_layers();
        let lines = text_block_lines(&sample_place());

        let layers = assemble_layers(&canvas, &sample_response(), &enabled, &lines)
            .expect("map ways plus text");

        assert_eq!(layers.len(), 3);
        assert_eq!(layers[2].style.layer, Layer::Text);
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
        .expect("export input");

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
        .expect("export input");

        assert!(input.text_lines.is_empty());
    }

    #[test]
    fn given_empty_select_value_when_parsing_material_id_then_none() {
        assert_eq!(parse_material_id(""), Ok(None));
        assert_eq!(parse_material_id("   "), Ok(None));
    }

    #[test]
    fn given_numeric_select_value_when_parsing_material_id_then_id() {
        assert_eq!(parse_material_id("1"), Ok(Some(1)));
        assert_eq!(parse_material_id("174"), Ok(Some(174)));
    }

    #[test]
    fn given_garbage_select_value_when_parsing_material_id_then_actionable_error() {
        for raw in ["abc", "-1", "1.5"] {
            let message = parse_material_id(raw).expect_err("garbage must not parse silently");
            assert!(
                message.contains(raw),
                "message should name the rejected input: {message}"
            );
            assert!(
                message.contains("Material"),
                "message should be actionable German UI copy: {message}"
            );
        }
    }

    #[test]
    fn given_material_when_building_option_label_then_german_name_and_thickness() {
        let basswood = find_material(1).expect("basswood in catalog");
        assert_eq!(
            material_option_label(&basswood),
            "3mm Lindensperrholz · 3 mm"
        );

        // 0.2 mm with German decimal comma, whole millimeters without decimals.
        let business_card = find_material(985).expect("business card in catalog");
        assert_eq!(
            material_option_label(&business_card),
            "0,2 mm Aluminiumlegierung schwarz lackiert · 0,2 mm"
        );
    }

    #[test]
    fn given_no_material_id_when_resolving_then_none() {
        assert_eq!(resolve_material(None).expect("resolvable"), None);
    }

    #[test]
    fn given_known_material_id_when_resolving_then_catalog_material() {
        let material = resolve_material(Some(1))
            .expect("resolvable")
            .expect("material");
        assert_eq!(material.id, 1);
        assert_eq!(material.name_de, "3mm Lindensperrholz");
        assert_eq!(material.thickness_mm, 3.0);
    }

    #[test]
    fn given_unknown_material_id_when_resolving_then_actionable_error() {
        let message = resolve_material(Some(999_999)).expect_err("error");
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
        .expect("export input");

        let material = input.material.expect("material");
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
        .expect("export input");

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

        assert!(result.expect_err("error").contains("Material"));
    }
}
