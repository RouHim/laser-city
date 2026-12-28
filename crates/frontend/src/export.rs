//! Client-side two-sheet export via `laser-city-shared` (no export endpoint).
//!
//! Produces independent top and backing SVG, XCS or XS files from the loaded
//! map data and triggers the browser downloads. wasm32 only for the download
//! wrapper; the file builder is natively testable.

use laser_city_shared::cutout_export::{backing_sheet, top_sheet};
use laser_city_shared::cutout_geometry::build_cutout;
use laser_city_shared::material::{XcsMaterial, find_material};
use laser_city_shared::print_mesh::build_print_mesh;
use laser_city_shared::stl_writer::write_binary_stl;
use laser_city_shared::svg_generator::{SvgOptions, generate_svg};
use laser_city_shared::xcs_writer::{UuidIdSource, XcsOptions, generate_xcs};
use laser_city_shared::xs_writer::generate_xs;

use crate::cutout_model::{build_cutout_input, warning_messages};
use crate::download::download_binary_file;
use crate::model::{ExportInput, build_canvas, file_stem, geo_error_message};

/// File formats supported by the physical two-sheet export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CutoutExportFormat {
    Svg,
    Xcs,
    Xs,
}

impl CutoutExportFormat {
    fn extension(self) -> &'static str {
        match self {
            Self::Svg => "svg",
            Self::Xcs => "xcs",
            Self::Xs => "xs",
        }
    }

    fn mime_type(self) -> &'static str {
        match self {
            Self::Svg => "image/svg+xml",
            Self::Xcs => "application/json",
            Self::Xs => "application/zip",
        }
    }
}

/// One downloadable file of a cutout pair.
#[derive(Debug, Clone, PartialEq)]
pub struct CutoutExportFile {
    pub filename: String,
    pub content: Vec<u8>,
    pub mime_type: &'static str,
}

/// The independent top and backing documents produced from one input.
#[derive(Debug, Clone, PartialEq)]
pub struct CutoutExportPair {
    pub top: CutoutExportFile,
    pub backing: CutoutExportFile,
    pub warnings: Vec<String>,
}

fn export_file(
    stem: &str,
    suffix: &str,
    format: CutoutExportFormat,
    content: Vec<u8>,
) -> CutoutExportFile {
    CutoutExportFile {
        filename: format!("{stem}-{suffix}.{}", format.extension()),
        content,
        mime_type: format.mime_type(),
    }
}

/// Resolves the top-sheet material: the chosen one or the default ID 1.
fn top_material(input: &ExportInput) -> Result<XcsMaterial, String> {
    match &input.material {
        Some(material) => Ok(material.clone()),
        None => {
            find_material(1).ok_or_else(|| "Das Standardmaterial wurde nicht gefunden.".to_string())
        }
    }
}

/// Builds both files without browser I/O, so all format contracts are
/// natively testable and the wasm wrapper only downloads the result.
pub fn build_export_pair(
    input: &ExportInput,
    format: CutoutExportFormat,
    created_ms: i64,
) -> Result<CutoutExportPair, String> {
    let canvas = build_canvas(&input.bbox, input.width_mm, input.height_mm)?;
    let cutout_input = build_cutout_input(input, &canvas)?;
    let geometry = build_cutout(&cutout_input).map_err(|error| geo_error_message(&error))?;
    let top = top_sheet(&canvas, &geometry).map_err(|error| geo_error_message(&error))?;
    let backing = backing_sheet(&geometry).map_err(|error| geo_error_message(&error))?;
    let warnings = warning_messages(&geometry);
    let stem = file_stem(&input.place_name);

    let (top_content, backing_content) = match format {
        CutoutExportFormat::Svg => {
            let options = SvgOptions { show_frame: false };
            (
                generate_svg(&top.canvas, &top.layers, &options).into_bytes(),
                generate_svg(&backing.canvas, &backing.layers, &options).into_bytes(),
            )
        }
        CutoutExportFormat::Xcs | CutoutExportFormat::Xs => {
            let top_material = Some(top_material(input)?);
            let backing_material = find_material(1424)
                .ok_or_else(|| "Das Rückseitenmaterial wurde nicht gefunden.".to_string())?;
            let mut top_options = XcsOptions::new("M1", 10, created_ms);
            top_options.show_frame = false;
            top_options.material = top_material;
            let mut backing_options = XcsOptions::new("M1", 10, created_ms);
            backing_options.show_frame = false;
            backing_options.material = Some(backing_material);
            let mut ids = UuidIdSource;
            if format == CutoutExportFormat::Xcs {
                (
                    generate_xcs(&top.canvas, &top.layers, &top_options, &mut ids)
                        .map_err(|error| geo_error_message(&error))?
                        .into_bytes(),
                    generate_xcs(&backing.canvas, &backing.layers, &backing_options, &mut ids)
                        .map_err(|error| geo_error_message(&error))?
                        .into_bytes(),
                )
            } else {
                (
                    generate_xs(&top.canvas, &top.layers, &top_options, &mut ids)
                        .map_err(|error| geo_error_message(&error))?,
                    generate_xs(&backing.canvas, &backing.layers, &backing_options, &mut ids)
                        .map_err(|error| geo_error_message(&error))?,
                )
            }
        }
    };

    Ok(CutoutExportPair {
        top: export_file(&stem, "top", format, top_content),
        backing: export_file(&stem, "backing", format, backing_content),
        warnings,
    })
}

