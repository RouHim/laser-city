//! Karte „6 · Vorschau“: rendert das erzeugte SVG live (WYSIWYG zum Export).

use leptos::prelude::*;

use crate::model::PreviewState;

#[component]
pub fn PreviewCard(preview: Memo<PreviewState>, svg: Memo<String>) -> impl IntoView {
    view! {
        <section class="card preview-card">
            <h2>{"6 · Vorschau"}</h2>
            <div class="preview-frame">
                // Das SVG wird als HTML eingebettet und per CSS auf die
                // Containerbreite skaliert (width: 100%, height: auto).
                <div class="preview-canvas" inner_html=move || svg.get()></div>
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
                    view! {
                        <p class="hint">
                            {format!(
                                "{:.0} × {:.0} mm · {} Wege",
                                data.width_mm,
                                data.height_mm,
                                data.way_count,
                            )}
                        </p>
                    }
                        .into_any()
                }
                _ => ().into_any(),
            }}
        </section>
    }
}
