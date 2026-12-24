//! Karte „Einstellungen“: Kartenausschnitt (2), Ausgabebreite (3),
//! Layer (4), Schneiderahmen (5), Textblock (6).

use std::collections::HashSet;

use laser_city_shared::layer::Layer;
use leptos::prelude::*;

use crate::model::{MAX_SPAN_M, layer_label, parse_span_m, parse_width_mm};

const SPAN_PRESETS: [f64; 3] = [1000.0, 2000.0, 5000.0];
const WIDTH_PRESETS: [f64; 3] = [100.0, 200.0, 300.0];

/// Zahlenfeld mit Einheit und Preset-Buttons (Segmented Control).
///
/// `parse` validiert die Roheingabe; ungültige Eingaben bleiben im
/// Feld stehen und werden an anderer Stelle als Fehlermeldung gezeigt.
#[component]
fn NumberField(
    aria_label: &'static str,
    unit: &'static str,
    input: RwSignal<String>,
    parse: fn(&str) -> Result<f64, String>,
    presets: [f64; 3],
) -> impl IntoView {
    view! {
        <div class="width-row">
            <input
                type="text"
                inputmode="decimal"
                aria-label=aria_label
                prop:value=move || input.get()
                on:input=move |ev| input.set(event_target_value(&ev))
            />
            <span class="unit">{unit}</span>
        </div>
        <div class="segmented" role="group" aria-label=aria_label>
            {presets
                .map(|preset| {
                    view! {
                        <button
                            type="button"
                            class="segment"
                            class:active=move || {
                                parse(&input.get()).is_ok_and(|value| value == preset)
                            }
                            on:click=move |_| input.set(format!("{}", preset as i64))
                        >
                            {format!("{} {}", preset as i64, unit)}
                        </button>
                    }
                })
                .into_view()}
        </div>
    }
}

#[component]
pub fn SettingsCard(
    span_m: RwSignal<String>,
    width_input: RwSignal<String>,
    enabled: RwSignal<HashSet<Layer>>,
    show_frame: RwSignal<bool>,
    text_enabled: RwSignal<bool>,
) -> impl IntoView {
    view! {
        <section class="card">
            <h2>{"Einstellungen"}</h2>

            <h3>{"2 · Kartenausschnitt"}</h3>
            <NumberField
                aria_label="Kartenausschnitt in Metern"
                unit="m"
                input=span_m
                parse=parse_span_m
                presets=SPAN_PRESETS
            />
            <p class="hint">
                {format!(
                    "Quadratischer Ausschnitt um das Orts-Zentrum, Kantenlänge in Metern (max. {} m).",
                    MAX_SPAN_M as i64
                )}
            </p>

            <h3>{"3 · Ausgabebreite"}</h3>
            <NumberField
                aria_label="Ausgabebreite in Millimetern"
                unit="mm"
                input=width_input
                parse=parse_width_mm
                presets=WIDTH_PRESETS
            />

            <h3>{"4 · Layer"}</h3>
            <div class="layer-list">
                <For
                    each=move || Layer::ALL
                    key=|layer: &Layer| layer.id_slug().to_string()
                    children=move |layer: Layer| {
                        view! {
                            <label class="check-row">
                                <input
                                    type="checkbox"
                                    prop:checked=move || enabled.get().contains(&layer)
                                    on:change=move |ev| {
                                        let checked = event_target_checked(&ev);
                                        enabled.update(|set| {
                                            if checked {
                                                set.insert(layer);
                                            } else {
                                                set.remove(&layer);
                                            }
                                        });
                                    }
                                />
                                <span
                                    class="layer-dot"
                                    style=format!("background-color: {}", layer.color())
                                ></span>
                                <span>{layer_label(layer)}</span>
                            </label>
                        }
                    }
                />
            </div>

            <h3>{"5 · Schneiderahmen"}</h3>
            <label class="check-row">
                <input
                    type="checkbox"
                    prop:checked=move || show_frame.get()
                    on:change=move |ev| show_frame.set(event_target_checked(&ev))
                />
                <span class="layer-dot frame-dot"></span>
                <span>{"Roten Schnittrahmen um die Karte legen"}</span>
            </label>

            <h3>{"6 · Textblock"}</h3>
            <label class="check-row">
                <input
                    type="checkbox"
                    prop:checked=move || text_enabled.get()
                    on:change=move |ev| text_enabled.set(event_target_checked(&ev))
                />
                <span
                    class="layer-dot"
                    style=format!("background-color: {}", Layer::Text.color())
                ></span>
                <span>{"Textblock mit Ortsname, Koordinaten und ODbL-Hinweis gravieren"}</span>
            </label>
        </section>
    }
}
