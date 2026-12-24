//! Configuration from environment variables (defaults for local operation).

/// Runtime configuration of the server.
pub struct Config {
    pub bind_addr: String,
    pub nominatim_url: String,
    pub overpass_mirrors: String,
    pub user_agent: String,
}

impl Config {
    /// Reads the configuration from the environment:
    /// LASER_CITY_BIND, LASER_CITY_NOMINATIM_URL, LASER_CITY_OVERPASS_URL,
    /// LASER_CITY_USER_AGENT. The Overpass setting accepts comma-separated
    /// mirror URLs in priority order.
    pub fn from_env() -> Self {
        Self {
            bind_addr: std::env::var("LASER_CITY_BIND")
                .unwrap_or_else(|_| "127.0.0.1:8787".to_string()),
            nominatim_url: std::env::var("LASER_CITY_NOMINATIM_URL")
                .unwrap_or_else(|_| "https://nominatim.openstreetmap.org".to_string()),
            overpass_mirrors: std::env::var("LASER_CITY_OVERPASS_URL").unwrap_or_else(|_| {
                "https://overpass.private.coffee/api/interpreter,https://overpass-api.de/api/interpreter".to_string()
            }),
            user_agent: std::env::var("LASER_CITY_USER_AGENT")
                .unwrap_or_else(|_| "laser-city/0.1 (local laser map generator)".to_string()),
        }
    }
}
