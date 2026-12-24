//! Backend von laser-city: liefert das eingebettete Frontend aus und
//! proxyt die OSM-APIs (Nominatim, Overpass) mit Cache und Rate-Limit.

use laser_city_server::cache::TtlCache;
use laser_city_server::config::Config;
use laser_city_server::handlers::AppState;
use laser_city_server::rate_limit::RateLimiter;
use laser_city_server::router::build_app;
use laser_city_server::upstream::UreqUpstream;
use std::sync::Arc;
use std::time::Duration;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let config = Config::from_env();
    let state = Arc::new(AppState {
        upstream: Arc::new(UreqUpstream::new(
            &config.nominatim_url,
            &config.overpass_url,
            &config.user_agent,
        )),
        cache: Arc::new(TtlCache::new(Duration::from_secs(3600))),
        geocode_limiter: Arc::new(RateLimiter::new(Duration::from_secs(1))),
        map_limiter: Arc::new(RateLimiter::new(Duration::from_millis(500))),
    });

    let app = build_app(state);
    let listener = tokio::net::TcpListener::bind(&config.bind_addr).await?;
    tracing::info!("laser-city lauscht auf http://{}", config.bind_addr);
    axum::serve(listener, app).await?;
    Ok(())
}
