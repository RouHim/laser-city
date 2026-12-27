//! HTTP handlers per API contract v1.
//!
//! Order per request: validation → cache → map upstream lock → second cache
//! check → rate limit → upstream. Cache hits consume no upstream quota.

use crate::api::{ErrorBody, LayerWays, MapRequest, MapResponse, WayDto};
use crate::cache::TtlCache;
use crate::error_text::geo_error_message;
use crate::rate_limit::RateLimiter;
use crate::upstream::Upstream;
use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use laser_city_shared::bbox::LatLonBbox;
use laser_city_shared::layer::Layer;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

/// Maximum edge length of a map excerpt in ground meters (5 km).
const MAX_EXTENT_M: f64 = 5000.0;

/// Tolerance for the size limit: building a bbox from ground meters and
/// measuring it back through degrees introduces float noise (~1e-9 m), so
/// an exact 5 km excerpt must not tip over the limit.
const SIZE_LIMIT_EPSILON_M: f64 = 1e-6;

/// Shared application state (upstream as a trait → mockable in tests).
pub struct AppState {
    pub upstream: Arc<dyn Upstream>,
    pub cache: Arc<TtlCache>,
    pub geocode_limiter: Arc<RateLimiter>,
    pub map_limiter: Arc<RateLimiter>,
    pub map_upstream_lock: Arc<tokio::sync::Mutex<()>>,
}

/// GET /api/geocode?q=… → normalized places or error body.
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
        return error_response(
            StatusCode::BAD_REQUEST,
            "Fehlender Query-Parameter 'q': bitte einen Suchbegriff angeben (z. B. ?q=Berlin).",
        );
    }

    let now = Instant::now();
    let cache_key = format!("geocode:{query}");
    if let Some(cached) = state.cache.get(&cache_key, now) {
        return json_response(StatusCode::OK, cached);
    }
    if !state.geocode_limiter.check_and_record(now) {
        return error_response(
            StatusCode::TOO_MANY_REQUESTS,
            "Zu viele Anfragen: Die Ortssuche erlaubt maximal 1 Anfrage pro Sekunde. Bitte einen Moment warten und erneut versuchen.",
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
                &format!(
                    "Interner Fehler: Die Antwort konnte nicht erstellt werden ({error}). Bitte erneut versuchen."
                ),
            ),
        },
        Ok(Err(error)) => error_response(StatusCode::BAD_GATEWAY, &error.to_string()),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!(
                "Interner Fehler: Die Bearbeitung wurde abgebrochen ({error}). Bitte erneut versuchen."
            ),
        ),
    }
}

