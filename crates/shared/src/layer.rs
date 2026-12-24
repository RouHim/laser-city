//! Map layers with default colors, laser operations and Overpass filters.

use serde::{Deserialize, Serialize};

/// The five map layers of laser-city, plus generated export layers.
///
/// `Text` and `Cutout` are deliberately NOT part of [`Layer::ALL`]: they
/// are not map layers (no Overpass filter, no UI checkbox, never sent to
/// the API), but generated layers for engraving and physical cut paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layer {
    Roads,
    Water,
    Buildings,
    Parks,
    Railways,
    Text,
    Cutout,
}

/// Laser operation assigned to a layer or shape in the export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaserOperation {
    VectorCut,
    VectorEngrave,
    FillVectorEngrave,
}

impl LaserOperation {
    /// The processing-type string used in the XCS file format.
    pub fn xcs_processing_type(&self) -> &'static str {
        match self {
            Self::VectorCut => "VECTOR_CUTTING",
            Self::VectorEngrave => "VECTOR_ENGRAVING",
            Self::FillVectorEngrave => "FILL_VECTOR_ENGRAVING",
        }
    }

    /// Default laser power in percent (starting point, editable in the
    /// app and in xTool Studio).
    pub fn default_power(&self) -> u32 {
        match self {
            Self::VectorCut => 80,
            Self::VectorEngrave => 30,
            Self::FillVectorEngrave => 45,
        }
    }

    /// Default speed in mm/s (starting point).
    pub fn default_speed_mm_s(&self) -> f64 {
        match self {
            Self::VectorCut => 10.0,
            Self::VectorEngrave => 100.0,
            Self::FillVectorEngrave => 150.0,
        }
    }
}

impl Layer {
    /// All layers in display order.
    pub const ALL: [Layer; 5] = [
        Layer::Roads,
        Layer::Water,
        Layer::Buildings,
        Layer::Parks,
        Layer::Railways,
    ];

    /// Default layer color as hex string. In XCS, one layer per stroke
    /// color is created, so colors must stay distinct.
    pub fn color(&self) -> &'static str {
        match self {
            Self::Roads => "#1a1a1a",
            Self::Water => "#0066cc",
            Self::Buildings => "#6d4c41",
            Self::Parks => "#2e7d32",
            Self::Railways => "#616161",
            Self::Text => "#000000",
            Self::Cutout => CUT_FRAME_COLOR,
        }
    }

    /// Default laser operation for this layer (editable in the app).
    pub fn default_operation(&self) -> LaserOperation {
        match self {
            Self::Cutout => LaserOperation::VectorCut,
            _ => LaserOperation::VectorEngrave,
        }
    }

    /// Default stroke width in millimeters.
    pub fn default_stroke_mm(&self) -> f64 {
        match self {
            Self::Cutout => CUT_FRAME_STROKE_MM,
            Self::Buildings => 0.2,
            _ => 0.3,
        }
    }

    /// Whether the layer is enabled in the default (minimalist) view.
    pub fn is_enabled_by_default(&self) -> bool {
        matches!(self, Self::Roads | Self::Water)
    }

    /// Lowercase slug used for element ids, e.g. `layer-roads`.
    pub fn id_slug(&self) -> &'static str {
        match self {
            Self::Roads => "roads",
            Self::Water => "water",
            Self::Buildings => "buildings",
            Self::Parks => "parks",
            Self::Railways => "railways",
            Self::Text => "text",
            Self::Cutout => "cutout",
        }
    }

    /// Overpass filters for this layer (ways only in v1), without the
    /// bounding-box suffix. `Text` is generated client-side and has none.
    pub fn overpass_filters(&self) -> &'static [&'static str] {
        match self {
            Self::Roads => &["way[\"highway\"]"],
            Self::Water => &["way[\"natural\"=\"water\"]", "way[\"waterway\"]"],
            Self::Buildings => &["way[\"building\"]"],
            Self::Parks => &["way[\"leisure\"=\"park\"]", "way[\"landuse\"=\"grass\"]"],
            Self::Railways => &["way[\"railway\"~\"^(rail|light_rail|subway|tram)$\"]"],
            Self::Text | Self::Cutout => &[],
        }
    }
}

/// Style of the optional cut frame around the map.
pub const CUT_FRAME_COLOR: &str = "#ff0000";
pub const CUT_FRAME_STROKE_MM: f64 = 0.1;

/// A layer together with its editable style (color, stroke, operation).
#[derive(Debug, Clone, PartialEq)]
pub struct LayerStyle {
    pub layer: Layer,
    pub color: String,
    pub stroke_mm: f64,
    pub operation: LaserOperation,
}

