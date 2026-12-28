//! XCS writer: produces an .xcs project file (a single JSON document,
//! millimeters, Y pointing down) for xTool Studio.
//!
//! Format basis: community documentation (kerfview.com/xcs-file-format)
//! and the Python reference writers (unofficial-xcs-writer-py,
//! xtool_xcs, lbrn2xcs). The structure must be verified against a real
//! xTool Studio version with a probe file.

use crate::clip::clip_polyline;
use crate::error::GeoError;
use crate::layer::{CUT_FRAME_COLOR, CUT_FRAME_STROKE_MM, LaserOperation, Layer, LayerStyle};
use crate::layer_paths::LayerPaths;
use crate::material::XcsMaterial;
use crate::mercator::ProjectedPoint;
use crate::mm_canvas::{MmCanvas, MmPoint};
use crate::path_data::fmt_mm;
use serde_json::{Map, Value, json};

/// Source of unique ids for canvas, groups and displays.
/// Inject a deterministic source in tests.
pub trait IdSource {
    fn next_id(&mut self) -> String;
}

/// Production id source: random UUIDs (v4), as real XCS files use.
pub struct UuidIdSource;

impl IdSource for UuidIdSource {
    fn next_id(&mut self) -> String {
        uuid::Uuid::new_v4().to_string()
    }
}

/// Options for XCS generation.
pub struct XcsOptions {
    /// xTool machine id, e.g. "P2S" (goes into `device.id`/`extId`).
    pub device_id: String,
    /// Machine power class, e.g. 55 for P2S.
    pub device_power: u32,
    /// Processing mode; "LASER_PLANE" fits most machines.
    pub mode: String,
    /// Whether to add the cut frame as its own display.
    pub show_frame: bool,
    /// Creation timestamp in epoch milliseconds (injected for determinism).
    pub created_ms: i64,
    /// Optional material binding from [`crate::material`]. `None` keeps the
    /// previous output: `material: 0`, the "Unknown Material" sentinel.
    pub material: Option<XcsMaterial>,
}

impl XcsOptions {
    pub fn new(device_id: &str, device_power: u32, created_ms: i64) -> Self {
        Self {
            device_id: device_id.to_string(),
            device_power,
            mode: "LASER_PLANE".to_string(),
            show_frame: true,
            created_ms,
            material: None,
        }
    }
}

const UA: &str = "laser-city/0.1.0";
const FORMAT_VERSION: &str = "1.5.8";
const MIN_REQUIRED_VERSION: &str = "2.6.0";
const EXTEND_INFO_VERSION: &str = "2.15.93";
const MIN_CANVAS_VERSION: &str = "0.0.0";
/// 1x1 transparent PNG as cover preview (safer than an empty string).
const COVER_PNG_DATA_URL: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