/// Builds and downloads both independent sheets. If the second browser
/// download fails, the error names the first file so a partial result is
/// never reported as a successful pair.
pub fn export_cutout(
    input: &ExportInput,
    format: CutoutExportFormat,
) -> Result<CutoutExportPair, String> {
    let pair = build_export_pair(input, format, js_sys::Date::now() as i64)?;
    download_binary_file(&pair.top.filename, &pair.top.content, pair.top.mime_type)?;
    if let Err(error) = download_binary_file(
        &pair.backing.filename,
        &pair.backing.content,
        pair.backing.mime_type,
    ) {
        return Err(format!(
            "{} wurde gestartet, aber {} konnte nicht heruntergeladen werden: {error}",
            pair.top.filename, pair.backing.filename
        ));
    }
    Ok(pair)
}

/// The single-file STL print export of the top sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct StlExport {
    pub file: CutoutExportFile,
    pub warnings: Vec<String>,
}

/// Builds the binary STL of the top sheet extruded to the selected
/// top-material thickness, without browser I/O.
pub fn build_stl_export(input: &ExportInput) -> Result<StlExport, String> {
    let canvas = build_canvas(&input.bbox, input.width_mm, input.height_mm)?;
    let cutout_input = build_cutout_input(input, &canvas)?;
    let geometry = build_cutout(&cutout_input).map_err(|error| geo_error_message(&error))?;
    let thickness_mm = top_material(input)?.thickness_mm;
    let mesh =
        build_print_mesh(&geometry, thickness_mm).map_err(|error| geo_error_message(&error))?;
    let stem = file_stem(&input.place_name);
    Ok(StlExport {
        file: CutoutExportFile {
            filename: format!("{stem}-top.stl"),
            content: write_binary_stl(&mesh.triangles),
            mime_type: "model/stl",
        },
        warnings: warning_messages(&geometry),
    })
}

