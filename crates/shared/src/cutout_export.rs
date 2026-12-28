//! Adapters from physical cutout geometry to the existing SVG/XCS/XS writers.

use crate::cutout_geometry::CutoutGeometry;
use crate::error::GeoError;
use crate::extent::MapExtent;
use crate::layer::{Layer, LayerStyle};
use crate::layer_paths::LayerPaths;
use crate::mercator::ProjectedPoint;
use crate::mm_canvas::{MmCanvas, MmPoint};

/// One independent export document: its own canvas and generated layers.
pub struct CutoutSheet {
    pub canvas: MmCanvas,
    pub layers: Vec<LayerPaths>,
}

fn projected_paths(canvas: &MmCanvas, paths: &[Vec<MmPoint>]) -> Vec<Vec<ProjectedPoint>> {
    paths
        .iter()
        .map(|path| path.iter().map(|point| canvas.unproject(*point)).collect())
        .collect()
}

fn generated_layer(canvas: &MmCanvas, style: LayerStyle, paths: &[Vec<MmPoint>]) -> LayerPaths {
    LayerPaths {
        style,
        paths: projected_paths(canvas, paths),
    }
}

fn push_layer(
    layers: &mut Vec<LayerPaths>,
    canvas: &MmCanvas,
    style: LayerStyle,
    paths: &[Vec<MmPoint>],
) {
    if !paths.is_empty() {
        layers.push(generated_layer(canvas, style, paths));
    }
}

/// Builds the top sheet with cut paths. The city-name plaque is part
/// of the cut geometry: its letter ink is cut out like any other waste.
pub fn top_sheet(canvas: &MmCanvas, geometry: &CutoutGeometry) -> Result<CutoutSheet, GeoError> {
    if (canvas.width_mm() - geometry.width_mm).abs() > 0.001
        || (canvas.height_mm() - geometry.height_mm).abs() > 0.001
    {
        return Err(GeoError::ExportFailed(
            "cutout geometry and canvas dimensions differ".to_string(),
        ));
    }
    let mut layers = Vec::new();
    push_layer(
        &mut layers,
        canvas,
        LayerStyle::defaults(Layer::Cutout),
        &geometry.top_cut_paths,
    );
    if layers.is_empty() {
        return Err(GeoError::NoLayersSelected);
    }
    Ok(CutoutSheet {
        canvas: *canvas,
        layers,
    })
}

