//! Router: wires the HTTP endpoints per API contract v1.

use crate::handlers::{AppState, geocode_handler, map_handler};
use axum::Router;
use axum::routing::{get, post};
use std::sync::Arc;

/// Builds the router with all API routes.
pub fn build_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/api/geocode", get(geocode_handler))
        .route("/api/map", post(map_handler))
        .with_state(state)
}

/// Builds the complete app: API routes + embedded frontend.
pub fn build_app(state: Arc<AppState>) -> Router {
    build_router(state)
        .route("/", get(crate::static_files::serve_root))
        .route(
            "/assets/{*path}",
            get(crate::static_files::serve_asset_path),
        )
        // trunk generates root-relative asset URLs by default → the fallback serves them.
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
                highway: Some("tertiary".to_string()),
            }])
        }
    }

    struct BlockingUpstream {
        map_calls: Mutex<usize>,
        started: tokio::sync::Notify,
        released: Mutex<bool>,
        release_signal: std::sync::Condvar,
    }

    impl BlockingUpstream {
        fn new() -> Self {
            Self {
                map_calls: Mutex::new(0),
                started: tokio::sync::Notify::new(),
                released: Mutex::new(false),
                release_signal: std::sync::Condvar::new(),
            }
        }

        fn release(&self) {
            *self.released.lock().unwrap() = true;
            self.release_signal.notify_all();
        }
    }

    impl Upstream for BlockingUpstream {
        fn geocode(&self, _query: &str) -> Result<Vec<Place>, UpstreamError> {
            Err(UpstreamError("not used in this test".to_string()))
        }

        fn fetch_layer(
            &self,
            _bbox: &LatLonBbox,
            _layer: Layer,
        ) -> Result<Vec<WayData>, UpstreamError> {
            let call = {
                let mut calls = self.map_calls.lock().unwrap();
                *calls += 1;
                *calls
            };
            if call == 1 {
                self.started.notify_one();
                let mut released = self.released.lock().unwrap();
                while !*released {
                    released = self.release_signal.wait(released).unwrap();
                }
            }
            Ok(Vec::new())
        }
    }

    fn test_state(mock: Arc<dyn Upstream>) -> Arc<AppState> {
        Arc::new(AppState {
            upstream: mock,
            cache: Arc::new(TtlCache::new(Duration::from_secs(60))),
            geocode_limiter: Arc::new(RateLimiter::new(Duration::from_secs(1))),
            map_limiter: Arc::new(RateLimiter::new(Duration::from_millis(500))),
            map_upstream_lock: Arc::new(tokio::sync::Mutex::new(())),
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
        assert_eq!(json["layers"][0]["ways"][0]["highway"], "tertiary");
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
    async fn given_cached_roads_when_adding_buildings_then_only_buildings_is_fetched() {
        let mock = Arc::new(MockUpstream::new());
        let app = build_router(test_state(mock.clone()));
        let combined_body = r#"{
            "bbox": { "south": 52.52, "west": 13.404, "north": 52.521, "east": 13.405 },
            "layers": ["roads", "buildings"]
        }"#;

        let first = app
            .clone()
            .oneshot(post_map_request(VALID_MAP_BODY))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(510)).await;
        let second = app.oneshot(post_map_request(combined_body)).await.unwrap();

        assert_eq!(first.status(), StatusCode::OK);
        assert_eq!(second.status(), StatusCode::OK);
        let json: serde_json::Value = serde_json::from_str(&body_string(second).await).unwrap();
        assert_eq!(json["layers"].as_array().unwrap().len(), 2);
        assert_eq!(*mock.map_calls.lock().unwrap(), 2);
    }

    #[tokio::test]
    async fn given_overlapping_identical_requests_when_first_finishes_then_second_serves_from_cache()
     {
        let mock = Arc::new(BlockingUpstream::new());
        let app = build_router(test_state(mock.clone()));
        let first_app = app.clone();
        let first = tokio::spawn(async move {
            first_app
                .oneshot(post_map_request(VALID_MAP_BODY))
                .await
                .unwrap()
        });
        mock.started.notified().await;

        let second_app = app.clone();
        let second = tokio::spawn(async move {
            second_app
                .oneshot(post_map_request(VALID_MAP_BODY))
                .await
                .unwrap()
        });
        tokio::time::sleep(Duration::from_millis(100)).await;
        let second_finished_early = second.is_finished();
        mock.release();

        let (first, second) = tokio::join!(first, second);
        assert!(!second_finished_early, "the second request should wait");
        assert_eq!(first.unwrap().status(), StatusCode::OK);
        assert_eq!(second.unwrap().status(), StatusCode::OK);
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
        // The upstream must not be contacted on validation errors:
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
        // Berlin city bbox: ~44 km × ~54 km → above the 5 km limit.
        let body = r#"{
            "bbox": { "south": 52.3, "west": 13.0, "north": 52.7, "east": 13.8 },
            "layers": ["roads"]
        }"#;

        let response = app.oneshot(post_map_request(body)).await.unwrap();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let json: serde_json::Value = serde_json::from_str(&body_string(response).await).unwrap();
        let message = json["error"].as_str().unwrap();
        assert!(message.contains("zu groß"));
        // The reported size is in ground meters (54.2 km × 44.5 km), not
        // inflated Web Mercator meters (~89 km × ~73 km at 52.5° N).
        assert!(
            message.contains("54.2 km × 44.5 km"),
            "message reports ground meters: {message}"
        );
        assert!(message.contains("5 km × 5 km"));
        assert!(message.contains("kleineren Ausschnitt"));
        // The upstream must not be contacted on validation errors:
        assert_eq!(*mock.map_calls.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn given_max_span_bbox_when_fetching_map_then_is_accepted() {
        let mock = Arc::new(MockUpstream::new());
        let app = build_router(test_state(mock.clone()));
        // A true 5 km × 5 km excerpt at 51° N, built exactly like the
        // frontend does (ground meters via LatLonBbox::around_center).
        // Web Mercator stretches it to ~7.9 km projected, which must not
        // trip the 5 km ground-meter limit.
        let bbox = LatLonBbox::around_center(51.0, 13.0, 5000.0).expect("valid span");
        let body = format!(
            r#"{{"bbox": {{"south": {}, "west": {}, "north": {}, "east": {}}}, "layers": ["roads"]}}"#,
            bbox.south, bbox.west, bbox.north, bbox.east
        );

        let response = app.oneshot(post_map_request(&body)).await.unwrap();
        let status = response.status();
        let response_body = body_string(response).await;

        assert_eq!(
            status,
            StatusCode::OK,
            "unexpected response: {response_body}"
        );
        assert_eq!(*mock.map_calls.lock().unwrap(), 1);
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