/// Builds and downloads the single STL print file.
pub fn export_stl(input: &ExportInput) -> Result<StlExport, String> {
    let export = build_stl_export(input)?;
    download_binary_file(
        &export.file.filename,
        &export.file.content,
        export.file.mime_type,
    )?;
    Ok(export)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::{BboxDto, LatLonDto, LayerDataDto, MapResponse, WayDto};
    use laser_city_shared::layer::Layer;
    use laser_city_shared::plaque_font::PlaqueFont;

    fn sample_input() -> ExportInput {
        ExportInput {
            place_name: "Berlin, Deutschland".to_string(),
            bbox: BboxDto {
                south: 52.0,
                west: 13.0,
                north: 53.0,
                east: 14.0,
            },
            width_mm: 200.0,
            height_mm: 100.0,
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
                        highway: None,
                    }],
                }],
            },
            enabled: [Layer::Roads].into_iter().collect(),
            width_factor: 1.0,
            frame_width_mm: 3.0,
            city_name: None,
            plaque_font: PlaqueFont::default(),
            material: None,
        }
    }

    fn text_only_input() -> ExportInput {
        let mut input = sample_input();
        input.response = MapResponse { layers: Vec::new() };
        input.city_name = Some("Berlin".to_string());
        input
    }

    #[test]
    fn given_text_only_input_when_building_svg_pair_then_two_distinct_files_are_generated() {
        let pair =
            build_export_pair(&text_only_input(), CutoutExportFormat::Svg, 0).expect("SVG pair");

        assert_eq!(pair.top.filename, "berlin-top.svg");
        assert_eq!(pair.backing.filename, "berlin-backing.svg");
        assert_eq!(pair.top.mime_type, "image/svg+xml");
        let top = String::from_utf8(pair.top.content).expect("top SVG is UTF-8");
        let backing = String::from_utf8(pair.backing.content).expect("backing SVG is UTF-8");
        // The plaque letters are cut geometry, so there is no text layer.
        assert!(!top.contains("layer-text"));
        assert!(top.contains("layer-cutout"));
        assert!(!backing.contains("layer-text"));
        assert!(backing.contains("layer-cutout"));
    }

    #[test]
    fn given_text_only_input_when_building_xcs_and_xs_pairs_then_materials_and_operations_stay_separate()
     {
        for format in [CutoutExportFormat::Xcs, CutoutExportFormat::Xs] {
            let pair = build_export_pair(&text_only_input(), format, 1_798_100_259_339)
                .expect("xTool pair");
            let top = String::from_utf8_lossy(&pair.top.content);
            let backing = String::from_utf8_lossy(&pair.backing.content);

            assert!(
                pair.top
                    .filename
                    .ends_with(if format == CutoutExportFormat::Xcs {
                        ".xcs"
                    } else {
                        ".xs"
                    })
            );
            assert!(pair.backing.filename.contains("-backing."));
            // The top sheet only ever cuts: the plaque letters are cut
            // geometry, not an engraving.
            assert!(!top.contains("\"processingType\":\"VECTOR_ENGRAVING\""));
            assert!(top.contains("\"processingType\":\"VECTOR_CUTTING\""));
            assert!(top.contains("\"material\":1"));
            assert!(!backing.contains("\"processingType\":\"VECTOR_ENGRAVING\""));
            assert!(backing.contains("\"processingType\":\"VECTOR_CUTTING\""));
            assert!(backing.contains("\"material\":1424"));
        }
    }

    #[test]
    fn given_overlong_city_name_when_building_pair_then_warning_is_returned_without_plaque() {
        let mut input = text_only_input();
        input.width_mm = 40.0;
        input.city_name =
            Some("Ein sehr langer Ortsname der nicht in den Rahmen passt".to_string());

        let pair = build_export_pair(&input, CutoutExportFormat::Svg, 0)
            .expect("overlong name is non-fatal");
        let top = String::from_utf8(pair.top.content).expect("top SVG is UTF-8");

        assert!(
            pair.warnings
                .iter()
                .any(|warning| warning.contains("Der Stadtname passt nicht auf die Karte"))
        );
        assert!(!top.contains("layer-text"));
        assert!(top.contains("layer-cutout"));
    }

    fn stl_axis_bounds(bytes: &[u8], axis: usize) -> (f32, f32) {
        let count = u32::from_le_bytes(bytes[80..84].try_into().expect("count")) as usize;
        assert_eq!(bytes.len(), 84 + 50 * count, "binary STL length");
        let mut bounds = (f32::INFINITY, f32::NEG_INFINITY);
        for index in 0..count {
            let base = 84 + 50 * index;
            for vertex in 0..3 {
                let offset = base + 12 + 12 * vertex + 4 * axis;
                let value =
                    f32::from_le_bytes(bytes[offset..offset + 4].try_into().expect("axis bytes"));
                bounds = (bounds.0.min(value), bounds.1.max(value));
            }
        }
        bounds
    }

    #[test]
    fn given_text_only_input_when_building_stl_then_single_top_file_with_default_thickness() {
        let export = build_stl_export(&text_only_input()).expect("STL export");

        assert_eq!(export.file.filename, "berlin-top.stl");
        assert_eq!(export.file.mime_type, "model/stl");
        let bytes = &export.file.content;
        assert!(bytes.len() > 84, "STL needs at least one triangle");
        // Default material ID 1 is 3 mm linden plywood; z vertices are
        // constructed as exact literals, so the bounds are exact.
        assert_eq!(stl_axis_bounds(bytes, 2), (0.0, 3.0));
        // The output dimensions are the requested canvas size.
        let (min_x, max_x) = stl_axis_bounds(bytes, 0);
        let (min_y, max_y) = stl_axis_bounds(bytes, 1);
        assert!(min_x.abs() < 0.001 && (max_x - 200.0).abs() < 0.001);
        assert!(min_y.abs() < 0.001 && (max_y - 100.0).abs() < 0.001);
    }

    #[test]
    fn given_chosen_material_when_building_stl_then_thickness_follows_the_material() {
        let mut input = text_only_input();
        input.material = find_material(174); // 1.5 mm dog tag

        let export = build_stl_export(&input).expect("STL export");

        assert_eq!(stl_axis_bounds(&export.file.content, 2), (0.0, 1.5));
    }
}
