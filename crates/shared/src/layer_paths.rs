//! Paths of one layer together with its style — the shared input
//! for the export writers (SVG and XCS).

use crate::layer::LayerStyle;
use crate::mercator::ProjectedPoint;

/// Paths of one layer, already projected into Web Mercator meters.
pub struct LayerPaths {
    pub style: LayerStyle,
    pub paths: Vec<Vec<ProjectedPoint>>,
}
