//! HTTP client for the backend API (gloo-net, wasm32 only).
//!
//! Deliberately slim: gloo-net instead of raw `web-sys/fetch`, because the
//! request builder API with Serde JSON needs much less boilerplate
//! (no `JsFuture`/promise handling) and fits the Leptos wasm ecosystem.

use gloo_net::http::{Request, Response};
use laser_city_shared::layer::Layer;
use serde::de::DeserializeOwned;
use web_sys::AbortSignal;

use crate::dto::{BboxDto, ErrorBody, GeocodeResult, MapRequest, MapResponse};

/// `GET /api/geocode?q=…` — place search via the backend proxy.
pub async fn geocode(query: &str) -> Result<Vec<GeocodeResult>, String> {
    let response = Request::get("/api/geocode")
        .query([("q", query)])
        .send()
        .await
        .map_err(|error| {
            leptos::logging::error!("geocode request failed: {error}");
            "Ortssuche nicht erreichbar. Läuft der Server?".to_string()
        })?;
    decode(response).await
}

/// `POST /api/map` — map data for bounding box and layers.
pub async fn fetch_map(
    bbox: BboxDto,
    layers: Vec<Layer>,
    abort_signal: Option<&AbortSignal>,
) -> Result<MapResponse, String> {
    let body = MapRequest { bbox, layers };
    let request = Request::post("/api/map")
        .abort_signal(abort_signal)
        .json(&body)
        .map_err(|error| {
            leptos::logging::error!("map request build failed: {error}");
            "Anfrage konnte nicht erstellt werden. Bitte erneut versuchen.".to_string()
        })?;
    let response = request.send().await.map_err(|error| {
        leptos::logging::error!("map request failed: {error}");
        "Kartendaten nicht erreichbar. Läuft der Server?".to_string()
    })?;
    decode(response).await
}

/// Decodes a response: the target type on success, the server's
/// `{"error": …}` message on failure (with the HTTP status as context).
async fn decode<T: DeserializeOwned>(response: Response) -> Result<T, String> {
    let status = response.status();
    if response.ok() {
        return response.json::<T>().await.map_err(|error| {
            leptos::logging::error!("response decode failed: {error}");
            "Antwort des Servers konnte nicht gelesen werden. Bitte erneut versuchen.".to_string()
        });
    }
    let detail = response
        .json::<ErrorBody>()
        .await
        .map(|body| body.error)
        .ok();
    Err(match detail {
        Some(message) => format!("{message} (HTTP {status})"),
        None => format!("Anfrage fehlgeschlagen (HTTP {status}). Bitte erneut versuchen."),
    })
}
