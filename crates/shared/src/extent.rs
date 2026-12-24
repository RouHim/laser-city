//! Map extent (bounding box) in projected Web Mercator meters,
//! with validation of the geographic input.

use crate::error::GeoError;
use crate::mercator::{WEB_MERCATOR_MAX_LATITUDE, project_web_mercator};

/// A rectangular map extent in projected Web Mercator meters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapExtent {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

impl MapExtent {
    /// Builds an extent from a geographic bounding box in degrees.
    ///
    /// `south`/`north` are latitudes, `west`/`east` are longitudes.
    /// Returns an error when a latitude exceeds the Web Mercator range
    /// or when the box is inverted or degenerate.
    pub fn from_lat_lon_bbox(
        south: f64,
        west: f64,
        north: f64,
        east: f64,
    ) -> Result<Self, GeoError> {
        for lat in [south, north] {
            if !lat.is_finite() || lat.abs() > WEB_MERCATOR_MAX_LATITUDE {
                return Err(GeoError::LatitudeOutOfRange(lat));
            }
        }
        if !west.is_finite() || !east.is_finite() || south >= north || west >= east {
            return Err(GeoError::InvalidBoundingBox);
        }

        let south_west = project_web_mercator(south, west);
        let north_east = project_web_mercator(north, east);
        Ok(Self {
            min_x: south_west.x,
            min_y: south_west.y,
            max_x: north_east.x,
            max_y: north_east.y,
        })
    }

    /// Width of the extent in projected meters.
    pub fn width_m(&self) -> f64 {
        self.max_x - self.min_x
    }

    /// Height of the extent in projected meters.
    pub fn height_m(&self) -> f64 {
        self.max_y - self.min_y
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::GeoError;
    use crate::mercator::project_web_mercator;

    #[test]
    fn given_valid_bbox_when_building_extent_then_corners_map_to_extent_bounds() {
        let extent = MapExtent::from_lat_lon_bbox(52.0, 13.0, 53.0, 14.0).expect("valid bbox");

        let south_west = project_web_mercator(52.0, 13.0);
        let north_east = project_web_mercator(53.0, 14.0);
        assert_eq!(extent.min_x, south_west.x);
        assert_eq!(extent.min_y, south_west.y);
        assert_eq!(extent.max_x, north_east.x);
        assert_eq!(extent.max_y, north_east.y);
    }

    #[test]
    fn given_latitude_beyond_mercator_limit_when_building_extent_then_returns_error() {
        let result = MapExtent::from_lat_lon_bbox(80.0, 13.0, 86.0, 14.0);

        assert_eq!(result, Err(GeoError::LatitudeOutOfRange(86.0)));
    }

    #[test]
    fn given_inverted_latitudes_when_building_extent_then_returns_error() {
        let result = MapExtent::from_lat_lon_bbox(53.0, 13.0, 52.0, 14.0);

        assert_eq!(result, Err(GeoError::InvalidBoundingBox));
    }

    #[test]
    fn given_inverted_longitudes_when_building_extent_then_returns_error() {
        let result = MapExtent::from_lat_lon_bbox(52.0, 14.0, 53.0, 13.0);

        assert_eq!(result, Err(GeoError::InvalidBoundingBox));
    }
}
