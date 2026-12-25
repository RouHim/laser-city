//! Road-class web widths for the picture-look cutout.
//!
//! The reference look (laser-cut city maps like the Walthamstow piece)
//! shows a clear width hierarchy: main roads are wide webs, residential
//! streets medium, and service ways or footpaths thin. The base widths
//! below are millimeters at width factor 1.0; the caller scales them
//! with the global width factor.

/// Base web width for main roads (motorway to secondary).
pub const MAIN_ROAD_WEB_WIDTH_MM: f64 = 2.4;
/// Base web width for tertiary roads.
pub const TERTIARY_ROAD_WEB_WIDTH_MM: f64 = 1.8;
/// Base web width for residential-class streets.
pub const RESIDENTIAL_WEB_WIDTH_MM: f64 = 1.4;
/// Base web width for service ways, tracks and footpaths.
pub const MINOR_PATH_WEB_WIDTH_MM: f64 = 1.0;

/// Maps an OSM `highway` tag value to its base web width in millimeters.
///
/// `_link` connectors inherit the width of their parent class. Missing
/// or unknown values fall back to the residential width, the most
/// common street class in city excerpts.
pub fn base_web_width_mm(highway: Option<&str>) -> f64 {
    let Some(class) = highway else {
        return RESIDENTIAL_WEB_WIDTH_MM;
    };
    let class = class.strip_suffix("_link").unwrap_or(class);
    match class {
        "motorway" | "trunk" | "primary" | "secondary" => MAIN_ROAD_WEB_WIDTH_MM,
        "tertiary" => TERTIARY_ROAD_WEB_WIDTH_MM,
        "service" | "track" | "footway" | "cycleway" | "path" | "steps" | "bridleway" => {
            MINOR_PATH_WEB_WIDTH_MM
        }
        _ => RESIDENTIAL_WEB_WIDTH_MM,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn given_main_road_classes_when_mapping_then_widest_web() {
        for class in ["motorway", "trunk", "primary", "secondary"] {
            assert_eq!(base_web_width_mm(Some(class)), MAIN_ROAD_WEB_WIDTH_MM);
        }
    }

    #[test]
    fn given_link_roads_when_mapping_then_they_inherit_the_parent_class() {
        assert_eq!(
            base_web_width_mm(Some("secondary_link")),
            MAIN_ROAD_WEB_WIDTH_MM
        );
        assert_eq!(
            base_web_width_mm(Some("tertiary_link")),
            TERTIARY_ROAD_WEB_WIDTH_MM
        );
    }

    #[test]
    fn given_tertiary_when_mapping_then_second_widest_web() {
        assert_eq!(
            base_web_width_mm(Some("tertiary")),
            TERTIARY_ROAD_WEB_WIDTH_MM
        );
    }

    #[test]
    fn given_residential_classes_when_mapping_then_medium_web() {
        for class in ["residential", "unclassified", "living_street", "pedestrian"] {
            assert_eq!(base_web_width_mm(Some(class)), RESIDENTIAL_WEB_WIDTH_MM);
        }
    }

    #[test]
    fn given_minor_paths_when_mapping_then_thinnest_web() {
        for class in [
            "service",
            "track",
            "footway",
            "cycleway",
            "path",
            "steps",
            "bridleway",
        ] {
            assert_eq!(base_web_width_mm(Some(class)), MINOR_PATH_WEB_WIDTH_MM);
        }
    }

    #[test]
    fn given_missing_or_unknown_class_when_mapping_then_residential_default() {
        assert_eq!(base_web_width_mm(None), RESIDENTIAL_WEB_WIDTH_MM);
        assert_eq!(base_web_width_mm(Some("busway")), RESIDENTIAL_WEB_WIDTH_MM);
    }
}
