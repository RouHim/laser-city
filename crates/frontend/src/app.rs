//! Root component: state, data flow and layout of the app.

use std::cell::RefCell;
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
use crate::dto::GeocodeResult;
use crate::map_request::{MAP_DEBOUNCE_MS, RequestGate, sleep};
use crate::model::{
    MapState, PreviewState, SearchState, build_bbox_around, build_preview, default_enabled_layers,
    parse_span_m, parse_width_mm, text_block_lines,
};

#[component]
pub fn App() -> impl IntoView {
    // --- Zustand ---
    let query = RwSignal::new(String::new());
    let search_state = RwSignal::new(SearchState::Idle);
    let place = RwSignal::new(None::<GeocodeResult>);
    let span_m = RwSignal::new("2000".to_string());
    let width_input = RwSignal::new("200".to_string());
    let enabled = RwSignal::new(default_enabled_layers());
    let show_frame = RwSignal::new(true);
    let text_enabled = RwSignal::new(true);
    let material_id = RwSignal::new(None::<u32>);
    let map_state = RwSignal::new(MapState::Idle);
    let request_gate = Rc::new(RequestGate::default());
    let active_request = Rc::new(RefCell::new(None::<AbortController>));

    // Reload map data when place, excerpt or layers change.
    Effect::new(move || {
        let request_id = request_gate.next();
        if let Some(previous) = active_request.borrow_mut().take() {
            previous.abort();
        }

        let current_place = place.get();
        let current_enabled = enabled.get();
        let span_raw = span_m.get();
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
        let Ok(span_value) = parse_span_m(&span_raw) else {
            map_state.set(MapState::Idle);
            return;
        };
        let bbox = match build_bbox_around(&current_place, span_value) {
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
                && span_m.get() == span_raw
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

    // Derive the live preview from the current settings.
    let preview = Memo::new(move |_| {
        let Some(current_place) = place.get() else {
            return PreviewState::Empty;
        };
        let width_mm = match parse_width_mm(&width_input.get()) {
            Ok(width_mm) => width_mm,
            Err(message) => return PreviewState::Error(message),
        };
        let span_value = match parse_span_m(&span_m.get()) {
            Ok(span_value) => span_value,
            Err(message) => return PreviewState::Error(message),
        };
        let bbox = match build_bbox_around(&current_place, span_value) {
            Ok(bbox) => bbox,
            Err(message) => return PreviewState::Error(message),
        };
        let current_enabled = enabled.get();
        if current_enabled.is_empty() {
            return PreviewState::Error("Bitte mindestens einen Layer aktivieren.".to_string());
        }
        match map_state.get() {
            MapState::Idle | MapState::Loading => PreviewState::Loading,
            MapState::Error(message) => PreviewState::Error(message),
            MapState::Ready(response) => {
                let text_lines = if text_enabled.get() {
                    text_block_lines(&current_place)
                } else {
                    Vec::new()
                };
                match build_preview(
                    &bbox,
                    width_mm,
                    &response,
                    &current_enabled,
                    show_frame.get(),
                    &text_lines,
                ) {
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
                        span_m=span_m
                        width_input=width_input
                        enabled=enabled
                        show_frame=show_frame
                        text_enabled=text_enabled
                    />
                    <ExportCard
                        place=place
                        span_m=span_m
                        width_input=width_input
                        map_state=map_state
                        enabled=enabled
                        show_frame=show_frame
                        text_enabled=text_enabled
                        material_id=material_id
                        preview=preview
                    />
                </div>
                <PreviewCard preview=preview svg=svg />
            </main>
            <footer class="app-footer">
                {"Kartendaten © OpenStreetMap contributors (ODbL)"}
            </footer>
        </div>
    }
}
