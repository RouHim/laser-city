//! Upstream access to the OSM APIs (Nominatim, Overpass) via ureq (rustls).
//! Handlers depend on the Upstream trait (dependency inversion); tests mock it.

use laser_city_shared::bbox::LatLonBbox;
use laser_city_shared::geocoding::Place;
use laser_city_shared::layer::Layer;
use laser_city_shared::osm_model::LatLon;
use std::fmt;
use std::time::Duration;

/// Maximum upstream body limit (64 MiB) — beyond ureq's default of 10 MiB,
/// because large Overpass responses would otherwise be truncated while reading.
const MAX_UPSTREAM_BODY_BYTES: u64 = 64 * 1024 * 1024;
const MAX_ATTEMPTS_PER_MIRROR: usize = 3;
const RETRY_DELAYS: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(2)];

/// One way with inline geometry from the Overpass response.
#[derive(Debug, Clone)]
pub struct WayData {
    pub id: u64,
    pub geometry: Vec<LatLon>,
    /// Value of the OSM `highway` tag (road class), `None` when the way
    /// has no tags or no `highway` tag.
    pub highway: Option<String>,
}

/// Error while accessing the upstream (network, HTTP status, parsing).
#[derive(Debug)]
pub struct UpstreamError(pub String);

impl fmt::Display for UpstreamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Fehler beim Kartendienst: {}", self.0)
    }
}

impl std::error::Error for UpstreamError {}

#[derive(Debug)]
struct MirrorAttemptError {
    error: UpstreamError,
    retryable: bool,
}

impl MirrorAttemptError {
    fn new(error: UpstreamError, retryable: bool) -> Self {
        Self { error, retryable }
    }
}

/// Abstraction over the OSM upstreams (Nominatim + Overpass).
pub trait Upstream: Send + Sync {
    fn geocode(&self, query: &str) -> Result<Vec<Place>, UpstreamError>;
    fn fetch_layer(&self, bbox: &LatLonBbox, layer: Layer) -> Result<Vec<WayData>, UpstreamError>;
}

/// Production upstream: ureq (blocking, rustls) against Nominatim + Overpass.
/// Blocking calls are executed by the handlers via spawn_blocking.
pub struct UreqUpstream {
    geocode_agent: ureq::Agent,
    overpass_agent: ureq::Agent,
    nominatim_url: String,
    overpass_urls: Vec<String>,
    user_agent: String,
}

impl UreqUpstream {
    pub fn new(nominatim_url: &str, overpass_mirrors: &str, user_agent: &str) -> Self {
        Self {
            geocode_agent: ureq::Agent::new_with_defaults(),
            overpass_agent: ureq::Agent::config_builder()
                .http_status_as_error(false)
                .build()
                .new_agent(),
            nominatim_url: nominatim_url.trim_end_matches('/').to_string(),
            overpass_urls: overpass_mirrors
                .split(',')
                .map(str::trim)
                .filter(|url| !url.is_empty())
                .map(str::to_string)
                .collect(),
            user_agent: user_agent.to_string(),
        }
    }

    fn fetch_layer_from(
        &self,
        overpass_url: &str,
        query: &str,
    ) -> Result<Vec<WayData>, MirrorAttemptError> {
        let mut response = self
            .overpass_agent
            .post(overpass_url)
            .header("User-Agent", &self.user_agent)
            .send_form([("data", query)])
            .map_err(|error| {
                let retryable = matches!(
                    &error,
                    ureq::Error::Io(_)
                        | ureq::Error::Timeout(_)
                        | ureq::Error::HostNotFound
                        | ureq::Error::ConnectionFailed
                        | ureq::Error::Protocol(_)
                );
                MirrorAttemptError::new(
                    UpstreamError(format!(
                        "Kartenanfrage fehlgeschlagen ({error}). Bitte später erneut versuchen."
                    )),
                    retryable,
                )
            })?;
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_UPSTREAM_BODY_BYTES)
            .read_to_string()
            .map_err(|error| {
                MirrorAttemptError::new(
                    UpstreamError(format!(
                        "Kartenantwort konnte nicht gelesen werden ({error}). Bitte erneut versuchen."
                    )),
                    true,
                )
            })?;
        let status = response.status();
        if !status.is_success() {
            tracing::warn!(
                status = %status.as_u16(),
                body_preview = %body.chars().take(240).collect::<String>(),
                "Overpass mirror returned an HTTP error"
            );
            return Err(MirrorAttemptError::new(
                UpstreamError(format!(
                    "Kartenanfrage fehlgeschlagen (http status: {}). Bitte später erneut versuchen.",
                    status.as_u16()
                )),
                false,
            ));
        }
        let parsed =
            laser_city_shared::osm_model::OverpassResponse::parse(&body).map_err(|error| {
                tracing::warn!(
                    body_preview = %body.chars().take(240).collect::<String>(),
                    "Overpass mirror returned a non-JSON response"
                );
                MirrorAttemptError::new(
                    UpstreamError(crate::error_text::osm_error_message(&error)),
                    true,
                )
            })?;
        Ok(parsed
            .ways()
            .map(|way| WayData {
                id: way.id,
                geometry: way.geometry.clone().unwrap_or_default(),
                highway: way
                    .tags
                    .as_ref()
                    .and_then(|tags| tags.get("highway").cloned()),
            })
            .collect())
    }
}

