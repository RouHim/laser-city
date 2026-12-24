//! Projection of OSM paths (geographic) into projected meters.

use crate::mercator::{ProjectedPoint, project_web_mercator};
use crate::osm_model::LatLon;

/// Projects every coordinate of a path, preserving order.
pub fn project_path(path: &[LatLon]) -> Vec<ProjectedPoint> {
    path.iter()
        .map(|coordinate| project_web_mercator(coordinate.lat, coordinate.lon))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mercator::project_web_mercator;
    use crate::osm_model::LatLon;

    #[test]
    fn given_lat_lon_path_when_projecting_then_each_point_projects_in_order() {
        let path = vec![
            LatLon { lat: 0.0, lon: 0.0 },
            LatLon {
                lat: 0.0,
                lon: 180.0,
            },
        ];

        let projected = project_path(&path);

        assert_eq!(projected.len(), 2);
        assert_eq!(projected[0], project_web_mercator(0.0, 0.0));
        assert_eq!(projected[1], project_web_mercator(0.0, 180.0));
    }
}
