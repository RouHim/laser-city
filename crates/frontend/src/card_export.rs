//! Card "8 · Export": .xcs, .xs and .svg download (generated client-side).

use std::collections::HashSet;

use laser_city_shared::layer::Layer;
use laser_city_shared::material::{XcsMaterial, m1_material_catalog};
use leptos::prelude::*;

use crate::dto::GeocodeResult;
use crate::export;
use crate::model::{
    ExportInput, ExportStatus, MapState, PreviewState, collect_export_input, material_option_label,
    parse_material_id,
};

/// Runs an export and reports the result in the UI.
#[allow(clippy::too_many_arguments)]
fn handle_export(
    status: RwSignal<Option<ExportStatus>>,
    place: RwSignal<Option<GeocodeResult>>,
    span_m: RwSignal<String>,
    width_input: RwSignal<String>,
    map_state: RwSignal<MapState>,
    enabled: RwSignal<HashSet<Layer>>,
    show_frame: RwSignal<bool>,
    text_enabled: RwSignal<bool>,
    material_id: RwSignal<Option<u32>>,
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
        text_enabled.get(),
        material_id.get(),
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
    text_enabled: RwSignal<bool>,
    material_id: RwSignal<Option<u32>>,
    preview: Memo<PreviewState>,
) -> impl IntoView {
    let export_status = RwSignal::new(None::<ExportStatus>);
    let material_error = RwSignal::new(None::<String>);
    // Catalog embedded at compile time; a parse failure is practically
    // impossible, but it must surface as an actionable German UI error
    // instead of a silently empty select. The technical detail goes to
    // the browser console, the user sees the actionable message.
    let catalog = m1_material_catalog();
    let catalog_error = catalog.as_ref().err().map(|error| {
        leptos::logging::error!("embedded material catalog is invalid: {error}");
        "Der Materialkatalog konnte nicht geladen werden. \
         Bitte die Seite neu laden und es erneut versuchen."
            .to_string()
    });
    let catalog_failed = catalog_error.is_some();
    let materials = catalog.unwrap_or_default();

    let on_export_xcs = move |_| {
        handle_export(
            export_status,
            place,
            span_m,
            width_input,
            map_state,
            enabled,
            show_frame,
            text_enabled,
            material_id,
            export::export_xcs,
        );
    };

    let on_export_xs = move |_| {
        handle_export(
            export_status,
            place,
            span_m,
            width_input,
            map_state,
            enabled,
            show_frame,
            text_enabled,
            material_id,
            export::export_xs,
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
            text_enabled,
            material_id,
            export::export_svg,
        );
    };

    view! {
        <section class="card">
            <h2>{"8 · Export"}</h2>
            {move || {
                catalog_error.clone().map(|message| {
                    view! { <p class="error" role="alert">{message}</p> }
                })
            }}
            <label class="width-row material-row">
                <span>{"Material"}</span>
                <select
                    class="material-select"
                    prop:disabled=move || catalog_failed
                    prop:value=move || {
                        material_id.get().map(|id| id.to_string()).unwrap_or_default()
                    }
                    on:change=move |ev| {
                        match parse_material_id(&event_target_value(&ev)) {
                            Ok(id) => {
                                material_id.set(id);
                                material_error.set(None);
                            }
                            Err(message) => material_error.set(Some(message)),
                        }
                    }
                >
                    <option value="">{"— kein Material —"}</option>
                    <For
                        each=move || materials.clone()
                        key=|material: &XcsMaterial| material.id
                        children=move |material: XcsMaterial| {
                            view! {
                                <option value=material.id.to_string()>
                                    {material_option_label(&material)}
                                </option>
                            }
                        }
                    />
                </select>
            </label>
            {move || {
                material_error
                    .get()
                    .map(|message| view! { <p class="error" role="alert">{message}</p> })
            }}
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
                    on:click=on_export_xs
                >
                    {".xs herunterladen"}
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
