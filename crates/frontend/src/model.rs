//! Pure domain logic and UI state of the frontend.
//!
//! All functions here are free of framework and I/O dependencies and
//! therefore natively testable. The wasm-specific parts (HTTP, download)
//! live in `api`, `download` and `export`.

use std::collections::HashSet;
use std::sync::Arc;

use laser_city_shared::bbox::LatLonBbox;
use laser_city_shared::cutout_geometry::{
    CutoutGeometry, MAX_FRAME_WIDTH_MM, MAX_WIDTH_FACTOR, MIN_FRAME_WIDTH_MM, MIN_WIDTH_FACTOR,
};
use laser_city_shared::error::GeoError;
use laser_city_shared::geometry::project_path;
use laser_city_shared::layer::{Layer, LayerStyle};
use laser_city_shared::layer_paths::LayerPaths;
use laser_city_shared::material::{XcsMaterial, find_material};
use laser_city_shared::mm_canvas::MmCanvas;
use laser_city_shared::osm_model::LatLon;
use laser_city_shared::plaque_font::PlaqueFont;

use crate::dto::{BboxDto, GeocodeResult, MapResponse, WayDto};

pub const DEFAULT_THICKNESS_MM: f64 = 3.0;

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
#[derive(Clone, Debug)]
pub struct PreviewData {
    pub svg: String,
    /// Exact physical geometry shared by the 2D and 3D previews.
    pub geometry: Arc<CutoutGeometry>,
    pub top_thickness_mm: f64,
    pub backing_thickness_mm: f64,
    pub width_mm: f64,
    pub height_mm: f64,
    pub way_count: usize,
    pub frame_width_mm: f64,
    pub omitted_components: usize,
    pub bridge_count: usize,
    pub warnings: Vec<String>,
}

impl PartialEq for PreviewData {
    fn eq(&self, other: &Self) -> bool {
        // Immutable geometry uses pointer identity to avoid comparing every path.
        // A new allocation conservatively requests an update even for equal values.
        Arc::ptr_eq(&self.geometry, &other.geometry)
            && self.svg == other.svg
            && self.top_thickness_mm == other.top_thickness_mm
            && self.backing_thickness_mm == other.backing_thickness_mm
            && self.width_mm == other.width_mm
            && self.height_mm == other.height_mm
            && self.way_count == other.way_count
            && self.frame_width_mm == other.frame_width_mm
            && self.omitted_components == other.omitted_components
            && self.bridge_count == other.bridge_count
            && self.warnings == other.warnings
    }
}

/// Selects the visible representation inside the preview card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewMode {
    TwoD,
    ThreeD,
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

/// Outcome of the cheap preview input check in [`plan_preview`].
#[derive(Clone, Debug, PartialEq)]
pub enum PreviewPlan {
    /// Show this state right away; no geometry build is needed.
    Immediate(PreviewState),
    /// Map data is ready: run the debounced geometry build.
    Build,
}

/// Checks the preview inputs without touching the expensive geometry.
/// Returns the state to show immediately, or [`PreviewPlan::Build`]
/// when the map is ready and the debounced build should run. The check
/// order matches the error priority of the export input collection.
#[allow(clippy::too_many_arguments)]
pub fn plan_preview(
    place: Option<&GeocodeResult>,
    width_raw: &str,
    span_width_raw: &str,
    height_raw: &str,
    map_state: &MapState,
    enabled: &HashSet<Layer>,
    width_factor_raw: &str,
    frame_width_raw: &str,
    thickness_raw: &str,
    plaque_offset_y_raw: &str,
) -> PreviewPlan {
    if place.is_none() {
        return PreviewPlan::Immediate(PreviewState::Empty);
    }
    let validation: Result<(), String> = (|| {
        let width_mm = parse_width_mm(width_raw)?;
        let span_width_m = parse_span_m(span_width_raw)?;
        let height_mm = parse_height_mm(height_raw)?;
        derive_span_height_m(span_width_m, width_mm, height_mm)?;
        parse_width_factor(width_factor_raw)?;
        parse_frame_width_mm(frame_width_raw)?;
        parse_thickness_mm(thickness_raw)?;
        parse_plaque_offset_y_mm(plaque_offset_y_raw)?;
        Ok(())
    })();
    if let Err(message) = validation {
        return PreviewPlan::Immediate(PreviewState::Error(message));
    }
    if enabled.is_empty() {
        return PreviewPlan::Immediate(PreviewState::Error(
            "Bitte mindestens einen Layer aktivieren.".to_string(),
        ));
    }
    match map_state {
        MapState::Idle | MapState::Loading => PreviewPlan::Immediate(PreviewState::Loading),
        MapState::Error(message) => PreviewPlan::Immediate(PreviewState::Error(message.clone())),
        MapState::Ready(_) => PreviewPlan::Build,
    }
}

/// Feedback after an export click.
#[derive(Clone, Debug, PartialEq)]
pub enum ExportStatus {
    Success {
        top_filename: String,
        backing_filename: String,
        warnings: Vec<String>,
    },
    /// Single-file export (the STL print file).
    Single {
        filename: String,
        warnings: Vec<String>,
    },
    Error(String),
}

