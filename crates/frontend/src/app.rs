//! Root component: state, data flow and layout of the app.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use laser_city_shared::layer::Layer;
use leptos::prelude::*;
use leptos::task::spawn_local;
use web_sys::AbortController;

use crate::api;
use crate::card_export::ExportCard;
use crate::card_preview::PreviewCard;
use crate::card_search::SearchCard;
use crate::card_settings::SettingsCard;
use crate::cutout_model::build_cutout_preview;
use crate::dto::GeocodeResult;
use crate::map_request::{MAP_DEBOUNCE_MS, RequestGate, sleep};
use crate::model::{
    MapState, PreviewMode, PreviewState, SearchState, build_bbox_around,
    collect_cutout_export_input, parse_frame_width_mm, parse_span_m, parse_width_factor,
    parse_width_mm,
};
use crate::url_config::{
    SharedPlace, UrlConfig, config_from_raw, parse_query, read_browser_query,
    replace_browser_query, serialize_query,
};

#[component]
pub fn App() -> impl IntoView {
    // --- Zustand ---
    let defaults = UrlConfig::default();
    let query = RwSignal::new(String::new());
    let search_state = RwSignal::new(SearchState::Idle);
    let place = RwSignal::new(None::<GeocodeResult>);
    let span_width_input = RwSignal::new(defaults.span_width_m.to_string().replace('.', ","));
    let span_height_input = RwSignal::new(defaults.span_height_m.to_string().replace('.', ","));
    let width_input = RwSignal::new(defaults.width_mm.to_string().replace('.', ","));
    let enabled = RwSignal::new(defaults.enabled.clone());
    let width_factor_input = RwSignal::new(defaults.width_factor.to_string().replace('.', ","));
    let frame_width_input = RwSignal::new(defaults.frame_width_mm.to_string().replace('.', ","));
    let city_name_enabled = RwSignal::new(defaults.city_name_enabled);
    let material_id = RwSignal::new(Some(defaults.material_id));
    let map_state = RwSignal::new(MapState::Idle);
    let preview_mode = RwSignal::new(PreviewMode::TwoD);
    let request_gate = Rc::new(RequestGate::default());
    let active_request = Rc::new(RefCell::new(None::<AbortController>));
    let url_error = RwSignal::new(None::<String>);

    let apply_url_config = move |config: &UrlConfig| -> Result<(), String> {
        let restored_place = match &config.place {
            Some(shared) => {
                let bbox = build_bbox_around(
                    shared.lat,
                    shared.lon,
                    config.span_width_m,
                    config.span_height_m,
                )?;
                Some(GeocodeResult {
                    display_name: shared.display_name.clone(),
                    lat: shared.lat,
                    lon: shared.lon,
                    bbox,
                })
            }
            None => None,
        };
        place.set(restored_place);
        span_width_input.set(config.span_width_m.to_string().replace('.', ","));
        span_height_input.set(config.span_height_m.to_string().replace('.', ","));
        width_input.set(config.width_mm.to_string().replace('.', ","));
        enabled.set(config.enabled.clone());
        width_factor_input.set(config.width_factor.to_string().replace('.', ","));
        frame_width_input.set(config.frame_width_mm.to_string().replace('.', ","));
        city_name_enabled.set(config.city_name_enabled);
        material_id.set(Some(config.material_id));
        Ok(())
    };

    match read_browser_query() {
        Ok(current_query) => match parse_query(&current_query) {
            Ok(Some(config)) => {
                if let Err(message) = apply_url_config(&config) {
                    url_error.set(Some(format!("Die geteilte URL ist ungültig: {message}")));
                } else {
                    let canonical = serialize_query(&config, &current_query)
                        .and_then(|query| replace_browser_query(&query));
                    if let Err(message) = canonical {
                        url_error.set(Some(message));
                    }
                }
            }
            Ok(None) => {}
            Err(message) => {
                url_error.set(Some(format!("Die geteilte URL ist ungültig: {message}")));
            }
        },
        Err(message) => url_error.set(Some(message)),
    }

    // Reload map data when place, excerpt or layers change.
    Effect::new(move || {
        let request_id = request_gate.next();
        if let Some(previous) = active_request.borrow_mut().take() {
            previous.abort();
        }

        let current_place = place.get();
        let current_enabled = enabled.get();
        let span_width_raw = span_width_input.get();
        let span_height_raw = span_height_input.get();
        let Some(current_place) = current_place else {
            map_state.set(MapState::Idle);
            return;
        };
        if current_enabled.is_empty() {
            map_state.set(MapState::Idle);
            return;
        }
        // Invalid span input: do not load; the preview memo shows the
        // actionable error message.
        let (Ok(span_width_value), Ok(span_height_value)) = (
            parse_span_m(&span_width_raw),
            parse_span_m(&span_height_raw),
        ) else {
            map_state.set(MapState::Idle);
            return;
        };
        let bbox = match build_bbox_around(
            current_place.lat,
            current_place.lon,
            span_width_value,
            span_height_value,
        ) {
            Ok(bbox) => bbox,
            Err(message) => {
                map_state.set(MapState::Error(message));
                return;
            }
        };
        let layers: Vec<Layer> = Layer::ALL
            .iter()
            .copied()
            .filter(|layer| current_enabled.contains(layer))
            .collect();
        map_state.set(MapState::Loading);

        let controller = match AbortController::new() {
            Ok(controller) => controller,
            Err(error) => {
                leptos::logging::error!("map abort controller failed: {error:?}");
                map_state.set(MapState::Error(
                    "Die Kartenanfrage konnte nicht gestartet werden. Bitte erneut versuchen."
                        .to_string(),
                ));
                return;
            }
        };
        active_request.borrow_mut().replace(controller.clone());
        let gate_for_request = request_gate.clone();
        let active_for_request = active_request.clone();

        spawn_local(async move {
            if let Err(error) = sleep(MAP_DEBOUNCE_MS).await {
                if gate_for_request.is_current(request_id) {
                    active_for_request.borrow_mut().take();
                    leptos::logging::error!("map debounce failed: {error:?}");
                    map_state.set(MapState::Error(
                        "Die Kartenanfrage konnte nicht gestartet werden. Bitte erneut versuchen."
                            .to_string(),
                    ));
                }
                return;
            }
            if !gate_for_request.is_current(request_id) {
                return;
            }

            let signal = controller.signal();
            let result = api::fetch_map(bbox, layers, Some(&signal)).await;
            if !gate_for_request.is_current(request_id) {
                return;
            }
            active_for_request.borrow_mut().take();

            // Discard stale responses: only apply them if the selection
            // (place, excerpt, layers) still matches the request.
            let still_current = place.get().as_ref() == Some(&current_place)
                && span_width_input.get() == span_width_raw
                && span_height_input.get() == span_height_raw
                && enabled.get() == current_enabled;
            if !still_current {
                return;
            }
            map_state.set(match result {
                Ok(response) => MapState::Ready(response),
                Err(message) => MapState::Error(message),
            });
        });
    });

    let first_url_update = Cell::new(true);
    Effect::new(move || {
        let current_place = place.get();
        let span_width_raw = span_width_input.get();
        let span_height_raw = span_height_input.get();
        let width_raw = width_input.get();
        let current_enabled = enabled.get();
        let width_factor_raw = width_factor_input.get();
        let frame_width_raw = frame_width_input.get();
        let current_city_name = city_name_enabled.get();
        let current_material = material_id.get();

        if first_url_update.replace(false) {
            return;
        }
        url_error.set(None);
        let shared_place = current_place.as_ref().map(|current| SharedPlace {
            display_name: current.display_name.clone(),
            lat: current.lat,
            lon: current.lon,
        });
        // Invalid intermediate input keeps the last valid URL; the existing
        // preview validation shows the actionable field error.
        let Ok(config) = config_from_raw(
            shared_place,
            &span_width_raw,
            &span_height_raw,
            &width_raw,
            &current_enabled,
            &width_factor_raw,
            &frame_width_raw,
            current_city_name,
            current_material,
        ) else {
            return;
        };
        let result = read_browser_query()
            .and_then(|current_query| serialize_query(&config, &current_query))
            .and_then(|query| replace_browser_query(&query));
        if let Err(message) = result {
            url_error.set(Some(message));
        }
    });

    // Derive the live physical preview from the same input used for export.
    let preview = Memo::new(move |_| {
        if let Some(message) = url_error.get() {
            return PreviewState::Error(message);
        }
        let current_place = place.get();
        let Some(current_place) = current_place else {
            return PreviewState::Empty;
        };
        if let Err(message) = parse_width_mm(&width_input.get()) {
            return PreviewState::Error(message);
        }
        if let Err(message) = parse_span_m(&span_width_input.get()) {
            return PreviewState::Error(message);
        }
        if let Err(message) = parse_span_m(&span_height_input.get()) {
            return PreviewState::Error(message);
        }
        if let Err(message) = parse_width_factor(&width_factor_input.get()) {
            return PreviewState::Error(message);
        }
        if let Err(message) = parse_frame_width_mm(&frame_width_input.get()) {
            return PreviewState::Error(message);
        }
        let current_enabled = enabled.get();
        if current_enabled.is_empty() {
            return PreviewState::Error("Bitte mindestens einen Layer aktivieren.".to_string());
        }
        match map_state.get() {
            MapState::Idle | MapState::Loading => PreviewState::Loading,
            MapState::Error(message) => PreviewState::Error(message),
            MapState::Ready(response) => {
                let input = collect_cutout_export_input(
                    Some(&current_place),
                    &width_input.get(),
                    &span_width_input.get(),
                    &span_height_input.get(),
                    &MapState::Ready(response),
                    &current_enabled,
                    &width_factor_input.get(),
                    &frame_width_input.get(),
                    city_name_enabled.get(),
                    material_id.get(),
                );
                match input.and_then(|input| build_cutout_preview(&input)) {
                    Ok(data) => PreviewState::Ready(data),
                    Err(message) => PreviewState::Error(message),
                }
            }
        }
    });

    let svg = Memo::new(move |_| match preview.get() {
        PreviewState::Ready(data) => data.svg,
        _ => String::new(),
    });

    view! {
        <div class="app">
            <header class="app-header">
                <h1>{"Laser City"}</h1>
            </header>
            <main class="layout">
                <div class="controls">
                    <SearchCard query=query search_state=search_state place=place />
                    <SettingsCard
                        span_width_input=span_width_input
                        span_height_input=span_height_input
                        width_input=width_input
                        enabled=enabled
                        width_factor_input=width_factor_input
                        frame_width_input=frame_width_input
                        city_name_enabled=city_name_enabled
                    />
                    <ExportCard
                        place=place
                        span_width_input=span_width_input
                        span_height_input=span_height_input
                        width_input=width_input
                        map_state=map_state
                        enabled=enabled
                        width_factor_input=width_factor_input
                        frame_width_input=frame_width_input
                        city_name_enabled=city_name_enabled
                        material_id=material_id
                        preview=preview
                    />
                </div>
                <PreviewCard preview=preview svg=svg mode=preview_mode />
            </main>
            <footer class="app-footer">
                {"Kartendaten © OpenStreetMap contributors (ODbL)"}
            </footer>
        </div>
    }
}
