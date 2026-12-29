//! Card "Settings": map excerpt, output width, layers and physical cutout settings.

use std::collections::HashSet;

use laser_city_shared::layer::Layer;
use laser_city_shared::plaque_font::PlaqueFont;
use leptos::prelude::*;

use crate::model::{
    MAX_SPAN_M, derive_span_height_m, format_de_number, layer_label, parse_frame_width_mm,
    parse_height_mm, parse_plaque_offset_y_mm, parse_span_m, parse_width_factor, parse_width_mm,
    plaque_font_label,
};

const SPAN_PRESETS: [f64; 3] = [1000.0, 2000.0, 5000.0];
const MM_PRESETS: [f64; 3] = [100.0, 200.0, 300.0];
/// Common picture-frame inner sizes (width × height in mm) that set both
/// output dimensions at once.
const FRAME_SIZE_PRESETS: [(f64, f64); 4] = [
    (300.0, 200.0),
    (400.0, 300.0),
    (500.0, 400.0),
    (700.0, 500.0),
];
const WIDTH_FACTOR_PRESETS: [f64; 3] = [0.5, 1.0, 2.0];
const FRAME_WIDTH_PRESETS: [f64; 3] = [3.0, 6.0, 10.0];
const PLAQUE_OFFSET_PRESETS: [f64; 3] = [0.0, 5.0, 10.0];

/// Numeric field with unit and preset buttons (segmented control).
///
/// `parse` validates the raw input; invalid entries stay in the field
/// and are shown as an error message elsewhere.
#[component]
pub(crate) fn NumberField(
    aria_label: &'static str,
    unit: &'static str,
    input: RwSignal<String>,
    parse: fn(&str) -> Result<f64, String>,
    presets: [f64; 3],
    #[prop(optional)] label: Option<&'static str>,
) -> impl IntoView {
    view! {
        <div class="width-row">
            {label.map(|text| view! { <span class="field-label">{text}</span> })}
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
                            on:click=move |_| input.set(format_de_number(preset))
                        >
                            {format!("{} {}", format_de_number(preset), unit)}
                        </button>
                    }
                })
                .into_view()}
        </div>
    }
}