/// POST /api/map → ways per layer or error body.
pub async fn map_handler(
    State(state): State<Arc<AppState>>,
    payload: Result<Json<MapRequest>, JsonRejection>,
) -> Response {
    let Json(request) = match payload {
        Ok(json) => json,
        Err(_rejection) => {
            return error_response(
                StatusCode::BAD_REQUEST,
                "Ungültige Anfrage: bitte einen gültigen JSON-Body mit Content-Type application/json senden.",
            );
        }
    };

    let bbox = match LatLonBbox::new(
        request.bbox.south,
        request.bbox.west,
        request.bbox.north,
        request.bbox.east,
    ) {
        Ok(bbox) => bbox,
        Err(error) => {
            return error_response(StatusCode::BAD_REQUEST, &geo_error_message(&error));
        }
    };
    if request.layers.is_empty() {
        return error_response(
            StatusCode::BAD_REQUEST,
            "Keine Layer ausgewählt: bitte mindestens einen Layer aktivieren.",
        );
    }

    let (width_m, height_m) = bbox.ground_size_m();
    if width_m > MAX_EXTENT_M + SIZE_LIMIT_EPSILON_M
        || height_m > MAX_EXTENT_M + SIZE_LIMIT_EPSILON_M
    {
        return error_response(
            StatusCode::BAD_REQUEST,
            &format!(
                "Der Kartenausschnitt ist zu groß ({:.1} km × {:.1} km): maximal sind 5 km × 5 km erlaubt. Bitte einen kleineren Ausschnitt wählen.",
                width_m / 1000.0,
                height_m / 1000.0
            ),
        );
    }

    tracing::debug!(
        bbox = %bbox.overpass_literal(),
        layers = ?request.layers,
        "Map request"
    );
    let now = Instant::now();
    let mut cached_layers = HashMap::new();
    let mut needs_upstream = false;
    for layer in &request.layers {
        if let Some(layer_ways) = cached_layer(&state, &bbox, *layer, now) {
            cached_layers.insert(*layer, layer_ways);
        } else {
            needs_upstream = true;
        }
    }

    let map_guard = if needs_upstream {
        let guard = state.map_upstream_lock.lock().await;
        // Another request may have populated the cache while this request waited.
        for layer in &request.layers {
            if cached_layers.contains_key(layer) {
                continue;
            }
            if let Some(layer_ways) = cached_layer(&state, &bbox, *layer, Instant::now()) {
                cached_layers.insert(*layer, layer_ways);
            }
        }
        needs_upstream = request
            .layers
            .iter()
            .any(|layer| !cached_layers.contains_key(layer));
        if needs_upstream && !state.map_limiter.check_and_record(Instant::now()) {
            return error_response(
                StatusCode::TOO_MANY_REQUESTS,
                "Zu viele Kartenanfragen: bitte einen Moment warten und erneut versuchen.",
            );
        }
        Some(guard)
    } else {
        None
    };

    let mut layers = Vec::new();
    for layer in &request.layers {
        if let Some(cached) = cached_layers.remove(layer) {
            layers.push(cached);
            continue;
        }

        let cache_key = map_cache_key(&bbox, *layer);
        let upstream = state.upstream.clone();
        let layer_copy = *layer;
        let result =
            tokio::task::spawn_blocking(move || upstream.fetch_layer(&bbox, layer_copy)).await;
        match result {
            Ok(Ok(ways)) => {
                let layer_ways = LayerWays {
                    layer: *layer,
                    ways: ways
                        .into_iter()
                        .map(|way| WayDto {
                            id: way.id,
                            geometry: way.geometry,
                            highway: way.highway,
                        })
                        .collect(),
                };
                match serde_json::to_string(&layer_ways) {
                    Ok(body) => state.cache.insert(cache_key, body, Instant::now()),
                    Err(error) => {
                        return error_response(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            &format!(
                                "Interner Fehler: Die Antwort konnte nicht erstellt werden ({error}). Bitte erneut versuchen."
                            ),
                        );
                    }
                }
                layers.push(layer_ways);
            }
            Ok(Err(error)) => return error_response(StatusCode::BAD_GATEWAY, &error.to_string()),
            Err(error) => {
                return error_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &format!(
                        "Interner Fehler: Die Bearbeitung wurde abgebrochen ({error}). Bitte erneut versuchen."
                    ),
                );
            }
        }
    }

    drop(map_guard);
    match serde_json::to_string(&MapResponse { layers }) {
        Ok(body) => json_response(StatusCode::OK, body),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!(
                "Interner Fehler: Die Antwort konnte nicht erstellt werden ({error}). Bitte erneut versuchen."
            ),
        ),
    }
}

fn cached_layer(
    state: &AppState,
    bbox: &LatLonBbox,
    layer: Layer,
    now: Instant,
) -> Option<LayerWays> {
    let cache_key = map_cache_key(bbox, layer);
    let cached = state.cache.get(&cache_key, now)?;
    match serde_json::from_str::<LayerWays>(&cached) {
        Ok(layer_ways) => Some(layer_ways),
        Err(error) => {
            tracing::warn!(%error, "Ignoring invalid cached map layer");
            None
        }
    }
}

fn map_cache_key(bbox: &LatLonBbox, layer: Layer) -> String {
    format!("map:{}:{}", layer.id_slug(), bbox.overpass_literal())
}

fn json_response(status: StatusCode, body: String) -> Response {
    (status, [(header::CONTENT_TYPE, "application/json")], body).into_response()
}

fn error_response(status: StatusCode, message: &str) -> Response {
    let body = serde_json::to_string(&ErrorBody {
        error: message.to_string(),
    })
    .unwrap_or_else(|_| {
        r#"{"error":"Interner Fehler: Die Fehlermeldung konnte nicht erstellt werden."}"#
            .to_string()
    });
    json_response(status, body)
}
