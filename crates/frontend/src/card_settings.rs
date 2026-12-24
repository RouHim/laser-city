//! Karte „Einstellungen“: Ausgabebreite (2), Layer (3), Schneiderahmen (4).

use std::collections::HashSet;

use laser_city_shared::layer::Layer;
use leptos::prelude::*;

use crate::model::{layer_label, parse_width_mm};

const WIDTH_PRESETS: [f64; 3] = [100.0, 200.0, 300.0];

#[component]
pub fn SettingsCard(
    width_input: RwSignal<String>,
    enabled: RwSignal<HashSet<Layer>>,
    show_frame: RwSignal<bool>,
) -> impl IntoView {
    view! {
        <section class="card">
            <h2>{"Einstellungen"}</h2>

            <h3>{"2 · Ausgabebreite"}</h3>
            <div class="width-row">
                <input
                    type="text"
                    inputmode="decimal"
                    aria-label="Ausgabebreite in Millimetern"
                    prop:value=move || width_input.get()
                    on:input=move |ev| width_input.set(event_target_value(&ev))
                />
                <span class="unit">{"mm"}</span>
            </div>
            <div class="segmented" role="group" aria-label="Breiten-Presets">
                {WIDTH_PRESETS
                    .map(|preset| {
                        view! {
                            <button
                                type="button"
                                class="segment"
                                class:active=move || {
                                    parse_width_mm(&width_input.get()).is_ok_and(|w| w == preset)
                                }
                                on:click=move |_| {
                                    width_input.set(format!("{}", preset as i64))
                                }
                            >
                                {format!("{} mm", preset as i64)}
                            </button>
                        }
                    })
                    .into_view()}
            </div>

            <h3>{"3 · Layer"}</h3>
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

            <h3>{"4 · Schneiderahmen"}</h3>
            <label class="check-row">
                <input
                    type="checkbox"
                    prop:checked=move || show_frame.get()
                    on:change=move |ev| show_frame.set(event_target_checked(&ev))
                />
                <span class="layer-dot frame-dot"></span>
                <span>{"Roten Schnittrahmen um die Karte legen"}</span>
            </label>
        </section>
    }
}
