//! Pure frontend composition of map DTOs into physical cutout previews.

use std::sync::Arc;

use laser_city_shared::cutout_export::top_sheet;
use laser_city_shared::cutout_geometry::{
    CutoutGeometry, CutoutInput, CutoutWarning, LinearPath, build_cutout,
};
use laser_city_shared::geometry::project_path;
use laser_city_shared::layer::Layer;
use laser_city_shared::material::find_material;
use laser_city_shared::mm_canvas::{MmCanvas, MmPoint};
use laser_city_shared::road_class;
use laser_city_shared::svg_generator::{SvgOptions, generate_svg};

use crate::dto::WayDto;
use crate::model::{
    ExportInput, PreviewData, build_canvas, build_layer_paths, effective_thickness_mm,
    format_de_number, geo_error_message, material_thickness_warning, way_coordinates,
};

fn is_closed(path: &[MmPoint]) -> bool {
    path.first().zip(path.last()).is_some_and(|(first, last)| {
        (first.x - last.x).abs() <= 0.001 && (first.y - last.y).abs() <= 0.001
    })
}

fn has_drawable_segment(path: &[MmPoint]) -> bool {
    path.windows(2)
        .any(|pair| (pair[0].x - pair[1].x).hypot(pair[0].y - pair[1].y) > 0.001)
}

/// Projects one way's geometry into millimeter canvas space, exactly
/// like [`build_layer_paths`] does.
fn project_way_mm(way: &WayDto, canvas: &MmCanvas) -> Vec<MmPoint> {
    project_path(&way_coordinates(way))
        .iter()
        .map(|point| canvas.project(*point))
        .collect()
}

/// Converts enabled OSM ways into the picture-look cutout input: roads
/// and railways become linear webs whose width follows the OSM highway
/// class, closed building rings become solid islands, and closed water
/// and park rings become negative (cut-out) space.
pub fn build_cutout_input(input: &ExportInput, canvas: &MmCanvas) -> Result<CutoutInput, String> {
    let mut cutout = CutoutInput::new(canvas.width_mm(), canvas.height_mm());
    cutout.width_factor = input.width_factor;
    cutout.frame_width_mm = input.frame_width_mm;
    cutout.city_name = input.city_name.clone();
    cutout.plaque_font = input.plaque_font;
    cutout.plaque_offset_y_mm = input.plaque_offset_y_mm;
    for layer_data in &input.response.layers {
        if !input.enabled.contains(&layer_data.layer) {
            continue;
        }
        for way in &layer_data.ways {
            let mm_path = project_way_mm(way, canvas);
            if !has_drawable_segment(&mm_path) {
                continue;
            }
            let closed_ring = mm_path.len() >= 4 && is_closed(&mm_path);
            match layer_data.layer {
                Layer::Roads => cutout.linear_paths.push(LinearPath {
                    points: mm_path,
                    width_mm: road_class::base_web_width_mm(way.highway.as_deref()),
                }),
                Layer::Railways => cutout.linear_paths.push(LinearPath {
                    points: mm_path,
                    width_mm: road_class::MINOR_PATH_WEB_WIDTH_MM,
                }),
                Layer::Buildings => {
                    if closed_ring {
                        cutout.island_paths.push(mm_path);
                    } else {
                        // Open building ways keep the old fallback
                        // semantics: a linear web at residential width.
                        cutout.linear_paths.push(LinearPath {
                            points: mm_path,
                            width_mm: road_class::RESIDENTIAL_WEB_WIDTH_MM,
                        });
                    }
                }
                // Water and parks are negative space in the new look;
                // open ways of these layers have no area and are skipped.
                Layer::Parks | Layer::Water => {
                    if closed_ring {
                        cutout.negative_paths.push(mm_path);
                    }
                }
                // Generated cut geometry is never part of the API response.
                Layer::Cutout => {}
            }
        }
    }
    let has_city_name = input
        .city_name
        .as_deref()
        .is_some_and(|name| !name.trim().is_empty());
    if cutout.linear_paths.is_empty() && cutout.island_paths.is_empty() && !has_city_name {
        return Err(concat!(
            "Keine Daten: die gewählten Layer ergeben für diesen Ausschnitt keine schneidbare Geometrie. ",
            "Bitte anderen Ausschnitt oder andere Layer wählen."
        )
        .to_string());
    }
    Ok(cutout)
}

