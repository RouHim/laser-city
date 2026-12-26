//! Frontend von laser-city (Leptos CSR, wasm32).

mod api;
mod app;
mod card_export;
mod card_preview;
mod card_search;
mod card_settings;
mod cutout_model;
mod download;
mod dto;
mod export;
mod map_request;
mod model;
#[cfg(target_arch = "wasm32")]
mod preview_3d;
#[cfg(target_arch = "wasm32")]
mod preview_renderer;
mod url_config;

fn main() {
    console_error_panic_hook::set_once();
    leptos::prelude::mount_to_body(app::App);
}
