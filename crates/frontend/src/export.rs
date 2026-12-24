//! Client-side export via `laser-city-shared` (no export endpoint).
//!
//! Produces SVG, XCS or XS from the loaded map data and triggers the
//! browser download. wasm32 only (js-sys for the timestamp, web-sys for
//! the download).

use laser_city_shared::layer_paths::LayerPaths;
use laser_city_shared::mm_canvas::MmCanvas;
use laser_city_shared::svg_generator::{SvgOptions, generate_svg};
use laser_city_shared::xcs_writer::{UuidIdSource, XcsOptions, generate_xcs};
use laser_city_shared::xs_writer::generate_xs;

use crate::download::{download_binary_file, download_text_file};
use crate::model::{ExportInput, assemble_layers, build_canvas, file_stem, geo_error_message};

/// Builds the XCS options from the export input (pure, natively testable):
/// machine M1 (10 W), frame option and chosen material.
fn xcs_options(input: &ExportInput, created_ms: i64) -> XcsOptions {
    let mut options = XcsOptions::new("M1", 10, created_ms);
    options.show_frame = input.show_frame;
    options.material = input.material.clone();
    options
}

/// Exports the current data as SVG and downloads the file.
///
/// Returns the file name on success.
pub fn export_svg(input: &ExportInput) -> Result<String, String> {
    let canvas = build_canvas(&input.bbox, input.width_mm)?;
    let layers = exportable_layers(input, &canvas)?;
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

/// Exports the current data as XCS for the xTool M1 (10 W) and downloads
/// the file. Returns the file name on success.
pub fn export_xcs(input: &ExportInput) -> Result<String, String> {
    let canvas = build_canvas(&input.bbox, input.width_mm)?;
    let layers = exportable_layers(input, &canvas)?;

    let created_ms = js_sys::Date::now() as i64;
    let options = xcs_options(input, created_ms);
    let mut ids = UuidIdSource;
    let xcs = generate_xcs(&canvas, &layers, &options, &mut ids)
        .map_err(|error| geo_error_message(&error))?;

    let filename = format!("{}.xcs", file_stem(&input.place_name));
    download_text_file(&filename, &xcs, "application/json")?;
    Ok(filename)
}

/// Exports the current data as .xs (xTool Studio >= 1.7, ZIP container)
/// for the xTool M1 (10 W) and downloads the file. Returns the file name
/// on success.
pub fn export_xs(input: &ExportInput) -> Result<String, String> {
    let canvas = build_canvas(&input.bbox, input.width_mm)?;
    let layers = exportable_layers(input, &canvas)?;

    let created_ms = js_sys::Date::now() as i64;
    let options = xcs_options(input, created_ms);
    let mut ids = UuidIdSource;
    let xs = generate_xs(&canvas, &layers, &options, &mut ids)
        .map_err(|error| geo_error_message(&error))?;

    let filename = format!("{}.xs", file_stem(&input.place_name));
    download_binary_file(&filename, &xs, "application/zip")?;
    Ok(filename)
}

/// Layer paths for the export. Delegates to [`assemble_layers`] so that
/// preview and export share exactly one assembly rule (including the
/// text-only case and the shared "no data" error).
fn exportable_layers(input: &ExportInput, canvas: &MmCanvas) -> Result<Vec<LayerPaths>, String> {
    assemble_layers(canvas, &input.response, &input.enabled, &input.text_lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::{BboxDto, LatLonDto, LayerDataDto, MapResponse, WayDto};
    use laser_city_shared::layer::Layer;
    use laser_city_shared::material::find_material;

    fn sample_input(text_lines: Vec<String>) -> ExportInput {
        ExportInput {
            place_name: "Berlin, Deutschland".to_string(),
            bbox: BboxDto {
                south: 52.0,
                west: 13.0,
                north: 53.0,
                east: 14.0,
            },
            width_mm: 200.0,
            response: MapResponse {
                layers: vec![LayerDataDto {
                    layer: Layer::Roads,
                    ways: vec![WayDto {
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
                    }],
                }],
            },
            enabled: [Layer::Roads].into_iter().collect(),
            show_frame: true,
            text_lines,
            material: None,
        }
    }

    #[test]
    fn given_text_lines_when_collecting_exportable_layers_then_text_layer_appended() {
        let input = sample_input(vec![
            "Berlin".to_string(),
            "52.5200 N  13.4050 O".to_string(),
        ]);
        let canvas = build_canvas(&input.bbox, input.width_mm).expect("canvas");

        let layers = exportable_layers(&input, &canvas).expect("layer");

        let text_layers: Vec<_> = layers
            .iter()
            .filter(|layer| layer.style.layer == Layer::Text)
            .collect();
        assert_eq!(text_layers.len(), 1);
        assert!(!text_layers[0].paths.is_empty());
    }

    #[test]
    fn given_no_text_lines_when_collecting_exportable_layers_then_no_text_layer() {
        let input = sample_input(Vec::new());
        let canvas = build_canvas(&input.bbox, input.width_mm).expect("canvas");

        let layers = exportable_layers(&input, &canvas).expect("layer");

        assert!(!layers.iter().any(|layer| layer.style.layer == Layer::Text));
        assert!(!layers.is_empty());
    }

    #[test]
    fn given_no_map_ways_when_collecting_exportable_layers_then_actionable_error() {
        let mut input = sample_input(Vec::new());
        input.response = MapResponse { layers: Vec::new() };
        let canvas = build_canvas(&input.bbox, input.width_mm).expect("canvas");

        let message = match exportable_layers(&input, &canvas) {
            Err(message) => message,
            Ok(_) => panic!("expected an error"),
        };

        assert!(message.contains("Keine Daten"));
        assert!(
            !message.contains("Exportieren"),
            "wording must stay neutral because preview and export share it: {message}"
        );
    }

    #[test]
    fn given_no_map_ways_but_text_lines_when_collecting_exportable_layers_then_text_only_allowed() {
        let mut input = sample_input(vec![
            "Berlin".to_string(),
            "52.5200 N  13.4050 O".to_string(),
        ]);
        input.response = MapResponse { layers: Vec::new() };
        let canvas = build_canvas(&input.bbox, input.width_mm).expect("canvas");

        let layers = exportable_layers(&input, &canvas).expect("text-only export is allowed");

        assert_eq!(layers.len(), 1);
        assert_eq!(layers[0].style.layer, Layer::Text);
        assert!(!layers[0].paths.is_empty());
    }

    #[test]
    fn given_input_with_material_when_building_xcs_options_then_material_propagates() {
        let mut input = sample_input(Vec::new());
        input.material = find_material(1);
        input.show_frame = false;

        let options = xcs_options(&input, 1_798_100_259_339);

        assert_eq!(options.material, input.material);
        assert!(!options.show_frame);
        assert_eq!(options.device_id, "M1");
        assert_eq!(options.device_power, 10);
        assert_eq!(options.created_ms, 1_798_100_259_339);
    }

    #[test]
    fn given_input_without_material_when_building_xcs_options_then_no_material() {
        let input = sample_input(Vec::new());

        let options = xcs_options(&input, 1_798_100_259_339);

        assert_eq!(options.material, None);
        assert!(options.show_frame);
    }
}