/// All inputs an export needs (read from the UI signals).
#[derive(Clone, Debug, PartialEq)]
pub struct ExportInput {
    pub place_name: String,
    pub bbox: BboxDto,
    pub width_mm: f64,
    pub height_mm: f64,
    pub response: MapResponse,
    pub enabled: HashSet<Layer>,
    pub width_factor: f64,
    pub frame_width_mm: f64,
    pub city_name: Option<String>,
    /// Font of the city-name plaque outline text.
    pub plaque_font: PlaqueFont,
    /// Chosen material for the top sheet; `None` uses the default ID 1.
    pub material: Option<XcsMaterial>,
    /// Manual physical top-sheet thickness in mm. Material catalog values
    /// are only presets for this value, never an implicit override.
    pub thickness_mm: f64,
    /// Mirror only the binary STL across the vertical canvas axis.
    pub mirror_stl: bool,
    /// Upward plaque offset in mm; zero preserves the legacy layout.
    pub plaque_offset_y_mm: f64,
}

/// Returns the validated manual top-sheet thickness.
pub fn effective_thickness_mm(input: &ExportInput) -> Result<f64, String> {
    validate_thickness_mm(input.thickness_mm)
}

/// Parses a numeric range input (German decimal comma accepted). `unit`
/// is the suffix used in the range error message, e.g. `" mm"` for
/// physical widths or `""` for unitless factors.
fn parse_range(
    input: &str,
    minimum: f64,
    maximum: f64,
    label: &str,
    unit: &str,
) -> Result<f64, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(format!("Bitte einen Wert für „{label}“ eingeben."));
    }
    let normalized = trimmed.replace(',', ".");
    let value: f64 = normalized
        .parse()
        .map_err(|_| format!("„{trimmed}“ ist kein gültiger Wert für „{label}“."))?;
    if !value.is_finite() || value < minimum || value > maximum {
        let minimum = format_de_number(minimum);
        let maximum = format_de_number(maximum);
        return Err(format!(
            "{label} {trimmed}{unit} ist ungültig: bitte einen Wert zwischen {minimum} und {maximum}{unit} eingeben."
        ));
    }
    Ok(value)
}

/// Parses the global width factor that scales all web widths.
pub fn parse_width_factor(input: &str) -> Result<f64, String> {
    parse_range(
        input,
        MIN_WIDTH_FACTOR,
        MAX_WIDTH_FACTOR,
        "Breitenfaktor",
        "",
    )
}

/// Parses the physical frame width in millimeters.
pub fn parse_frame_width_mm(input: &str) -> Result<f64, String> {
    parse_range(
        input,
        MIN_FRAME_WIDTH_MM,
        MAX_FRAME_WIDTH_MM,
        "Rahmenbreite",
        " mm",
    )
}

/// Validates a manual top-sheet thickness. Catalog values are presets,
/// not a restriction on the physical value the user can enter.
pub fn validate_thickness_mm(value: f64) -> Result<f64, String> {
    if !value.is_finite() || value <= 0.0 {
        return Err(format!(
            "Materialdicke {value} mm ist ungültig: bitte eine positive endliche Zahl eingeben."
        ));
    }
    Ok(value)
}

/// Parses the single manual top-sheet thickness in millimeters.
pub fn parse_thickness_mm(input: &str) -> Result<f64, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Bitte eine Materialdicke in mm eingeben.".to_string());
    }
    let normalized = trimmed.replace(',', ".");
    let value = normalized.parse::<f64>().map_err(|_| {
        format!("„{trimmed}“ ist keine gültige Materialdicke. Bitte z. B. 3 eingeben.")
    })?;
    validate_thickness_mm(value)
}

/// Validates the nonnegative upward plaque offset before geometry layout.
pub fn validate_plaque_offset_y_mm(value: f64) -> Result<f64, String> {
    if !value.is_finite() || value < 0.0 {
        return Err(format!(
            "Schild-Offset {value} mm ist ungültig: bitte eine nichtnegative endliche Zahl eingeben."
        ));
    }
    Ok(value)
}

/// Parses the manual upward plaque offset in millimeters.
pub fn parse_plaque_offset_y_mm(input: &str) -> Result<f64, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Bitte einen Schild-Offset in mm eingeben.".to_string());
    }
    let normalized = trimmed.replace(',', ".");
    let value = normalized.parse::<f64>().map_err(|_| {
        format!("„{trimmed}“ ist kein gültiger Schild-Offset. Bitte z. B. 10 eingeben.")
    })?;
    validate_plaque_offset_y_mm(value)
}

