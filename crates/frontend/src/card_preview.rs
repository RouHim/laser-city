//! Card "Preview": renders the generated cutout SVG or its physical 3D mesh.

use leptos::prelude::*;

use crate::model::{PreviewMode, PreviewState};
#[cfg(target_arch = "wasm32")]
use crate::preview_3d::Preview3D;

#[cfg(not(target_arch = "wasm32"))]
#[component]
fn Preview3D(preview: ReadSignal<PreviewState>) -> impl IntoView {
    view! {
        <div class="preview-overlay">
            <p>{move || {
                let _ = preview.get();
                "Die 3D-Vorschau ist nur im Browser verfügbar."
            }}</p>
        </div>
    }
}

#[component]
pub fn PreviewCard(
    preview: ReadSignal<PreviewState>,
    svg: Memo<String>,
    mode: RwSignal<PreviewMode>,
) -> impl IntoView {
    view! {
        <section class="card preview-card">
            <h2>{"Vorschau"}</h2>
            <div class="segmented preview-mode-switch" role="group" aria-label="Vorschaumodus">
                <button
                    type="button"
                    class="segment"
                    class:active=move || mode.get() == PreviewMode::TwoD
                    aria-pressed=move || (mode.get() == PreviewMode::TwoD).to_string()
                    on:click=move |_| mode.set(PreviewMode::TwoD)
                >
                    {"2D"}
                </button>
                <button
                    type="button"
                    class="segment"
                    class:active=move || mode.get() == PreviewMode::ThreeD
                    aria-pressed=move || (mode.get() == PreviewMode::ThreeD).to_string()
                    on:click=move |_| mode.set(PreviewMode::ThreeD)
                >
                    {"3D"}
                </button>
            </div>
            <div class="preview-frame">
                {move || match mode.get() {
                    PreviewMode::TwoD => {
                        view! {
                            // The SVG is embedded as HTML and scaled to the container
                            // width via CSS (width: 100%, height: auto).
                            <div class="preview-canvas" inner_html=move || svg.get()></div>
                        }
                            .into_any()
                    }
                    PreviewMode::ThreeD => {
                        view! { <Preview3D preview=preview /> }.into_any()
                    }
                }}
                {move || match preview.get() {
                    PreviewState::Empty => {
                        view! {
                            <div class="preview-overlay">
                                <p>{"Wähle links einen Ort, um die Vorschau zu sehen."}</p>
                            </div>
                        }
                            .into_any()
                    }
                    PreviewState::Loading => {
                        view! {
                            <div class="preview-overlay">
                                <span class="spinner"></span>
                                <p>{"Karte wird geladen …"}</p>
                            </div>
                        }
                            .into_any()
                    }
                    PreviewState::Error(message) => {
                        view! {
                            <div class="preview-overlay">
                                <p class="error" role="alert">{message}</p>
                            </div>
                        }
                            .into_any()
                    }
                    PreviewState::Ready(_) => ().into_any(),
                }}
            </div>
            {move || match preview.get() {
                PreviewState::Ready(data) => {
                    let warnings = data.warnings.clone();
                    let show_print_recommendation = warnings
                        .iter()
                        .any(|warning| warning.contains("3D-Druck"));
                    view! {
                        <div class="preview-meta">
                            <p class="hint">
                                {format!(
                                    "{:.0} × {:.0} mm · {} Wege · Rahmen {:.1} mm · {} Brücken",
                                    data.width_mm,
                                    data.height_mm,
                                    data.way_count,
                                    data.frame_width_mm,
                                    data.bridge_count,
                                )}
                            </p>
                            <p class="hint">
                                {"Oberseite und separate, nur schneidende Rückseite (je Seite 1 mm kleiner)."}
                            </p>
                            {show_print_recommendation.then(|| view! {
                                <p class="hint">
                                    {"3D-Druck-Empfehlung (Annahme: 0,4-mm-Düse): etwa 5–6 mm Schrifthöhe und ungefähr 0,8 mm Strichstärke; bitte einen Probedruck machen."}
                                </p>
                            })}
                            {warnings
                                .into_iter()
                                .map(|warning| view! {
                                    <p class="warning" role="status">{warning}</p>
                                })
                                .collect_view()}
                        </div>
                    }
                        .into_any()
                }
                _ => ().into_any(),
            }}
        </section>
    }
}