/// Maps non-fatal geometry conditions to German UI copy.
pub fn warning_messages(geometry: &CutoutGeometry) -> Vec<String> {
    let mut messages = Vec::new();
    if geometry.omitted_components > 0 {
        messages.push(format!(
            "{} nicht verbundene Teile wurden weggelassen.",
            geometry.omitted_components
        ));
    }
    for warning in &geometry.warnings {
        match warning {
            CutoutWarning::CityNameExceedsCanvas {
                width_mm,
                available_mm,
            } => {
                messages.push(format!(
                    "Der Stadtname passt nicht auf die Karte ({width_mm:.1} mm benötigt, verfügbar {available_mm:.1} mm). Bitte einen kürzeren Namen oder einen größeren Ausschnitt wählen."
                ));
            }
            CutoutWarning::CityNameUnsupportedCharacter(character) => {
                messages.push(format!(
                    "Der Stadtname enthält das Zeichen „{character}“, das die eingebettete Schrift nicht unterstützt; das Schild wird weggelassen. Bitte einen anderen Namen wählen."
                ));
            }
            CutoutWarning::PlaqueEntersMap { offset_y_mm } => {
                messages.push(format!(
                    "Der Schild-Offset von {} mm verschiebt das Schild in den Kartenbereich. Straßen, Gewässer oder Parks können überdeckt werden; bitte Offset oder Ausschnitt prüfen.",
                    format_de_number(*offset_y_mm)
                ));
            }
        }
    }
    messages
}

/// Combines geometry warnings with advisories that depend on export input.
pub fn export_warning_messages(input: &ExportInput, geometry: &CutoutGeometry) -> Vec<String> {
    let mut messages = warning_messages(geometry);
    if let Some(warning) = material_thickness_warning(input.material.as_ref(), input.thickness_mm) {
        messages.push(warning);
    }
    messages
}

/// Conservative FDM advisory, not a measurement or a print guarantee.
pub fn print_warning_messages(geometry: &CutoutGeometry) -> Vec<String> {
    let Some(cap_height_mm) = geometry.plaque_cap_height_mm else {
        return Vec::new();
    };
    if cap_height_mm >= 5.0 {
        return Vec::new();
    }
    let cap_height_label = format!("{cap_height_mm:.1}").replace('.', ",");
    vec![format!(
        "Die Schrift ist nur {cap_height_label} mm hoch. Für den 3D-Druck werden bei einer 0,4-mm-Düse etwa 5–6 mm Schrifthöhe und ungefähr 0,8 mm Strichstärke empfohlen (Annahme, keine Vermessung der Schrift); bitte einen Probedruck machen."
    )]
}

