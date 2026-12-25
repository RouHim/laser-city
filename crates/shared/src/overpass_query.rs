//! Overpass QL query builder: builds an Overpass query with inline
//! geometry (`out geom;`) from a bounding box and a layer selection.

use crate::bbox::LatLonBbox;
use crate::error::GeoError;
use crate::layer::Layer;

/// Builds an Overpass QL query for the given bbox and layers.
///
/// The query requests ways with inline geometry so no node resolution
/// is needed. Returns [`GeoError::NoLayersSelected`] when `layers` is empty.
pub fn build_overpass_query(bbox: &LatLonBbox, layers: &[Layer]) -> Result<String, GeoError> {
    if layers.is_empty() {
        return Err(GeoError::NoLayersSelected);
    }

    let mut query = String::from("[out:json][timeout:25];\n(\n");
    let mut filter_count = 0usize;
    for layer in layers {
        for filter in layer.overpass_filters() {
            filter_count += 1;
            query.push_str("  ");
            query.push_str(filter);
            query.push_str(&bbox.overpass_literal());
            query.push_str(";\n");
        }
    }
    if filter_count == 0 {
        // Only layers without Overpass filters (e.g. Cutout): nothing to query.
        return Err(GeoError::NoLayersSelected);
    }
    query.push_str(");\nout geom;");
    Ok(query)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bbox::LatLonBbox;
    use crate::error::GeoError;
    use crate::layer::Layer;

    fn berlin_bbox() -> LatLonBbox {
        LatLonBbox::new(52.52, 13.404, 52.521, 13.405).expect("valid bbox")
    }

    #[test]
    fn given_roads_layer_when_building_query_then_golden_query_string() {
        let query = build_overpass_query(&berlin_bbox(), &[Layer::Roads]).expect("layers selected");

        let expected = "[out:json][timeout:25];\n(\n  way[\"highway\"](52.52,13.404,52.521,13.405);\n);\nout geom;";
        assert_eq!(query, expected);
    }

    #[test]
    fn given_roads_and_water_when_building_query_then_all_filters_in_order() {
        let query = build_overpass_query(&berlin_bbox(), &[Layer::Roads, Layer::Water])
            .expect("layers selected");

        let expected = "[out:json][timeout:25];\n(\n  way[\"highway\"](52.52,13.404,52.521,13.405);\n  way[\"natural\"=\"water\"](52.52,13.404,52.521,13.405);\n  way[\"waterway\"](52.52,13.404,52.521,13.405);\n);\nout geom;";
        assert_eq!(query, expected);
    }

    #[test]
    fn given_railways_layer_when_building_query_then_regex_filter_is_closed() {
        let query = build_overpass_query(&berlin_bbox(), &[Layer::Railways])
            .expect("railways layer selected");

        let expected = "[out:json][timeout:25];\n(\n  way[\"railway\"~\"^(rail|light_rail|subway|tram)$\"](52.52,13.404,52.521,13.405);\n);\nout geom;";
        assert_eq!(query, expected);
    }

    #[test]
    fn given_no_layers_when_building_query_then_returns_error() {
        let result = build_overpass_query(&berlin_bbox(), &[]);

        assert_eq!(result, Err(GeoError::NoLayersSelected));
    }

    #[test]
    fn given_only_filterless_layer_when_building_query_then_returns_error() {
        // Cutout is generated client-side and has no Overpass filter.
        let result = build_overpass_query(&berlin_bbox(), &[Layer::Cutout]);

        assert_eq!(result, Err(GeoError::NoLayersSelected));
    }
}
