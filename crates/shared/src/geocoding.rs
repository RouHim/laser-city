//! Geocoding: parses Nominatim responses into normalized places
//! (API contract: display_name, lat/lon as numbers, bbox as object).

use crate::bbox::LatLonBbox;
use serde::{Deserialize, Serialize};
use std::fmt;

/// A normalized geocoding result (API contract shape).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Place {
    pub display_name: String,
    pub lat: f64,
    pub lon: f64,
    pub bbox: LatLonBbox,
}

/// Error returned when a Nominatim response cannot be parsed.
#[derive(Debug)]
pub struct GeocodingError(pub String);

impl fmt::Display for GeocodingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "could not parse geocoding response: {}", self.0)
    }
}

impl std::error::Error for GeocodingError {}

/// Raw Nominatim place: coordinates arrive as strings.
#[derive(Deserialize)]
struct NominatimPlace {
    display_name: String,
    lat: String,
    lon: String,
    /// [min_lat, max_lat, min_lon, max_lon] as strings.
    boundingbox: Vec<String>,
}

fn parse_coordinate(value: &str, field: &str) -> Result<f64, GeocodingError> {
    value
        .parse::<f64>()
        .map_err(|_| GeocodingError(format!("unparseable {field}: {value}")))
}

/// Parses a Nominatim search response into normalized places.
pub fn parse_nominatim_response(json: &str) -> Result<Vec<Place>, GeocodingError> {
    let raw: Vec<NominatimPlace> =
        serde_json::from_str(json).map_err(|error| GeocodingError(error.to_string()))?;

    raw.iter()
        .map(|place| {
            if place.boundingbox.len() != 4 {
                return Err(GeocodingError(format!(
                    "boundingbox must have 4 entries, got {}",
                    place.boundingbox.len()
                )));
            }
            let lat = parse_coordinate(&place.lat, "lat")?;
            let lon = parse_coordinate(&place.lon, "lon")?;
            let south = parse_coordinate(&place.boundingbox[0], "bbox south")?;
            let north = parse_coordinate(&place.boundingbox[1], "bbox north")?;
            let west = parse_coordinate(&place.boundingbox[2], "bbox west")?;
            let east = parse_coordinate(&place.boundingbox[3], "bbox east")?;
            let bbox = LatLonBbox::new(south, west, north, east)
                .map_err(|error| GeocodingError(error.to_string()))?;
            Ok(Place {
                display_name: place.display_name.clone(),
                lat,
                lon,
                bbox,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/nominatim_berlin.json"
    ));

    #[test]
    fn given_real_nominatim_response_when_parsing_then_places_are_normalized() {
        let places = parse_nominatim_response(FIXTURE).expect("fixture parses");

        assert_eq!(places.len(), 1);
        let place = &places[0];
        assert_eq!(place.display_name, "Berlin, Deutschland");
        assert!((place.lat - 52.517_388_5).abs() < 1e-9);
        assert!((place.lon - 13.395_130_9).abs() < 1e-9);
        // Nominatim boundingbox = [min_lat, max_lat, min_lon, max_lon]:
        assert!((place.bbox.south - 52.338_244_8).abs() < 1e-9);
        assert!((place.bbox.north - 52.675_508_7).abs() < 1e-9);
        assert!((place.bbox.west - 13.088_345_0).abs() < 1e-9);
        assert!((place.bbox.east - 13.761_160_9).abs() < 1e-9);
    }

    #[test]
    fn given_place_when_serializing_then_matches_api_contract() {
        let places = parse_nominatim_response(FIXTURE).expect("fixture parses");

        let json = serde_json::to_value(&places[0]).expect("serializable");
        assert_eq!(json["display_name"], "Berlin, Deutschland");
        assert!(json["lat"].is_number());
        assert!(json["lon"].is_number());
        assert!(json["bbox"]["south"].is_number());
        assert!(json["bbox"]["west"].is_number());
        assert!(json["bbox"]["north"].is_number());
        assert!(json["bbox"]["east"].is_number());
    }

    #[test]
    fn given_invalid_json_when_parsing_then_returns_error() {
        assert!(parse_nominatim_response("not json").is_err());
    }

    #[test]
    fn given_unparseable_coordinate_when_parsing_then_returns_error() {
        let json =
            r#"[{"display_name":"X","lat":"abc","lon":"13.4","boundingbox":["1","2","3","4"]}]"#;

        assert!(parse_nominatim_response(json).is_err());
    }
}
