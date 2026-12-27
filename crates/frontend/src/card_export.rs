//! Card "Export": two-sheet .xcs, .xs and .svg downloads.

use std::collections::HashSet;

use laser_city_shared::layer::Layer;
use laser_city_shared::material::{XcsMaterial, m1_material_catalog};
use laser_city_shared::plaque_font::PlaqueFont;
use leptos::prelude::*;

use crate::dto::GeocodeResult;
use crate::export::{self, CutoutExportFormat};
use crate::model::{
    ExportStatus, MapState, PreviewState, collect_cutout_export_input, material_option_label,
    parse_material_id,
};

const CATALOG_ERROR_MESSAGE: &str = concat!(
    "Der Materialkatalog konnte nicht geladen werden. ",
    "Bitte die Seite neu laden und es erneut versuchen."
);

/// Runs an export and reports both filenames or the actionable failure.
#[allow(clippy::too_many_arguments)]
fn handle_export(
    status: RwSignal<Option<ExportStatus>>,
    place: RwSignal<Option<GeocodeResult>>,
    span_width_input: RwSignal<String>,
    span_height_input: RwSignal<String>,
    width_input: RwSignal<String>,
    map_state: RwSignal<MapState>,
    enabled: RwSignal<HashSet<Layer>>,
    width_factor_input: RwSignal<String>,
    frame_width_input: RwSignal<String>,
    city_name_enabled: RwSignal<bool>,
    plaque_font: RwSignal<PlaqueFont>,
    material_id: RwSignal<Option<u32>>,
    format: CutoutExportFormat,
) {
    status.set(None);
    let result = collect_cutout_export_input(
        place.get_untracked().as_ref(),
        &width_input.get_untracked(),
        &span_width_input.get_untracked(),
        &span_height_input.get_untracked(),
        &map_state.get_untracked(),
        &enabled.get_untracked(),
        &width_factor_input.get_untracked(),
        &frame_width_input.get_untracked(),
        city_name_enabled.get_untracked(),
        plaque_font.get_untracked(),
        material_id.get_untracked(),
    )
    .and_then(|input| export::export_cutout(&input, format));
    status.set(Some(match result {
        Ok(pair) => ExportStatus::Success {
            top_filename: pair.top.filename,
            backing_filename: pair.backing.filename,
            warnings: pair.warnings,
        },
        Err(message) => ExportStatus::Error(message),
    }));
}

#[component]
pub fn ExportCard(
    place: RwSignal<Option<GeocodeResult>>,
    span_width_input: RwSignal<String>,
    span_height_input: RwSignal<String>,
    width_input: RwSignal<String>,
    map_state: RwSignal<MapState>,
    enabled: RwSignal<HashSet<Layer>>,
    width_factor_input: RwSignal<String>,
    frame_width_input: RwSignal<String>,
    city_name_enabled: RwSignal<bool>,
    plaque_font: RwSignal<PlaqueFont>,
    material_id: RwSignal<Option<u32>>,
    preview: ReadSignal<PreviewState>,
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
        CATALOG_ERROR_MESSAGE.to_string()
    });
    let catalog_failed = catalog_error.is_some();
    let materials = catalog.unwrap_or_default();

    let on_export_xcs = move |_| {
        handle_export(
            export_status,
            place,
            span_width_input,
            span_height_input,
            width_input,
            map_state,
            enabled,
            width_factor_input,
            frame_width_input,
            city_name_enabled,
            plaque_font,
            material_id,
            CutoutExportFormat::Xcs,
        );
    };

    let on_export_xs = move |_| {
        handle_export(
            export_status,
            place,
            span_width_input,
            span_height_input,
            width_input,
            map_state,
            enabled,
            width_factor_input,
            frame_width_input,
            city_name_enabled,
            plaque_font,
            material_id,
            CutoutExportFormat::Xs,
        );
    };

    let on_export_svg = move |_| {
        handle_export(
            export_status,
            place,
            span_width_input,
            span_height_input,
            width_input,
            map_state,
            enabled,
            width_factor_input,
            frame_width_input,
            city_name_enabled,
            plaque_font,
            material_id,
            CutoutExportFormat::Svg,
        );
    };

    view! {
        <section class="card">
            <h2>{"Export"}</h2>
            {move || {
                catalog_error.clone().map(|message| {
                    view! { <p class="error" role="alert">{message}</p> }
                })
            }}
            <label class="width-row material-row">
                <span>{"Material Oberseite"}</span>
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
                    <option value="">{"— Standard: 3 mm Lindensperrholz —"}</option>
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
            <p class="hint">
                {"Oberseite standardmäßig ID 1 (3 mm Lindensperrholz). Rückseite fest: Wellpappe ID 1424, 3,5 mm, je Seite 1 mm kleiner."}
            </p>
            <div class="export-row">
                <button
                    type="button"
                    class="primary"
                    prop:disabled=move || !matches!(preview.get(), PreviewState::Ready(_))
                    on:click=on_export_xcs
                >
                    {".xcs-Paar herunterladen"}
                </button>
                <button
                    type="button"
                    class="secondary"
                    prop:disabled=move || !matches!(preview.get(), PreviewState::Ready(_))
                    on:click=on_export_xs
                >
                    {".xs-Paar herunterladen"}
                </button>
                <button
                    type="button"
                    class="secondary"
                    prop:disabled=move || !matches!(preview.get(), PreviewState::Ready(_))
                    on:click=on_export_svg
                >
                    {".svg-Paar herunterladen"}
                </button>
            </div>
            <p class="hint">
                {"XCS ist für die xTool M1 (10 W) voreingestellt. Der Browser kann nach der Erlaubnis für mehrere Downloads fragen; bitte beide Dateien zulassen."}
            </p>
            <p class="hint">
                {"Zur 3D-Vorschau in xTool Studio: Sie zeigt Material-Tiefenschnitte (Oben/Mitte/Unten) und kann laut xTool erheblich vom Endergebnis abweichen. Unsere 3D-Vorschau zeigt das beabsichtigte Endprodukt aus denselben Schnittdaten wie dieser Export."}
            </p>
            {move || {
                export_status.get().map(|status| match status {
                    ExportStatus::Success {
                        top_filename,
                        backing_filename,
                        warnings,
                    } => {
                        view! {
                            <div class="export-result" role="status">
                                <p class="success">
                                    {format!("{top_filename} und {backing_filename} heruntergeladen.")}
                                </p>
                                {warnings
                                    .into_iter()
                                    .map(|warning| view! { <p class="warning">{warning}</p> })
                                    .collect_view()}
                            </div>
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn given_catalog_failure_when_displaying_error_then_message_has_no_literal_backslash() {
        assert_eq!(
            CATALOG_ERROR_MESSAGE,
            "Der Materialkatalog konnte nicht geladen werden. Bitte die Seite neu laden und es erneut versuchen."
        );
    }
}
