//! Karte „7 · Export“: .xcs- und .svg-Download (clientseitig erzeugt).

use std::collections::HashSet;

use laser_city_shared::layer::Layer;
use leptos::prelude::*;

use crate::dto::GeocodeResult;
use crate::export;
use crate::model::{ExportInput, ExportStatus, MapState, PreviewState, collect_export_input};

/// Führt einen Export aus und meldet das Ergebnis in der UI.
#[allow(clippy::too_many_arguments)]
fn handle_export(
    status: RwSignal<Option<ExportStatus>>,
    place: RwSignal<Option<GeocodeResult>>,
    span_m: RwSignal<String>,
    width_input: RwSignal<String>,
    map_state: RwSignal<MapState>,
    enabled: RwSignal<HashSet<Layer>>,
    show_frame: RwSignal<bool>,
    export_fn: fn(&ExportInput) -> Result<String, String>,
) {
    status.set(None);
    let result = collect_export_input(
        place.get().as_ref(),
        &width_input.get(),
        &span_m.get(),
        &map_state.get(),
        &enabled.get(),
        show_frame.get(),
    )
    .and_then(|input| export_fn(&input));
    status.set(Some(match result {
        Ok(filename) => ExportStatus::Success(filename),
        Err(message) => ExportStatus::Error(message),
    }));
}

#[component]
pub fn ExportCard(
    place: RwSignal<Option<GeocodeResult>>,
    span_m: RwSignal<String>,
    width_input: RwSignal<String>,
    map_state: RwSignal<MapState>,
    enabled: RwSignal<HashSet<Layer>>,
    show_frame: RwSignal<bool>,
    preview: Memo<PreviewState>,
) -> impl IntoView {
    let export_status = RwSignal::new(None::<ExportStatus>);

    let on_export_xcs = move |_| {
        handle_export(
            export_status,
            place,
            span_m,
            width_input,
            map_state,
            enabled,
            show_frame,
            export::export_xcs,
        );
    };

    let on_export_svg = move |_| {
        handle_export(
            export_status,
            place,
            span_m,
            width_input,
            map_state,
            enabled,
            show_frame,
            export::export_svg,
        );
    };

    view! {
        <section class="card">
            <h2>{"7 · Export"}</h2>
            <div class="export-row">
                <button
                    type="button"
                    class="primary"
                    prop:disabled=move || !matches!(preview.get(), PreviewState::Ready(_))
                    on:click=on_export_xcs
                >
                    {".xcs herunterladen"}
                </button>
                <button
                    type="button"
                    class="secondary"
                    prop:disabled=move || !matches!(preview.get(), PreviewState::Ready(_))
                    on:click=on_export_svg
                >
                    {".svg herunterladen"}
                </button>
            </div>
            <p class="hint">
                {"XCS ist für die xTool M1 (10 W) voreingestellt und lässt sich direkt in xTool Studio öffnen."}
            </p>
            {move || {
                export_status.get().map(|status| match status {
                    ExportStatus::Success(filename) => {
                        view! {
                            <p class="success" role="status">
                                {format!("{filename} heruntergeladen.")}
                            </p>
                        }
                            .into_any()
                    }
                    ExportStatus::Error(message) => {
                        view! { <p class="error" role="alert">{message}</p> }.into_any()
                    }
                })
            }}
        </section>
    }
}
