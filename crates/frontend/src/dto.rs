//! DTOs for the backend HTTP API (contract: see the project brief).
//!
//! Pure Serde types without framework dependencies, so they compile on
//! every target and are natively testable.

use laser_city_shared::layer::Layer;
use serde::{Deserialize, Serialize};

/// Bounding box in degrees, as delivered and expected by the API.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BboxDto {
    pub south: f64,
    pub west: f64,
    pub north: f64,
    pub east: f64,
}

/// One entry of the place search (`GET /api/geocode`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GeocodeResult {
    pub display_name: String,
    pub lat: f64,
    pub lon: f64,
    pub bbox: BboxDto,
}

/// Request body for `POST /api/map`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MapRequest {
    pub bbox: BboxDto,
    pub layers: Vec<Layer>,
}

/// One coordinate in degrees, as delivered in the ways of `POST /api/map`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LatLonDto {
    pub lat: f64,
    pub lon: f64,
}

/// One way with inline geometry from `POST /api/map`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WayDto {
    pub id: u64,
    pub geometry: Vec<LatLonDto>,
    /// OSM `highway` tag value of the way; `null` when the way has no
    /// such tag (e.g. waterways or buildings).
    #[serde(default)]
    pub highway: Option<String>,
}

/// The ways of one layer from `POST /api/map`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayerDataDto {
    pub layer: Layer,
    pub ways: Vec<WayDto>,
}

/// Response body of `POST /api/map`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MapResponse {
    pub layers: Vec<LayerDataDto>,
}

/// Error body of the API for 400/429/502.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub error: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn given_geocode_json_when_deserializing_then_fields_match_contract() {
        let json = r#"[{"display_name":"Berlin, Deutschland","lat":52.52,"lon":13.405,"bbox":{"south":52.4,"west":13.1,"north":52.6,"east":13.7}}]"#;

        let results: Vec<GeocodeResult> = serde_json::from_str(json).expect("valid json");

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].display_name, "Berlin, Deutschland");
        assert_eq!(results[0].bbox.south, 52.4);
        assert_eq!(results[0].bbox.east, 13.7);
    }

    #[test]
    fn given_map_request_when_serializing_then_layers_are_lowercase_slugs() {
        let request = MapRequest {
            bbox: BboxDto {
                south: 52.4,
                west: 13.1,
                north: 52.6,
                east: 13.7,
            },
            layers: vec![Layer::Roads, Layer::Water],
        };

        let json = serde_json::to_string(&request).expect("serializable");

        assert!(json.contains("\"layers\":[\"roads\",\"water\"]"));
        assert!(json.contains("\"south\":52.4"));
    }

    #[test]
    fn given_map_response_json_when_deserializing_then_ways_with_geometry_parse() {
        let json = r#"{"layers":[{"layer":"roads","ways":[{"id":42,"geometry":[{"lat":52.5,"lon":13.4},{"lat":52.51,"lon":13.41}]}]}]}"#;

        let response: MapResponse = serde_json::from_str(json).expect("valid json");

        assert_eq!(response.layers.len(), 1);
        assert_eq!(response.layers[0].layer, Layer::Roads);
        assert_eq!(response.layers[0].ways[0].id, 42);
        assert_eq!(response.layers[0].ways[0].geometry.len(), 2);
        assert_eq!(response.layers[0].ways[0].geometry[0].lat, 52.5);
        // Without a highway field the tag defaults to None.
        assert_eq!(response.layers[0].ways[0].highway, None);
    }

    #[test]
    fn given_map_response_json_with_highway_when_deserializing_then_tag_is_read() {
        let json = r#"{"layers":[{"layer":"roads","ways":[{"id":42,"highway":"primary","geometry":[{"lat":52.5,"lon":13.4},{"lat":52.51,"lon":13.41}]},{"id":43,"highway":null,"geometry":[{"lat":52.5,"lon":13.4},{"lat":52.51,"lon":13.41}]}]}]}"#;

        let response: MapResponse = serde_json::from_str(json).expect("valid json");

        assert_eq!(
            response.layers[0].ways[0].highway.as_deref(),
            Some("primary")
        );
        assert_eq!(response.layers[0].ways[1].highway, None);
    }

    #[test]
    fn given_error_body_json_when_deserializing_then_message_is_read() {
        let body: ErrorBody =
            serde_json::from_str(r#"{"error":"Zu viele Anfragen"}"#).expect("valid json");

        assert_eq!(body.error, "Zu viele Anfragen");
    }
}
