//! Card "Settings": map excerpt, output width, layers and physical cutout settings.

use std::collections::HashSet;

use laser_city_shared::layer::Layer;
use leptos::prelude::*;

use crate::model::{
    MAX_SPAN_M, layer_label, parse_frame_width_mm, parse_span_m, parse_web_width_mm, parse_width_mm,
};

const SPAN_PRESETS: [f64; 3] = [1000.0, 2000.0, 5000.0];
const WIDTH_PRESETS: [f64; 3] = [100.0, 200.0, 300.0];
const WEB_WIDTH_PRESETS: [f64; 3] = [0.8, 1.2, 2.0];
const FRAME_WIDTH_PRESETS: [f64; 3] = [2.0, 3.0, 10.0];

fn format_preset(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        value.to_string().replace('.', ",")
    }
}

/// Numeric field with unit and preset buttons (segmented control).
///
/// `parse` validates the raw input; invalid entries stay in the field
/// and are shown as an error message elsewhere.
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
                            on:click=move |_| input.set(format_preset(preset))
                        >
                            {format!("{} {}", format_preset(preset), unit)}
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
    web_width_input: RwSignal<String>,
    frame_width_input: RwSignal<String>,
    city_name_enabled: RwSignal<bool>,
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
            <p class="hint">
                {"Linien werden zu stehenden Stegen; geschlossene Gebäude und Parks bleiben solide Inseln."}
            </p>

            <h3>{"5 · Schneidegeometrie"}</h3>
            <NumberField
                aria_label="Stegbreite in Millimetern"
                unit="mm"
                input=web_width_input
                parse=parse_web_width_mm
                presets=WEB_WIDTH_PRESETS
            />
            <p class="hint">{"Stegbreite von 0,8 bis 2,0 mm; Standard ist 1,2 mm."}</p>
            <NumberField
                aria_label="Rahmenbreite in Millimetern"
                unit="mm"
                input=frame_width_input
                parse=parse_frame_width_mm
                presets=FRAME_WIDTH_PRESETS
            />
            <p class="hint">
                {"Rahmen direkt an der Schnittkante, 2 bis 10 mm. Für den Ortsnamen wird er bei Bedarf verbreitert."}
            </p>

            <h3>{"6 · Stadtname"}</h3>
            <label class="check-row">
                <input
                    type="checkbox"
                    prop:checked=move || city_name_enabled.get()
                    on:change=move |ev| city_name_enabled.set(event_target_checked(&ev))
                />
                <span
                    class="layer-dot"
                    style=format!("background-color: {}", Layer::Text.color())
                ></span>
                <span>{"Ortsnamen mittig im unteren Rahmen gravieren"}</span>
            </label>
            <p class="hint">
                {"Nur der kurze Ortsname; keine GPS-Daten und keine ODbL-Attribution im Export."}
            </p>
        </section>
    }
}
