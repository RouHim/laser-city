//! Geographic bounding box (degrees) as input DTO, with validation
//! and Overpass QL formatting.

use crate::error::GeoError;
use crate::extent::MapExtent;
use crate::mercator::{WEB_MERCATOR_MAX_LATITUDE, project_web_mercator};
use serde::{Deserialize, Serialize};

/// A geographic bounding box in degrees.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LatLonBbox {
    pub south: f64,
    pub west: f64,
    pub north: f64,
    pub east: f64,
}

impl LatLonBbox {
    /// Validates and builds a bounding box. `south`/`north` are latitudes,
    /// `west`/`east` are longitudes.
    pub fn new(south: f64, west: f64, north: f64, east: f64) -> Result<Self, GeoError> {
        for lat in [south, north] {
            if !lat.is_finite() || lat.abs() > WEB_MERCATOR_MAX_LATITUDE {
                return Err(GeoError::LatitudeOutOfRange(lat));
            }
        }
        if !west.is_finite() || !east.is_finite() || south >= north || west >= east {
            return Err(GeoError::InvalidBoundingBox);
        }
        Ok(Self {
            south,
            west,
            north,
            east,
        })
    }

    /// Baut einen quadratischen Ausschnitt um ein Zentrum (`lat`/`lon`)
    /// mit Kantenlänge `span_m` in Metern. Die Längengrad-Spanne wird
    /// durch cos(lat) korrigiert, damit beide Kanten in Metern gleich lang sind.
    pub fn around_center(lat: f64, lon: f64, span_m: f64) -> Result<Self, GeoError> {
        if !span_m.is_finite() || span_m <= 0.0 {
            return Err(GeoError::InvalidSpanM(span_m));
        }
        const METERS_PER_DEGREE_LAT: f64 = 111_320.0;
        let half_lat = (span_m / 2.0) / METERS_PER_DEGREE_LAT;
        let cos_lat = lat.to_radians().cos().abs().max(0.01);
        let half_lon = (span_m / 2.0) / (METERS_PER_DEGREE_LAT * cos_lat);
        Self::new(
            lat - half_lat,
            lon - half_lon,
            lat + half_lat,
            lon + half_lon,
        )
    }

    /// Formats the box as an Overpass QL bbox literal, e.g.
    /// `(52.52,13.404,52.521,13.405)`.
    pub fn overpass_literal(&self) -> String {
        format!(
            "({},{},{},{})",
            self.south, self.west, self.north, self.east
        )
    }

    /// Projects the box into a Web Mercator extent. Infallible because
    /// the box was validated at construction.
    pub fn to_extent(&self) -> MapExtent {
        let south_west = project_web_mercator(self.south, self.west);
        let north_east = project_web_mercator(self.north, self.east);
        MapExtent {
            min_x: south_west.x,
            min_y: south_west.y,
            max_x: north_east.x,
            max_y: north_east.y,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::GeoError;
    use crate::extent::MapExtent;

    #[test]
    fn given_valid_bbox_when_formatting_overpass_literal_then_matches_expected_string() {
        let bbox = LatLonBbox::new(52.52, 13.404, 52.521, 13.405).expect("valid bbox");

        assert_eq!(bbox.overpass_literal(), "(52.52,13.404,52.521,13.405)");
    }

    #[test]
    fn given_inverted_bbox_when_building_then_returns_error() {
        let result = LatLonBbox::new(53.0, 13.0, 52.0, 14.0);

        assert_eq!(result, Err(GeoError::InvalidBoundingBox));
    }

    #[test]
    fn given_latitude_out_of_range_when_building_then_returns_error() {
        let result = LatLonBbox::new(80.0, 13.0, 90.0, 14.0);

        assert_eq!(result, Err(GeoError::LatitudeOutOfRange(90.0)));
    }

    #[test]
    fn given_valid_bbox_when_converting_to_extent_then_matches_direct_construction() {
        let bbox = LatLonBbox::new(52.0, 13.0, 53.0, 14.0).expect("valid bbox");

        let via_bbox = bbox.to_extent();
        let direct = MapExtent::from_lat_lon_bbox(52.0, 13.0, 53.0, 14.0).expect("valid bbox");
        assert_eq!(via_bbox, direct);
    }

    #[test]
    fn given_center_and_span_when_building_around_center_then_bbox_is_centered() {
        let bbox = LatLonBbox::around_center(52.52, 13.405, 2000.0).expect("valid span");

        // Zentrum bleibt Zentrum:
        assert!(((bbox.south + bbox.north) / 2.0 - 52.52).abs() < 1e-9);
        assert!(((bbox.west + bbox.east) / 2.0 - 13.405).abs() < 1e-9);
        // Süd/Nord-Spanne entspricht 2000 m (1 Grad lat ≈ 111320 m):
        let lat_span = bbox.north - bbox.south;
        assert!((lat_span - 2000.0 / 111_320.0).abs() < 1e-9);
        // West/Ost ist weiter auseinander (cos(lat) < 1 auf 52°):
        assert!(bbox.east - bbox.west > lat_span);
    }

    #[test]
    fn given_zero_span_when_building_around_center_then_returns_error() {
        assert_eq!(
            LatLonBbox::around_center(52.52, 13.405, 0.0),
            Err(GeoError::InvalidSpanM(0.0))
        );
    }
}
