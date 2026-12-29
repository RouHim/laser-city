//! Card "Export": two-sheet .xcs, .xs and .svg downloads.

use std::collections::HashSet;

use laser_city_shared::layer::Layer;
use laser_city_shared::material::{XcsMaterial, find_material, m1_material_catalog};
use laser_city_shared::plaque_font::PlaqueFont;
use leptos::prelude::*;

use crate::card_settings::NumberField;
use crate::dto::GeocodeResult;
use crate::export::{self, CutoutExportFormat};
use crate::model::{
    DEFAULT_THICKNESS_MM, ExportStatus, MapState, PreviewState, collect_cutout_export_input,
    format_de_number, material_option_label, material_thickness_warning, parse_material_id,
    parse_thickness_mm,
};

const CATALOG_ERROR_MESSAGE: &str = concat!(
    "Der Materialkatalog konnte nicht geladen werden. ",
    "Bitte die Seite neu laden und es erneut versuchen."
);
const THICKNESS_PRESETS: [f64; 3] = [1.5, 3.0, 6.0];

/// What an export click produces: a laser pair or the single STL file.
#[derive(Clone, Copy)]
enum ExportCommand {
    Pair(CutoutExportFormat),
    Stl,
}

/// Runs an export and reports both filenames or the actionable failure.
#[allow(clippy::too_many_arguments)]
fn handle_export(
    status: RwSignal<Option<ExportStatus>>,
    place: RwSignal<Option<GeocodeResult>>,
    span_width_input: RwSignal<String>,
    height_input: RwSignal<String>,
    width_input: RwSignal<String>,
    map_state: RwSignal<MapState>,
    enabled: RwSignal<HashSet<Layer>>,
    width_factor_input: RwSignal<String>,
    frame_width_input: RwSignal<String>,
    city_name_enabled: RwSignal<bool>,
    plaque_font: RwSignal<PlaqueFont>,
    material_id: RwSignal<Option<u32>>,
    thickness_input: RwSignal<String>,
    mirror_stl: RwSignal<bool>,
    plaque_offset_y_input: RwSignal<String>,
    command: ExportCommand,
) {
    status.set(None);
    let result = collect_cutout_export_input(
        place.get_untracked().as_ref(),
        &width_input.get_untracked(),
        &span_width_input.get_untracked(),
        &height_input.get_untracked(),
        &map_state.get_untracked(),
        &enabled.get_untracked(),
        &width_factor_input.get_untracked(),
        &frame_width_input.get_untracked(),
        city_name_enabled.get_untracked(),
        plaque_font.get_untracked(),
        material_id.get_untracked(),
        &thickness_input.get_untracked(),
        mirror_stl.get_untracked(),
        &plaque_offset_y_input.get_untracked(),
    )
    .and_then(|input| match command {
        ExportCommand::Pair(format) => {
            export::export_cutout(&input, format).map(|pair| ExportStatus::Success {
                top_filename: pair.top.filename,
                backing_filename: pair.backing.filename,
                warnings: pair.warnings,
            })
        }
        ExportCommand::Stl => export::export_stl(&input).map(|export| ExportStatus::Single {
            filename: export.file.filename,
            warnings: export.warnings,
        }),
    });
    status.set(Some(result.unwrap_or_else(ExportStatus::Error)));
}

