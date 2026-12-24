//! Upstream-Zugriff auf die OSM-APIs (Nominatim, Overpass) mit ureq (rustls).
//! Handler hängen am Upstream-Trait (Dependency Inversion); Tests mocken es.

use laser_city_shared::bbox::LatLonBbox;
use laser_city_shared::geocoding::Place;
use laser_city_shared::layer::Layer;
use laser_city_shared::osm_model::LatLon;
use std::fmt;

/// Maximales Upstream-Body-Limit (64 MiB) — über ureqs Default von 10 MiB
/// hinaus, da große Overpass-Antworten sonst beim Lesen abschneiden.
const MAX_UPSTREAM_BODY_BYTES: u64 = 64 * 1024 * 1024;

/// Ein Way mit Inline-Geometrie aus der Overpass-Antwort.
#[derive(Debug, Clone)]
pub struct WayData {
    pub id: u64,
    pub geometry: Vec<LatLon>,
}

/// Fehler beim Upstream-Zugriff (Netzwerk, HTTP-Status, Parsing).
#[derive(Debug)]
pub struct UpstreamError(pub String);

impl fmt::Display for UpstreamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "upstream error: {}", self.0)
    }
}

impl std::error::Error for UpstreamError {}

/// Abstraktion über die OSM-Upstreams (Nominatim + Overpass).
pub trait Upstream: Send + Sync {
    fn geocode(&self, query: &str) -> Result<Vec<Place>, UpstreamError>;
    fn fetch_layer(&self, bbox: &LatLonBbox, layer: Layer) -> Result<Vec<WayData>, UpstreamError>;
}

/// Production-Upstream: ureq (blocking, rustls) gegen Nominatim + Overpass.
/// Blocking Calls werden von den Handlern via spawn_blocking ausgeführt.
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
            .map_err(|error| UpstreamError(format!("geocoding request failed: {error}")))?;
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_UPSTREAM_BODY_BYTES)
            .read_to_string()
            .map_err(|error| UpstreamError(format!("could not read geocoding body: {error}")))?;
        laser_city_shared::geocoding::parse_nominatim_response(&body)
            .map_err(|error| UpstreamError(error.to_string()))
    }

    fn fetch_layer(&self, bbox: &LatLonBbox, layer: Layer) -> Result<Vec<WayData>, UpstreamError> {
        let query = laser_city_shared::overpass_query::build_overpass_query(bbox, &[layer])
            .map_err(|error| UpstreamError(error.to_string()))?;
        let mut response = self
            .agent
            .post(&self.overpass_url)
            .header("User-Agent", &self.user_agent)
            .send_form([("data", query.as_str())])
            .map_err(|error| UpstreamError(format!("overpass request failed: {error}")))?;
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_UPSTREAM_BODY_BYTES)
            .read_to_string()
            .map_err(|error| UpstreamError(format!("could not read overpass body: {error}")))?;
        let parsed = laser_city_shared::osm_model::OverpassResponse::parse(&body)
            .map_err(|error| UpstreamError(error.to_string()))?;
        Ok(parsed
            .ways()
            .map(|way| WayData {
                id: way.id,
                geometry: way.geometry.clone().unwrap_or_default(),
            })
            .collect())
    }
}

/// Percent-Encodierung nach RFC 3986 (unreserved characters bleiben erhalten).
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
}
