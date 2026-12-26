//! Card "Search place": search field, result list, selection.

use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api;
use crate::dto::GeocodeResult;
use crate::model::SearchState;

#[component]
pub fn SearchCard(
    query: RwSignal<String>,
    search_state: RwSignal<SearchState>,
    place: RwSignal<Option<GeocodeResult>>,
) -> impl IntoView {
    // Sequence number used to discard stale search responses.
    let search_seq = RwSignal::new(0u64);

    view! {
        <section class="card">
            <h2>{"Ort suchen"}</h2>
            <form class="search-row" on:submit=move |ev| {
                ev.prevent_default();
                let trimmed = query.get().trim().to_string();
                if trimmed.is_empty() {
                    search_state
                        .set(SearchState::Error("Bitte einen Ortsnamen eingeben.".to_string()));
                    return;
                }
                search_seq.update(|seq| *seq += 1);
                let own_seq = search_seq.get_untracked();
                search_state.set(SearchState::Loading);
                spawn_local(async move {
                    let result = api::geocode(&trimmed).await;
                    if search_seq.get_untracked() != own_seq {
                        return;
                    }
                    search_state
                        .set(match result {
                            Ok(results) => SearchState::Results(results),
                            Err(message) => SearchState::Error(message),
                        });
                });
            }>
                <input
                    type="text"
                    placeholder="z. B. Berlin"
                    aria-label="Ortsname"
                    prop:value=move || query.get()
                    on:input=move |ev| query.set(event_target_value(&ev))
                />
                <button type="submit" class="primary">
                    {"Suchen"}
                </button>
            </form>

            {move || match search_state.get() {
                SearchState::Idle => ().into_any(),
                SearchState::Loading => {
                    view! { <p class="hint"><span class="spinner"></span>{"Suche läuft …"}</p> }
                        .into_any()
                }
                SearchState::Error(message) => {
                    view! { <p class="error" role="alert">{message}</p> }.into_any()
                }
                SearchState::Results(results) => {
                    if results.is_empty() {
                        view! { <p class="hint">{"Keine Treffer. Bitte anderen Suchbegriff versuchen."}</p> }
                            .into_any()
                    } else {
                        view! {
                            <ul class="results">
                                <For
                                    each=move || results.clone()
                                    key=|result: &GeocodeResult| {
                                        format!(
                                            "{}-{}-{}",
                                            result.display_name, result.lat, result.lon
                                        )
                                    }
                                    children=move |result: GeocodeResult| {
                                        let lat = result.lat;
                                        let lon = result.lon;
                                        let name = result.display_name.clone();
                                        view! {
                                            <li>
                                                <button
                                                    type="button"
                                                    class="result-button"
                                                    class:selected=move || {
                                                        place.get().is_some_and(|p| {
                                                            p.lat == lat && p.lon == lon
                                                        })
                                                    }
                                                    on:click=move |_| place.set(Some(result.clone()))
                                                >
                                                    {name}
                                                </button>
                                            </li>
                                        }
                                    }
                                />
                            </ul>
                        }
                            .into_any()
                    }
                }
            }}

            {move || {
                place.get().map(|selected| {
                    view! {
                        <p class="selected-place">
                            {"Ausgewählt: "}
                            <strong>{selected.display_name.clone()}</strong>
                        </p>
                    }
                })
            }}
        </section>
    }
}