impl Upstream for UreqUpstream {
    fn geocode(&self, query: &str) -> Result<Vec<Place>, UpstreamError> {
        let url = format!(
            "{}/search?q={}&format=json&limit=5",
            self.nominatim_url,
            percent_encode(query)
        );
        let mut response = self
            .geocode_agent
            .get(&url)
            .header("User-Agent", &self.user_agent)
            .call()
            .map_err(|error| {
                UpstreamError(format!(
                    "Ortssuche fehlgeschlagen ({error}). Bitte später erneut versuchen."
                ))
            })?;
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_UPSTREAM_BODY_BYTES)
            .read_to_string()
            .map_err(|error| {
                UpstreamError(format!(
                    "Antwort der Ortssuche konnte nicht gelesen werden ({error}). Bitte erneut versuchen."
                ))
            })?;
        laser_city_shared::geocoding::parse_nominatim_response(&body)
            .map_err(|error| UpstreamError(crate::error_text::geocoding_error_message(&error)))
    }

    fn fetch_layer(&self, bbox: &LatLonBbox, layer: Layer) -> Result<Vec<WayData>, UpstreamError> {
        let query = laser_city_shared::overpass_query::build_overpass_query(bbox, &[layer])
            .map_err(|error| {
                UpstreamError(format!(
                    "Kartenanfrage konnte nicht erstellt werden: {}",
                    crate::error_text::geo_error_message(&error)
                ))
            })?;
        tracing::debug!(query = %query, "Overpass query");
        let mut last_error = None;
        for (mirror_index, overpass_url) in self.overpass_urls.iter().enumerate() {
            for attempt in 1..=MAX_ATTEMPTS_PER_MIRROR {
                match self.fetch_layer_from(overpass_url, &query) {
                    Ok(ways) => return Ok(ways),
                    Err(attempt_error) => {
                        let MirrorAttemptError { error, retryable } = attempt_error;
                        tracing::warn!(
                            mirror = mirror_index + 1,
                            attempt,
                            retryable,
                            %error,
                            "Overpass mirror attempt failed"
                        );
                        last_error = Some(error);
                        if retryable && let Some(delay) = RETRY_DELAYS.get(attempt - 1) {
                            std::thread::sleep(*delay);
                            continue;
                        }
                        break;
                    }
                }
            }
        }
        match last_error {
            Some(error) => Err(error),
            None => Err(UpstreamError(
                "Kein Overpass-Mirror konfiguriert. Bitte LASER_CITY_OVERPASS_URL setzen."
                    .to_string(),
            )),
        }
    }
}