/// Builds the independent, cut-only backing sheet.
pub fn backing_sheet(geometry: &CutoutGeometry) -> Result<CutoutSheet, GeoError> {
    let canvas = MmCanvas::new(
        MapExtent {
            min_x: 0.0,
            min_y: 0.0,
            max_x: geometry.backing_width_mm,
            max_y: geometry.backing_height_mm,
        },
        geometry.backing_width_mm,
        geometry.backing_height_mm,
    )?;
    let mut layers = Vec::new();
    push_layer(
        &mut layers,
        &canvas,
        LayerStyle::defaults(Layer::Cutout),
        &geometry.backing_cut_paths,
    );
    if layers.is_empty() {
        return Err(GeoError::NoLayersSelected);
    }
    Ok(CutoutSheet { canvas, layers })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cutout_geometry::{CutoutInput, build_cutout};
    use crate::extent::MapExtent;
    use crate::material::find_material;
    use crate::svg_generator::{SvgOptions, generate_svg};
    use crate::xcs_writer::{IdSource, XcsOptions, generate_xcs};
    use crate::xs_writer::generate_xs;

    struct SequentialIds(usize);

    impl IdSource for SequentialIds {
        fn next_id(&mut self) -> String {
            self.0 += 1;
            format!("test-id-{}", self.0)
        }
    }

    fn generate_xcs_value(sheet: &CutoutSheet, material_id: u32) -> serde_json::Value {
        let mut options = XcsOptions::new("M1", 10, 1_798_100_259_339);
        options.show_frame = false;
        options.material = find_material(material_id);
        let json = generate_xcs(
            &sheet.canvas,
            &sheet.layers,
            &options,
            &mut SequentialIds(0),
        )
        .expect("XCS generation succeeds");
        serde_json::from_str(&json).expect("valid XCS JSON")
    }

    fn generate_xs_bytes(sheet: &CutoutSheet, material_id: u32) -> Vec<u8> {
        let mut options = XcsOptions::new("M1", 10, 1_798_100_259_339);
        options.show_frame = false;
        options.material = find_material(material_id);
        generate_xs(
            &sheet.canvas,
            &sheet.layers,
            &options,
            &mut SequentialIds(0),
        )
        .expect("XS generation succeeds")
    }

    fn canvas(width_mm: f64, height_mm: f64) -> MmCanvas {
        MmCanvas::new(
            MapExtent {
                min_x: 0.0,
                min_y: 0.0,
                max_x: width_mm,
                max_y: height_mm,
            },
            width_mm,
            height_mm,
        )
        .expect("valid test canvas")
    }

    fn geometry() -> CutoutGeometry {
        let mut input = CutoutInput::new(40.0, 30.0);
        input.city_name = Some("Berlin".to_string());
        build_cutout(&input).expect("valid cutout")
    }

    #[test]
    fn given_cutout_geometry_when_generating_svg_then_top_and_backing_are_distinct_documents() {
        let geometry = geometry();
        let top = top_sheet(&canvas(40.0, 30.0), &geometry).expect("top sheet");
        let backing = backing_sheet(&geometry).expect("backing sheet");
        let options = SvgOptions { show_frame: false };

        let top_svg = generate_svg(&top.canvas, &top.layers, &options);
        let backing_svg = generate_svg(&backing.canvas, &backing.layers, &options);

        assert!(top_svg.contains("layer-cutout"));
        assert!(top_svg.contains(" Z"));
        assert!(!top_svg.contains("OpenStreetMap"));
        assert!(!top_svg.contains("GPS"));
        assert!(backing_svg.contains("width=\"38mm\""));
        assert!(backing_svg.contains("height=\"28mm\""));
        assert!(backing_svg.contains("layer-cutout"));
    }

    #[test]
    fn given_cutout_geometry_when_generating_xcs_then_both_sheets_only_cut() {
        let geometry = geometry();
        let top = top_sheet(&canvas(40.0, 30.0), &geometry).expect("top sheet");
        let backing = backing_sheet(&geometry).expect("backing sheet");

        let top_value = generate_xcs_value(&top, 1);
        let backing_value = generate_xcs_value(&backing, 1424);
        let top_processing = top_value["device"]["data"]["value"][0][1]["displays"]["value"]
            .as_array()
            .expect("top processing entries");
        let backing_processing =
            backing_value["device"]["data"]["value"][0][1]["displays"]["value"]
                .as_array()
                .expect("backing processing entries");

        assert!(
            top_processing
                .iter()
                .all(|entry| entry[1]["processingType"] == "VECTOR_CUTTING")
        );
        assert!(
            backing_processing
                .iter()
                .all(|entry| entry[1]["processingType"] == "VECTOR_CUTTING")
        );
        assert_eq!(
            top_value["device"]["data"]["value"][0][1]["data"]["LASER_PLANE"]["material"],
            serde_json::json!(1)
        );
        assert_eq!(
            backing_value["device"]["data"]["value"][0][1]["data"]["LASER_PLANE"]["material"],
            serde_json::json!(1424)
        );
        assert_eq!(
            backing_value["device"]["data"]["value"][0][1]["data"]["LASER_PLANE"]["thickness"],
            serde_json::json!(3.5)
        );
    }

    #[test]
    fn given_cutout_geometry_when_generating_xcs_then_cut_params_follow_material_recommendation() {
        let geometry = geometry();
        let top = top_sheet(&canvas(40.0, 30.0), &geometry).expect("top sheet");
        let backing = backing_sheet(&geometry).expect("backing sheet");

        let top_value = generate_xcs_value(&top, 1);
        let backing_value = generate_xcs_value(&backing, 1424);

        fn cut_block(value: &serde_json::Value) -> &serde_json::Value {
            &value["device"]["data"]["value"][0][1]["displays"]["value"][0][1]["data"]["VECTOR_CUTTING"]
                ["parameter"]["customize"]
        }
        // Basswood has an official M1 10W recommendation (100% / 6 mm/s).
        assert_eq!(cut_block(&top_value)["power"], serde_json::json!(100));
        assert_eq!(cut_block(&top_value)["speed"], serde_json::json!(6.0));
        // Corrugated cardboard has none; the generic default remains.
        assert_eq!(cut_block(&backing_value)["power"], serde_json::json!(80));
        assert_eq!(cut_block(&backing_value)["speed"], serde_json::json!(10.0));
    }

    #[test]
    fn given_cutout_geometry_when_generating_xs_then_each_sheet_has_its_own_archive() {
        let geometry = geometry();
        let top = top_sheet(&canvas(40.0, 30.0), &geometry).expect("top sheet");
        let backing = backing_sheet(&geometry).expect("backing sheet");

        let top_bytes = generate_xs_bytes(&top, 1);
        let backing_bytes = generate_xs_bytes(&backing, 1424);
        let top_content = String::from_utf8_lossy(&top_bytes);
        let backing_content = String::from_utf8_lossy(&backing_bytes);

        assert_ne!(top_bytes, backing_bytes);
        assert!(top_content.contains("VECTOR_CUTTING"));
        assert!(!top_content.contains("VECTOR_ENGRAVING"));
        assert!(backing_content.contains("VECTOR_CUTTING"));
        assert!(!backing_content.contains("VECTOR_ENGRAVING"));
        assert!(backing_content.contains("\"material\":1424"));
    }

    #[test]
    fn given_real_mercator_canvas_when_generating_cutout_files_then_every_cut_ring_stays_closed() {
        let extent = MapExtent::from_lat_lon_bbox(
            -0.6149480299613472,
            -118.86052014755083,
            0.518752475815474,
            -117.16636259207208,
        )
        .expect("valid mercator extent");
        let height_mm = 200.0 * extent.height_m() / extent.width_m();
        let canvas = MmCanvas::new(extent, 200.0, height_mm).expect("valid mercator canvas");
        let geometry = build_cutout(&CutoutInput::new(canvas.width_mm(), canvas.height_mm()))
            .expect("cutout geometry");
        let top = top_sheet(&canvas, &geometry).expect("top sheet");

        let svg = generate_svg(&top.canvas, &top.layers, &SvgOptions { show_frame: false });
        assert_eq!(
            svg.matches("<path ").count(),
            geometry.top_cut_paths.len(),
            "every cut ring needs a path: {svg}"
        );
        assert_eq!(
            svg.matches(r#" Z"/>"#).count(),
            geometry.top_cut_paths.len(),
            "every SVG cut ring needs an explicit close: {svg}"
        );

        let value = generate_xcs_value(&top, 1);
        let displays = value["canvas"][0]["displays"]
            .as_array()
            .expect("XCS displays");
        assert_eq!(displays.len(), geometry.top_cut_paths.len());
        for display in displays {
            assert_eq!(display["isClosePath"], true);
            assert!(
                display["dPath"]
                    .as_str()
                    .is_some_and(|path| path.ends_with(" Z")),
                "XCS ring is not closed: {display}"
            );
        }
    }
}