#[component]
pub fn ExportCard(
    place: RwSignal<Option<GeocodeResult>>,
    span_width_input: RwSignal<String>,
    height_input: RwSignal<String>,
    width_input: RwSignal<String>,
    map_state: RwSignal<MapState>,
    enabled: RwSignal<HashSet<Layer>>,
    width_factor_input: RwSignal<String>,
    frame_width_input: RwSignal<String>,
    city_name_enabled: RwSignal<bool>,
    plaque_font: RwSignal<PlaqueFont>,
    material_id: RwSignal<Option<u32>>,
    thickness_input: RwSignal<String>,
    mirror_stl: RwSignal<bool>,
    plaque_offset_y_input: RwSignal<String>,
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
            height_input,
            width_input,
            map_state,
            enabled,
            width_factor_input,
            frame_width_input,
            city_name_enabled,
            plaque_font,
            material_id,
            thickness_input,
            mirror_stl,
            plaque_offset_y_input,
            ExportCommand::Pair(CutoutExportFormat::Xcs),
        );
    };

    let on_export_xs = move |_| {
        handle_export(
            export_status,
            place,
            span_width_input,
            height_input,
            width_input,
            map_state,
            enabled,
            width_factor_input,
            frame_width_input,
            city_name_enabled,
            plaque_font,
            material_id,
            thickness_input,
            mirror_stl,
            plaque_offset_y_input,
            ExportCommand::Pair(CutoutExportFormat::Xs),
        );
    };

    let on_export_svg = move |_| {
        handle_export(
            export_status,
            place,
            span_width_input,
            height_input,
            width_input,
            map_state,
            enabled,
            width_factor_input,
            frame_width_input,
            city_name_enabled,
            plaque_font,
            material_id,
            thickness_input,
            mirror_stl,
            plaque_offset_y_input,
            ExportCommand::Pair(CutoutExportFormat::Svg),
        );
    };

    let on_export_stl = move |_| {
        handle_export(
            export_status,
            place,
            span_width_input,
            height_input,
            width_input,
            map_state,
            enabled,
            width_factor_input,
            frame_width_input,
            city_name_enabled,
            plaque_font,
            material_id,
            thickness_input,
            mirror_stl,
            plaque_offset_y_input,
            ExportCommand::Stl,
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
                                if let Some(material) = id.and_then(find_material) {
                                    thickness_input.set(format_de_number(material.thickness_mm));
                                } else if id.is_none() {
                                    thickness_input.set(format_de_number(DEFAULT_THICKNESS_MM));
                                }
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
            <NumberField
                aria_label="Materialdicke in Millimetern"
                unit="mm"
                input=thickness_input
                parse=parse_thickness_mm
                presets=THICKNESS_PRESETS
                label="Materialdicke"
            />
            {move || {
                let material = material_id.get().and_then(find_material);
                let warning = parse_thickness_mm(&thickness_input.get())
                    .ok()
                    .and_then(|thickness_mm| {
                        material_thickness_warning(material.as_ref(), thickness_mm)
                    });
                warning.map(|message| view! { <p class="warning" role="status">{message}</p> })
            }}
            <p class="hint">
                {"Die Materialauswahl setzt die Dicke als veränderbares Preset; danach gilt der manuelle Wert für Vorschau, Laser und STL. Oberseite standardmäßig ID 1 (3 mm Lindensperrholz). Rückseite fest: Wellpappe ID 1424, 3,5 mm, je Seite 1 mm kleiner."}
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
                <button
                    type="button"
                    class="secondary"
                    prop:disabled=move || !matches!(preview.get(), PreviewState::Ready(_))
                    on:click=on_export_stl
                >
                    {"STL herunterladen"}
                </button>
                <label class="check-row">
                    <input
                        type="checkbox"
                        prop:checked=move || mirror_stl.get()
                        on:change=move |ev| mirror_stl.set(event_target_checked(&ev))
                    />
                    <span>{"STL für die glatte Druckbettseite spiegeln"}</span>
                </label>
            </div>
            <p class="hint">
                {"STL ist die Oberseite als 3D-Druckdatei (Binary STL, mm) in der eingestellten Materialdicke; die Rückseite kommt aus dem Bilderrahmen (Rückwand), nicht aus dem Druck. Der Haken spiegelt nur die STL horizontal und speichert sie als …-top-mirrored.stl; Vorschau und Laser-Exporte bleiben ungespiegelt."}
            </p>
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
                    ExportStatus::Single {
                        filename,
                        warnings,
                    } => {
                        view! {
                            <div class="export-result" role="status">
                                <p class="success">
                                    {format!("{filename} heruntergeladen.")}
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