/// Collects the inputs for the physical cutout export.
#[allow(clippy::too_many_arguments)]
pub fn collect_cutout_export_input(
    place: Option<&GeocodeResult>,
    width_raw: &str,
    span_width_raw: &str,
    height_raw: &str,
    map_state: &MapState,
    enabled: &HashSet<Layer>,
    width_factor_raw: &str,
    frame_width_raw: &str,
    city_name_enabled: bool,
    plaque_font: PlaqueFont,
    material_id: Option<u32>,
    thickness_raw: &str,
    mirror_stl: bool,
    plaque_offset_y_raw: &str,
) -> Result<ExportInput, String> {
    let place = place.ok_or_else(|| "Bitte zuerst einen Ort auswählen.".to_string())?;
    let width_mm = parse_width_mm(width_raw)?;
    let span_width_m = parse_span_m(span_width_raw)?;
    let height_mm = parse_height_mm(height_raw)?;
    let span_height_m = derive_span_height_m(span_width_m, width_mm, height_mm)?;
    let bbox = build_bbox_around(place.lat, place.lon, span_width_m, span_height_m)?;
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
    let width_factor = parse_width_factor(width_factor_raw)?;
    let frame_width_mm = parse_frame_width_mm(frame_width_raw)?;
    let city_name = city_name_enabled.then(|| short_place_name(&place.display_name));
    let thickness_mm = parse_thickness_mm(thickness_raw)?;
    let plaque_offset_y_mm = parse_plaque_offset_y_mm(plaque_offset_y_raw)?;
    Ok(ExportInput {
        place_name: place.display_name.clone(),
        bbox,
        width_mm,
        height_mm,
        response,
        enabled: enabled.clone(),
        width_factor,
        frame_width_mm,
        city_name,
        plaque_font,
        material,
        thickness_mm,
        mirror_stl,
        plaque_offset_y_mm,
    })
}

/// Parses the value of the material select: empty → default material,
/// numeric → material id, anything else → actionable German error.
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
        format_de_number(material.thickness_mm)
    )
}

/// Explains a manual/catalog mismatch without changing either value.
/// `None` is the effective default material ID 1, just as in the exporter.
pub fn material_thickness_warning(
    material: Option<&XcsMaterial>,
    thickness_mm: f64,
) -> Option<String> {
    let default_material = find_material(1);
    let material = material.or(default_material.as_ref())?;
    if !thickness_mm.is_finite() || (material.thickness_mm - thickness_mm).abs() <= 0.000_001 {
        return None;
    }
    Some(format!(
        "Die manuelle Dicke {} mm weicht vom Katalogwert {} mm für {} ab. Der manuelle Wert wird verwendet; bitte Material und Schnittparameter prüfen.",
        format_de_number(thickness_mm),
        format_de_number(material.thickness_mm),
        material.name_de,
    ))
}

/// Formats a number for German UI inputs: integers without decimals,
/// otherwise with a German decimal comma.
pub fn format_de_number(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}").replace('.', ",")
    }
}

/// Resolves the chosen material id against the embedded catalog.
/// Unknown ids are reported as an actionable error so that an export never
/// silently happens with an unknown material.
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
        // Generated export layers are not map-layer checkboxes.
        Layer::Cutout => "Schnittkanten",
    }
}

/// German display names of the plaque fonts in select order.
pub fn plaque_font_label(font: PlaqueFont) -> &'static str {
    match font {
        PlaqueFont::StardosStencilBold => "Stencil-Serif (fett)",
        PlaqueFont::StardosStencilRegular => "Stencil-Serif",
        PlaqueFont::AllertaStencil => "Stencil-Sans",
        PlaqueFont::DejaVuSerif => "Serif (klassisch)",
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

/// Smallest and largest supported output dimension in millimeters.
pub const MIN_OUTPUT_MM: f64 = 100.0;
pub const MAX_OUTPUT_MM: f64 = 1000.0;

/// Parses an output dimension (width or height) in millimeters; also
/// accepts a German decimal comma. `label` names the dimension in the
/// empty-input message, `short_label` in the range messages.
fn parse_output_mm(input: &str, label: &str, short_label: &str) -> Result<f64, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(format!("Bitte eine {label} in mm eingeben."));
    }
    let normalized = trimmed.replace(',', ".");
    let value: f64 = normalized
        .parse()
        .map_err(|_| format!("„{trimmed}“ ist keine gültige Zahl. Bitte z. B. 200 eingeben."))?;
    if !value.is_finite() || value <= 0.0 {
        return Err(format!(
            "{short_label} {trimmed} mm ist ungültig: bitte eine positive Zahl eingeben."
        ));
    }
    if value < MIN_OUTPUT_MM || value > MAX_OUTPUT_MM {
        return Err(format!(
            "{short_label} {trimmed} mm ist ungültig: bitte einen Wert zwischen {} und {} mm eingeben.",
            format_de_number(MIN_OUTPUT_MM),
            format_de_number(MAX_OUTPUT_MM)
        ));
    }
    Ok(value)
}

/// Parses the output width input and validates it against the
/// supported physical range.
pub fn parse_width_mm(input: &str) -> Result<f64, String> {
    parse_output_mm(input, "Ausgabebreite", "Breite")
}

