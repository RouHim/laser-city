//! API DTOs per API contract v1 (see project notes api-contract.md).

use laser_city_shared::bbox::LatLonBbox;
use laser_city_shared::layer::Layer;
use laser_city_shared::osm_model::LatLon;
use serde::{Deserialize, Serialize};

/// Request body for POST /api/map.
/// Note: the bbox is not validated during deserialization —
/// the handler validates it again via LatLonBbox::new.
#[derive(Debug, Deserialize)]
pub struct MapRequest {
    pub bbox: LatLonBbox,
    pub layers: Vec<Layer>,
}

/// Response body for POST /api/map.
#[derive(Debug, Serialize)]
pub struct MapResponse {
    pub layers: Vec<LayerWays>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct LayerWays {
    pub layer: Layer,
    pub ways: Vec<WayDto>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WayDto {
    pub id: u64,
    pub geometry: Vec<LatLon>,
    /// Value of the OSM `highway` tag (road class) for per-class cut
    /// widths. Always serialized, `null` when the way has no such tag.
    pub highway: Option<String>,
}

/// Error body per contract: {"error": "..."}.
#[derive(Debug, Serialize)]
pub struct ErrorBody {
    pub error: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn given_way_dto_when_serializing_then_highway_is_always_present() {
        let with_class = WayDto {
            id: 1,
            geometry: vec![],
            highway: Some("tertiary".to_string()),
        };
        assert_eq!(
            serde_json::to_string(&with_class).expect("serializable"),
            r#"{"id":1,"geometry":[],"highway":"tertiary"}"#
        );

        let without_class = WayDto {
            id: 2,
            geometry: vec![],
            highway: None,
        };
        assert_eq!(
            serde_json::to_string(&without_class).expect("serializable"),
            r#"{"id":2,"geometry":[],"highway":null}"#
        );
    }
}
