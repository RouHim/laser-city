//! OSM/Overpass response model: deserializes Overpass JSON
//! (`out geom;`) into ways with inline geometry.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;

/// A geographic coordinate in degrees, as delivered by `out geom;`.
#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
pub struct LatLon {
    pub lat: f64,
    pub lon: f64,
}

/// One element of an Overpass response. Only the fields laser-city
/// needs are modeled; unknown fields are ignored by serde.
#[derive(Debug, Deserialize)]
pub struct OsmElement {
    #[serde(rename = "type")]
    pub element_type: String,
    pub id: u64,
    pub tags: Option<HashMap<String, String>>,
    pub geometry: Option<Vec<LatLon>>,
}

/// A parsed Overpass JSON response.
#[derive(Debug, Deserialize)]
pub struct OverpassResponse {
    pub elements: Vec<OsmElement>,
}

/// Error returned when an Overpass response cannot be parsed.
#[derive(Debug)]
pub struct OsmParseError(pub String);

impl fmt::Display for OsmParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "could not parse Overpass response: {}", self.0)
    }
}

impl std::error::Error for OsmParseError {}

impl OverpassResponse {
    /// Parses an Overpass JSON response body.
    pub fn parse(json: &str) -> Result<Self, OsmParseError> {
        serde_json::from_str(json).map_err(|error| OsmParseError(error.to_string()))
    }

    /// Iterates over all ways that carry inline geometry.
    pub fn ways(&self) -> impl Iterator<Item = &OsmElement> {
        self.elements
            .iter()
            .filter(|element| element.element_type == "way" && element.geometry.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/overpass_sample.json"
    ));

    #[test]
    fn given_real_overpass_response_when_parsing_then_all_elements_parse() {
        let response = OverpassResponse::parse(FIXTURE).expect("fixture parses");

        assert_eq!(response.elements.len(), 2);
    }

    #[test]
    fn given_real_overpass_response_when_reading_first_way_then_matches_known_values() {
        let response = OverpassResponse::parse(FIXTURE).expect("fixture parses");

        let way = &response.elements[0];
        assert_eq!(way.element_type, "way");
        assert_eq!(way.id, 4_773_465);
        let geometry = way.geometry.as_ref().expect("way has geometry");
        assert_eq!(geometry.len(), 7);
        assert!((geometry[0].lat - 52.520_155_1).abs() < 1e-9);
        assert!((geometry[0].lon - 13.404_817_3).abs() < 1e-9);
    }

    #[test]
    fn given_real_overpass_response_when_reading_tags_then_tags_are_parsed() {
        let response = OverpassResponse::parse(FIXTURE).expect("fixture parses");

        let tags = response.elements[0].tags.as_ref().expect("way has tags");
        assert_eq!(
            tags.get("cycleway:left").map(String::as_str),
            Some("no")
        );
    }

    #[test]
    fn given_response_with_ways_when_iterating_ways_then_only_ways_with_geometry() {
        let response = OverpassResponse::parse(FIXTURE).expect("fixture parses");

        let ways: Vec<&OsmElement> = response.ways().collect();
        assert_eq!(ways.len(), 2);
    }

    #[test]
    fn given_invalid_json_when_parsing_then_returns_error() {
        let result = OverpassResponse::parse("this is not json");

        assert!(result.is_err());
    }
}