/// Builds the live physical preview from the same input used for export.
pub fn build_cutout_preview(input: &ExportInput) -> Result<PreviewData, String> {
    let canvas = build_canvas(&input.bbox, input.width_mm, input.height_mm)?;
    let cutout_input = build_cutout_input(input, &canvas)?;
    let geometry = build_cutout(&cutout_input).map_err(|error| geo_error_message(&error))?;
    let top = top_sheet(&canvas, &geometry).map_err(|error| geo_error_message(&error))?;
    let svg = generate_svg(&top.canvas, &top.layers, &SvgOptions { show_frame: false });
    let way_count = build_layer_paths(&input.response, &input.enabled)
        .iter()
        .filter(|layer| !matches!(layer.style.layer, Layer::Cutout))
        .map(|layer| layer.paths.len())
        .sum();
    let top_thickness_mm = effective_thickness_mm(input)?;
    let backing_thickness_mm = find_material(1424)
        .map(|material| material.thickness_mm)
        .ok_or_else(|| {
            "Das Rückseitenmaterial wurde nicht gefunden. Bitte die Anwendung neu starten."
                .to_string()
        })?;
    let mut warnings = export_warning_messages(input, &geometry);
    warnings.extend(print_warning_messages(&geometry));
    Ok(PreviewData {
        svg,
        width_mm: canvas.width_mm(),
        height_mm: canvas.height_mm(),
        way_count,
        frame_width_mm: geometry.frame_width_mm,
        omitted_components: geometry.omitted_components,
        bridge_count: geometry.bridge_count,
        warnings,
        geometry: Arc::new(geometry),
        top_thickness_mm,
        backing_thickness_mm,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::{BboxDto, LatLonDto, LayerDataDto, MapResponse};
    use laser_city_shared::layer::Layer;
    use laser_city_shared::plaque_font::PlaqueFont;

    fn input(response: MapResponse) -> ExportInput {
        ExportInput {
            place_name: "Berlin, Deutschland".to_string(),
            bbox: BboxDto {
                south: 52.0,
                west: 13.0,
                north: 52.1,
                east: 13.1,
            },
            width_mm: 200.0,
            height_mm: 100.0,
            response,
            enabled: [Layer::Roads].into_iter().collect(),
            width_factor: 1.0,
            frame_width_mm: 3.0,
            city_name: Some("Berlin".to_string()),
            plaque_font: PlaqueFont::default(),
            material: None,
            thickness_mm: 3.0,
            mirror_stl: false,
            plaque_offset_y_mm: 0.0,
        }
    }

    fn way(id: u64, highway: Option<&str>, points: &[(f64, f64)]) -> WayDto {
        WayDto {
            id,
            highway: highway.map(str::to_string),
            geometry: points
                .iter()
                .map(|&(lat, lon)| LatLonDto { lat, lon })
                .collect(),
        }
    }

    /// Closed square ring (first point repeated last) with ~0.01° sides.
    fn closed_ring(lat: f64, lon: f64) -> Vec<(f64, f64)> {
        vec![
            (lat, lon),
            (lat, lon + 0.01),
            (lat + 0.01, lon + 0.01),
            (lat + 0.01, lon),
            (lat, lon),
        ]
    }

    #[test]
    fn given_city_name_without_map_ways_when_building_preview_then_physical_text_only_preview() {
        let preview = build_cutout_preview(&input(MapResponse { layers: Vec::new() }))
            .expect("text-only cutout preview");

        assert!(preview.svg.contains("layer-cutout"));
        assert!(!preview.svg.contains("layer-text"));
        assert!(!preview.svg.contains("OpenStreetMap"));
        assert!(!preview.svg.contains("GPS"));
        // The frame is exactly the input value; the plaque no longer
        // widens it.
        assert_eq!(preview.frame_width_mm, 3.0);
        assert_eq!(preview.way_count, 0);
        assert!(preview.warnings.is_empty());
    }

    #[test]
    fn given_roads_with_highway_tags_when_assembling_cutout_input_then_widths_follow_road_class() {
        let response = MapResponse {
            layers: vec![LayerDataDto {
                layer: Layer::Roads,
                ways: vec![
                    way(1, Some("primary"), &[(52.05, 13.05), (52.06, 13.06)]),
                    way(2, Some("service"), &[(52.02, 13.02), (52.03, 13.03)]),
                    way(3, None, &[(52.07, 13.07), (52.08, 13.08)]),
                ],
            }],
        };
        let mut input = input(response);
        input.width_factor = 1.5;
        let canvas = build_canvas(&input.bbox, input.width_mm, input.height_mm).expect("canvas");

        let cutout = build_cutout_input(&input, &canvas).expect("cutout input");

        assert_eq!(cutout.linear_paths.len(), 3);
        assert_eq!(cutout.linear_paths[0].width_mm, 2.4);
        assert_eq!(cutout.linear_paths[1].width_mm, 1.0);
        assert_eq!(cutout.linear_paths[2].width_mm, 1.4);
        assert_eq!(cutout.width_factor, 1.5);
        assert!(cutout.island_paths.is_empty());
        assert!(cutout.negative_paths.is_empty());
    }

    #[test]
    fn given_buildings_when_assembling_cutout_input_then_closed_rings_become_islands_and_open_ways_webs()
     {
        let response = MapResponse {
            layers: vec![
                LayerDataDto {
                    layer: Layer::Roads,
                    ways: vec![way(1, None, &[(52.05, 13.05), (52.06, 13.06)])],
                },
                LayerDataDto {
                    layer: Layer::Buildings,
                    ways: vec![
                        way(2, None, &closed_ring(52.02, 13.02)),
                        way(3, None, &[(52.07, 13.02), (52.08, 13.03)]),
                    ],
                },
            ],
        };
        let mut input = input(response);
        input.enabled = [Layer::Roads, Layer::Buildings].into_iter().collect();
        let canvas = build_canvas(&input.bbox, input.width_mm, input.height_mm).expect("canvas");

        let cutout = build_cutout_input(&input, &canvas).expect("cutout input");

        assert_eq!(cutout.linear_paths.len(), 2);
        assert_eq!(cutout.island_paths.len(), 1);
        // The road without a highway tag and the open building way both
        // fall back to the residential base width.
        assert_eq!(cutout.linear_paths[0].width_mm, 1.4);
        assert_eq!(cutout.linear_paths[1].width_mm, 1.4);
        assert_eq!(cutout.city_name.as_deref(), Some("Berlin"));
    }

    #[test]
    fn given_closed_water_when_assembling_cutout_input_then_it_becomes_negative_space() {
        let response = MapResponse {
            layers: vec![LayerDataDto {
                layer: Layer::Water,
                ways: vec![
                    way(1, None, &closed_ring(52.02, 13.02)),
                    // Open waterways have no area and are skipped.
                    way(2, None, &[(52.05, 13.05), (52.06, 13.06)]),
                ],
            }],
        };
        let mut input = input(response);
        input.enabled = [Layer::Water].into_iter().collect();
        let canvas = build_canvas(&input.bbox, input.width_mm, input.height_mm).expect("canvas");

        let cutout = build_cutout_input(&input, &canvas).expect("cutout input");

        assert_eq!(cutout.negative_paths.len(), 1);
        assert!(cutout.linear_paths.is_empty());
        assert!(cutout.island_paths.is_empty());
    }

    #[test]
    fn given_closed_parks_when_assembling_cutout_input_then_they_become_negative_space() {
        let response = MapResponse {
            layers: vec![LayerDataDto {
                layer: Layer::Parks,
                ways: vec![
                    way(1, None, &closed_ring(52.02, 13.02)),
                    // Open park ways have no area and are skipped.
                    way(2, None, &[(52.05, 13.05), (52.06, 13.06)]),
                ],
            }],
        };
        let mut input = input(response);
        input.enabled = [Layer::Parks].into_iter().collect();
        let canvas = build_canvas(&input.bbox, input.width_mm, input.height_mm).expect("canvas");

        let cutout = build_cutout_input(&input, &canvas).expect("cutout input");

        assert_eq!(cutout.negative_paths.len(), 1);
        assert!(cutout.linear_paths.is_empty());
        assert!(cutout.island_paths.is_empty());
    }

    #[test]
    fn given_railways_when_assembling_cutout_input_then_they_use_the_minor_path_width() {
        let response = MapResponse {
            layers: vec![LayerDataDto {
                layer: Layer::Railways,
                ways: vec![way(1, None, &[(52.05, 13.05), (52.06, 13.06)])],
            }],
        };
        let mut input = input(response);
        input.enabled = [Layer::Railways].into_iter().collect();
        let canvas = build_canvas(&input.bbox, input.width_mm, input.height_mm).expect("canvas");

        let cutout = build_cutout_input(&input, &canvas).expect("cutout input");

        assert_eq!(cutout.linear_paths.len(), 1);
        assert_eq!(cutout.linear_paths[0].width_mm, 1.0);
    }

    #[test]
    fn given_unreachable_component_when_mapping_warnings_then_copy_says_components() {
        let mut cutout = CutoutInput::new(40.0, 30.0);
        cutout.island_paths = vec![vec![
            MmPoint { x: 15.0, y: 10.0 },
            MmPoint { x: 20.0, y: 10.0 },
            MmPoint { x: 20.0, y: 15.0 },
            MmPoint { x: 15.0, y: 15.0 },
            MmPoint { x: 15.0, y: 10.0 },
        ]];
        let geometry = build_cutout(&cutout).expect("cutout geometry");

        let messages = warning_messages(&geometry);

        assert_eq!(geometry.omitted_components, 1);
        assert!(
            messages
                .iter()
                .any(|message| message.contains("1 nicht verbundene Teile"))
        );
    }

    #[test]
    fn given_mirror_stl_when_building_preview_then_preview_is_not_mirrored() {
        let mut input = input(MapResponse { layers: Vec::new() });
        let normal = build_cutout_preview(&input).expect("normal preview");
        input.mirror_stl = true;

        let mirrored = build_cutout_preview(&input).expect("mirror flag preview");

        assert_eq!(normal.svg, mirrored.svg);
        assert_eq!(normal.geometry.as_ref(), mirrored.geometry.as_ref());
    }

    #[test]
    fn given_plaque_offset_when_building_preview_then_geometry_and_warning_update() {
        let mut input = input(MapResponse { layers: Vec::new() });
        let baseline = build_cutout_preview(&input).expect("baseline preview");
        input.plaque_offset_y_mm = 20.0;

        let shifted = build_cutout_preview(&input).expect("offset preview");

        assert_ne!(baseline.svg, shifted.svg);
        assert_ne!(baseline.geometry.as_ref(), shifted.geometry.as_ref());
        assert!(
            shifted
                .warnings
                .iter()
                .any(|warning| warning.contains("Kartenbereich"))
        );
        let baseline_meshes = laser_city_shared::preview_mesh::build_preview_meshes(
            &baseline.geometry,
            baseline.top_thickness_mm,
            baseline.backing_thickness_mm,
        )
        .expect("baseline meshes");
        let shifted_meshes = laser_city_shared::preview_mesh::build_preview_meshes(
            &shifted.geometry,
            shifted.top_thickness_mm,
            shifted.backing_thickness_mm,
        )
        .expect("offset meshes");
        assert_ne!(baseline_meshes.top, shifted_meshes.top);
    }

    #[test]
    fn given_small_cap_height_when_building_preview_then_print_advisory_has_real_dimensions() {
        let mut input = input(MapResponse { layers: Vec::new() });
        input.width_mm = 100.0;
        input.height_mm = 100.0;

        let preview = build_cutout_preview(&input).expect("small but valid preview");

        assert!(
            preview
                .geometry
                .plaque_cap_height_mm
                .is_some_and(|value| (value - 2.8).abs() < 0.000_001)
        );
        let warning = preview
            .warnings
            .iter()
            .find(|warning| warning.contains("3D-Druck"))
            .expect("small text needs a print advisory");
        assert!(warning.contains("2,8 mm"), "{warning}");
        assert!(warning.contains("0,4-mm-Düse"), "{warning}");
        assert!(warning.contains("Annahme"), "{warning}");
    }

    #[test]
    fn given_excessive_plaque_offset_when_building_preview_then_german_maximum_is_actionable() {
        let mut input = input(MapResponse { layers: Vec::new() });
        input.plaque_offset_y_mm = 1_000.0;

        let message = build_cutout_preview(&input).expect_err("excessive offset");

        assert!(message.contains("Schild-Offset"), "{message}");
        assert!(message.contains("maximal"), "{message}");
        assert!(message.contains("mm"), "{message}");
    }

    #[test]
    fn given_manual_thickness_when_building_preview_then_top_uses_manual_and_backing_stays_fixed() {
        let mut input = input(MapResponse { layers: Vec::new() });
        input.thickness_mm = 4.25;

        let preview = build_cutout_preview(&input).expect("manual-thickness preview");

        assert_eq!(preview.top_thickness_mm, 4.25);
        assert_eq!(preview.backing_thickness_mm, 3.5);
    }

    #[test]
    fn given_material_thickness_mismatch_when_building_preview_then_warning_preserves_manual_value()
    {
        let mut input = input(MapResponse { layers: Vec::new() });
        input.material = find_material(174);
        input.thickness_mm = 4.25;

        let preview = build_cutout_preview(&input).expect("mismatched but valid preview");

        assert_eq!(preview.top_thickness_mm, 4.25);
        assert!(
            preview
                .warnings
                .iter()
                .any(|warning| warning.contains("weicht vom Katalogwert 1,5 mm"))
        );
    }

    #[test]
    fn given_preview_when_building_3d_meshes_then_it_uses_preview_geometry_and_material_thicknesses()
     {
        let preview = build_cutout_preview(&input(MapResponse { layers: Vec::new() }))
            .expect("text-only cutout preview");

        assert_eq!(preview.top_thickness_mm, 3.0);
        assert_eq!(preview.backing_thickness_mm, 3.5);
        let meshes = laser_city_shared::preview_mesh::build_preview_meshes(
            &preview.geometry,
            preview.top_thickness_mm,
            preview.backing_thickness_mm,
        )
        .expect("meshes from the exact preview geometry");
        assert!(!meshes.top.indices.is_empty());
        assert!(!meshes.backing.indices.is_empty());
    }

    #[test]
    fn given_degenerate_closed_building_when_assembling_cutout_input_then_it_is_skipped() {
        let response = MapResponse {
            layers: vec![LayerDataDto {
                layer: Layer::Buildings,
                ways: vec![way(1, None, &[(52.02, 13.02), (52.02, 13.02)])],
            }],
        };
        let mut input = input(response);
        input.enabled = [Layer::Buildings].into_iter().collect();
        input.city_name = None;
        let canvas = build_canvas(&input.bbox, input.width_mm, input.height_mm).expect("canvas");

        let message = build_cutout_input(&input, &canvas).expect_err("no drawable data");

        assert_eq!(
            message,
            "Keine Daten: die gewählten Layer ergeben für diesen Ausschnitt keine schneidbare Geometrie. Bitte anderen Ausschnitt oder andere Layer wählen."
        );
    }
}
