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
}

/// Error body per contract: {"error": "..."}.
#[derive(Debug, Serialize)]
pub struct ErrorBody {
    pub error: String,
}
