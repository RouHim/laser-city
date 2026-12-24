//! Web Mercator projection (EPSG:3857): geographic coordinates to
//! projected meters.

/// Maximum latitude representable in Web Mercator (EPSG:3857 square bound).
pub const WEB_MERCATOR_MAX_LATITUDE: f64 = 85.051_128_779_806_6;

/// Earth radius used by EPSG:3857, in meters.
const EARTH_RADIUS_M: f64 = 6_378_137.0;

/// A point in projected Web Mercator meters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProjectedPoint {
    pub x: f64,
    pub y: f64,
}

/// Projects a geographic coordinate (degrees) to Web Mercator meters.
///
/// The valid domain is `|lat| <= WEB_MERCATOR_MAX_LATITUDE`; input
/// validation happens at the boundary (see `extent` module).
pub fn project_web_mercator(lat: f64, lon: f64) -> ProjectedPoint {
    let lat_rad = lat.to_radians();
    let x = EARTH_RADIUS_M * lon.to_radians();
    let y = EARTH_RADIUS_M * (std::f64::consts::FRAC_PI_4 + lat_rad / 2.0).tan().ln();
    ProjectedPoint { x, y }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn given_lon_180_at_equator_when_projecting_then_x_matches_epsg3857_bound() {
        let point = project_web_mercator(0.0, 180.0);

        assert!((point.x - 20_037_508.342_789_244).abs() < 0.001);
        assert!(point.y.abs() < 0.001);
    }

    #[test]
    fn given_max_mercator_latitude_when_projecting_then_y_matches_epsg3857_bound() {
        let point = project_web_mercator(WEB_MERCATOR_MAX_LATITUDE, 0.0);

        assert!((point.y - 20_037_508.342_789_244).abs() < 0.01);
        assert!(point.x.abs() < 0.001);
    }
}
