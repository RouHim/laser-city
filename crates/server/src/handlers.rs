//! HTTP-Handler gemäß API-Vertrag v1.
//!
//! Reihenfolge pro Request: Validierung → Cache → Rate-Limit → Upstream.
//! Cache-Treffer verbrauchen kein Upstream-Kontingent.

use crate::api::{ErrorBody, LayerWays, MapRequest, MapResponse, WayDto};
use crate::cache::TtlCache;
use crate::rate_limit::RateLimiter;
use crate::upstream::Upstream;
use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use laser_city_shared::bbox::LatLonBbox;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

/// Maximale Kantenlänge eines Karten-Ausschnitts in projizierten Metern (5 km).
const MAX_EXTENT_M: f64 = 5000.0;

/// Geteilter Anwendungszustand (Upstream als Trait → in Tests mockbar).
pub struct AppState {
    pub upstream: Arc<dyn Upstream>,
    pub cache: Arc<TtlCache>,
    pub geocode_limiter: Arc<RateLimiter>,
    pub map_limiter: Arc<RateLimiter>,
}

/// GET /api/geocode?q=… → normalisierte Orte oder Fehler-Body.
pub async fn geocode_handler(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let query = params
        .get("q")
        .map(String::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if query.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "missing query parameter 'q'");
    }

    let now = Instant::now();
    let cache_key = format!("geocode:{query}");
    if let Some(cached) = state.cache.get(&cache_key, now) {
        return json_response(StatusCode::OK, cached);
    }
    if !state.geocode_limiter.check_and_record(now) {
        return error_response(
            StatusCode::TOO_MANY_REQUESTS,
            "rate limit: max 1 geocoding request per second",
        );
    }

    let upstream = state.upstream.clone();
    let query_for_upstream = query.clone();
    let result = tokio::task::spawn_blocking(move || upstream.geocode(&query_for_upstream)).await;
    match result {
        Ok(Ok(places)) => match serde_json::to_string(&places) {
            Ok(body) => {
                state.cache.insert(cache_key, body.clone(), Instant::now());
                json_response(StatusCode::OK, body)
            }
            Err(error) => error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("serialization failed: {error}"),
            ),
        },
        Ok(Err(error)) => error_response(StatusCode::BAD_GATEWAY, &error.to_string()),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("task failed: {error}"),
        ),
    }
}

/// POST /api/map → Ways je Layer oder Fehler-Body.
pub async fn map_handler(
    State(state): State<Arc<AppState>>,
    payload: Result<Json<MapRequest>, JsonRejection>,
) -> Response {
    let Json(request) = match payload {
        Ok(json) => json,
        Err(rejection) => {
            return error_response(StatusCode::BAD_REQUEST, &rejection.body_text());
        }
    };

    let bbox = match LatLonBbox::new(
        request.bbox.south,
        request.bbox.west,
        request.bbox.north,
        request.bbox.east,
    ) {
        Ok(bbox) => bbox,
        Err(error) => return error_response(StatusCode::BAD_REQUEST, &error.to_string()),
    };
    if request.layers.is_empty() {
        return error_response(
            StatusCode::BAD_REQUEST,
            "no layers selected: choose at least one layer",
        );
    }

    let extent = bbox.to_extent();
    if extent.width_m() > MAX_EXTENT_M || extent.height_m() > MAX_EXTENT_M {
        return error_response(
            StatusCode::BAD_REQUEST,
            &format!(
                "map extent too large ({:.1} km × {:.1} km): maximum is 5 km × 5 km — please choose a smaller area",
                extent.width_m() / 1000.0,
                extent.height_m() / 1000.0
            ),
        );
    }

    let now = Instant::now();
    let mut layer_slugs: Vec<&str> = request.layers.iter().map(|layer| layer.id_slug()).collect();
    layer_slugs.sort_unstable();
    let cache_key = format!("map:{}:{}", layer_slugs.join(","), bbox.overpass_literal());
    if let Some(cached) = state.cache.get(&cache_key, now) {
        return json_response(StatusCode::OK, cached);
    }
    if !state.map_limiter.check_and_record(now) {
        return error_response(
            StatusCode::TOO_MANY_REQUESTS,
            "rate limit: map requests too frequent",
        );
    }

    let mut layers = Vec::new();
    for layer in &request.layers {
        let upstream = state.upstream.clone();
        let layer_copy = *layer;
        let result =
            tokio::task::spawn_blocking(move || upstream.fetch_layer(&bbox, layer_copy)).await;
        match result {
            Ok(Ok(ways)) => layers.push(LayerWays {
                layer: *layer,
                ways: ways
                    .into_iter()
                    .map(|way| WayDto {
                        id: way.id,
                        geometry: way.geometry,
                    })
                    .collect(),
            }),
            Ok(Err(error)) => return error_response(StatusCode::BAD_GATEWAY, &error.to_string()),
            Err(error) => {
                return error_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &format!("task failed: {error}"),
                );
            }
        }
    }

    match serde_json::to_string(&MapResponse { layers }) {
        Ok(body) => {
            state.cache.insert(cache_key, body.clone(), Instant::now());
            json_response(StatusCode::OK, body)
        }
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("serialization failed: {error}"),
        ),
    }
}

fn json_response(status: StatusCode, body: String) -> Response {
    (status, [(header::CONTENT_TYPE, "application/json")], body).into_response()
}

fn error_response(status: StatusCode, message: &str) -> Response {
    let body = serde_json::to_string(&ErrorBody {
        error: message.to_string(),
    })
    .unwrap_or_else(|_| r#"{"error":"serialization failed"}"#.to_string());
    json_response(status, body)
}