/// Generates an .xcs document for the given canvas and layers.
///
/// Paths with fewer than two points are skipped. Returns
/// [`GeoError::NoLayersSelected`] when `layers` is empty.
pub fn generate_xcs(
    canvas: &MmCanvas,
    layers: &[LayerPaths],
    options: &XcsOptions,
    ids: &mut dyn IdSource,
) -> Result<String, GeoError> {
    if layers.is_empty() {
        return Err(GeoError::NoLayersSelected);
    }

    let canvas_id = ids.next_id();
    let group_id = ids.next_id();

    let mut displays = Vec::new();
    let mut processing = Vec::new();
    let mut layer_data = Map::new();
    let mut z_order = 0;

    for layer in layers {
        if layer.paths.is_empty() {
            continue;
        }
        let color = layer.style.color.clone();
        let order = layer_data.len() + 1;
        layer_data.insert(
            color.clone(),
            json!({ "name": color.to_uppercase(), "order": order, "visible": true }),
        );
        for path in &layer.paths {
            if path.len() < 2 {
                continue;
            }
            // After clipping nothing drawable may remain;
            // then no display is created.
            let Some(geometry) = LocalPathGeometry::new(canvas, path) else {
                continue;
            };
            z_order += 1;
            let display_id = ids.next_id();
            displays.push(path_display(
                &display_id,
                &group_id,
                &layer.style,
                &geometry,
                z_order,
            ));
            processing.push(json!([
                display_id,
                processing_entry(layer.style.operation, "PATH", options.material.as_ref())
            ]));
        }
    }

    if options.show_frame
        && !layers
            .iter()
            .any(|layer| layer.style.layer == Layer::Cutout)
    {
        z_order += 1;
        let frame_id = ids.next_id();
        let order = layer_data.len() + 1;
        layer_data.insert(
            CUT_FRAME_COLOR.to_string(),
            json!({ "name": CUT_FRAME_COLOR.to_uppercase(), "order": order, "visible": true }),
        );
        displays.push(frame_display(&frame_id, &group_id, canvas, z_order));
        processing.push(json!([
            frame_id,
            processing_entry(LaserOperation::VectorCut, "RECT", options.material.as_ref())
        ]));
    }

    let group_data = json!({
        (group_id.clone()): {
            "groupName": "",
            "groupTag": group_id,
            "visible": true,
            "enableTransform": true,
            "zOrder": 2
        }
    });

    // Material binding (verified in docs/material-xcs-report.md against
    // xTool Studio 36.2.0): `material: 0` is the "Unknown Material"
    // sentinel. A real material needs its numeric id and thickness in
    // LASER_PLANE plus a materialNameMap entry in customProjectData.
    // `materialList`/`materialTypeList` stay empty, as Studio writes them.
    let (material_id, thickness, diameter, perimeter) = match &options.material {
        Some(material) => (
            json!(material.id),
            json!(material.thickness_mm),
            json!(material.diameter_mm),
            json!(material.diameter_mm.map(round_perimeter)),
        ),
        None => (json!(0), Value::Null, Value::Null, Value::Null),
    };

    let custom_project_data = match &options.material {
        Some(material) => json!({
            "materialNameMap": {
                (canvas_id.clone()): {
                    "id": material.id,
                    "name": {
                        "en": material.name_en,
                        "de": material.name_de,
                    },
                    "thickness": material.thickness_mm,
                }
            }
        }),
        None => json!({}),
    };

    let document = json!({
        "canvasId": canvas_id.clone(),
        "canvas": [{
            "id": canvas_id.clone(),
            "title": "{panel}1",
            "layerData": Value::Object(layer_data),
            "groupData": group_data,
            "displays": displays,
            "extendInfo": {
                "version": EXTEND_INFO_VERSION,
                "minCanvasVersion": MIN_CANVAS_VERSION,
                "displayProcessConfigMap": {},
                "rulerPluginData": { "rulerGuide": [] },
                "type": "2d",
                "gridOptions": { "color": "normal", "isShow": true }
            }
        }],
        "extId": options.device_id.clone(),
        "extName": options.device_id.clone(),
        "device": {
            "id": options.device_id.clone(),
            "power": options.device_power,
            "data": {
                "dataType": "Map",
                "value": [[canvas_id.clone(), {
                    "mode": options.mode.clone(),
                    "data": {
                        "LASER_PLANE": {
                            "material": material_id,
                            "thickness": thickness,
                            "perimeter": perimeter,
                            "diameter": diameter,
                            "isProcessByLayer": false,
                            "pathPlanning": "auto",
                            "fillPlanning": "separate",
                            "scanDirection": "topToBottom"
                        }
                    },
                    "displays": { "dataType": "Map", "value": processing }
                }]]
            },
            "materialList": [],
            "materialTypeList": [],
            "customProjectData": custom_project_data
        },
        "version": FORMAT_VERSION,
        "created": options.created_ms,
        "modify": options.created_ms,
        "ua": UA,
        "meta": [{ "version": FORMAT_VERSION, "date": options.created_ms, "ua": UA }],
        "cover": COVER_PNG_DATA_URL,
        "minRequiredVersion": MIN_REQUIRED_VERSION,
        "appMinRequiredVersion": "",
        "webMinRequiredVersion": "",
        "projectTraceID": ids.next_id()
    });

    serde_json::to_string(&document).map_err(|error| GeoError::ExportFailed(error.to_string()))
}