/// Percent encoding per RFC 3986 (unreserved characters stay unchanged).
fn percent_encode(input: &str) -> String {
    let mut encoded = String::new();
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char);
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn given_simple_query_when_percent_encoding_then_unreserved_chars_stay() {
        assert_eq!(percent_encode("Berlin"), "Berlin");
    }

    #[test]
    fn given_query_with_spaces_and_umlauts_when_percent_encoding_then_encoded() {
        assert_eq!(percent_encode("München Hbf"), "M%C3%BCnchen%20Hbf");
    }

    #[test]
    fn given_query_with_reserved_chars_when_percent_encoding_then_encoded() {
        assert_eq!(percent_encode("a&b=c?d"), "a%26b%3Dc%3Fd");
    }

    #[test]
    fn given_filterless_layer_when_fetching_layer_then_german_actionable_error() {
        let upstream = UreqUpstream::new(
            "http://127.0.0.1:9",
            "http://127.0.0.1:9",
            "laser-city-test",
        );
        let bbox = LatLonBbox::new(52.52, 13.404, 52.521, 13.405).expect("valid bbox");

        // Layer::Cutout has no Overpass filter (it is generated
        // client-side), so query building fails before any network access.
        let error = upstream
            .fetch_layer(&bbox, Layer::Cutout)
            .expect_err("a filterless layer cannot build an Overpass query");

        let message = error.to_string();
        assert!(
            message.contains("Keine Layer ausgewählt"),
            "expected the shared German mapping, got: {message}"
        );
        assert!(
            !message.contains("no layers selected"),
            "the English GeoError display must not leak into the UI text: {message}"
        );
    }

    const VALID_OVERPASS_RESPONSE: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../shared/tests/fixtures/overpass_sample.json"
    ));

    /// Starts a local HTTP server that answers each request with the next
    /// configured response, without a real Nominatim/Overpass.
    fn serve_responses(
        responses: Vec<(u16, &'static str, &'static str)>,
    ) -> (String, std::thread::JoinHandle<()>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind test server");
        let addr = listener.local_addr().expect("test server addr");
        let handle = std::thread::spawn(move || {
            for (status, content_type, body) in responses {
                let (mut stream, _) = listener.accept().expect("accept");
                stream
                    .set_read_timeout(Some(std::time::Duration::from_millis(300)))
                    .expect("read timeout");
                let mut buf = [0u8; 8192];
                loop {
                    match stream.read(&mut buf) {
                        Ok(0) => break,
                        Ok(_) => continue,
                        // Read timeout: the request is fully sent, answer now.
                        Err(_) => break,
                    }
                }
                let reason = if status == 200 { "OK" } else { "Error" };
                let response = format!(
                    "HTTP/1.1 {status} {reason}\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });
        (format!("http://{addr}"), handle)
    }

    fn serve_sequence(
        responses: Vec<(&'static str, &'static str)>,
    ) -> (String, std::thread::JoinHandle<()>) {
        serve_responses(
            responses
                .into_iter()
                .map(|(content_type, body)| (200, content_type, body))
                .collect(),
        )
    }

    fn serve_status_once(status: u16, body: &'static str) -> (String, std::thread::JoinHandle<()>) {
        serve_responses(vec![(status, "text/plain", body)])
    }

    fn serve_once(
        content_type: &'static str,
        body: &'static str,
    ) -> (String, std::thread::JoinHandle<()>) {
        serve_sequence(vec![(content_type, body)])
    }

    fn serve_invalid_json_once() -> (String, std::thread::JoinHandle<()>) {
        serve_once("application/json", "%%%")
    }

    fn serve_valid_overpass_once() -> (String, std::thread::JoinHandle<()>) {
        serve_once("application/json", VALID_OVERPASS_RESPONSE)
    }

    #[test]
    fn given_invalid_json_when_geocoding_then_german_actionable_error() {
        let (url, server) = serve_invalid_json_once();
        let upstream = UreqUpstream::new(&url, "http://127.0.0.1:9", "laser-city-test");

        let error = upstream
            .geocode("Berlin")
            .expect_err("invalid JSON must not parse");

        server.join().expect("test server thread");
        let message = error.to_string();
        assert!(
            message.contains("Ortssuche"),
            "expected the German mapping, got: {message}"
        );
        assert!(
            !message.contains("could not parse") && !message.contains("expected value"),
            "english error text must not leak into the UI message: {message}"
        );
    }

    #[test]
    fn given_invalid_json_when_fetching_layer_then_german_actionable_error() {
        let (url, server) = serve_sequence(vec![
            ("application/json", "%%%"),
            ("application/json", "%%%"),
            ("application/json", "%%%"),
        ]);
        let upstream = UreqUpstream::new("http://127.0.0.1:9", &url, "laser-city-test");
        let bbox = LatLonBbox::new(52.52, 13.404, 52.521, 13.405).expect("valid bbox");

        let error = upstream
            .fetch_layer(&bbox, Layer::Roads)
            .expect_err("invalid JSON must not parse");

        server.join().expect("test server thread");
        let message = error.to_string();
        assert!(
            message.contains("Kartenantwort"),
            "expected the German mapping, got: {message}"
        );
        assert!(
            !message.contains("could not parse") && !message.contains("expected value"),
            "english error text must not leak into the UI message: {message}"
        );
    }

    #[test]
    fn given_non_json_primary_when_fetching_layer_then_falls_back_to_next_mirror() {
        let (primary, primary_server) = serve_sequence(vec![
            ("text/plain", "Error: dispatcher timeout"),
            ("text/plain", "Error: dispatcher timeout"),
            ("text/plain", "Error: dispatcher timeout"),
        ]);
        let (fallback, fallback_server) = serve_valid_overpass_once();
        let mirror_urls = format!("{primary},{fallback}");
        let upstream = UreqUpstream::new("http://127.0.0.1:9", &mirror_urls, "laser-city-test");
        let bbox = LatLonBbox::new(52.52, 13.404, 52.521, 13.405).expect("valid bbox");

        let ways = upstream
            .fetch_layer(&bbox, Layer::Buildings)
            .expect("the valid fallback mirror should supply the ways");

        primary_server.join().expect("primary test server thread");
        fallback_server.join().expect("fallback test server thread");
        assert_eq!(ways.len(), 2);
        assert_eq!(ways[0].id, 4_773_465);
    }

    #[test]
    fn given_http_error_primary_when_fetching_layer_then_falls_back_to_next_mirror() {
        let (primary, primary_server) = serve_status_once(400, "Error: unsupported query");
        let (fallback, fallback_server) = serve_valid_overpass_once();
        let mirror_urls = format!("{primary},{fallback}");
        let upstream = UreqUpstream::new("http://127.0.0.1:9", &mirror_urls, "laser-city-test");
        let bbox = LatLonBbox::new(52.52, 13.404, 52.521, 13.405).expect("valid bbox");

        let ways = upstream
            .fetch_layer(&bbox, Layer::Buildings)
            .expect("the valid fallback mirror should supply the ways");

        primary_server.join().expect("primary test server thread");
        fallback_server.join().expect("fallback test server thread");
        assert_eq!(ways.len(), 2);
    }

    #[test]
    fn given_two_transient_failures_when_fetching_layer_then_third_attempt_succeeds() {
        let (mirror, server) = serve_sequence(vec![
            ("text/plain", "Error: temporary failure"),
            ("text/plain", "Error: temporary failure"),
            ("application/json", VALID_OVERPASS_RESPONSE),
        ]);
        let upstream = UreqUpstream::new("http://127.0.0.1:9", &mirror, "laser-city-test");
        let bbox = LatLonBbox::new(52.52, 13.404, 52.521, 13.405).expect("valid bbox");

        let ways = upstream
            .fetch_layer(&bbox, Layer::Railways)
            .expect("the third attempt should succeed");

        server.join().expect("test server thread");
        assert_eq!(ways.len(), 2);
    }

    #[test]
    fn given_transient_non_json_when_fetching_layer_then_retries_same_mirror() {
        let (mirror, server) = serve_sequence(vec![
            ("text/plain", "Error: dispatcher timeout"),
            ("application/json", VALID_OVERPASS_RESPONSE),
        ]);
        let upstream = UreqUpstream::new("http://127.0.0.1:9", &mirror, "laser-city-test");
        let bbox = LatLonBbox::new(52.52, 13.404, 52.521, 13.405).expect("valid bbox");

        let ways = upstream
            .fetch_layer(&bbox, Layer::Buildings)
            .expect("the second attempt should succeed");

        server.join().expect("test server thread");
        assert_eq!(ways.len(), 2);
    }

    #[test]
    fn given_ways_with_and_without_highway_tag_when_fetching_layer_then_class_is_mapped() {
        let body = r#"{
            "elements": [
                {
                    "type": "way",
                    "id": 1,
                    "tags": { "highway": "residential", "name": "Testweg" },
                    "geometry": [ { "lat": 52.52, "lon": 13.404 } ]
                },
                {
                    "type": "way",
                    "id": 2,
                    "geometry": [ { "lat": 52.521, "lon": 13.405 } ]
                }
            ]
        }"#;
        let (url, server) = serve_once("application/json", body);
        let upstream = UreqUpstream::new("http://127.0.0.1:9", &url, "laser-city-test");
        let bbox = LatLonBbox::new(52.52, 13.404, 52.521, 13.405).expect("valid bbox");

        let ways = upstream
            .fetch_layer(&bbox, Layer::Roads)
            .expect("the local test server supplies the ways");

        server.join().expect("test server thread");
        assert_eq!(ways.len(), 2);
        assert_eq!(ways[0].highway.as_deref(), Some("residential"));
        assert_eq!(ways[1].highway.as_deref(), None);
    }
}
