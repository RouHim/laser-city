//! Upstream access to the OSM APIs (Nominatim, Overpass) via ureq (rustls).
//! Handlers depend on the Upstream trait (dependency inversion); tests mock it.

use laser_city_shared::bbox::LatLonBbox;
use laser_city_shared::geocoding::Place;
use laser_city_shared::layer::Layer;
use laser_city_shared::osm_model::LatLon;
use std::fmt;

/// Maximum upstream body limit (64 MiB) — beyond ureq's default of 10 MiB,
/// because large Overpass responses would otherwise be truncated while reading.
const MAX_UPSTREAM_BODY_BYTES: u64 = 64 * 1024 * 1024;

/// One way with inline geometry from the Overpass response.
#[derive(Debug, Clone)]
pub struct WayData {
    pub id: u64,
    pub geometry: Vec<LatLon>,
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

/// Abstraction over the OSM upstreams (Nominatim + Overpass).
pub trait Upstream: Send + Sync {
    fn geocode(&self, query: &str) -> Result<Vec<Place>, UpstreamError>;
    fn fetch_layer(&self, bbox: &LatLonBbox, layer: Layer) -> Result<Vec<WayData>, UpstreamError>;
}

/// Production upstream: ureq (blocking, rustls) against Nominatim + Overpass.
/// Blocking calls are executed by the handlers via spawn_blocking.
pub struct UreqUpstream {
    agent: ureq::Agent,
    nominatim_url: String,
    overpass_url: String,
    user_agent: String,
}

impl UreqUpstream {
    pub fn new(nominatim_url: &str, overpass_url: &str, user_agent: &str) -> Self {
        Self {
            agent: ureq::Agent::new_with_defaults(),
            nominatim_url: nominatim_url.trim_end_matches('/').to_string(),
            overpass_url: overpass_url.to_string(),
            user_agent: user_agent.to_string(),
        }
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
            .agent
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
        let mut response = self
            .agent
            .post(&self.overpass_url)
            .header("User-Agent", &self.user_agent)
            .send_form([("data", query.as_str())])
            .map_err(|error| {
                UpstreamError(format!(
                    "Kartenanfrage fehlgeschlagen ({error}). Bitte später erneut versuchen."
                ))
            })?;
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_UPSTREAM_BODY_BYTES)
            .read_to_string()
            .map_err(|error| {
                UpstreamError(format!(
                    "Kartenantwort konnte nicht gelesen werden ({error}). Bitte erneut versuchen."
                ))
            })?;
        let parsed = laser_city_shared::osm_model::OverpassResponse::parse(&body)
            .map_err(|error| UpstreamError(crate::error_text::osm_error_message(&error)))?;
        Ok(parsed
            .ways()
            .map(|way| WayData {
                id: way.id,
                geometry: way.geometry.clone().unwrap_or_default(),
            })
            .collect())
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

        // Layer::Text has no Overpass filter, so query building fails before
        // any network access happens.
        let error = upstream
            .fetch_layer(&bbox, Layer::Text)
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

    /// Starts a one-shot HTTP server that answers a single request with an
    /// invalid JSON body, so the upstream parse error paths can be tested
    /// without a real Nominatim/Overpass.
    fn serve_invalid_json_once() -> (String, std::thread::JoinHandle<()>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind test server");
        let addr = listener.local_addr().expect("test server addr");
        let handle = std::thread::spawn(move || {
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
            let body = "%%%";
            let response = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        });
        (format!("http://{addr}"), handle)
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
        let (url, server) = serve_invalid_json_once();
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
}