/// Geometry of one path in local display coordinates: the `dPath`
/// is relative to the bounding-box origin (`graphicX`/`graphicY`).
struct LocalPathGeometry {
    d_path: String,
    min_x: f64,
    min_y: f64,
    width: f64,
    height: f64,
    closed: bool,
}

fn subpath_is_closed(subpath: &[MmPoint]) -> bool {
    subpath
        .first()
        .zip(subpath.last())
        .is_some_and(|(first, last)| {
            (first.x - last.x).abs() < 1e-9 && (first.y - last.y).abs() < 1e-9
        })
}

impl LocalPathGeometry {
    /// Clips the path to the canvas rectangle first; returns None when
    /// nothing of the path remains inside. The bounding box and the
    /// `dPath` are computed from the clipped subpaths only.
    fn new(canvas: &MmCanvas, path: &[ProjectedPoint]) -> Option<Self> {
        let points: Vec<MmPoint> = path
            .iter()
            .map(|point| round_mm_point(canvas.project(*point)))
            .collect();
        let subpaths = clip_polyline(
            &points,
            round_mm(canvas.width_mm()),
            round_mm(canvas.height_mm()),
        );
        if subpaths.is_empty() {
            return None;
        }
        let closed = subpaths.iter().all(|subpath| subpath_is_closed(subpath));
        let clipped: Vec<MmPoint> = subpaths
            .iter()
            .flatten()
            .map(|point| round_mm_point(*point))
            .collect();
        let min_x = clipped.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
        let min_y = clipped.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
        let max_x = clipped
            .iter()
            .map(|p| p.x)
            .fold(f64::NEG_INFINITY, f64::max);
        let max_y = clipped
            .iter()
            .map(|p| p.y)
            .fold(f64::NEG_INFINITY, f64::max);

        let mut d_path = String::new();
        for subpath in &subpaths {
            if !d_path.is_empty() {
                d_path.push(' ');
            }
            for (index, point) in subpath.iter().enumerate() {
                let point = round_mm_point(*point);
                if index == 0 {
                    d_path.push_str("M ");
                } else {
                    d_path.push_str(" L ");
                }
                d_path.push_str(&fmt_mm(point.x - min_x));
                d_path.push(' ');
                d_path.push_str(&fmt_mm(point.y - min_y));
            }
            if subpath_is_closed(subpath) {
                d_path.push_str(" Z");
            }
        }

        Some(Self {
            d_path,
            min_x,
            min_y,
            width: max_x - min_x,
            height: max_y - min_y,
            closed,
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn path_display(
    id: &str,
    group_id: &str,
    style: &LayerStyle,
    geometry: &LocalPathGeometry,
    z_order: usize,
) -> Value {
    let color_int = hex_to_int(&style.color);
    json!({
        "id": id,
        "name": null,
        "type": "PATH",
        "x": geometry.min_x,
        "y": geometry.min_y,
        "angle": 0,
        "scale": { "x": 1, "y": 1 },
        "skew": { "x": 0, "y": 0 },
        "pivot": { "x": 0, "y": 0 },
        "localSkew": { "x": 0, "y": 0 },
        "offsetX": geometry.min_x,
        "offsetY": geometry.min_y,
        "lockRatio": true,
        "isClosePath": geometry.closed,
        "zOrder": z_order,
        "groupTag": group_id,
        "layerTag": style.color.clone(),
        "layerColor": style.color.clone(),
        "visible": true,
        "originColor": style.color.clone(),
        "enableTransform": true,
        "visibleState": true,
        "lockState": false,
        "resourceOrigin": "",
        "customData": {},
        "rootComponentId": "",
        "minCanvasVersion": MIN_CANVAS_VERSION,
        "fill": { "paintType": "color", "visible": false, "color": 0, "alpha": 1 },
        "stroke": {
            "paintType": "color",
            "visible": true,
            "color": color_int,
            "alpha": 1,
            "width": round_mm(style.stroke_mm),
            "cap": "butt",
            "join": "miter",
            "miterLimit": 4,
            "alignment": 0.5
        },
        "width": geometry.width,
        "height": geometry.height,
        "isFill": false,
        "lineColor": color_int,
        "fillColor": style.color.clone(),
        "points": [],
        "dPath": geometry.d_path.clone(),
        "fillRule": "nonzero",
        "graphicX": geometry.min_x,
        "graphicY": geometry.min_y,
        "isCompoundPath": false
    })
}

fn frame_display(id: &str, group_id: &str, canvas: &MmCanvas, z_order: usize) -> Value {
    let color_int = hex_to_int(CUT_FRAME_COLOR);
    json!({
        "id": id,
        "name": null,
        "type": "RECT",
        "x": 0.0,
        "y": 0.0,
        "angle": 0,
        "scale": { "x": 1, "y": 1 },
        "skew": { "x": 0, "y": 0 },
        "pivot": { "x": 0, "y": 0 },
        "localSkew": { "x": 0, "y": 0 },
        "offsetX": 0.0,
        "offsetY": 0.0,
        "lockRatio": true,
        "isClosePath": true,
        "zOrder": z_order,
        "groupTag": group_id,
        "layerTag": CUT_FRAME_COLOR,
        "layerColor": CUT_FRAME_COLOR,
        "visible": true,
        "originColor": CUT_FRAME_COLOR,
        "enableTransform": true,
        "visibleState": true,
        "lockState": false,
        "resourceOrigin": "",
        "customData": {},
        "rootComponentId": "",
        "minCanvasVersion": MIN_CANVAS_VERSION,
        "fill": { "paintType": "color", "visible": false, "color": 0, "alpha": 1 },
        "stroke": {
            "paintType": "color",
            "visible": true,
            "color": color_int,
            "alpha": 1,
            "width": CUT_FRAME_STROKE_MM,
            "cap": "butt",
            "join": "miter",
            "miterLimit": 4,
            "alignment": 0.5
        },
        "width": round_mm(canvas.width_mm()),
        "height": round_mm(canvas.height_mm()),
        "isFill": false,
        "lineColor": color_int,
        "fillColor": CUT_FRAME_COLOR,
        "radius": 0,
        "maxRadius": 15
    })
}

/// Processing entry for one display. XCS stores all operation blocks
/// with defaults; `processingType` selects the active one. The cut block
/// carries the material's official M1 10W recommendation when the bound
/// material has one, so the laser actually cuts through.
fn processing_entry(
    operation: LaserOperation,
    display_type: &str,
    material: Option<&XcsMaterial>,
) -> Value {
    json!({
        "isFill": false,
        "type": display_type,
        "processingType": operation.xcs_processing_type(),
        "data": {
            "VECTOR_CUTTING": operation_block(LaserOperation::VectorCut, material),
            "VECTOR_ENGRAVING": operation_block(LaserOperation::VectorEngrave, material),
            "FILL_VECTOR_ENGRAVING": fill_operation_block(material)
        },
        "processIgnore": false
    })
}

fn operation_block(operation: LaserOperation, material: Option<&XcsMaterial>) -> Value {
    let (power, speed) = match (
        operation,
        material.and_then(XcsMaterial::official_cut_params),
    ) {
        (LaserOperation::VectorCut, Some((power, speed))) => (power, speed),
        _ => (operation.default_power(), operation.default_speed_mm_s()),
    };
    json!({
        "materialType": "customize",
        "parameter": {
            "customize": {
                "power": power,
                "speed": speed,
                "repeat": 1,
                "enableKerf": false,
                "kerfDistance": 0
            }
        }
    })
}

fn fill_operation_block(material: Option<&XcsMaterial>) -> Value {
    let mut block = operation_block(LaserOperation::FillVectorEngrave, material);
    block["parameter"]["customize"]["density"] = json!(100);
    block["parameter"]["customize"]["bitmapScanMode"] = json!("zMode");
    block
}

/// Rounds a millimeter value to micron precision (3 decimals).
fn round_mm(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

/// Circumference of round material in mm, rounded to 0.1 mm — the way
/// xTool Studio writes `LASER_PLANE.perimeter`.
fn round_perimeter(diameter_mm: f64) -> f64 {
    (diameter_mm * std::f64::consts::PI * 10.0).round() / 10.0
}

/// Rounds a point's coordinates to micron precision.
fn round_mm_point(point: MmPoint) -> MmPoint {
    MmPoint {
        x: round_mm(point.x),
        y: round_mm(point.y),
    }
}

/// Converts a `#rrggbb` hex color to its integer representation.
/// Defaults to 0 (black) for malformed input; color validation
/// happens at the API boundary.
fn hex_to_int(color: &str) -> u32 {
    let hex = color.trim_start_matches('#');
    u32::from_str_radix(hex, 16).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::GeoError;
    use crate::extent::MapExtent;
    use crate::layer::{Layer, LayerStyle};
    use crate::layer_paths::LayerPaths;
    use crate::mercator::ProjectedPoint;
    use crate::mm_canvas::MmCanvas;

    struct SequentialIds {
        counter: usize,
    }

    impl SequentialIds {
        fn new() -> Self {
            Self { counter: 0 }
        }
    }

    impl IdSource for SequentialIds {
        fn next_id(&mut self) -> String {
            self.counter += 1;
            format!("test-id-{}", self.counter)
        }
    }

    fn sample_canvas() -> MmCanvas {
        let extent = MapExtent {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 1024.0,
            max_y: 512.0,
        };
        MmCanvas::new(extent, 128.0, 64.0).expect("valid canvas")
    }

    fn sample_options() -> XcsOptions {
        XcsOptions::new("P2S", 55, 1_798_100_259_339)
    }

    fn one_road_path() -> Vec<LayerPaths> {
        vec![LayerPaths {
            style: LayerStyle::defaults(Layer::Roads),
            paths: vec![vec![
                ProjectedPoint { x: 512.0, y: 256.0 },
                ProjectedPoint {
                    x: 1024.0,
                    y: 512.0,
                },
            ]],
        }]
    }

    fn generate(layers: &[LayerPaths]) -> serde_json::Value {
        let json = generate_xcs(
            &sample_canvas(),
            layers,
            &sample_options(),
            &mut SequentialIds::new(),
        )
        .expect("generation succeeds");
        serde_json::from_str(&json).expect("valid json")
    }

    #[test]
    fn given_one_road_path_when_generating_xcs_then_path_display_with_local_mm_coordinates() {
        let value = generate(&one_road_path());

        let display = &value["canvas"][0]["displays"][0];
        assert_eq!(display["type"], "PATH");
        // mm points: (64,32) and (128,0); local relative to the bbox origin (64,0):
        assert_eq!(display["dPath"], "M 0 32 L 64 0");
        assert_eq!(display["graphicX"], 64.0);
        assert_eq!(display["graphicY"], 0.0);
        assert_eq!(display["width"], 64.0);
        assert_eq!(display["height"], 32.0);
        assert_eq!(display["layerColor"], "#1a1a1a");
    }

    #[test]
    fn given_one_road_path_when_generating_xcs_then_processing_type_is_engraving() {
        let value = generate(&one_road_path());

        let processing = &value["device"]["data"]["value"][0][1]["displays"]["value"][0][1];
        assert_eq!(processing["processingType"], "VECTOR_ENGRAVING");
    }

    #[test]
    fn given_roads_layer_when_generating_xcs_then_layer_data_contains_layer_color() {
        let value = generate(&one_road_path());

        assert_eq!(value["canvas"][0]["layerData"]["#1a1a1a"]["visible"], true);
    }

    #[test]
    fn given_frame_enabled_when_generating_xcs_then_frame_display_with_vector_cutting() {
        let value = generate(&one_road_path());

        let displays = value["canvas"][0]["displays"]
            .as_array()
            .expect("displays array");
        let frame = displays.last().expect("at least one display");
        assert_eq!(frame["type"], "RECT");
        assert_eq!(frame["layerColor"], "#ff0000");

        let processing = &value["device"]["data"]["value"][0][1]["displays"]["value"];
        let frame_processing = processing
            .as_array()
            .expect("processing array")
            .last()
            .expect("at least one entry")[1]
            .clone();
        assert_eq!(frame_processing["processingType"], "VECTOR_CUTTING");
    }

    #[test]
    fn given_fractional_mm_values_when_generating_xcs_then_coordinates_rounded_to_microns() {
        let extent = MapExtent {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 1000.0,
            max_y: 500.0,
        };
        let canvas = MmCanvas::new(extent, 100.0, 50.0).expect("valid canvas");
        let layers = vec![LayerPaths {
            style: LayerStyle::defaults(Layer::Roads),
            paths: vec![vec![
                ProjectedPoint { x: 333.0, y: 111.0 },
                ProjectedPoint { x: 666.0, y: 222.0 },
            ]],
        }];

        let json = generate_xcs(
            &canvas,
            &layers,
            &sample_options(),
            &mut SequentialIds::new(),
        )
        .expect("generation succeeds");
        let value: serde_json::Value = serde_json::from_str(&json).expect("valid json");
        let display = &value["canvas"][0]["displays"][0];

        // 333 m * 0.1 = 33.300000000000004 unrounded:
        assert_eq!(display["graphicX"], 33.3);
        assert_eq!(display["graphicY"], 27.8);
        assert_eq!(display["dPath"], "M 0 11.1 L 33.3 0");
    }

    #[test]
    fn given_no_layers_when_generating_xcs_then_returns_error() {
        let result = generate_xcs(
            &sample_canvas(),
            &[],
            &sample_options(),
            &mut SequentialIds::new(),
        );

        assert_eq!(result, Err(GeoError::NoLayersSelected));
    }

    #[test]
    fn given_path_fully_outside_canvas_when_generating_xcs_then_display_is_skipped() {
        let mut options = sample_options();
        options.show_frame = false;
        let layers = vec![LayerPaths {
            style: LayerStyle::defaults(Layer::Roads),
            paths: vec![
                vec![
                    ProjectedPoint {
                        x: -100.0,
                        y: -100.0,
                    },
                    ProjectedPoint { x: -50.0, y: -50.0 },
                ],
                vec![
                    ProjectedPoint { x: 512.0, y: 256.0 },
                    ProjectedPoint {
                        x: 1024.0,
                        y: 512.0,
                    },
                ],
            ],
        }];

        let json = generate_xcs(
            &sample_canvas(),
            &layers,
            &options,
            &mut SequentialIds::new(),
        )
        .expect("generation succeeds");
        let value: serde_json::Value = serde_json::from_str(&json).expect("valid json");

        let displays = value["canvas"][0]["displays"].as_array().expect("displays");
        assert_eq!(displays.len(), 1, "nur der innenliegende Pfad bleibt");
        let processing = value["device"]["data"]["value"][0][1]["displays"]["value"]
            .as_array()
            .expect("processing");
        assert_eq!(processing.len(), 1);
    }

    #[test]
    fn given_path_crossing_canvas_when_generating_xcs_then_display_uses_clipped_geometry() {
        let mut options = sample_options();
        options.show_frame = false;
        let layers = vec![LayerPaths {
            style: LayerStyle::defaults(Layer::Roads),
            paths: vec![vec![
                ProjectedPoint {
                    x: -100.0,
                    y: 256.0,
                },
                ProjectedPoint {
                    x: 1124.0,
                    y: 256.0,
                },
            ]],
        }];

        let json = generate_xcs(
            &sample_canvas(),
            &layers,
            &options,
            &mut SequentialIds::new(),
        )
        .expect("generation succeeds");
        let value: serde_json::Value = serde_json::from_str(&json).expect("valid json");
        let display = &value["canvas"][0]["displays"][0];

        // Clipped to [(0,32), (128,32)] mm; bbox origin (0,32).
        assert_eq!(display["dPath"], "M 0 0 L 128 0");
        assert_eq!(display["graphicX"], 0.0);
        assert_eq!(display["graphicY"], 32.0);
        assert_eq!(display["width"], 128.0);
        assert_eq!(display["height"], 0.0);
    }

    #[test]
    fn given_path_leaving_and_reentering_when_generating_xcs_then_dpath_has_two_subpaths() {
        let mut options = sample_options();
        options.show_frame = false;
        let layers = vec![LayerPaths {
            style: LayerStyle::defaults(Layer::Roads),
            paths: vec![vec![
                ProjectedPoint {
                    x: -100.0,
                    y: 256.0,
                },
                ProjectedPoint { x: 512.0, y: 256.0 },
                ProjectedPoint {
                    x: 1124.0,
                    y: 256.0,
                },
                ProjectedPoint {
                    x: 1124.0,
                    y: 100.0,
                },
                ProjectedPoint {
                    x: -100.0,
                    y: 100.0,
                },
            ]],
        }];

        let json = generate_xcs(
            &sample_canvas(),
            &layers,
            &options,
            &mut SequentialIds::new(),
        )
        .expect("generation succeeds");
        let value: serde_json::Value = serde_json::from_str(&json).expect("valid json");
        let display = &value["canvas"][0]["displays"][0];

        // Subpaths [(0,32),(64,32),(128,32)] and [(128,51.5),(0,51.5)];
        // bbox origin (0,32), height 19.5.
        assert_eq!(display["dPath"], "M 0 0 L 64 0 L 128 0 M 128 19.5 L 0 19.5");
        assert_eq!(display["graphicX"], 0.0);
        assert_eq!(display["graphicY"], 32.0);
        assert_eq!(display["width"], 128.0);
        assert_eq!(display["height"], 19.5);
    }

    fn basswood_material() -> XcsMaterial {
        XcsMaterial {
            id: 1,
            name_en: "1/8\"(3mm) Basswood Plywood".to_string(),
            name_de: "3mm Lindensperrholz".to_string(),
            thickness_mm: 3.0,
            diameter_mm: None,
            cut_power: None,
            cut_speed_mm_s: None,
        }
    }

    fn generate_with_options(layers: &[LayerPaths], options: &XcsOptions) -> serde_json::Value {
        let json = generate_xcs(&sample_canvas(), layers, options, &mut SequentialIds::new())
            .expect("generation succeeds");
        serde_json::from_str(&json).expect("valid json")
    }

    #[test]
    fn given_material_when_generating_xcs_then_laser_plane_carries_id_and_thickness() {
        let mut options = sample_options();
        options.material = Some(basswood_material());

        let value = generate_with_options(&one_road_path(), &options);

        let laser_plane = &value["device"]["data"]["value"][0][1]["data"]["LASER_PLANE"];
        assert_eq!(laser_plane["material"], json!(1));
        assert_eq!(laser_plane["thickness"], json!(3.0));
        assert_eq!(laser_plane["diameter"], Value::Null);
        assert_eq!(laser_plane["perimeter"], Value::Null);
    }

    #[test]
    fn given_material_when_generating_xcs_then_name_map_entry_exists_for_canvas() {
        let mut options = sample_options();
        options.material = Some(basswood_material());

        let value = generate_with_options(&one_road_path(), &options);

        let canvas_id = value["canvasId"].as_str().expect("canvas id");
        let entry = &value["device"]["customProjectData"]["materialNameMap"][canvas_id];
        assert_eq!(entry["id"], json!(1));
        assert_eq!(entry["name"]["en"], json!("1/8\"(3mm) Basswood Plywood"));
        assert_eq!(entry["name"]["de"], json!("3mm Lindensperrholz"));
        assert_eq!(entry["thickness"], json!(3.0));
    }

    #[test]
    fn given_no_material_when_generating_xcs_then_unknown_material_sentinel_remains() {
        let value = generate(&one_road_path());

        let laser_plane = &value["device"]["data"]["value"][0][1]["data"]["LASER_PLANE"];
        assert_eq!(laser_plane["material"], json!(0));
        assert_eq!(laser_plane["thickness"], Value::Null);
        assert_eq!(laser_plane["diameter"], Value::Null);
        assert_eq!(laser_plane["perimeter"], Value::Null);
        assert_eq!(value["device"]["customProjectData"], json!({}));
        assert_eq!(value["device"]["materialList"], json!([]));
        assert_eq!(value["device"]["materialTypeList"], json!([]));
    }

    #[test]
    fn given_round_material_when_generating_xcs_then_diameter_and_perimeter_are_set() {
        let mut options = sample_options();
        options.material = Some(XcsMaterial {
            id: 174,
            name_en: "1.8mm Round Stainless Steel Dog Tag".to_string(),
            name_de: "1,8 mm Runde Edelstahl Erkennungsmarke".to_string(),
            thickness_mm: 1.5,
            diameter_mm: Some(38.0),
            cut_power: None,
            cut_speed_mm_s: None,
        });

        let value = generate_with_options(&one_road_path(), &options);

        let laser_plane = &value["device"]["data"]["value"][0][1]["data"]["LASER_PLANE"];
        assert_eq!(laser_plane["material"], json!(174));
        assert_eq!(laser_plane["thickness"], json!(1.5));
        assert_eq!(laser_plane["diameter"], json!(38.0));
        // round(38 * pi * 10) / 10 = 119.4, as xTool Studio writes it.
        assert_eq!(laser_plane["perimeter"], json!(119.4));
    }

    #[test]
    fn given_closed_cut_ring_when_generating_xcs_then_display_preserves_closure_and_operation() {
        let canvas = sample_canvas();
        let ring = [
            crate::mm_canvas::MmPoint { x: 10.0, y: 10.0 },
            crate::mm_canvas::MmPoint { x: 20.0, y: 10.0 },
            crate::mm_canvas::MmPoint { x: 20.0, y: 20.0 },
            crate::mm_canvas::MmPoint { x: 10.0, y: 20.0 },
            crate::mm_canvas::MmPoint { x: 10.0, y: 10.0 },
        ];
        let mut style = LayerStyle::defaults(Layer::Roads);
        style.operation = LaserOperation::VectorCut;
        let layers = vec![LayerPaths {
            style,
            paths: vec![
                ring.into_iter()
                    .map(|point| canvas.unproject(point))
                    .collect(),
            ],
        }];
        let mut options = sample_options();
        options.show_frame = false;

        let json = generate_xcs(&canvas, &layers, &options, &mut SequentialIds::new())
            .expect("generation succeeds");
        let value: serde_json::Value = serde_json::from_str(&json).expect("valid json");
        let display = &value["canvas"][0]["displays"][0];

        assert_eq!(display["isClosePath"], true);
        assert_eq!(display["dPath"], "M 0 0 L 10 0 L 10 10 L 0 10 L 0 0 Z");
        let processing = &value["device"]["data"]["value"][0][1]["displays"]["value"][0][1];
        assert_eq!(processing["processingType"], "VECTOR_CUTTING");
    }

    #[test]
    fn given_generated_cutout_layer_and_default_frame_option_when_generating_xcs_then_no_duplicate_frame()
     {
        let mut layers = one_road_path();
        layers[0].style.layer = Layer::Cutout;
        layers[0].style.operation = LaserOperation::VectorCut;

        let value = generate(&layers);
        let displays = value["canvas"][0]["displays"].as_array().expect("displays");

        assert_eq!(displays.len(), 1, "cutout already owns the outer cut");
    }

    fn first_processing(value: &serde_json::Value) -> &serde_json::Value {
        &value["device"]["data"]["value"][0][1]["displays"]["value"][0][1]
    }

    #[test]
    fn given_material_with_official_cut_params_when_generating_xcs_then_cut_block_uses_official_values()
     {
        let mut options = sample_options();
        options.material = crate::material::find_material(1);

        let value = generate_with_options(&one_road_path(), &options);

        let cut = &first_processing(&value)["data"]["VECTOR_CUTTING"]["parameter"]["customize"];
        assert_eq!(cut["power"], json!(100));
        assert_eq!(cut["speed"], json!(6.0));
        // Inactive operation blocks keep their generic defaults.
        let engrave =
            &first_processing(&value)["data"]["VECTOR_ENGRAVING"]["parameter"]["customize"];
        assert_eq!(engrave["power"], json!(30));
        assert_eq!(engrave["speed"], json!(100.0));
    }

    #[test]
    fn given_material_without_official_cut_params_when_generating_xcs_then_cut_block_keeps_defaults()
     {
        let mut options = sample_options();
        options.material = crate::material::find_material(1424);

        let value = generate_with_options(&one_road_path(), &options);

        let cut = &first_processing(&value)["data"]["VECTOR_CUTTING"]["parameter"]["customize"];
        assert_eq!(cut["power"], json!(80));
        assert_eq!(cut["speed"], json!(10.0));
    }
}
