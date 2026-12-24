//! API-DTOs gemäß API-Vertrag v1 (siehe Projektnotizen api-contract.md).

use laser_city_shared::bbox::LatLonBbox;
use laser_city_shared::layer::Layer;
use laser_city_shared::osm_model::LatLon;
use serde::{Deserialize, Serialize};

/// Request-Body für POST /api/map.
/// Hinweis: Die bbox wird bei der Deserialisierung nicht validiert —
/// der Handler validiert sie erneut ueber LatLonBbox::new.
#[derive(Debug, Deserialize)]
pub struct MapRequest {
    pub bbox: LatLonBbox,
    pub layers: Vec<Layer>,
}

/// Response-Body für POST /api/map.
#[derive(Debug, Serialize)]
pub struct MapResponse {
    pub layers: Vec<LayerWays>,
}

#[derive(Debug, Serialize)]
pub struct LayerWays {
    pub layer: Layer,
    pub ways: Vec<WayDto>,
}

#[derive(Debug, Serialize)]
pub struct WayDto {
    pub id: u64,
    pub geometry: Vec<LatLon>,
}

/// Fehler-Body gemäß Vertrag: {"error": "..."}.
#[derive(Debug, Serialize)]
pub struct ErrorBody {
    pub error: String,
}
