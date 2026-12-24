//! Root-Komponente: Zustand, Datenfluss und Layout der App.

use laser_city_shared::layer::Layer;
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api;
use crate::card_export::ExportCard;
use crate::card_preview::PreviewCard;
use crate::card_search::SearchCard;
use crate::card_settings::SettingsCard;
use crate::dto::GeocodeResult;
use crate::model::{
    MapState, PreviewState, SearchState, build_preview, default_enabled_layers, parse_width_mm,
};

#[component]
pub fn App() -> impl IntoView {
    // --- Zustand ---
    let query = RwSignal::new(String::new());
    let search_state = RwSignal::new(SearchState::Idle);
    let place = RwSignal::new(None::<GeocodeResult>);
    let width_input = RwSignal::new("200".to_string());
    let enabled = RwSignal::new(default_enabled_layers());
    let show_frame = RwSignal::new(true);
    let map_state = RwSignal::new(MapState::Idle);

    // Kartendaten neu laden, wenn sich Ort oder Layer-Auswahl ändern.
    Effect::new(move || {
        let current_place = place.get();
        let current_enabled = enabled.get();
        let Some(current_place) = current_place else {
            map_state.set(MapState::Idle);
            return;
        };
        if current_enabled.is_empty() {
            map_state.set(MapState::Idle);
            return;
        }
        let bbox = current_place.bbox;
        let layers: Vec<Layer> = Layer::ALL
            .iter()
            .copied()
            .filter(|layer| current_enabled.contains(layer))
            .collect();
        map_state.set(MapState::Loading);
        spawn_local(async move {
            let result = api::fetch_map(bbox, layers).await;
            // Veraltete Antworten verwerfen: nur anwenden, wenn die
            // Auswahl noch zur Anfrage passt.
            let still_current =
                place.get().is_some_and(|p| p.bbox == bbox) && enabled.get() == current_enabled;
            if !still_current {
                return;
            }
            map_state.set(match result {
                Ok(response) => MapState::Ready(response),
                Err(message) => MapState::Error(message),
            });
        });
    });

    // Live-Vorschau aus den aktuellen Einstellungen ableiten.
    let preview = Memo::new(move |_| {
        let Some(current_place) = place.get() else {
            return PreviewState::Empty;
        };
        let width_mm = match parse_width_mm(&width_input.get()) {
            Ok(width_mm) => width_mm,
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
                match build_preview(
                    &current_place.bbox,
                    width_mm,
                    &response,
                    &current_enabled,
                    show_frame.get(),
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
                <h1>{"laser-city"}</h1>
                <p class="subtitle">{"Stadtkarten aus OpenStreetMap-Daten für den Laser"}</p>
            </header>
            <main class="layout">
                <div class="controls">
                    <SearchCard query=query search_state=search_state place=place />
                    <SettingsCard width_input=width_input enabled=enabled show_frame=show_frame />
                    <ExportCard
                        place=place
                        width_input=width_input
                        map_state=map_state
                        enabled=enabled
                        show_frame=show_frame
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
