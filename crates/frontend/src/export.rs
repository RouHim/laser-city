//! Clientseitiger Export über `laser-city-shared` (kein Export-Endpoint).
//!
//! Erzeugt SVG bzw. XCS aus den geladenen Kartendaten und stößt den
//! Browser-Download an. Nur wasm32 lauffähig (js-sys für den Zeitstempel,
//! web-sys für den Download).

use laser_city_shared::layer_paths::LayerPaths;
use laser_city_shared::svg_generator::{SvgOptions, generate_svg};
use laser_city_shared::xcs_writer::{UuidIdSource, XcsOptions, generate_xcs};

use crate::download::download_text_file;
use crate::model::{ExportInput, build_canvas, build_layer_paths, file_stem, geo_error_message};

/// Exportiert die aktuellen Daten als SVG und lädt die Datei herunter.
///
/// Gibt den Dateinamen bei Erfolg zurück.
pub fn export_svg(input: &ExportInput) -> Result<String, String> {
    let canvas = build_canvas(&input.bbox, input.width_mm)?;
    let layers = exportable_layers(input)?;
    let svg = generate_svg(
        &canvas,
        &layers,
        &SvgOptions {
            show_frame: input.show_frame,
        },
    );
    let filename = format!("{}.svg", file_stem(&input.place_name));
    download_text_file(&filename, &svg, "image/svg+xml")?;
    Ok(filename)
}

/// Exportiert die aktuellen Daten als XCS für die xTool M1 (10 W)
/// und lädt die Datei herunter. Gibt den Dateinamen bei Erfolg zurück.
pub fn export_xcs(input: &ExportInput) -> Result<String, String> {
    let canvas = build_canvas(&input.bbox, input.width_mm)?;
    let layers = exportable_layers(input)?;

    let created_ms = js_sys::Date::now() as i64;
    let mut options = XcsOptions::new("M1", 10, created_ms);
    options.show_frame = input.show_frame;
    let mut ids = UuidIdSource;
    let xcs = generate_xcs(&canvas, &layers, &options, &mut ids)
        .map_err(|error| geo_error_message(&error))?;

    let filename = format!("{}.xcs", file_stem(&input.place_name));
    download_text_file(&filename, &xcs, "application/json")?;
    Ok(filename)
}

/// Layer-Pfade für den Export: nur aktivierte Layer, nur Layer mit
/// verwertbaren Pfaden. Fehler, wenn nichts übrig bleibt.
fn exportable_layers(input: &ExportInput) -> Result<Vec<LayerPaths>, String> {
    let layers: Vec<LayerPaths> = build_layer_paths(&input.response, &input.enabled)
        .into_iter()
        .filter(|layer| !layer.paths.is_empty())
        .collect();
    if layers.is_empty() {
        return Err(
            "Keine Daten zum Exportieren: die gewählten Layer enthalten für diesen Ausschnitt keine Wege."
                .to_string(),
        );
    }
    Ok(layers)
}