/// Parses the output height input and validates it against the
/// supported physical range.
pub fn parse_height_mm(input: &str) -> Result<f64, String> {
    parse_output_mm(input, "Ausgabehöhe", "Höhe")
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

/// Derives the excerpt height in meters from the output aspect ratio.
/// The excerpt always covers the ground area that fills the requested
/// output dimensions, so the map is never stretched or cropped.
pub fn derive_span_height_m(
    span_width_m: f64,
    width_mm: f64,
    height_mm: f64,
) -> Result<f64, String> {
    let span_height_m = span_width_m * height_mm / width_mm;
    if !span_height_m.is_finite() || span_height_m <= 0.0 {
        return Err("Der Ausschnitt ist ungültig: bitte das Ausgabeformat anpassen.".to_string());
    }
    if span_height_m > MAX_SPAN_M {
        return Err(format!(
            "Der Ausschnitt wäre {} m hoch (maximal {} m pro Seite): bitte die Ausgabehöhe verringern oder die Ausschnitt-Breite verkleinern.",
            format_de_number(span_height_m.round()),
            MAX_SPAN_M as i64
        ));
    }
    Ok(span_height_m)
}

/// Builds the map excerpt around the center of the chosen place.
///
/// The raw Nominatim bbox of the search result is far too large for the
/// laser (e.g. Berlin ~44×54 km); instead a rectangular excerpt with
/// edge lengths `span_width_m` (east-west) and `span_height_m`
/// (north-south) is placed around `lat`/`lon` (shared API
/// `LatLonBbox::around_center_rect`, lon span cos-corrected).
pub fn build_bbox_around(
    lat: f64,
    lon: f64,
    span_width_m: f64,
    span_height_m: f64,
) -> Result<BboxDto, String> {
    let bbox = LatLonBbox::around_center_rect(lat, lon, span_width_m, span_height_m)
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
        GeoError::InvalidHeightMm(height) => {
            format!("Höhe {height} mm ist ungültig: bitte eine positive Zahl eingeben.")
        }
        GeoError::InvalidWidthRangeMm {
            value,
            minimum,
            maximum,
        } => format!(
            "Breite {value} mm ist ungültig: bitte einen Wert zwischen {minimum} und {maximum} mm eingeben."
        ),
        GeoError::NoLayersSelected => {
            "Keine Layer ausgewählt: bitte mindestens einen Layer aktivieren.".to_string()
        }
        GeoError::FrameExceedsCanvas => concat!(
            "Der Rahmen ist für diesen Ausschnitt zu breit. ",
            "Bitte Ausgabebreite vergrößern oder Rahmenbreite verringern."
        )
        .to_string(),
        GeoError::InvalidPlaqueOffsetYMm(value) => format!(
            "Schild-Offset {value} mm ist ungültig: bitte eine nichtnegative endliche Zahl eingeben."
        ),
        GeoError::PlaqueOffsetExceedsCanvas { value, maximum } => format!(
            "Schild-Offset {} mm ist zu groß: für dieses Schild sind maximal {} mm möglich. Bitte Offset verringern oder Ausgabehöhe beziehungsweise Schriftgröße anpassen.",
            format_de_number(*value),
            format_de_number(*maximum),
        ),
        GeoError::ExportFailed(reason) => format!("Export fehlgeschlagen: {reason}"),
        GeoError::InvalidSpanM(span) => {
            format!("Ausschnitt-Größe {span} m ist ungültig: bitte eine positive Zahl eingeben.")
        }
        GeoError::GeometryBudgetExceeded(_) => concat!(
            "Der Kartenausschnitt ist zu komplex für die Ausschneide-Berechnung. ",
            "Bitte Layer reduzieren oder einen kleineren Ausschnitt wählen."
        )
        .to_string(),
    }
}

/// Builds the mm canvas from bounding box and desired output size.
pub fn build_canvas(bbox: &BboxDto, width_mm: f64, height_mm: f64) -> Result<MmCanvas, String> {
    let validated = LatLonBbox::new(bbox.south, bbox.west, bbox.north, bbox.east)
        .map_err(|e| geo_error_message(&e))?;
    MmCanvas::new(validated.to_extent(), width_mm, height_mm).map_err(|e| geo_error_message(&e))
}

/// Converts the API response into projected layer paths.
///
/// Only considers enabled layers and discards ways with fewer than two
/// coordinates (not usable for the laser).
/// Converts one way's DTO geometry into shared LatLon coordinates.
/// Shared by [`build_layer_paths`] and the cutout input assembly so both
/// project identical data (WYSIWYG between preview and export).
pub fn way_coordinates(way: &WayDto) -> Vec<LatLon> {
    way.geometry
        .iter()
        .map(|point| LatLon {
            lat: point.lat,
            lon: point.lon,
        })
        .collect()
}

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
                .map(|way| project_path(&way_coordinates(way)))
                .collect(),
        })
        .collect()
}

