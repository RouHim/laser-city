//! Router: verdrahtet die HTTP-Endpoints gemäß API-Vertrag v1.

use crate::handlers::{AppState, geocode_handler, map_handler};
use axum::Router;
use axum::routing::{get, post};
use std::sync::Arc;

/// Baut den Router mit allen API-Routen.
pub fn build_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/api/geocode", get(geocode_handler))
        .route("/api/map", post(map_handler))
        .with_state(state)
}

/// Baut die komplette App: API-Routen + eingebettetes Frontend.
pub fn build_app(state: Arc<AppState>) -> Router {
    build_router(state)
        .route("/", get(crate::static_files::serve_root))
        .route(
            "/assets/{*path}",
            get(crate::static_files::serve_asset_path),
        )
        // trunk erzeugt standardmäßig Root-relative Asset-URLs → Fallback bedient sie.
        .fallback(crate::static_files::serve_spa)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::TtlCache;
    use crate::handlers::AppState;
    use crate::rate_limit::RateLimiter;
    use crate::upstream::{Upstream, UpstreamError, WayData};
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use laser_city_shared::bbox::LatLonBbox;
    use laser_city_shared::geocoding::Place;
    use laser_city_shared::layer::Layer;
    use laser_city_shared::osm_model::LatLon;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use tower::ServiceExt;

    struct MockUpstream {
        geocode_calls: Mutex<usize>,
        map_calls: Mutex<usize>,
        fail: bool,
    }

    impl MockUpstream {
        fn new() -> Self {
            Self {
                geocode_calls: Mutex::new(0),
                map_calls: Mutex::new(0),
                fail: false,
            }
        }

        fn failing() -> Self {
            Self {
                geocode_calls: Mutex::new(0),
                map_calls: Mutex::new(0),
                fail: true,
            }
        }
    }

    impl Upstream for MockUpstream {
        fn geocode(&self, _query: &str) -> Result<Vec<Place>, UpstreamError> {
            *self.geocode_calls.lock().unwrap() += 1;
            if self.fail {
                return Err(UpstreamError(
                    "Ortssuche im Test nicht erreichbar".to_string(),
                ));
            }
            Ok(vec![Place {
                display_name: "Berlin, Deutschland".to_string(),
                lat: 52.52,
                lon: 13.405,
                bbox: LatLonBbox::new(52.3, 13.0, 52.7, 13.8).unwrap(),
            }])
        }

        fn fetch_layer(
            &self,
            _bbox: &LatLonBbox,
            _layer: Layer,
        ) -> Result<Vec<WayData>, UpstreamError> {
            *self.map_calls.lock().unwrap() += 1;
            if self.fail {
                return Err(UpstreamError(
                    "Kartendaten im Test nicht erreichbar".to_string(),
                ));
            }
            Ok(vec![WayData {
                id: 4_773_465,
                geometry: vec![
                    LatLon {
                        lat: 52.520_155_1,
                        lon: 13.404_817_3,
                    },
                    LatLon {
                        lat: 52.521_0,
                        lon: 13.405_0,
                    },
                ],
            }])
        }
    }

    fn test_state(mock: Arc<MockUpstream>) -> Arc<AppState> {
        Arc::new(AppState {
            upstream: mock,
            cache: Arc::new(TtlCache::new(Duration::from_secs(60))),
            geocode_limiter: Arc::new(RateLimiter::new(Duration::from_secs(1))),
            map_limiter: Arc::new(RateLimiter::new(Duration::from_millis(500))),
        })
    }

    async fn body_string(response: axum::response::Response) -> String {
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    fn get_request(uri: &str) -> Request<Body> {
        Request::builder().uri(uri).body(Body::empty()).unwrap()
    }

    fn post_map_request(body: &str) -> Request<Body> {
        Request::builder()
            .method("POST")
            .uri("/api/map")
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    const VALID_MAP_BODY: &str = r#"{
        "bbox": { "south": 52.52, "west": 13.404, "north": 52.521, "east": 13.405 },
        "layers": ["roads"]
    }"#;

    #[tokio::test]
    async fn given_query_when_geocoding_then_returns_places() {
        let mock = Arc::new(MockUpstream::new());
        let app = build_router(test_state(mock.clone()));

        let response = app
            .oneshot(get_request("/api/geocode?q=Berlin"))
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let json: serde_json::Value = serde_json::from_str(&body_string(response).await).unwrap();
        assert_eq!(json[0]["display_name"], "Berlin, Deutschland");
        assert!((json[0]["lat"].as_f64().unwrap() - 52.52).abs() < 1e-9);
        assert_eq!(*mock.geocode_calls.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn given_same_query_twice_when_geocoding_then_second_serves_from_cache() {
        let mock = Arc::new(MockUpstream::new());
        let app = build_router(test_state(mock.clone()));

        let first = app
            .clone()
            .oneshot(get_request("/api/geocode?q=Berlin"))
            .await
            .unwrap();
        let second = app
            .oneshot(get_request("/api/geocode?q=Berlin"))
            .await
            .unwrap();

        assert_eq!(first.status(), StatusCode::OK);
        assert_eq!(second.status(), StatusCode::OK);
        assert_eq!(*mock.geocode_calls.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn given_two_different_queries_in_interval_when_geocoding_then_second_is_rate_limited() {
        let mock = Arc::new(MockUpstream::new());
        let app = build_router(test_state(mock.clone()));

        let first = app
            .clone()
            .oneshot(get_request("/api/geocode?q=Berlin"))
            .await
            .unwrap();
        let second = app
            .oneshot(get_request("/api/geocode?q=Hamburg"))
            .await
            .unwrap();

        assert_eq!(first.status(), StatusCode::OK);
        assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);
        let json: serde_json::Value = serde_json::from_str(&body_string(second).await).unwrap();
        assert_eq!(
            json["error"].as_str().unwrap(),
            "Zu viele Anfragen: Die Ortssuche erlaubt maximal 1 Anfrage pro Sekunde. Bitte einen Moment warten und erneut versuchen."
        );
        assert_eq!(*mock.geocode_calls.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn given_missing_query_when_geocoding_then_returns_bad_request() {
        let app = build_router(test_state(Arc::new(MockUpstream::new())));

        let response = app.oneshot(get_request("/api/geocode")).await.unwrap();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let json: serde_json::Value = serde_json::from_str(&body_string(response).await).unwrap();
        assert_eq!(
            json["error"].as_str().unwrap(),
            "Fehlender Query-Parameter 'q': bitte einen Suchbegriff angeben (z. B. ?q=Berlin)."
        );
    }

    #[tokio::test]
    async fn given_failing_upstream_when_geocoding_then_returns_bad_gateway() {
        let app = build_router(test_state(Arc::new(MockUpstream::failing())));

        let response = app
            .oneshot(get_request("/api/geocode?q=Berlin"))
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
        let json: serde_json::Value = serde_json::from_str(&body_string(response).await).unwrap();
        assert_eq!(
            json["error"].as_str().unwrap(),
            "Fehler beim Kartendienst: Ortssuche im Test nicht erreichbar"
        );
    }

    #[tokio::test]
    async fn given_valid_body_when_fetching_map_then_returns_layer_ways() {
        let mock = Arc::new(MockUpstream::new());
        let app = build_router(test_state(mock.clone()));

        let response = app.oneshot(post_map_request(VALID_MAP_BODY)).await.unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let json: serde_json::Value = serde_json::from_str(&body_string(response).await).unwrap();
        assert_eq!(json["layers"][0]["layer"], "roads");
        assert_eq!(json["layers"][0]["ways"][0]["id"], 4_773_465);
        assert_eq!(
            json["layers"][0]["ways"][0]["geometry"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(*mock.map_calls.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn given_same_map_request_twice_when_fetching_map_then_second_serves_from_cache() {
        let mock = Arc::new(MockUpstream::new());
        let app = build_router(test_state(mock.clone()));

        let first = app
            .clone()
            .oneshot(post_map_request(VALID_MAP_BODY))
            .await
            .unwrap();
        let second = app.oneshot(post_map_request(VALID_MAP_BODY)).await.unwrap();

        assert_eq!(first.status(), StatusCode::OK);
        assert_eq!(second.status(), StatusCode::OK);
        assert_eq!(*mock.map_calls.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn given_two_different_map_requests_in_interval_when_fetching_map_then_second_is_rate_limited()
     {
        let mock = Arc::new(MockUpstream::new());
        let app = build_router(test_state(mock.clone()));
        let other_body = r#"{
            "bbox": { "south": 52.53, "west": 13.404, "north": 52.531, "east": 13.405 },
            "layers": ["roads"]
        }"#;

        let first = app
            .clone()
            .oneshot(post_map_request(VALID_MAP_BODY))
            .await
            .unwrap();
        let second = app.oneshot(post_map_request(other_body)).await.unwrap();

        assert_eq!(first.status(), StatusCode::OK);
        assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);
        let json: serde_json::Value = serde_json::from_str(&body_string(second).await).unwrap();
        assert_eq!(
            json["error"].as_str().unwrap(),
            "Zu viele Kartenanfragen: bitte einen Moment warten und erneut versuchen."
        );
        assert_eq!(*mock.map_calls.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn given_inverted_bbox_when_fetching_map_then_returns_bad_request() {
        let app = build_router(test_state(Arc::new(MockUpstream::new())));
        let body = r#"{
            "bbox": { "south": 53.0, "west": 13.404, "north": 52.0, "east": 13.405 },
            "layers": ["roads"]
        }"#;

        let response = app.oneshot(post_map_request(body)).await.unwrap();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let json: serde_json::Value = serde_json::from_str(&body_string(response).await).unwrap();
        assert_eq!(
            json["error"].as_str().unwrap(),
            "Der Kartenausschnitt ist ungültig (Süden muss unter Norden und Westen links von Osten liegen). Bitte den Ausschnitt anpassen."
        );
    }

    #[tokio::test]
    async fn given_latitude_out_of_range_when_fetching_map_then_returns_bad_request_with_german_hint()
     {
        let mock = Arc::new(MockUpstream::new());
        let app = build_router(test_state(mock.clone()));
        let body = r#"{
            "bbox": { "south": 89.0, "west": 13.404, "north": 89.5, "east": 13.405 },
            "layers": ["roads"]
        }"#;

        let response = app.oneshot(post_map_request(body)).await.unwrap();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let json: serde_json::Value = serde_json::from_str(&body_string(response).await).unwrap();
        assert_eq!(
            json["error"].as_str().unwrap(),
            "Breitengrad 89 liegt außerhalb des Web-Mercator-Bereichs (±85,0511°). Bitte einen anderen Ausschnitt wählen."
        );
        // Upstream darf bei Validierungsfehler nicht kontaktiert werden:
        assert_eq!(*mock.map_calls.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn given_no_layers_when_fetching_map_then_returns_bad_request() {
        let app = build_router(test_state(Arc::new(MockUpstream::new())));
        let body = r#"{
            "bbox": { "south": 52.52, "west": 13.404, "north": 52.521, "east": 13.405 },
            "layers": []
        }"#;

        let response = app.oneshot(post_map_request(body)).await.unwrap();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let json: serde_json::Value = serde_json::from_str(&body_string(response).await).unwrap();
        assert_eq!(
            json["error"].as_str().unwrap(),
            "Keine Layer ausgewählt: bitte mindestens einen Layer aktivieren."
        );
    }

    #[tokio::test]
    async fn given_malformed_json_when_fetching_map_then_returns_bad_request_with_error_body() {
        let app = build_router(test_state(Arc::new(MockUpstream::new())));

        let response = app.oneshot(post_map_request("not json")).await.unwrap();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let json: serde_json::Value = serde_json::from_str(&body_string(response).await).unwrap();
        assert_eq!(
            json["error"].as_str().unwrap(),
            "Ungültige Anfrage: bitte einen gültigen JSON-Body mit Content-Type application/json senden."
        );
    }

    #[tokio::test]
    async fn given_oversized_bbox_when_fetching_map_then_returns_bad_request_with_hint() {
        let mock = Arc::new(MockUpstream::new());
        let app = build_router(test_state(mock.clone()));
        // Berlin-Stadt-BBox: ~44 km × ~54 km → über dem 5-km-Limit.
        let body = r#"{
            "bbox": { "south": 52.3, "west": 13.0, "north": 52.7, "east": 13.8 },
            "layers": ["roads"]
        }"#;

        let response = app.oneshot(post_map_request(body)).await.unwrap();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let json: serde_json::Value = serde_json::from_str(&body_string(response).await).unwrap();
        let message = json["error"].as_str().unwrap();
        assert!(message.contains("zu groß"));
        assert!(message.contains("5 km × 5 km"));
        assert!(message.contains("kleineren Ausschnitt"));
        // Upstream darf bei Validierungsfehler nicht kontaktiert werden:
        assert_eq!(*mock.map_calls.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn given_failing_upstream_when_fetching_map_then_returns_bad_gateway() {
        let app = build_router(test_state(Arc::new(MockUpstream::failing())));

        let response = app.oneshot(post_map_request(VALID_MAP_BODY)).await.unwrap();

        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
        let json: serde_json::Value = serde_json::from_str(&body_string(response).await).unwrap();
        assert_eq!(
            json["error"].as_str().unwrap(),
            "Fehler beim Kartendienst: Kartendaten im Test nicht erreichbar"
        );
    }
}
