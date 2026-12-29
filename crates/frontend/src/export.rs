//! Client-side two-sheet export via `laser-city-shared` (no export endpoint).
//!
//! Produces independent top and backing SVG, XCS or XS files from the loaded
//! map data and triggers the browser downloads. wasm32 only for the download
//! wrapper; the file builder is natively testable.

use laser_city_shared::cutout_export::{backing_sheet, top_sheet};
use laser_city_shared::cutout_geometry::{CutoutGeometry, build_cutout};
use laser_city_shared::material::{XcsMaterial, find_material};
use laser_city_shared::print_mesh::build_print_mesh;
use laser_city_shared::stl_writer::write_binary_stl;
use laser_city_shared::svg_generator::{SvgOptions, generate_svg};
use laser_city_shared::xcs_writer::{UuidIdSource, XcsOptions, generate_xcs};
use laser_city_shared::xs_writer::generate_xs;

use crate::cutout_model::{build_cutout_input, export_warning_messages, print_warning_messages};
use crate::download::download_binary_file;
use crate::model::{
    ExportInput, build_canvas, effective_thickness_mm, file_stem, geo_error_message,
};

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

/// Resolves the top-sheet material and applies the manual thickness while
/// preserving the selected material's ID and cutting parameters.
fn top_material(input: &ExportInput) -> Result<XcsMaterial, String> {
    let mut material = match &input.material {
        Some(material) => material.clone(),
        None => find_material(1)
            .ok_or_else(|| "Das Standardmaterial wurde nicht gefunden.".to_string())?,
    };
    material.thickness_mm = effective_thickness_mm(input)?;
    Ok(material)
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
    let warnings = export_warning_messages(input, &geometry);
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

/// Mirrors only the geometry consumed by the print-mesher. The mesher
/// re-normalizes ring orientation and triangle winding afterwards.
fn mirrored_print_geometry(geometry: &CutoutGeometry) -> CutoutGeometry {
    let mut mirrored = geometry.clone();
    for polygon in &mut mirrored.retained_polygons {
        for point in &mut polygon.outer {
            point.x = geometry.width_mm - point.x;
        }
        for hole in &mut polygon.holes {
            for point in hole {
                point.x = geometry.width_mm - point.x;
            }
        }
    }
    mirrored
}

/// Builds the binary STL of the top sheet extruded to the manual
/// thickness, without browser I/O.
pub fn build_stl_export(input: &ExportInput) -> Result<StlExport, String> {
    let canvas = build_canvas(&input.bbox, input.width_mm, input.height_mm)?;
    let cutout_input = build_cutout_input(input, &canvas)?;
    let geometry = build_cutout(&cutout_input).map_err(|error| geo_error_message(&error))?;
    let geometry = if input.mirror_stl {
        mirrored_print_geometry(&geometry)
    } else {
        geometry
    };
    let thickness_mm = effective_thickness_mm(input)?;
    let mesh =
        build_print_mesh(&geometry, thickness_mm).map_err(|error| geo_error_message(&error))?;
    let mut warnings = export_warning_messages(input, &geometry);
    warnings.extend(print_warning_messages(&geometry));
    let stem = file_stem(&input.place_name);
    let suffix = if input.mirror_stl {
        "top-mirrored"
    } else {
        "top"
    };
    Ok(StlExport {
        file: CutoutExportFile {
            filename: format!("{stem}-{suffix}.stl"),
            content: write_binary_stl(&mesh.triangles),
            mime_type: "model/stl",
        },
        warnings,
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
            thickness_mm: 3.0,
            mirror_stl: false,
            plaque_offset_y_mm: 0.0,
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

    fn laser_plane_thickness(bytes: &[u8]) -> f64 {
        let document: serde_json::Value =
            serde_json::from_slice(bytes).expect("XCS document is JSON");
        document["device"]["data"]["value"][0][1]["data"]["LASER_PLANE"]["thickness"]
            .as_f64()
            .expect("numeric LASER_PLANE thickness")
    }

    #[test]
    fn given_manual_thickness_when_building_xcs_then_only_top_thickness_changes() {
        let mut input = text_only_input();
        input.thickness_mm = 4.25;

        let pair = build_export_pair(&input, CutoutExportFormat::Xcs, 0).expect("XCS pair");

        assert_eq!(laser_plane_thickness(&pair.top.content), 4.25);
        assert_eq!(laser_plane_thickness(&pair.backing.content), 3.5);
    }

    #[test]
    fn given_material_thickness_mismatch_when_building_pair_then_warning_is_returned() {
        let mut input = text_only_input();
        input.material = find_material(174);
        input.thickness_mm = 4.25;

        let pair = build_export_pair(&input, CutoutExportFormat::Xcs, 0).expect("XCS pair");

        assert!(
            pair.warnings
                .iter()
                .any(|warning| warning.contains("Der manuelle Wert wird verwendet"))
        );
        assert_eq!(laser_plane_thickness(&pair.top.content), 4.25);
    }

    #[test]
    fn given_default_material_when_building_pair_then_mismatch_warning_is_returned() {
        let mut input = text_only_input();
        input.material = None;
        input.thickness_mm = 4.25;

        let pair = build_export_pair(&input, CutoutExportFormat::Xcs, 0).expect("XCS pair");

        assert!(
            pair.warnings
                .iter()
                .any(|warning| warning.contains("Katalogwert 3 mm"))
        );
        assert_eq!(laser_plane_thickness(&pair.top.content), 4.25);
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
    fn given_plaque_offset_when_building_exports_then_laser_and_stl_use_the_same_geometry() {
        let mut input = text_only_input();
        let normal_pair =
            build_export_pair(&input, CutoutExportFormat::Svg, 0).expect("baseline pair");
        let normal_stl = build_stl_export(&input).expect("baseline STL");
        input.plaque_offset_y_mm = 20.0;

        let shifted_pair =
            build_export_pair(&input, CutoutExportFormat::Svg, 0).expect("offset pair");
        let shifted_stl = build_stl_export(&input).expect("offset STL");

        assert_ne!(normal_pair.top.content, shifted_pair.top.content);
        assert_ne!(normal_stl.file.content, shifted_stl.file.content);
        assert!(
            shifted_pair
                .warnings
                .iter()
                .any(|warning| warning.contains("Kartenbereich"))
        );
        assert!(
            shifted_stl
                .warnings
                .iter()
                .any(|warning| warning.contains("Kartenbereich"))
        );
        assert_eq!(stl_axis_bounds(&shifted_stl.file.content, 0), (0.0, 200.0));
        assert_eq!(stl_axis_bounds(&shifted_stl.file.content, 1), (0.0, 100.0));
    }

    fn stl_vertices(bytes: &[u8]) -> Vec<[f32; 3]> {
        let count = u32::from_le_bytes(bytes[80..84].try_into().expect("count")) as usize;
        let mut vertices = Vec::with_capacity(count * 3);
        for index in 0..count {
            let base = 84 + 50 * index;
            for vertex in 0..3 {
                let offset = base + 12 + 12 * vertex;
                vertices.push([
                    f32::from_le_bytes(bytes[offset..offset + 4].try_into().expect("x bytes")),
                    f32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().expect("y bytes")),
                    f32::from_le_bytes(bytes[offset + 8..offset + 12].try_into().expect("z bytes")),
                ]);
            }
        }
        vertices
    }

    #[test]
    fn given_mirror_stl_when_building_export_then_x_is_mirrored_and_mesh_stays_valid() {
        let mut input = text_only_input();
        let normal = build_stl_export(&input).expect("normal STL export");
        input.mirror_stl = true;

        let mirrored = build_stl_export(&input).expect("mirrored STL export");

        assert_eq!(mirrored.file.filename, "berlin-top-mirrored.stl");
        assert_ne!(normal.file.content, mirrored.file.content);
        assert_eq!(stl_axis_bounds(&mirrored.file.content, 0), (0.0, 200.0));
        assert_eq!(stl_axis_bounds(&mirrored.file.content, 1), (0.0, 100.0));
        assert_eq!(stl_axis_bounds(&mirrored.file.content, 2), (0.0, 3.0));
        let normal_vertices = stl_vertices(&normal.file.content);
        let mirrored_vertices = stl_vertices(&mirrored.file.content);
        assert!(!normal_vertices.is_empty());
        for vertex in normal_vertices {
            let expected = [200.0 - vertex[0], vertex[1], vertex[2]];
            assert!(
                mirrored_vertices.iter().any(|candidate| {
                    (0..3).all(|axis| (candidate[axis] - expected[axis]).abs() < 0.002)
                }),
                "missing mirrored vertex {expected:?}"
            );
        }
    }

    #[test]
    fn given_mirror_stl_when_building_laser_pair_then_files_are_unchanged() {
        let mut input = text_only_input();
        let normal = build_export_pair(&input, CutoutExportFormat::Svg, 0).expect("normal pair");
        input.mirror_stl = true;

        let mirrored =
            build_export_pair(&input, CutoutExportFormat::Svg, 0).expect("mirrored pair");

        assert_eq!(normal, mirrored);
    }

    #[test]
    fn given_text_only_input_when_building_stl_then_single_top_file_with_default_thickness() {
        let export = build_stl_export(&text_only_input()).expect("STL export");

        assert_eq!(export.file.filename, "berlin-top.stl");
        assert_eq!(export.file.mime_type, "model/stl");
        let bytes = &export.file.content;
        assert!(bytes.len() > 84, "STL needs at least one triangle");
        // The default manual value is 3 mm; z vertices are constructed
        // as exact literals, so the bounds are exact.
        assert_eq!(stl_axis_bounds(bytes, 2), (0.0, 3.0));
        // The output dimensions are the requested canvas size.
        let (min_x, max_x) = stl_axis_bounds(bytes, 0);
        let (min_y, max_y) = stl_axis_bounds(bytes, 1);
        assert!(min_x.abs() < 0.001 && (max_x - 200.0).abs() < 0.001);
        assert!(min_y.abs() < 0.001 && (max_y - 100.0).abs() < 0.001);
    }

    #[test]
    fn given_chosen_material_when_building_stl_then_manual_thickness_is_independent() {
        let mut input = text_only_input();
        input.material = find_material(174); // 1.5 mm dog tag
        input.thickness_mm = 3.0;

        let export = build_stl_export(&input).expect("STL export");

        assert_eq!(stl_axis_bounds(&export.file.content, 2), (0.0, 3.0));
    }

    #[test]
    fn given_small_cap_height_when_building_stl_then_print_advisory_is_nonfatal() {
        let mut input = text_only_input();
        input.width_mm = 100.0;
        input.height_mm = 100.0;

        let export = build_stl_export(&input).expect("small text remains exportable");

        assert!(
            export
                .warnings
                .iter()
                .any(|warning| warning.contains("2,8 mm") && warning.contains("Probedruck"))
        );
        assert_eq!(stl_axis_bounds(&export.file.content, 2), (0.0, 3.0));
    }

    #[test]
    fn given_manual_thickness_when_building_stl_then_export_uses_the_manual_value() {
        let mut input = text_only_input();
        input.thickness_mm = 4.25;

        let export = build_stl_export(&input).expect("STL export");

        assert_eq!(stl_axis_bounds(&export.file.content, 2), (0.0, 4.25));
    }
}