/// Returns the short place name used for the physical city-name plaque.
pub fn short_place_name(display_name: &str) -> String {
    display_name
        .split(',')
        .next()
        .unwrap_or(display_name)
        .trim()
        .to_string()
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
                            highway: None,
                        },
                        WayDto {
                            id: 2,
                            geometry: vec![LatLonDto {
                                lat: 52.5,
                                lon: 13.4,
                            }],
                            highway: None,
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
                        highway: None,
                    }],
                },
            ],
        }
    }

    fn sample_place() -> GeocodeResult {
        GeocodeResult {
            display_name: "Berlin, Deutschland".to_string(),
            lat: 52.52,
            lon: 13.405,
            bbox: sample_bbox(),
        }
    }

    #[test]
    fn given_valid_input_when_parsing_width_then_returns_value() {
        assert_eq!(parse_width_mm("200").expect("valid"), 200.0);
        assert_eq!(parse_width_mm(" 200,5 ").expect("comma"), 200.5);
    }

    #[test]
    fn given_out_of_range_input_when_parsing_output_size_then_actionable_error() {
        for parse in [parse_width_mm, parse_height_mm] {
            assert!(parse("50").is_err(), "below minimum must error");
            assert!(parse("1500").is_err(), "above maximum must error");
            let message = parse("1500").expect_err("out of range");
            assert!(message.contains("zwischen 100 und 1000"), "{message}");
        }
    }

    #[test]
    fn given_valid_input_when_parsing_height_then_returns_value() {
        assert_eq!(parse_height_mm("200").expect("valid"), 200.0);
        assert_eq!(parse_height_mm("150,5").expect("comma"), 150.5);
        assert!(parse_height_mm("").is_err());
        assert!(parse_height_mm("abc").is_err());
        let message = parse_height_mm("0").expect_err("error");
        assert!(message.contains("Höhe"), "{message}");
    }

    #[test]
    fn given_output_aspect_when_deriving_span_height_then_scales_with_aspect() {
        assert_eq!(
            derive_span_height_m(2000.0, 200.0, 100.0).expect("valid"),
            1000.0
        );
        assert_eq!(
            derive_span_height_m(2000.0, 200.0, 200.0).expect("square"),
            2000.0
        );
    }

    #[test]
    fn given_too_tall_aspect_when_deriving_span_height_then_actionable_error() {
        let message = derive_span_height_m(5000.0, 100.0, 1000.0).expect_err("too tall");

        assert!(message.contains("5000"), "{message}");
        assert!(message.contains("Ausgabehöhe"), "{message}");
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
    fn given_valid_input_when_parsing_width_factor_then_returns_value() {
        assert_eq!(parse_width_factor("0,25").expect("minimum"), 0.25);
        assert_eq!(parse_width_factor("1").expect("valid"), 1.0);
        assert_eq!(parse_width_factor("0,5").expect("comma"), 0.5);
        assert_eq!(parse_width_factor("2").expect("maximum"), 2.0);
    }

    #[test]
    fn given_invalid_input_when_parsing_width_factor_then_actionable_error_without_mm() {
        assert!(parse_width_factor("").is_err());
        assert!(parse_width_factor("abc").is_err());
        assert!(parse_width_factor("0,24").is_err());
        assert!(parse_width_factor("2,1").is_err());
        let message = parse_width_factor("3").expect_err("out of range");
        assert!(message.contains("Breitenfaktor"));
        assert!(message.contains("zwischen 0,25 und 2"), "{message}");
        assert!(!message.contains("mm"), "factor is unitless: {message}");
    }

    #[test]
    fn given_geo_error_when_translating_then_german_actionable_message() {
        assert!(geo_error_message(&GeoError::NoLayersSelected).contains("mindestens einen Layer"));
        assert!(geo_error_message(&GeoError::InvalidWidthMm(0.0)).contains("positive Zahl"));
        assert!(geo_error_message(&GeoError::InvalidHeightMm(0.0)).contains("Höhe 0 mm"));
        assert!(
            geo_error_message(&GeoError::InvalidWidthRangeMm {
                value: 0.5,
                minimum: 0.8,
                maximum: 2.0,
            })
            .contains("zwischen 0.8 und 2")
        );
        assert!(geo_error_message(&GeoError::LatitudeOutOfRange(90.0)).contains("85,0511"));
        assert!(geo_error_message(&GeoError::InvalidBoundingBox).contains("ungültig"));
        assert!(geo_error_message(&GeoError::ExportFailed("xyz".to_string())).contains("xyz"));
        assert!(geo_error_message(&GeoError::InvalidSpanM(0.0)).contains("Ausschnitt-Größe 0 m"));
        assert!(
            geo_error_message(&GeoError::InvalidPlaqueOffsetYMm(-0.1)).contains("Schild-Offset")
        );
        assert!(
            geo_error_message(&GeoError::PlaqueOffsetExceedsCanvas {
                value: 1000.0,
                maximum: 84.136,
            })
            .contains("maximal 84,136 mm")
        );
        assert!(
            geo_error_message(&GeoError::GeometryBudgetExceeded("test")).contains("zu komplex")
        );
    }

    #[test]
    fn given_frame_exceeding_canvas_when_translating_then_german_recovery_message() {
        let input = laser_city_shared::cutout_geometry::CutoutInput::new(5.0, 5.0);
        let error = laser_city_shared::cutout_geometry::build_cutout(&input)
            .expect_err("frame must exceed canvas");

        assert_eq!(
            geo_error_message(&error),
            "Der Rahmen ist für diesen Ausschnitt zu breit. Bitte Ausgabebreite vergrößern oder Rahmenbreite verringern."
        );
    }

    #[test]
    fn given_valid_bbox_and_size_when_building_canvas_then_dimensions_match() {
        let canvas = build_canvas(&sample_bbox(), 200.0, 100.0).expect("valid canvas");

        assert_eq!(canvas.width_mm(), 200.0);
        assert_eq!(canvas.height_mm(), 100.0);
    }

    #[test]
    fn given_inverted_bbox_when_building_canvas_then_error_is_actionable() {
        let inverted = BboxDto {
            south: 53.0,
            west: 13.0,
            north: 52.0,
            east: 14.0,
        };

        assert!(build_canvas(&inverted, 200.0, 100.0).is_err());
    }

    #[test]
    fn given_response_when_building_layer_paths_then_only_enabled_layers_with_valid_ways() {
        let response = sample_response();
        let enabled: HashSet<Layer> = [Layer::Roads].into_iter().collect();

        let layers = build_layer_paths(&response, &enabled);

        assert_eq!(layers.len(), 1);
        assert_eq!(layers[0].paths.len(), 1);
        assert_eq!(layers[0].paths[0][0], project_web_mercator(52.5, 13.4));
    }

    #[test]
    fn given_no_enabled_layers_when_building_layer_paths_then_empty() {
        assert!(build_layer_paths(&sample_response(), &HashSet::new()).is_empty());
    }

    #[test]
    fn given_defaults_when_reading_enabled_layers_then_roads_and_water() {
        let enabled = default_enabled_layers();

        assert!(enabled.contains(&Layer::Roads));
        assert!(enabled.contains(&Layer::Water));
        assert!(!enabled.contains(&Layer::Buildings));
    }

    #[test]
    fn given_display_name_when_deriving_file_stem_then_ascii_slug() {
        assert_eq!(file_stem("München, Bayern"), "munchen");
        assert_eq!(file_stem("---"), "laser-city");
    }

    #[test]
    fn given_each_layer_when_reading_label_then_german_name() {
        assert_eq!(layer_label(Layer::Roads), "Straßen");
        assert_eq!(layer_label(Layer::Cutout), "Schnittkanten");
    }

    #[test]
    fn given_valid_input_when_parsing_span_then_returns_value() {
        assert_eq!(parse_span_m("2000").expect("valid"), 2000.0);
        assert_eq!(parse_span_m("2000,5").expect("comma"), 2000.5);
    }

    #[test]
    fn given_invalid_input_when_parsing_span_then_actionable_error() {
        assert!(parse_span_m("").is_err());
        assert!(parse_span_m("abc").is_err());
        assert!(parse_span_m("0").is_err());
        assert!(
            parse_span_m("6000")
                .expect_err("too large")
                .contains("5000")
        );
    }

    #[test]
    fn given_place_and_span_when_building_bbox_then_square_centered_on_place() {
        let place = sample_place();

        let bbox = build_bbox_around(place.lat, place.lon, 2000.0, 2000.0).expect("bbox");

        assert_ne!(bbox, place.bbox);
        let lat_span_m = (bbox.north - bbox.south) * 111_320.0;
        assert!((lat_span_m - 2000.0).abs() < 0.5);
    }

    #[test]
    fn given_rectangular_spans_when_building_bbox_then_edges_match_their_spans() {
        let place = sample_place();

        let bbox = build_bbox_around(place.lat, place.lon, 2000.0, 1000.0).expect("bbox");

        let lat_span_m = (bbox.north - bbox.south) * 111_320.0;
        assert!((lat_span_m - 1000.0).abs() < 0.5);
        let cos_lat = place.lat.to_radians().cos();
        let lon_span_m = (bbox.east - bbox.west) * 111_320.0 * cos_lat;
        assert!((lon_span_m - 2000.0).abs() < 0.5);
    }

    #[test]
    fn given_invalid_span_when_building_bbox_then_actionable_error() {
        let place = sample_place();
        assert!(build_bbox_around(place.lat, place.lon, 0.0, 2000.0).is_err());
        assert!(build_bbox_around(place.lat, place.lon, 2000.0, 0.0).is_err());
    }

    #[test]
    fn given_place_outside_mercator_when_building_bbox_then_latitude_error() {
        let place = GeocodeResult {
            lat: 90.0,
            ..sample_place()
        };

        let message =
            build_bbox_around(place.lat, place.lon, 2000.0, 2000.0).expect_err("latitude");
        assert!(message.contains("85,0511"));
    }

    #[test]
    fn given_valid_cutout_settings_when_collecting_input_then_only_short_city_name_is_exported() {
        let place = sample_place();

        let input = collect_cutout_export_input(
            Some(&place),
            "200",
            "2000",
            "200",
            &MapState::Ready(sample_response()),
            &default_enabled_layers(),
            "1",
            "3,5",
            true,
            PlaqueFont::default(),
            Some(1),
            "3",
            false,
            "0",
        )
        .expect("cutout export input");

        assert_eq!(input.width_factor, 1.0);
        assert_eq!(input.frame_width_mm, 3.5);
        assert_eq!(input.width_mm, 200.0);
        assert_eq!(input.height_mm, 200.0);
        assert_eq!(input.city_name.as_deref(), Some("Berlin"));
        assert_eq!(input.material.expect("material").id, 1);
        assert_eq!(input.thickness_mm, 3.0);
        assert_eq!(input.response.layers.len(), 2);
    }

    #[test]
    fn given_manual_print_settings_when_collecting_input_then_they_are_preserved() {
        let input = collect_cutout_export_input(
            Some(&sample_place()),
            "200",
            "2000",
            "200",
            &MapState::Ready(sample_response()),
            &default_enabled_layers(),
            "1",
            "3",
            true,
            PlaqueFont::default(),
            Some(174),
            "4,25",
            true,
            "12,5",
        )
        .expect("manual print settings are preserved");

        assert_eq!(input.material.expect("material").id, 174);
        assert_eq!(input.thickness_mm, 4.25);
        assert!(input.mirror_stl);
        assert_eq!(input.plaque_offset_y_mm, 12.5);
    }

    #[test]
    fn given_city_name_disabled_when_collecting_input_then_no_city_name_is_exported() {
        let input = collect_cutout_export_input(
            Some(&sample_place()),
            "200",
            "2000",
            "200",
            &MapState::Ready(sample_response()),
            &default_enabled_layers(),
            "1",
            "3",
            false,
            PlaqueFont::default(),
            None,
            "3",
            false,
            "0",
        )
        .expect("cutout export input");

        assert_eq!(input.city_name, None);
        assert_eq!(input.material, None);
    }

    #[test]
    fn given_no_place_when_collecting_input_then_actionable_error() {
        let result = collect_cutout_export_input(
            None,
            "200",
            "2000",
            "200",
            &MapState::Idle,
            &default_enabled_layers(),
            "1",
            "3",
            true,
            PlaqueFont::default(),
            None,
            "3",
            false,
            "0",
        );

        assert_eq!(
            result.expect_err("error"),
            "Bitte zuerst einen Ort auswählen.".to_string()
        );
    }

    #[test]
    fn given_loading_state_when_collecting_input_then_wait_message() {
        let result = collect_cutout_export_input(
            Some(&sample_place()),
            "200",
            "2000",
            "200",
            &MapState::Loading,
            &default_enabled_layers(),
            "1",
            "3",
            true,
            PlaqueFont::default(),
            None,
            "3",
            false,
            "0",
        );

        assert!(result.expect_err("error").contains("noch geladen"));
    }

    #[test]
    fn given_no_enabled_layers_when_collecting_input_then_layer_error() {
        let result = collect_cutout_export_input(
            Some(&sample_place()),
            "200",
            "2000",
            "200",
            &MapState::Ready(sample_response()),
            &HashSet::new(),
            "1",
            "3",
            true,
            PlaqueFont::default(),
            None,
            "3",
            false,
            "0",
        );

        assert!(
            result
                .expect_err("error")
                .contains("mindestens einen Layer")
        );
    }

    #[test]
    fn given_out_of_range_cutout_settings_when_collecting_input_then_german_error_is_actionable() {
        let place = sample_place();
        let result = collect_cutout_export_input(
            Some(&place),
            "200",
            "2000",
            "200",
            &MapState::Ready(sample_response()),
            &default_enabled_layers(),
            "0,2",
            "3",
            true,
            PlaqueFont::default(),
            None,
            "3",
            false,
            "0",
        );

        assert!(result.expect_err("error").contains("Breitenfaktor"));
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
            assert!(message.contains(raw));
        }
    }

    #[test]
    fn given_number_when_formatting_german_then_uses_integer_or_decimal_comma() {
        assert_eq!(format_de_number(2000.0), "2000");
        assert_eq!(format_de_number(1.5), "1,5");
    }

    #[test]
    fn given_default_material_when_checking_manual_thickness_then_warning_uses_default_catalog_value()
     {
        let warning = material_thickness_warning(None, 4.25)
            .expect("the effective default material must be checked");

        assert!(warning.contains("Katalogwert 3 mm"), "{warning}");
        assert!(
            warning.contains("Der manuelle Wert wird verwendet"),
            "{warning}"
        );
    }

    #[test]
    fn given_material_when_building_option_label_then_german_name_and_thickness() {
        let material = find_material(1).expect("material");

        assert_eq!(
            material_option_label(&material),
            "3mm Lindensperrholz · 3 mm"
        );
    }

    #[test]
    fn given_no_material_id_when_resolving_then_none() {
        assert_eq!(resolve_material(None).expect("valid"), None);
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

    fn roads_enabled() -> HashSet<Layer> {
        [Layer::Roads].into_iter().collect()
    }

    #[test]
    fn given_no_place_when_planning_preview_then_empty_even_with_invalid_width() {
        let plan = plan_preview(
            None,
            "abc",
            "2000",
            "200",
            &MapState::Idle,
            &roads_enabled(),
            "1",
            "6",
            "3",
            "0",
        );

        assert_eq!(plan, PreviewPlan::Immediate(PreviewState::Empty));
    }

    #[test]
    fn given_invalid_width_when_planning_preview_then_error_before_map_state() {
        let expected = parse_width_mm("abc").expect_err("invalid width");
        for map_state in [
            MapState::Loading,
            MapState::Ready(sample_response()),
            MapState::Error("Netzwerkfehler".to_string()),
        ] {
            let plan = plan_preview(
                Some(&sample_place()),
                "abc",
                "2000",
                "200",
                &map_state,
                &roads_enabled(),
                "1",
                "6",
                "3",
                "0",
            );

            assert_eq!(
                plan,
                PreviewPlan::Immediate(PreviewState::Error(expected.clone()))
            );
        }
    }

    #[test]
    fn given_invalid_span_or_height_when_planning_preview_then_error() {
        for (span_width, height) in [
            ("0", "200"),
            ("2000", "-5"),
            ("abc", "200"),
            ("5000", "1000"),
        ] {
            let plan = plan_preview(
                Some(&sample_place()),
                "200",
                span_width,
                height,
                &MapState::Ready(sample_response()),
                &roads_enabled(),
                "1",
                "6",
                "3",
                "0",
            );

            assert!(
                matches!(plan, PreviewPlan::Immediate(PreviewState::Error(_))),
                "span {span_width} height {height} must error, got {plan:?}"
            );
        }
    }

    #[test]
    fn given_invalid_width_factor_or_frame_when_planning_preview_then_error() {
        for (width_factor, frame_width) in [("3", "6"), ("1", "1"), ("0.2", "6"), ("1", "11")] {
            let plan = plan_preview(
                Some(&sample_place()),
                "200",
                "2000",
                "2000",
                &MapState::Ready(sample_response()),
                &roads_enabled(),
                width_factor,
                frame_width,
                "3",
                "0",
            );

            assert!(
                matches!(plan, PreviewPlan::Immediate(PreviewState::Error(_))),
                "factor {width_factor} frame {frame_width} must error, got {plan:?}"
            );
        }
    }

    #[test]
    fn given_several_invalid_inputs_when_planning_preview_then_first_error_wins() {
        let width_error = parse_width_mm("abc").expect_err("invalid width");
        let plan = plan_preview(
            Some(&sample_place()),
            "abc",
            "abc",
            "200",
            &MapState::Ready(sample_response()),
            &HashSet::new(),
            "3",
            "1",
            "3",
            "0",
        );

        assert_eq!(
            plan,
            PreviewPlan::Immediate(PreviewState::Error(width_error))
        );
    }

    #[test]
    fn given_no_enabled_layers_when_planning_preview_then_layer_error_before_map_state() {
        let plan = plan_preview(
            Some(&sample_place()),
            "200",
            "2000",
            "200",
            &MapState::Loading,
            &HashSet::new(),
            "1",
            "6",
            "3",
            "0",
        );

        assert_eq!(
            plan,
            PreviewPlan::Immediate(PreviewState::Error(
                "Bitte mindestens einen Layer aktivieren.".to_string()
            ))
        );
    }

    #[test]
    fn given_map_idle_or_loading_when_planning_preview_then_loading() {
        for map_state in [MapState::Idle, MapState::Loading] {
            let plan = plan_preview(
                Some(&sample_place()),
                "200",
                "2000",
                "200",
                &map_state,
                &roads_enabled(),
                "1",
                "6",
                "3",
                "0",
            );

            assert_eq!(plan, PreviewPlan::Immediate(PreviewState::Loading));
        }
    }

    #[test]
    fn given_map_error_when_planning_preview_then_that_error() {
        let plan = plan_preview(
            Some(&sample_place()),
            "200",
            "2000",
            "200",
            &MapState::Error("Kartendienst nicht erreichbar".to_string()),
            &roads_enabled(),
            "1",
            "6",
            "3",
            "0",
        );

        assert_eq!(
            plan,
            PreviewPlan::Immediate(PreviewState::Error(
                "Kartendienst nicht erreichbar".to_string()
            ))
        );
    }

    #[test]
    fn given_ready_map_and_valid_inputs_when_planning_preview_then_build() {
        let plan = plan_preview(
            Some(&sample_place()),
            "200",
            "2000",
            "200",
            &MapState::Ready(sample_response()),
            &roads_enabled(),
            "0,25",
            "6",
            "3",
            "0",
        );

        assert_eq!(plan, PreviewPlan::Build);
    }

    #[test]
    fn given_manual_thickness_when_parsing_then_accepts_positive_finite_mm() {
        assert_eq!(parse_thickness_mm("3").expect("integer"), 3.0);
        assert_eq!(parse_thickness_mm(" 4,25 ").expect("comma"), 4.25);
    }

    #[test]
    fn given_invalid_manual_thickness_when_parsing_then_actionable_error() {
        for raw in ["", "abc", "0", "-1", "NaN", "inf"] {
            assert!(parse_thickness_mm(raw).is_err(), "{raw:?} must fail");
        }
        assert!(
            parse_thickness_mm("0")
                .expect_err("zero must fail")
                .contains("positive endliche")
        );
    }

    #[test]
    fn given_plaque_offset_when_parsing_then_accepts_only_nonnegative_finite_mm() {
        assert_eq!(parse_plaque_offset_y_mm("0").expect("zero"), 0.0);
        assert_eq!(parse_plaque_offset_y_mm(" 1,5 ").expect("comma"), 1.5);
        for raw in ["", "abc", "-0,1", "NaN", "inf"] {
            assert!(parse_plaque_offset_y_mm(raw).is_err(), "{raw:?} must fail");
        }
    }
}
