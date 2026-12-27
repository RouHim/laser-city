//! Geographic bounding box (degrees) as input DTO, with validation
//! and Overpass QL formatting.

use crate::error::GeoError;
use crate::extent::MapExtent;
use crate::mercator::{WEB_MERCATOR_MAX_LATITUDE, project_web_mercator};
use serde::{Deserialize, Serialize};

/// Average meters per degree of latitude; longitude degrees shrink by
/// cos(latitude) (see [`LatLonBbox::around_center_rect`]).
const METERS_PER_DEGREE_LAT: f64 = 111_320.0;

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

    /// Builds a square excerpt around a center (`lat`/`lon`) with edge
    /// length `span_m` in meters. Delegates to
    /// [`LatLonBbox::around_center_rect`] with equal spans.
    pub fn around_center(lat: f64, lon: f64, span_m: f64) -> Result<Self, GeoError> {
        Self::around_center_rect(lat, lon, span_m, span_m)
    }

    /// Builds a rectangular excerpt around a center (`lat`/`lon`) with
    /// independent edge lengths: `span_width_m` east-west and
    /// `span_height_m` north-south, both in meters. The longitude span
    /// is corrected by cos(lat) so that both edges match their meter
    /// lengths.
    pub fn around_center_rect(
        lat: f64,
        lon: f64,
        span_width_m: f64,
        span_height_m: f64,
    ) -> Result<Self, GeoError> {
        if !span_width_m.is_finite() || span_width_m <= 0.0 {
            return Err(GeoError::InvalidSpanM(span_width_m));
        }
        if !span_height_m.is_finite() || span_height_m <= 0.0 {
            return Err(GeoError::InvalidSpanM(span_height_m));
        }
        let half_lat = (span_height_m / 2.0) / METERS_PER_DEGREE_LAT;
        let cos_lat = lat.to_radians().cos().abs().max(0.01);
        let half_lon = (span_width_m / 2.0) / (METERS_PER_DEGREE_LAT * cos_lat);
        Self::new(
            lat - half_lat,
            lon - half_lon,
            lat + half_lat,
            lon + half_lon,
        )
    }

    /// Ground-truth edge lengths of the box in meters as
    /// `(width_m, height_m)` (east-west × north-south). The longitude span
    /// is corrected by cos(center latitude), making this the exact inverse
    /// of [`LatLonBbox::around_center_rect`]. Unlike
    /// [`LatLonBbox::to_extent`] these are true ground meters, not
    /// projected Web Mercator meters (which are stretched by 1/cos(lat)).
    pub fn ground_size_m(&self) -> (f64, f64) {
        let mid_lat = (self.south + self.north) / 2.0;
        let cos_lat = mid_lat.to_radians().cos().abs().max(0.01);
        let width_m = (self.east - self.west) * METERS_PER_DEGREE_LAT * cos_lat;
        let height_m = (self.north - self.south) * METERS_PER_DEGREE_LAT;
        (width_m, height_m)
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

        // The center stays the center:
        assert!(((bbox.south + bbox.north) / 2.0 - 52.52).abs() < 1e-9);
        assert!(((bbox.west + bbox.east) / 2.0 - 13.405).abs() < 1e-9);
        // South/north span equals 2000 m (1 degree lat ≈ 111320 m):
        let lat_span = bbox.north - bbox.south;
        assert!((lat_span - 2000.0 / 111_320.0).abs() < 1e-9);
        // West/east is further apart (cos(lat) < 1 at 52°):
        assert!(bbox.east - bbox.west > lat_span);
    }

    #[test]
    fn given_zero_span_when_building_around_center_then_returns_error() {
        assert_eq!(
            LatLonBbox::around_center(52.52, 13.405, 0.0),
            Err(GeoError::InvalidSpanM(0.0))
        );
    }

    #[test]
    fn given_equal_spans_when_building_around_center_rect_then_matches_around_center() {
        let square = LatLonBbox::around_center(52.52, 13.405, 2000.0).expect("valid span");
        let rect =
            LatLonBbox::around_center_rect(52.52, 13.405, 2000.0, 2000.0).expect("valid spans");

        assert_eq!(square, rect);
    }

    #[test]
    fn given_rectangular_spans_when_building_around_center_rect_then_meter_deltas_match_ratio() {
        let bbox =
            LatLonBbox::around_center_rect(52.52, 13.405, 2000.0, 1000.0).expect("valid spans");

        // The center stays the center:
        assert!(((bbox.south + bbox.north) / 2.0 - 52.52).abs() < 1e-9);
        assert!(((bbox.west + bbox.east) / 2.0 - 13.405).abs() < 1e-9);
        // Projected meter deltas: both axes share the same mercator
        // 1/cos(lat) scale, so the east-west delta is roughly twice the
        // north-south delta.
        let extent = bbox.to_extent();
        let width_m = extent.max_x - extent.min_x;
        let height_m = extent.max_y - extent.min_y;
        assert!(
            (width_m / height_m - 2.0).abs() < 0.02,
            "width {width_m} m, height {height_m} m"
        );
        // Absolute anchor: the north-south delta matches the 1000 m
        // ground span scaled by the mercator factor at this latitude.
        let expected_height_m = 1000.0 / 52.52_f64.to_radians().cos();
        assert!(
            (height_m - expected_height_m).abs() < 2.0,
            "height {height_m} m, expected ~{expected_height_m} m"
        );
    }

    #[test]
    fn given_invalid_rect_span_when_building_around_center_rect_then_returns_error() {
        assert_eq!(
            LatLonBbox::around_center_rect(52.52, 13.405, 0.0, 1000.0),
            Err(GeoError::InvalidSpanM(0.0))
        );
        assert_eq!(
            LatLonBbox::around_center_rect(52.52, 13.405, 2000.0, -1.0),
            Err(GeoError::InvalidSpanM(-1.0))
        );
    }

    #[test]
    fn given_center_and_rect_span_when_measuring_ground_size_then_round_trips() {
        let bbox =
            LatLonBbox::around_center_rect(52.52, 13.405, 2000.0, 1000.0).expect("valid spans");

        let (width_m, height_m) = bbox.ground_size_m();

        assert!((width_m - 2000.0).abs() < 1e-6, "width {width_m} m");
        assert!((height_m - 1000.0).abs() < 1e-6, "height {height_m} m");
    }

    #[test]
    fn given_max_span_at_mid_latitude_when_measuring_ground_size_then_reads_ground_meters() {
        // 5 km ground at 51° N projects to ~7.9 km Web Mercator; the ground
        // size must still read 5000 m (limits are agreed in ground meters).
        let bbox = LatLonBbox::around_center(51.0, 13.0, 5000.0).expect("valid span");

        let (width_m, height_m) = bbox.ground_size_m();

        assert!((width_m - 5000.0).abs() < 1e-6, "width {width_m} m");
        assert!((height_m - 5000.0).abs() < 1e-6, "height {height_m} m");
        // Sanity check: the projected extent really is larger — measuring
        // it instead of the ground size was the original bug.
        let extent = bbox.to_extent();
        assert!(extent.width_m() > 7000.0, "projected {}", extent.width_m());
    }
}