impl LayerStyle {
    /// Builds the default style for a layer.
    pub fn defaults(layer: Layer) -> Self {
        Self {
            layer,
            color: layer.color().to_string(),
            stroke_mm: layer.default_stroke_mm(),
            operation: layer.default_operation(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn given_all_layers_when_collecting_colors_then_all_distinct() {
        let colors: HashSet<&str> = Layer::ALL.iter().map(|layer| layer.color()).collect();

        assert_eq!(Layer::ALL.len(), 5);
        assert_eq!(colors.len(), Layer::ALL.len());
    }

    #[test]
    fn given_default_selection_when_filtering_enabled_layers_then_only_roads_and_water() {
        let enabled: Vec<Layer> = Layer::ALL
            .iter()
            .copied()
            .filter(|layer| layer.is_enabled_by_default())
            .collect();

        assert_eq!(enabled, vec![Layer::Roads, Layer::Water]);
    }

    #[test]
    fn given_each_layer_when_reading_overpass_filters_then_at_least_one_filter_exists() {
        for layer in Layer::ALL {
            assert!(!layer.overpass_filters().is_empty());
        }
        assert!(Layer::Roads.overpass_filters()[0].contains("highway"));
    }

    #[test]
    fn given_operations_when_reading_xcs_processing_type_then_matches_xcs_format() {
        assert_eq!(
            LaserOperation::VectorCut.xcs_processing_type(),
            "VECTOR_CUTTING"
        );
        assert_eq!(
            LaserOperation::VectorEngrave.xcs_processing_type(),
            "VECTOR_ENGRAVING"
        );
        assert_eq!(
            LaserOperation::FillVectorEngrave.xcs_processing_type(),
            "FILL_VECTOR_ENGRAVING"
        );
    }

    #[test]
    fn given_roads_layer_when_reading_defaults_then_engrave_with_dark_color() {
        assert_eq!(
            Layer::Roads.default_operation(),
            LaserOperation::VectorEngrave
        );
        assert_eq!(Layer::Roads.color(), "#1a1a1a");
    }

    #[test]
    fn given_layer_when_reading_id_slug_then_lowercase_name() {
        assert_eq!(Layer::Roads.id_slug(), "roads");
        assert_eq!(Layer::Railways.id_slug(), "railways");
    }

    #[test]
    fn given_layer_when_building_default_style_then_matches_layer_defaults() {
        let style = LayerStyle::defaults(Layer::Water);

        assert_eq!(style.layer, Layer::Water);
        assert_eq!(style.color, "#0066cc");
        assert!((style.stroke_mm - 0.3).abs() < 1e-9);
        assert_eq!(style.operation, LaserOperation::VectorEngrave);
    }

    #[test]
    fn given_vector_cut_when_reading_default_params_then_power_80_speed_10() {
        assert_eq!(LaserOperation::VectorCut.default_power(), 80);
        assert!((LaserOperation::VectorCut.default_speed_mm_s() - 10.0).abs() < 1e-9);
    }

    #[test]
    fn given_vector_engrave_when_reading_default_params_then_power_30_speed_100() {
        assert_eq!(LaserOperation::VectorEngrave.default_power(), 30);
        assert!((LaserOperation::VectorEngrave.default_speed_mm_s() - 100.0).abs() < 1e-9);
    }

    #[test]
    fn given_layer_when_serializing_then_lowercase_name() {
        assert_eq!(
            serde_json::to_string(&Layer::Roads).expect("serializable"),
            "\"roads\""
        );
        assert_eq!(
            serde_json::from_str::<Layer>("\"water\"").expect("deserializable"),
            Layer::Water
        );
    }

    #[test]
    fn given_text_layer_when_reading_defaults_then_generated_layer_without_filter() {
        // Text is not a map layer: not in ALL, no filter, not enabled by
        // default, but with its own slug/color for the export pipeline.
        assert!(!Layer::ALL.contains(&Layer::Text));
        assert_eq!(Layer::ALL.len(), 5);
        assert_eq!(Layer::Text.id_slug(), "text");
        assert_eq!(Layer::Text.color(), "#000000");
        assert!(Layer::Text.overpass_filters().is_empty());
        assert!(!Layer::Text.is_enabled_by_default());
        assert_eq!(
            Layer::Text.default_operation(),
            LaserOperation::VectorEngrave
        );
        assert_eq!(
            serde_json::to_string(&Layer::Text).expect("serializable"),
            "\"text\""
        );
    }
}
