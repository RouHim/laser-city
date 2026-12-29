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
    MapState, PreviewMode, PreviewPlan, PreviewState, SearchState, build_bbox_around,
    collect_cutout_export_input, derive_span_height_m, format_de_number, parse_height_mm,
    parse_span_m, parse_width_mm, plan_preview,
};
use crate::url_config::{
    SharedPlace, UrlConfig, config_from_raw, parse_query, read_browser_query,
    replace_browser_query, serialize_query,
};

/// Debounce for the expensive preview geometry build: typing coalesces
/// into one rebuild per pause instead of one per keystroke.
const PREVIEW_DEBOUNCE_MS: i32 = 250;

#[component]
pub fn App() -> impl IntoView {
    // --- Zustand ---
    let defaults = UrlConfig::default();
    let query = RwSignal::new(String::new());
    let search_state = RwSignal::new(SearchState::Idle);
    let place = RwSignal::new(None::<GeocodeResult>);
    let span_width_input = RwSignal::new(format_de_number(defaults.span_width_m));
    let width_input = RwSignal::new(format_de_number(defaults.width_mm));
    let height_input = RwSignal::new(format_de_number(defaults.height_mm));
    let enabled = RwSignal::new(defaults.enabled.clone());
    let width_factor_input = RwSignal::new(format_de_number(defaults.width_factor));
    let frame_width_input = RwSignal::new(format_de_number(defaults.frame_width_mm));
    let city_name_enabled = RwSignal::new(defaults.city_name_enabled);
    let plaque_font = RwSignal::new(defaults.plaque_font);
    let material_id = RwSignal::new(Some(defaults.material_id));
    let thickness_input = RwSignal::new(format_de_number(defaults.thickness_mm));
    let mirror_stl = RwSignal::new(defaults.mirror_stl);
    let plaque_offset_y_input = RwSignal::new(format_de_number(defaults.plaque_offset_y_mm));
    let map_state = RwSignal::new(MapState::Idle);
    let preview_mode = RwSignal::new(PreviewMode::TwoD);
    let request_gate = Rc::new(RequestGate::default());
    let active_request = Rc::new(RefCell::new(None::<AbortController>));
    let url_error = RwSignal::new(None::<String>);

    let apply_url_config = move |config: &UrlConfig| -> Result<(), String> {
        let restored_place = match &config.place {
            Some(shared) => {
                let span_height_m =
                    derive_span_height_m(config.span_width_m, config.width_mm, config.height_mm)?;
                let bbox =
                    build_bbox_around(shared.lat, shared.lon, config.span_width_m, span_height_m)?;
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
        span_width_input.set(format_de_number(config.span_width_m));
        width_input.set(format_de_number(config.width_mm));
        height_input.set(format_de_number(config.height_mm));
        enabled.set(config.enabled.clone());
        width_factor_input.set(format_de_number(config.width_factor));
        frame_width_input.set(format_de_number(config.frame_width_mm));
        city_name_enabled.set(config.city_name_enabled);
        plaque_font.set(config.plaque_font);
        material_id.set(Some(config.material_id));
        thickness_input.set(format_de_number(config.thickness_mm));
        mirror_stl.set(config.mirror_stl);
        plaque_offset_y_input.set(format_de_number(config.plaque_offset_y_mm));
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
        let width_raw = width_input.get();
        let height_raw = height_input.get();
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
        let (Ok(span_width_value), Ok(width_value), Ok(height_value)) = (
            parse_span_m(&span_width_raw),
            parse_width_mm(&width_raw),
            parse_height_mm(&height_raw),
        ) else {
            map_state.set(MapState::Idle);
            return;
        };
        let Ok(span_height_value) =
            derive_span_height_m(span_width_value, width_value, height_value)
        else {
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
            let still_current = place.get_untracked().as_ref() == Some(&current_place)
                && span_width_input.get_untracked() == span_width_raw
                && width_input.get_untracked() == width_raw
                && height_input.get_untracked() == height_raw
                && enabled.get_untracked() == current_enabled;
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
        let width_raw = width_input.get();
        let height_raw = height_input.get();
        let current_enabled = enabled.get();
        let width_factor_raw = width_factor_input.get();
        let frame_width_raw = frame_width_input.get();
        let current_city_name = city_name_enabled.get();
        let current_plaque_font = plaque_font.get();
        let current_material = material_id.get();
        let thickness_raw = thickness_input.get();
        let current_mirror_stl = mirror_stl.get();
        let plaque_offset_y_raw = plaque_offset_y_input.get();

        if first_url_update.replace(false) {
            return;
        }
        let shared_place = current_place.as_ref().map(|current| SharedPlace {
            display_name: current.display_name.clone(),
            lat: current.lat,
            lon: current.lon,
        });
        // Invalid intermediate input keeps the last valid URL and any existing URL error.
        let Ok(config) = config_from_raw(
            shared_place,
            &span_width_raw,
            &width_raw,
            &height_raw,
            &current_enabled,
            &width_factor_raw,
            &frame_width_raw,
            current_city_name,
            current_plaque_font,
            current_material,
            &thickness_raw,
            current_mirror_stl,
            &plaque_offset_y_raw,
        ) else {
            return;
        };
        url_error.set(None);
        let result = read_browser_query()
            .and_then(|current_query| serialize_query(&config, &current_query))
            .and_then(|query| replace_browser_query(&query));
        if let Err(message) = result {
            url_error.set(Some(message));
        }
    });

    // Live physical preview from the same input used for export. Cheap
    // states (empty, loading, validation errors) update immediately; the
    // expensive geometry build is debounced so typing does not queue one
    // full rebuild per keystroke. The request gate makes the latest input
    // win; the previous preview stays visible while a build is pending.
    let preview = RwSignal::new(PreviewState::Empty);
    let preview_gate = Rc::new(RequestGate::default());
    Effect::new(move |_| {
        let request_id = preview_gate.next();
        if let Some(message) = url_error.get() {
            preview.set(PreviewState::Error(message));
            return;
        }
        let current_place = place.get();
        let width_raw = width_input.get();
        let span_width_raw = span_width_input.get();
        let height_raw = height_input.get();
        let width_factor_raw = width_factor_input.get();
        let frame_width_raw = frame_width_input.get();
        let current_enabled = enabled.get();
        let city_name = city_name_enabled.get();
        let current_plaque_font = plaque_font.get();
        let material = material_id.get();
        let thickness_raw = thickness_input.get();
        let current_mirror_stl = mirror_stl.get_untracked();
        let plaque_offset_y_raw = plaque_offset_y_input.get();
        let plan = map_state.with(|state| {
            plan_preview(
                current_place.as_ref(),
                &width_raw,
                &span_width_raw,
                &height_raw,
                state,
                &current_enabled,
                &width_factor_raw,
                &frame_width_raw,
                &thickness_raw,
                &plaque_offset_y_raw,
            )
        });
        match plan {
            PreviewPlan::Immediate(state) => preview.set(state),
            PreviewPlan::Build => {
                let gate = preview_gate.clone();
                spawn_local(async move {
                    if let Err(error) = sleep(PREVIEW_DEBOUNCE_MS).await {
                        leptos::logging::error!("preview debounce failed: {error:?}");
                        return;
                    }
                    if !gate.is_current(request_id) {
                        return;
                    }
                    // The effect tracks map_state above; this gated future
                    // reads only the latest snapshot without subscribing again.
                    let input = collect_cutout_export_input(
                        current_place.as_ref(),
                        &width_raw,
                        &span_width_raw,
                        &height_raw,
                        &map_state.get_untracked(),
                        &current_enabled,
                        &width_factor_raw,
                        &frame_width_raw,
                        city_name,
                        current_plaque_font,
                        material,
                        &thickness_raw,
                        current_mirror_stl,
                        &plaque_offset_y_raw,
                    );
                    let next = match input.and_then(|input| build_cutout_preview(&input)) {
                        Ok(data) => PreviewState::Ready(data),
                        Err(message) => PreviewState::Error(message),
                    };
                    // No await between the gate check and this set: the
                    // build is synchronous, so no newer input can
                    // interleave and stale the gate here.
                    preview.set(next);
                });
            }
        }
    });

    let svg = Memo::new(move |_| match preview.get() {
        PreviewState::Ready(data) => data.svg,
        _ => String::new(),
    });

    view! {
        <div class="app">
            <main class="layout">
                <div class="controls">
                    <SearchCard query=query search_state=search_state place=place />
                    <SettingsCard
                        span_width_input=span_width_input
                        height_input=height_input
                        width_input=width_input
                        enabled=enabled
                        width_factor_input=width_factor_input
                        frame_width_input=frame_width_input
                        city_name_enabled=city_name_enabled
                        plaque_font=plaque_font
                        plaque_offset_y_input=plaque_offset_y_input
                    />
                    <ExportCard
                        place=place
                        span_width_input=span_width_input
                        height_input=height_input
                        width_input=width_input
                        map_state=map_state
                        enabled=enabled
                        width_factor_input=width_factor_input
                        frame_width_input=frame_width_input
                        city_name_enabled=city_name_enabled
                        plaque_font=plaque_font
                        material_id=material_id
                        thickness_input=thickness_input
                        mirror_stl=mirror_stl
                        plaque_offset_y_input=plaque_offset_y_input
                        preview=preview.read_only()
                    />
                </div>
                <PreviewCard preview=preview.read_only() svg=svg mode=preview_mode />
            </main>
            <footer class="app-footer">
                {"Kartendaten © OpenStreetMap contributors (ODbL)"}
            </footer>
        </div>
    }
}
