//! Pure frontend composition of map DTOs into physical cutout previews.

use laser_city_shared::cutout_export::top_sheet;
use laser_city_shared::cutout_geometry::{
    CutoutGeometry, CutoutInput, CutoutWarning, build_cutout,
};
use laser_city_shared::layer::Layer;
use laser_city_shared::mm_canvas::{MmCanvas, MmPoint};
use laser_city_shared::svg_generator::{SvgOptions, generate_svg};

use crate::model::{ExportInput, PreviewData, build_canvas, build_layer_paths, geo_error_message};

fn is_closed(path: &[MmPoint]) -> bool {
    path.first().zip(path.last()).is_some_and(|(first, last)| {
        (first.x - last.x).abs() <= 0.001 && (first.y - last.y).abs() <= 0.001
    })
}

fn has_drawable_segment(path: &[MmPoint]) -> bool {
    path.windows(2)
        .any(|pair| (pair[0].x - pair[1].x).hypot(pair[0].y - pair[1].y) > 0.001)
}

/// Converts enabled OSM ways into linear webs and closed solid islands.
pub fn build_cutout_input(input: &ExportInput, canvas: &MmCanvas) -> Result<CutoutInput, String> {
    let mut cutout = CutoutInput::new(canvas.width_mm(), canvas.height_mm());
    cutout.web_width_mm = input.web_width_mm;
    cutout.frame_width_mm = input.frame_width_mm;
    cutout.city_name = input.city_name.clone();
    for layer in build_layer_paths(&input.response, &input.enabled) {
        let island_layer = matches!(layer.style.layer, Layer::Buildings | Layer::Parks);
        for path in layer.paths {
            let mm_path: Vec<MmPoint> = path.iter().map(|point| canvas.project(*point)).collect();
            if !has_drawable_segment(&mm_path) {
                continue;
            }
            // Only buildings and parks are area layers in the approved
            // contract; closed water and road ways remain linear webs.
            if island_layer && mm_path.len() >= 4 && is_closed(&mm_path) {
                cutout.island_paths.push(mm_path);
            } else {
                cutout.linear_paths.push(mm_path);
            }
        }
    }
    let has_city_name = input
        .city_name
        .as_deref()
        .is_some_and(|name| !name.trim().is_empty());
    if cutout.linear_paths.is_empty() && cutout.island_paths.is_empty() && !has_city_name {
        return Err(concat!(
            "Keine Daten: die gewählten Layer enthalten für diesen Ausschnitt keine Wege. ",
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
            CutoutWarning::CityNameNeedsWiderFrame { required_mm } => {
                messages.push(format!(
                    "Der Stadtname benötigt einen {required_mm:.1} mm breiten Rahmen; maximal sind 10 mm möglich."
                ));
            }
            CutoutWarning::CityNameExceedsCanvas {
                width_mm,
                available_mm,
            } => {
                messages.push(format!(
                    "Der Stadtname ist {width_mm:.1} mm breit; verfügbar sind {available_mm:.1} mm. Bitte einen kürzeren Namen wählen."
                ));
            }
        }
    }
    messages
}

/// Builds the live physical preview from the same input used for export.
pub fn build_cutout_preview(input: &ExportInput) -> Result<PreviewData, String> {
    let canvas = build_canvas(&input.bbox, input.width_mm)?;
    let cutout_input = build_cutout_input(input, &canvas)?;
    let geometry = build_cutout(&cutout_input).map_err(|error| geo_error_message(&error))?;
    let top = top_sheet(&canvas, &geometry).map_err(|error| geo_error_message(&error))?;
    let svg = generate_svg(&top.canvas, &top.layers, &SvgOptions { show_frame: false });
    let way_count = build_layer_paths(&input.response, &input.enabled)
        .iter()
        .filter(|layer| !matches!(layer.style.layer, Layer::Text | Layer::Cutout))
        .map(|layer| layer.paths.len())
        .sum();
    Ok(PreviewData {
        svg,
        width_mm: canvas.width_mm(),
        height_mm: canvas.height_mm(),
        way_count,
        frame_width_mm: geometry.frame_width_mm,
        omitted_components: geometry.omitted_components,
        bridge_count: geometry.bridge_count,
        warnings: warning_messages(&geometry),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::{BboxDto, LatLonDto, LayerDataDto, MapResponse, WayDto};
    use laser_city_shared::layer::Layer;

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
            response,
            enabled: [Layer::Roads].into_iter().collect(),
            web_width_mm: 1.2,
            frame_width_mm: 3.0,
            city_name: Some("Berlin".to_string()),
            material: None,
        }
    }

    #[test]
    fn given_city_name_without_map_ways_when_building_preview_then_physical_text_only_preview() {
        let preview = build_cutout_preview(&input(MapResponse { layers: Vec::new() }))
            .expect("text-only cutout preview");

        assert!(preview.svg.contains("layer-cutout"));
        assert!(preview.svg.contains("layer-text"));
        assert!(!preview.svg.contains("OpenStreetMap"));
        assert!(!preview.svg.contains("GPS"));
        assert!(preview.frame_width_mm > 3.0);
        assert_eq!(preview.way_count, 0);
        assert!(preview.warnings.is_empty());
    }

    #[test]
    fn given_roads_and_closed_buildings_when_assembling_cutout_input_then_webs_and_islands_are_split()
     {
        let response = MapResponse {
            layers: vec![
                LayerDataDto {
                    layer: Layer::Roads,
                    ways: vec![WayDto {
                        id: 1,
                        geometry: vec![
                            LatLonDto {
                                lat: 52.05,
                                lon: 13.05,
                            },
                            LatLonDto {
                                lat: 52.06,
                                lon: 13.06,
                            },
                        ],
                    }],
                },
                LayerDataDto {
                    layer: Layer::Buildings,
                    ways: vec![WayDto {
                        id: 2,
                        geometry: vec![
                            LatLonDto {
                                lat: 52.02,
                                lon: 13.02,
                            },
                            LatLonDto {
                                lat: 52.02,
                                lon: 13.03,
                            },
                            LatLonDto {
                                lat: 52.03,
                                lon: 13.03,
                            },
                            LatLonDto {
                                lat: 52.03,
                                lon: 13.02,
                            },
                            LatLonDto {
                                lat: 52.02,
                                lon: 13.02,
                            },
                        ],
                    }],
                },
            ],
        };
        let mut input = input(response);
        input.enabled = [Layer::Roads, Layer::Buildings].into_iter().collect();
        let canvas = build_canvas(&input.bbox, input.width_mm).expect("canvas");

        let cutout = build_cutout_input(&input, &canvas).expect("cutout input");

        assert_eq!(cutout.linear_paths.len(), 1);
        assert_eq!(cutout.island_paths.len(), 1);
        assert_eq!(cutout.city_name.as_deref(), Some("Berlin"));
    }

    #[test]
    fn given_closed_water_when_assembling_cutout_input_then_it_remains_a_linear_web() {
        let response = MapResponse {
            layers: vec![LayerDataDto {
                layer: Layer::Water,
                ways: vec![WayDto {
                    id: 1,
                    geometry: vec![
                        LatLonDto {
                            lat: 52.02,
                            lon: 13.02,
                        },
                        LatLonDto {
                            lat: 52.02,
                            lon: 13.03,
                        },
                        LatLonDto {
                            lat: 52.03,
                            lon: 13.03,
                        },
                        LatLonDto {
                            lat: 52.03,
                            lon: 13.02,
                        },
                        LatLonDto {
                            lat: 52.02,
                            lon: 13.02,
                        },
                    ],
                }],
            }],
        };
        let mut input = input(response);
        input.enabled = [Layer::Water].into_iter().collect();
        let canvas = build_canvas(&input.bbox, input.width_mm).expect("canvas");

        let cutout = build_cutout_input(&input, &canvas).expect("cutout input");

        assert_eq!(cutout.linear_paths.len(), 1);
        assert!(cutout.island_paths.is_empty());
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
    fn given_degenerate_closed_building_when_assembling_cutout_input_then_it_is_skipped() {
        let response = MapResponse {
            layers: vec![LayerDataDto {
                layer: Layer::Buildings,
                ways: vec![WayDto {
                    id: 1,
                    geometry: vec![
                        LatLonDto {
                            lat: 52.02,
                            lon: 13.02,
                        },
                        LatLonDto {
                            lat: 52.02,
                            lon: 13.02,
                        },
                    ],
                }],
            }],
        };
        let mut input = input(response);
        input.enabled = [Layer::Buildings].into_iter().collect();
        input.city_name = None;
        let canvas = build_canvas(&input.bbox, input.width_mm).expect("canvas");

        let message = build_cutout_input(&input, &canvas).expect_err("no drawable data");

        assert_eq!(
            message,
            "Keine Daten: die gewählten Layer enthalten für diesen Ausschnitt keine Wege. Bitte anderen Ausschnitt oder andere Layer wählen."
        );
    }
}
