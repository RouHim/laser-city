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
use laser_city_shared::error::GeoError;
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

/// POST /api/map → Ways je Layer oder Fehler-Body.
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
            return error_response(StatusCode::BAD_REQUEST, &bbox_error_message(&error));
        }
    };
    if request.layers.is_empty() {
        return error_response(
            StatusCode::BAD_REQUEST,
            "Keine Layer ausgewählt: bitte mindestens einen Layer aktivieren.",
        );
    }

    let extent = bbox.to_extent();
    if extent.width_m() > MAX_EXTENT_M || extent.height_m() > MAX_EXTENT_M {
        return error_response(
            StatusCode::BAD_REQUEST,
            &format!(
                "Der Kartenausschnitt ist zu groß ({:.1} km × {:.1} km): maximal sind 5 km × 5 km erlaubt. Bitte einen kleineren Ausschnitt wählen.",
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
            "Zu viele Kartenanfragen: bitte einen Moment warten und erneut versuchen.",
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
                    &format!(
                        "Interner Fehler: Die Bearbeitung wurde abgebrochen ({error}). Bitte erneut versuchen."
                    ),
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
            &format!(
                "Interner Fehler: Die Antwort konnte nicht erstellt werden ({error}). Bitte erneut versuchen."
            ),
        ),
    }
}

/// Maps a bbox validation error to an actionable German message.
/// Wording is aligned with the frontend so the UI sounds consistent.
fn bbox_error_message(error: &GeoError) -> String {
    match error {
        GeoError::LatitudeOutOfRange(lat) => format!(
            "Breitengrad {lat} liegt außerhalb des Web-Mercator-Bereichs (±85,0511°). Bitte einen anderen Ausschnitt wählen."
        ),
        GeoError::InvalidBoundingBox => concat!(
            "Der Kartenausschnitt ist ungültig (Süden muss unter Norden und Westen links von ",
            "Osten liegen). Bitte den Ausschnitt anpassen."
        )
        .to_string(),
        _ => "Der Kartenausschnitt ist ungültig. Bitte den Ausschnitt anpassen.".to_string(),
    }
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