#[component]
pub fn SettingsCard(
    span_width_input: RwSignal<String>,
    height_input: RwSignal<String>,
    width_input: RwSignal<String>,
    enabled: RwSignal<HashSet<Layer>>,
    width_factor_input: RwSignal<String>,
    frame_width_input: RwSignal<String>,
    city_name_enabled: RwSignal<bool>,
    plaque_font: RwSignal<PlaqueFont>,
    plaque_offset_y_input: RwSignal<String>,
) -> impl IntoView {
    view! {
        <section class="card">
            <h2>{"Einstellungen"}</h2>

            <h3>{"Kartenausschnitt"}</h3>
            <NumberField
                aria_label="Ausschnitt Breite in Metern"
                unit="m"
                input=span_width_input
                parse=parse_span_m
                presets=SPAN_PRESETS
            />
            <p class="hint">
                {move || {
                    let derived = parse_span_m(&span_width_input.get()).and_then(|span_width_m| {
                        parse_width_mm(&width_input.get()).and_then(|width_mm| {
                            parse_height_mm(&height_input.get()).and_then(|height_mm| {
                                derive_span_height_m(span_width_m, width_mm, height_mm)
                            })
                        })
                    });
                    match derived {
                        Ok(span_height_m) => format!(
                            "Rechteckiger Ausschnitt um das Orts-Zentrum (max. {} m pro Seite); die Höhe ergibt sich aus dem Ausgabeformat: {} m.",
                            MAX_SPAN_M as i64,
                            format_de_number(span_height_m.round())
                        ),
                        Err(_) => format!(
                            "Rechteckiger Ausschnitt um das Orts-Zentrum (max. {} m pro Seite); die Höhe ergibt sich aus dem Ausgabeformat.",
                            MAX_SPAN_M as i64
                        ),
                    }
                }}
            </p>

            <h3>{"Ausgabegröße"}</h3>
            <NumberField
                aria_label="Ausgabebreite in Millimetern"
                unit="mm"
                input=width_input
                parse=parse_width_mm
                presets=MM_PRESETS
                label="Breite"
            />
            <NumberField
                aria_label="Ausgabehöhe in Millimetern"
                unit="mm"
                input=height_input
                parse=parse_height_mm
                presets=MM_PRESETS
                label="Höhe"
            />
            <div class="segmented wrap" role="group" aria-label="Rahmenformate in Millimetern">
                {FRAME_SIZE_PRESETS
                    .map(|(width_mm, height_mm)| {
                        view! {
                            <button
                                type="button"
                                class="segment"
                                class:active=move || {
                                    parse_width_mm(&width_input.get())
                                        .is_ok_and(|value| value == width_mm)
                                        && parse_height_mm(&height_input.get())
                                            .is_ok_and(|value| value == height_mm)
                                }
                                on:click=move |_| {
                                    width_input.set(format_de_number(width_mm));
                                    height_input.set(format_de_number(height_mm));
                                }
                            >
                                {format!(
                                    "{}×{}",
                                    format_de_number(width_mm),
                                    format_de_number(height_mm)
                                )}
                            </button>
                        }
                    })
                    .into_view()}
            </div>
            <p class="hint">
                {"Breite und Höhe frei wählbar (100 bis 1000 mm); die Rahmenformate setzen beide Werte auf gängige Bilderrahmen-Maße."}
            </p>

            <h3>{"Layer"}</h3>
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
                {"Linien werden zu Stegen; geschlossene Gebäude bleiben solide Inseln, Gewässer und Parks werden ausgespart."}
            </p>

            <h3>{"Schneidegeometrie"}</h3>
            <NumberField
                aria_label="Breitenfaktor"
                unit="×"
                input=width_factor_input
                parse=parse_width_factor
                presets=WIDTH_FACTOR_PRESETS
            />
            <p class="hint">
                {"Stegbreiten folgen der Straßenklasse; der Faktor von 0,25 bis 2,0 skaliert alle Breiten (Standard 1), effektive Steg- und Brückenbreiten bleiben jedoch mindestens 0,5 mm."}
            </p>
            <NumberField
                aria_label="Rahmenbreite in Millimetern"
                unit="mm"
                input=frame_width_input
                parse=parse_frame_width_mm
                presets=FRAME_WIDTH_PRESETS
            />
            <p class="hint">
                {"Rahmen direkt an der Schnittkante, 2 bis 10 mm; Standard ist 6 mm."}
            </p>

            <h3>{"Stadtname"}</h3>
            <label class="check-row">
                <input
                    type="checkbox"
                    prop:checked=move || city_name_enabled.get()
                    on:change=move |ev| city_name_enabled.set(event_target_checked(&ev))
                />
                <span
                    class="layer-dot"
                    style=format!("background-color: {}", Layer::Cutout.color())
                ></span>
                <span>{"Ortsnamen als Schild in den unteren Rahmen stanzen"}</span>
            </label>
            <label class="width-row material-row">
                <span>{"Schrift"}</span>
                <select
                    class="material-select"
                    aria-label="Schrift des Ortsschilds"
                    prop:value=move || plaque_font.get().id_slug().to_string()
                    on:change=move |ev| {
                        if let Some(font) = PlaqueFont::from_slug(&event_target_value(&ev)) {
                            plaque_font.set(font);
                        }
                    }
                >
                    <For
                        each=move || PlaqueFont::ALL
                        key=|font: &PlaqueFont| font.id_slug()
                        children=move |font: PlaqueFont| {
                            view! {
                                <option value=font.id_slug()>{plaque_font_label(font)}</option>
                            }
                        }
                    />
                </select>
            </label>
            <NumberField
                aria_label="Schild-Offset in Millimetern"
                unit="mm"
                input=plaque_offset_y_input
                parse=parse_plaque_offset_y_mm
                presets=PLAQUE_OFFSET_PRESETS
                label="Schild nach oben"
            />
            <p class="hint">
                {"Nur der kurze Ortsname; keine GPS-Daten und keine ODbL-Attribution im Export. Stencil-Schriften halten die Innenflächen der Buchstaben von selbst verbunden, die klassische Serif braucht dünne Stege."}
            </p>
            <p class="hint">
                {"Für den 3D-Druck (Annahme: 0,4-mm-Düse) werden etwa 5–6 mm Schrifthöhe und ungefähr 0,8 mm Strichstärke empfohlen. Die fett Stencil-Schrift bleibt Standard; bei kleiner Schrifthöhe zeigt die Vorschau einen Hinweis zum Probedruck."}
            </p>
            <p class="hint">
                {"Der Offset verschiebt Schrift und obere Schildkante nach oben; das Schild bleibt unten durchgehend mit dem Rahmen verbunden. Ein Eintritt in den Kartenbereich wird angezeigt und kann Straßen, Gewässer oder Parks überdecken."}
            </p>
        </section>
    }
}
