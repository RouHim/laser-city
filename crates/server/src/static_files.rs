//! Auslieferung des eingebetteten Frontends (rust-embed).
//! Im Debug-Build liest rust-embed live von der Platte, im Release-Build
//! ist alles im Binary embedded (dann nach Frontend-Änderungen neu bauen).

use axum::extract::Path;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "../frontend/dist/"]
struct FrontendAssets;

/// GET / → index.html
pub async fn serve_root() -> Response {
    serve_asset("index.html")
}

/// GET /assets/{*path} → statische Datei aus dem Frontend-Bundle.
pub async fn serve_asset_path(Path(path): Path<String>) -> Response {
    serve_asset(&path)
}

/// Fallback für Root-relative Asset-Pfade (trunk-Default) und SPA-Routen.
/// Nutzt die URI direkt, da Fallback-Routen keine Pfad-Parameter haben.
pub async fn serve_spa(uri: axum::http::Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.is_empty() {
        return serve_asset("index.html");
    }
    serve_asset(path)
}

fn serve_asset(path: &str) -> Response {
    match FrontendAssets::get(path) {
        Some(content) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, mime_for(path))],
            content.data.into_owned(),
        )
            .into_response(),
        None => (StatusCode::NOT_FOUND, "Datei nicht gefunden").into_response(),
    }
}

fn mime_for(path: &str) -> &'static str {
    match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("png") => "image/png",
        Some("svg") => "image/svg+xml",
        Some("ico") => "image/x-icon",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::body::Body;
    use axum::http::Request;
    use axum::routing::get;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn test_app() -> Router {
        Router::new()
            .route("/", get(serve_root))
            .route("/assets/{*path}", get(serve_asset_path))
    }

    #[tokio::test]
    async fn given_dist_present_when_requesting_root_then_serves_html() {
        let response = test_app()
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "text/html; charset=utf-8"
        );
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(body.contains("<html"));
    }

    #[tokio::test]
    async fn given_unknown_asset_when_requesting_then_returns_404() {
        let response = test_app()
            .oneshot(
                Request::builder()
                    .uri("/assets/gibt-es-nicht.js")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(body.contains("Datei nicht gefunden"));
    }

    fn spa_app() -> Router {
        Router::new().fallback(serve_spa)
    }

    #[tokio::test]
    async fn given_root_relative_asset_path_when_requesting_spa_then_serves_file() {
        let response = spa_app()
            .oneshot(
                Request::builder()
                    .uri("/index.html")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "text/html; charset=utf-8"
        );
    }

    #[tokio::test]
    async fn given_unknown_root_path_when_requesting_spa_then_returns_404() {
        let response = spa_app()
            .oneshot(
                Request::builder()
                    .uri("/gibt-es-nicht.js")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(body.contains("Datei nicht gefunden"));
    }
}
