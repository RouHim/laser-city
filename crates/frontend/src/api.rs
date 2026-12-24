//! HTTP-Client für die Backend-API (gloo-net, nur wasm32 lauffähig).
//!
//! Bewusst schlank: gloo-net statt rohem `web-sys/fetch`, weil die
//! Request-Builder-API mit Serde-JSON deutlich weniger Boilerplate braucht
//! (kein `JsFuture`-/Promise-Handling) und zum Leptos-Wasm-Ökosystem passt.

use gloo_net::http::{Request, Response};
use laser_city_shared::layer::Layer;
use serde::de::DeserializeOwned;

use crate::dto::{BboxDto, ErrorBody, GeocodeResult, MapRequest, MapResponse};

/// `GET /api/geocode?q=…` — Ortssuche über den Backend-Proxy.
pub async fn geocode(query: &str) -> Result<Vec<GeocodeResult>, String> {
    let response = Request::get("/api/geocode")
        .query([("q", query)])
        .send()
        .await
        .map_err(|error| format!("Ortssuche nicht erreichbar: {error}. Läuft der Server?"))?;
    decode(response).await
}

/// `POST /api/map` — Kartendaten für Bounding Box und Layer.
pub async fn fetch_map(bbox: BboxDto, layers: Vec<Layer>) -> Result<MapResponse, String> {
    let body = MapRequest { bbox, layers };
    let request = Request::post("/api/map")
        .json(&body)
        .map_err(|error| format!("Anfrage konnte nicht erstellt werden: {error}"))?;
    let response = request
        .send()
        .await
        .map_err(|error| format!("Kartendaten nicht erreichbar: {error}. Läuft der Server?"))?;
    decode(response).await
}

/// Dekodiert eine Antwort: bei Erfolg den Zieltyp, bei Fehler die
/// `{"error": …}`-Meldung des Servers (mit HTTP-Status als Kontext).
async fn decode<T: DeserializeOwned>(response: Response) -> Result<T, String> {
    let status = response.status();
    if response.ok() {
        return response
            .json::<T>()
            .await
            .map_err(|error| format!("Antwort des Servers konnte nicht gelesen werden: {error}"));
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
