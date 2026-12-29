use std::collections::HashSet;

use laser_city_shared::layer::Layer;
use laser_city_shared::plaque_font::PlaqueFont;

const DEFAULT_MATERIAL_ID: u32 = 1;

#[derive(Clone, Debug, PartialEq)]
pub struct SharedPlace {
    pub display_name: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UrlConfig {
    pub place: Option<SharedPlace>,
    pub span_width_m: f64,
    pub width_mm: f64,
    pub height_mm: f64,
    pub enabled: HashSet<Layer>,
    pub width_factor: f64,
    pub frame_width_mm: f64,
    pub city_name_enabled: bool,
    pub plaque_font: PlaqueFont,
    pub material_id: u32,
    pub thickness_mm: f64,
    pub mirror_stl: bool,
    pub plaque_offset_y_mm: f64,
}

impl Default for UrlConfig {
    fn default() -> Self {
        Self {
            place: None,
            span_width_m: 2000.0,
            width_mm: 200.0,
            height_mm: 200.0,
            enabled: crate::model::default_enabled_layers(),
            width_factor: 1.0,
            frame_width_mm: 6.0,
            city_name_enabled: true,
            plaque_font: PlaqueFont::default(),
            material_id: DEFAULT_MATERIAL_ID,
            thickness_mm: crate::model::DEFAULT_THICKNESS_MM,
            mirror_stl: false,
            plaque_offset_y_mm: 0.0,
        }
    }
}

fn validate_config(config: &UrlConfig) -> Result<(), String> {
    if config.enabled.is_empty() {
        return Err("Bitte mindestens einen Layer aktivieren.".to_string());
    }
    let _ = crate::model::resolve_material(Some(config.material_id))?;
    crate::model::validate_thickness_mm(config.thickness_mm)?;
    crate::model::validate_plaque_offset_y_mm(config.plaque_offset_y_mm)?;
    // The derived excerpt height is validated for every config, with or
    // without a place: a place-less shared URL must not canonicalize an
    // impossible aspect either.
    let span_height_m =
        crate::model::derive_span_height_m(config.span_width_m, config.width_mm, config.height_mm)?;
    if let Some(place) = &config.place {
        if place.display_name.trim().is_empty() {
            return Err("Der Ortsname in der geteilten URL darf nicht leer sein.".to_string());
        }
        if !place.lon.is_finite() || place.lon.abs() > 180.0 {
            return Err(format!(
                "Längengrad {} ist ungültig: bitte einen Wert zwischen -180 und 180 eingeben.",
                place.lon
            ));
        }
        let _ = crate::model::build_bbox_around(
            place.lat,
            place.lon,
            config.span_width_m,
            span_height_m,
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn config_from_raw(
    place: Option<SharedPlace>,
    span_width_raw: &str,
    width_raw: &str,
    height_raw: &str,
    enabled: &HashSet<Layer>,
    width_factor_raw: &str,
    frame_width_raw: &str,
    city_name_enabled: bool,
    plaque_font: PlaqueFont,
    material_id: Option<u32>,
    thickness_raw: &str,
    mirror_stl: bool,
    plaque_offset_y_raw: &str,
) -> Result<UrlConfig, String> {
    let config = UrlConfig {
        place,
        span_width_m: crate::model::parse_span_m(span_width_raw)?,
        width_mm: crate::model::parse_width_mm(width_raw)?,
        height_mm: crate::model::parse_height_mm(height_raw)?,
        enabled: enabled.clone(),
        width_factor: crate::model::parse_width_factor(width_factor_raw)?,
        frame_width_mm: crate::model::parse_frame_width_mm(frame_width_raw)?,
        city_name_enabled,
        plaque_font,
        material_id: material_id.unwrap_or(DEFAULT_MATERIAL_ID),
        thickness_mm: crate::model::parse_thickness_mm(thickness_raw)?,
        mirror_stl,
        plaque_offset_y_mm: crate::model::parse_plaque_offset_y_mm(plaque_offset_y_raw)?,
    };
    validate_config(&config)?;
    Ok(config)
}

fn parse_coordinate(raw: &str, label: &str) -> Result<f64, String> {
    let normalized = raw.trim().replace(',', ".");
    let value = normalized
        .parse::<f64>()
        .map_err(|_| format!("„{raw}“ ist kein gültiger {label}."))?;
    if !value.is_finite() {
        return Err(format!("„{raw}“ ist kein gültiger {label}."));
    }
    Ok(value)
}

fn parse_layer(raw: &str) -> Result<Layer, String> {
    Layer::ALL
        .iter()
        .copied()
        .find(|layer| layer.id_slug() == raw)
        .ok_or_else(|| format!("„{raw}“ ist kein gültiger Layer in der geteilten URL."))
}

fn is_config_key(key: &str) -> bool {
    matches!(
        key,
        "v" | "lat"
            | "lon"
            | "name"
            | "span_width"
            | "span_height"
            | "width_mm"
            | "height_mm"
            | "layers"
            | "width_factor"
            | "frame_width_mm"
            | "city_name"
            | "font"
            | "material"
            | "thickness_mm"
            | "mirror_stl"
            | "plaque_offset_y_mm"
    )
}

pub fn parse_query(query: &str) -> Result<Option<UrlConfig>, String> {
    let query = query.strip_prefix('?').unwrap_or(query);
    let mut config = UrlConfig::default();
    let mut lat = None;
    let mut lon = None;
    let mut name = None;
    let mut has_config = false;
    let mut seen_keys = HashSet::new();

    for (key, value) in form_urlencoded::parse(query.as_bytes()) {
        if is_config_key(key.as_ref()) {
            has_config = true;
            if !seen_keys.insert(key.clone().into_owned()) {
                return Err(format!(
                    "Der Parameter „{key}“ darf in der geteilten URL nur einmal vorkommen."
                ));
            }
        }
        match key.as_ref() {
            "v" => {
                if value.as_ref() != "2" {
                    return Err(format!(
                        "Die Version „{value}“ der geteilten URL wird nicht unterstützt."
                    ));
                }
            }
            "lat" => lat = Some(parse_coordinate(value.as_ref(), "Breitengrad")?),
            "lon" => lon = Some(parse_coordinate(value.as_ref(), "Längengrad")?),
            "name" => name = Some(value.into_owned()),
            "span_width" => {
                config.span_width_m = crate::model::parse_span_m(value.as_ref())?;
            }
            "span_height" => {
                return Err(
                    "Der Parameter „span_height“ der geteilten URL wird nicht mehr unterstützt: die Ausschnitt-Höhe ergibt sich aus „width_mm“ und „height_mm“."
                        .to_string(),
                );
            }
            "width_mm" => config.width_mm = crate::model::parse_width_mm(value.as_ref())?,
            "height_mm" => config.height_mm = crate::model::parse_height_mm(value.as_ref())?,
            "layers" => {
                config.enabled = value
                    .as_ref()
                    .split(',')
                    .map(parse_layer)
                    .collect::<Result<HashSet<_>, String>>()?;
            }
            "width_factor" => {
                config.width_factor = crate::model::parse_width_factor(value.as_ref())?;
            }
            "frame_width_mm" => {
                config.frame_width_mm = crate::model::parse_frame_width_mm(value.as_ref())?;
            }
            "city_name" => {
                config.city_name_enabled = match value.as_ref() {
                    "true" => true,
                    "false" => false,
                    other => {
                        return Err(format!(
                            "„{other}“ ist kein gültiger Wert für „city_name“; erwartet wird true oder false."
                        ));
                    }
                };
            }
            "font" => {
                config.plaque_font = PlaqueFont::from_slug(value.as_ref()).ok_or_else(|| {
                    format!("„{value}“ ist keine gültige Schrift in der geteilten URL.")
                })?;
            }
            "material" => {
                config.material_id = value.as_ref().parse::<u32>().map_err(|_| {
                    format!("„{value}“ ist keine gültige Material-ID in der geteilten URL.")
                })?;
            }
            "thickness_mm" => {
                config.thickness_mm = crate::model::parse_thickness_mm(value.as_ref())?;
            }
            "mirror_stl" => {
                config.mirror_stl = match value.as_ref() {
                    "true" => true,
                    "false" => false,
                    other => {
                        return Err(format!(
                            "„{other}“ ist kein gültiger Wert für „mirror_stl“; erwartet wird true oder false."
                        ));
                    }
                };
            }
            "plaque_offset_y_mm" => {
                config.plaque_offset_y_mm = crate::model::parse_plaque_offset_y_mm(value.as_ref())?;
            }
            _ => {}
        }
    }

    if !has_config {
        return Ok(None);
    }
    config.place = match (lat, lon, name) {
        (None, None, None) => None,
        (Some(lat), Some(lon), Some(display_name)) if !display_name.trim().is_empty() => {
            Some(SharedPlace {
                display_name,
                lat,
                lon,
            })
        }
        _ => {
            return Err(
                "Der geteilten URL fehlt eine vollständige Ortsangabe aus „lat“, „lon“ und einem nicht leeren „name“."
                    .to_string(),
            );
        }
    };
    validate_config(&config)?;
    Ok(Some(config))
}

fn format_coordinate(value: f64) -> String {
    let formatted = format!("{value:.6}");
    let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn serialize_query(config: &UrlConfig, current_query: &str) -> Result<String, String> {
    validate_config(config)?;
    let defaults = UrlConfig::default();
    let current_query = current_query.strip_prefix('?').unwrap_or(current_query);
    let mut foreign_query = String::new();
    for segment in current_query.split('&') {
        if segment.is_empty() {
            continue;
        }
        let is_known = form_urlencoded::parse(segment.as_bytes())
            .next()
            .is_some_and(|(key, _)| is_config_key(key.as_ref()));
        if !is_known {
            if !foreign_query.is_empty() {
                foreign_query.push('&');
            }
            foreign_query.push_str(segment);
        }
    }
    let mut serializer = form_urlencoded::Serializer::new(String::new());
    serializer.append_pair("v", "2");
    if let Some(place) = &config.place {
        serializer.append_pair("lat", &format_coordinate(place.lat));
        serializer.append_pair("lon", &format_coordinate(place.lon));
        serializer.append_pair("name", &place.display_name);
    }
    if config.span_width_m != defaults.span_width_m {
        serializer.append_pair("span_width", &config.span_width_m.to_string());
    }
    if config.width_mm != defaults.width_mm {
        serializer.append_pair("width_mm", &config.width_mm.to_string());
    }
    if config.height_mm != defaults.height_mm {
        serializer.append_pair("height_mm", &config.height_mm.to_string());
    }
    if config.enabled != defaults.enabled {
        let layers = Layer::ALL
            .iter()
            .filter(|layer| config.enabled.contains(layer))
            .map(|layer| layer.id_slug())
            .collect::<Vec<_>>()
            .join(",");
        serializer.append_pair("layers", &layers);
    }
    if config.width_factor != defaults.width_factor {
        serializer.append_pair("width_factor", &config.width_factor.to_string());
    }
    if config.frame_width_mm != defaults.frame_width_mm {
        serializer.append_pair("frame_width_mm", &config.frame_width_mm.to_string());
    }
    if !config.city_name_enabled {
        serializer.append_pair("city_name", "false");
    }
    if config.plaque_font != defaults.plaque_font {
        serializer.append_pair("font", config.plaque_font.id_slug());
    }
    if config.material_id != defaults.material_id {
        serializer.append_pair("material", &config.material_id.to_string());
    }
    if config.thickness_mm != defaults.thickness_mm {
        serializer.append_pair("thickness_mm", &config.thickness_mm.to_string());
    }
    if config.mirror_stl {
        serializer.append_pair("mirror_stl", "true");
    }
    if config.plaque_offset_y_mm != defaults.plaque_offset_y_mm {
        serializer.append_pair("plaque_offset_y_mm", &config.plaque_offset_y_mm.to_string());
    }
    let config_query = serializer.finish();
    if foreign_query.is_empty() {
        Ok(config_query)
    } else {
        Ok(format!("{foreign_query}&{config_query}"))
    }
}

#[cfg(target_arch = "wasm32")]
pub fn read_browser_query() -> Result<String, String> {
    let window = web_sys::window().ok_or_else(|| {
        "Die Adresszeile ist nicht verfügbar. Bitte lade die Seite neu.".to_string()
    })?;
    let search = window.location().search().map_err(|error| {
        leptos::logging::error!("reading location.search failed: {error:?}");
        "Die Adresszeile konnte nicht gelesen werden. Bitte lade die Seite neu.".to_string()
    })?;
    Ok(search
        .strip_prefix('?')
        .unwrap_or(search.as_str())
        .to_string())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn read_browser_query() -> Result<String, String> {
    Ok(String::new())
}

#[cfg(target_arch = "wasm32")]
pub fn replace_browser_query(query: &str) -> Result<(), String> {
    let window = web_sys::window().ok_or_else(|| {
        "Die Adresszeile ist nicht verfügbar. Bitte lade die Seite neu.".to_string()
    })?;
    let href = window.location().href().map_err(|error| {
        leptos::logging::error!("reading location.href failed: {error:?}");
        "Die Adresszeile konnte nicht gelesen werden. Bitte lade die Seite neu.".to_string()
    })?;
    let url = web_sys::Url::new(&href).map_err(|error| {
        leptos::logging::error!("parsing location.href failed: {error:?}");
        "Die Adresszeile konnte nicht gelesen werden. Bitte lade die Seite neu.".to_string()
    })?;
    let search = if query.is_empty() {
        String::new()
    } else {
        format!("?{query}")
    };
    url.set_search(&search);
    let target = url.href();
    window
        .history()
        .map_err(|error| {
            leptos::logging::error!("reading history failed: {error:?}");
            "Die Adresszeile konnte nicht aktualisiert werden. Bitte lade die Seite neu und versuche es erneut.".to_string()
        })?
        .replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&target))
        .map_err(|error| {
            leptos::logging::error!("replaceState failed: {error:?}");
            "Die Adresszeile konnte nicht aktualisiert werden. Bitte lade die Seite neu und versuche es erneut.".to_string()
        })
}

#[cfg(not(target_arch = "wasm32"))]
pub fn replace_browser_query(_query: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use laser_city_shared::layer::Layer;

    use super::*;

    fn full_config() -> UrlConfig {
        UrlConfig {
            place: Some(SharedPlace {
                display_name: "Berlin, Deutschland".to_string(),
                lat: 52.52,
                lon: 13.405,
            }),
            span_width_m: 2500.0,
            width_mm: 250.0,
            height_mm: 180.0,
            enabled: HashSet::from([Layer::Parks, Layer::Roads, Layer::Water]),
            width_factor: 1.5,
            frame_width_mm: 8.0,
            city_name_enabled: false,
            plaque_font: PlaqueFont::DejaVuSerif,
            material_id: 174,
            thickness_mm: 4.25,
            mirror_stl: true,
            plaque_offset_y_mm: 12.5,
        }
    }

    fn default_config() -> UrlConfig {
        UrlConfig {
            place: None,
            span_width_m: 2000.0,
            width_mm: 200.0,
            height_mm: 200.0,
            enabled: HashSet::from([Layer::Roads, Layer::Water]),
            width_factor: 1.0,
            frame_width_mm: 6.0,
            city_name_enabled: true,
            plaque_font: PlaqueFont::default(),
            material_id: 1,
            thickness_mm: 3.0,
            mirror_stl: false,
            plaque_offset_y_mm: 0.0,
        }
    }

    #[test]
    fn given_default_config_without_place_when_serializing_then_only_version_remains() {
        let query = serialize_query(&default_config(), "").expect("valid config");

        assert_eq!(query, "v=2");
    }

    #[test]
    fn given_complete_config_when_serializing_then_emits_canonical_readable_query() {
        let query = serialize_query(&full_config(), "").expect("valid config");

        assert_eq!(
            query,
            "v=2&lat=52.52&lon=13.405&name=Berlin%2C+Deutschland&span_width=2500&width_mm=250&height_mm=180&layers=roads%2Cwater%2Cparks&width_factor=1.5&frame_width_mm=8&city_name=false&font=dejavu-serif&material=174&thickness_mm=4.25&mirror_stl=true&plaque_offset_y_mm=12.5"
        );
    }

    #[test]
    fn given_font_param_when_parsing_then_resolves_slug_and_rejects_unknown() {
        let parsed = parse_query("v=2&font=allerta")
            .expect("valid font URL")
            .expect("configuration present");
        assert_eq!(parsed.plaque_font, PlaqueFont::AllertaStencil);
        assert_eq!(
            serialize_query(&parsed, "v=2&font=allerta").expect("canonical URL"),
            "v=2&font=allerta"
        );

        // The default font is omitted from the canonical query.
        let default_font = parse_query("v=2&font=stardos-bold")
            .expect("valid font URL")
            .expect("configuration present");
        assert_eq!(default_font.plaque_font, PlaqueFont::default());
        assert_eq!(
            serialize_query(&default_font, "v=2&font=stardos-bold").expect("canonical URL"),
            "v=2"
        );

        let message = parse_query("v=2&font=comic-sans").expect_err("unknown font must fail");
        assert!(message.contains("Schrift"), "{message}");
    }

    #[test]
    fn given_serialized_complete_config_when_parsing_then_roundtrip_preserves_config() {
        let config = full_config();
        let query = serialize_query(&config, "").expect("serializable config");

        let parsed = parse_query(&query)
            .expect("valid shared URL")
            .expect("configuration present");

        assert_eq!(parsed, config);
    }

    #[test]
    fn given_query_without_config_when_parsing_then_returns_no_configuration() {
        for query in ["", "?", "utm_source=newsletter"] {
            assert_eq!(parse_query(query).expect("valid query"), None, "{query}");
        }
    }

    #[test]
    fn given_config_without_version_when_parsing_then_uses_current_version() {
        let query = "lat=52.52&lon=13.405&name=Berlin";
        let parsed = parse_query(query)
            .expect("version-less config uses the current version")
            .expect("configuration present");

        assert_eq!(parsed.place.as_ref().expect("place").lat, 52.52);
        assert_eq!(
            serialize_query(&parsed, query).expect("canonical current-version URL"),
            "v=2&lat=52.52&lon=13.405&name=Berlin"
        );
    }

    #[test]
    fn given_unsupported_version_when_parsing_then_rejects_url() {
        let message = parse_query("v=1&span_width=2500").expect_err("unsupported URL must fail");

        assert!(message.contains("Version"), "{message}");
    }

    #[test]
    fn given_removed_span_height_param_when_parsing_then_rejects_and_drops_it() {
        let message = parse_query("v=2&span_height=1800").expect_err("removed param must fail");

        assert!(message.contains("span_height"), "{message}");
        // The canonical URL must not preserve the removed parameter.
        assert_eq!(
            serialize_query(&default_config(), "v=2&span_height=1800").expect("valid config"),
            "v=2"
        );
    }

    #[test]
    fn given_place_less_config_with_impossible_aspect_when_parsing_then_rejects_derived_height() {
        // Derived excerpt height: 5000 m * 1000 mm / 100 mm = 50000 m.
        let message = parse_query("v=2&span_width=5000&width_mm=100&height_mm=1000")
            .expect_err("derived height above the maximum must fail");

        assert!(message.contains("5000"), "{message}");
    }

    #[test]
    fn given_existing_foreign_params_when_serializing_then_preserves_them_and_replaces_known_keys()
    {
        let query = serialize_query(
            &default_config(),
            "utm_source=newsletter&span_width=9999&utm_medium=email",
        )
        .expect("valid config");

        assert_eq!(query, "utm_source=newsletter&utm_medium=email&v=2");
    }

    #[test]
    fn given_raw_foreign_segments_when_serializing_then_preserves_their_exact_encoding() {
        let query = serialize_query(
            &default_config(),
            "foo&space=a%20b&v=2&plus=a+b&span_width=9999",
        )
        .expect("valid config");

        assert_eq!(query, "foo&space=a%20b&plus=a+b&v=2");
    }

    #[test]
    fn given_incomplete_place_when_parsing_then_rejects_whole_url() {
        for query in [
            "v=2&lat=52.52",
            "v=2&lon=13.405",
            "v=2&name=Berlin",
            "v=2&lat=52.52&lon=13.405",
            "v=2&lat=52.52&lon=13.405&name=",
        ] {
            let message = parse_query(query).expect_err("incomplete place must fail");
            assert!(message.contains("Ort"), "{message}");
        }
    }

    #[test]
    fn given_duplicate_known_param_when_parsing_then_rejects_url() {
        let message = parse_query("v=2&span_width=2000&span_width=2500")
            .expect_err("ambiguous parameter must fail");

        assert!(message.contains("span_width"), "{message}");
        assert!(message.contains("einmal"), "{message}");
    }

    #[test]
    fn given_raw_ui_values_when_building_config_then_matches_typed_config() {
        let config = config_from_raw(
            full_config().place,
            "2500",
            "250",
            "180",
            &HashSet::from([Layer::Parks, Layer::Roads, Layer::Water]),
            "1,5",
            "8",
            false,
            PlaqueFont::DejaVuSerif,
            Some(174),
            "4.25",
            true,
            "12.5",
        )
        .expect("valid raw values");

        assert_eq!(config, full_config());
    }

    #[test]
    fn given_no_enabled_layers_when_using_config_interfaces_then_rejects_config() {
        let mut config = default_config();
        config.enabled.clear();

        let serialize_error = serialize_query(&config, "").expect_err("empty layers must fail");
        let raw_error = config_from_raw(
            None,
            "2000",
            "200",
            "200",
            &HashSet::new(),
            "1",
            "6",
            true,
            PlaqueFont::default(),
            Some(1),
            "3",
            false,
            "0",
        )
        .expect_err("empty layers must fail");

        for message in [serialize_error, raw_error] {
            assert!(message.contains("mindestens einen Layer"), "{message}");
        }
        assert!(parse_query("v=2&layers=").is_err());
    }

    #[test]
    fn given_unknown_material_when_using_config_interfaces_then_rejects_config() {
        let mut config = default_config();
        config.material_id = 999_999;

        let serialize_error = serialize_query(&config, "").expect_err("unknown material");
        let raw_error = config_from_raw(
            None,
            "2000",
            "200",
            "200",
            &HashSet::from([Layer::Roads, Layer::Water]),
            "1",
            "6",
            true,
            PlaqueFont::default(),
            Some(999_999),
            "3",
            false,
            "0",
        )
        .expect_err("unknown material");
        let parse_error = parse_query("v=2&material=999999").expect_err("unknown material");

        for message in [serialize_error, raw_error, parse_error] {
            assert!(message.contains("Material"), "{message}");
            assert!(message.contains("999999"), "{message}");
        }
    }

    #[test]
    fn given_precise_coordinates_when_serializing_then_rounds_to_six_decimals() {
        let mut config = default_config();
        config.place = Some(SharedPlace {
            display_name: "Berlin".to_string(),
            lat: 52.12345678,
            lon: 13.40500001,
        });

        let query = serialize_query(&config, "").expect("valid coordinates");

        assert_eq!(query, "v=2&lat=52.123457&lon=13.405&name=Berlin");
    }

    #[test]
    fn given_invalid_coordinates_when_using_config_interfaces_then_rejects_config() {
        for (lat, lon) in [(90.0, 13.405), (52.52, 181.0)] {
            let place = Some(SharedPlace {
                display_name: "Berlin".to_string(),
                lat,
                lon,
            });
            let mut config = default_config();
            config.place = place.clone();

            assert!(serialize_query(&config, "").is_err(), "{lat},{lon}");
            assert!(
                config_from_raw(
                    place,
                    "2000",
                    "200",
                    "200",
                    &HashSet::from([Layer::Roads, Layer::Water]),
                    "1",
                    "6",
                    true,
                    PlaqueFont::default(),
                    Some(1),
                    "3",
                    false,
                    "0",
                )
                .is_err(),
                "{lat},{lon}"
            );
            assert!(
                parse_query(&format!("v=2&lat={lat}&lon={lon}&name=Berlin")).is_err(),
                "{lat},{lon}"
            );
        }
    }

    #[test]
    fn given_empty_place_name_when_using_config_interfaces_then_rejects_config() {
        let place = Some(SharedPlace {
            display_name: "  ".to_string(),
            lat: 52.52,
            lon: 13.405,
        });
        let mut config = default_config();
        config.place = place.clone();

        assert!(serialize_query(&config, "").is_err());
        assert!(
            config_from_raw(
                place,
                "2000",
                "200",
                "200",
                &HashSet::from([Layer::Roads, Layer::Water]),
                "1",
                "6",
                true,
                PlaqueFont::default(),
                Some(1),
                "3",
                false,
                "0",
            )
            .is_err()
        );
        assert!(parse_query("v=2&lat=52.52&lon=13.405&name= ").is_err());
    }

    #[test]
    fn given_partial_config_without_place_when_roundtripping_then_preserves_non_defaults() {
        let parsed = parse_query("v=2&span_width=2500")
            .expect("valid partial URL")
            .expect("configuration present");

        assert_eq!(parsed.place, None);
        assert_eq!(parsed.span_width_m, 2500.0);
        assert_eq!(parsed.height_mm, 200.0);
        assert_eq!(
            serialize_query(&parsed, "").expect("serializable partial config"),
            "v=2&span_width=2500"
        );
    }

    #[test]
    fn given_noncanonical_raw_defaults_when_serializing_then_emits_only_version() {
        let config = config_from_raw(
            None,
            "02000",
            "200,0",
            "200,0",
            &HashSet::from([Layer::Water, Layer::Roads]),
            "1,0",
            "6,0",
            true,
            PlaqueFont::default(),
            None,
            "3",
            false,
            "0",
        )
        .expect("valid raw defaults");

        assert_eq!(
            serialize_query(&config, "").expect("serializable defaults"),
            "v=2"
        );
    }

    #[test]
    fn given_thickness_param_when_using_url_config_then_validates_and_roundtrips() {
        let parsed = parse_query("v=2&thickness_mm=4.25")
            .expect("valid thickness URL")
            .expect("configuration present");
        assert_eq!(parsed.thickness_mm, 4.25);
        assert_eq!(
            serialize_query(&parsed, "").expect("canonical thickness URL"),
            "v=2&thickness_mm=4.25"
        );

        for query in [
            "v=2&thickness_mm=0",
            "v=2&thickness_mm=-1",
            "v=2&thickness_mm=NaN",
            "v=2&thickness_mm=abc",
        ] {
            assert!(parse_query(query).is_err(), "{query} must fail");
        }

        let old_url = parse_query("v=2&material=174")
            .expect("old URLs remain valid")
            .expect("configuration present");
        assert_eq!(old_url.thickness_mm, 3.0);
    }

    #[test]
    fn given_print_params_when_using_url_config_then_roundtrip_and_reject_invalid_values() {
        let parsed = parse_query("v=2&mirror_stl=true&plaque_offset_y_mm=10")
            .expect("valid print URL")
            .expect("configuration present");
        assert!(parsed.mirror_stl);
        assert_eq!(parsed.plaque_offset_y_mm, 10.0);
        assert_eq!(
            serialize_query(&parsed, "").expect("canonical print URL"),
            "v=2&mirror_stl=true&plaque_offset_y_mm=10"
        );

        assert!(parse_query("v=2&mirror_stl=yes").is_err());
        assert!(parse_query("v=2&plaque_offset_y_mm=-1").is_err());
        assert!(parse_query("v=2&plaque_offset_y_mm=NaN").is_err());
        let old_url = parse_query("v=2")
            .expect("old URL remains valid")
            .expect("configuration present");
        assert!(!old_url.mirror_stl);
        assert_eq!(old_url.plaque_offset_y_mm, 0.0);
    }

    #[test]
    fn given_minimum_width_factor_when_using_url_config_then_roundtrip_preserves_it() {
        let mut config = default_config();
        config.width_factor = 0.25;

        let query = serialize_query(&config, "").expect("serializable minimum factor");

        assert_eq!(query, "v=2&width_factor=0.25");
        let parsed = parse_query(&query)
            .expect("minimum factor must be accepted")
            .expect("configuration present");
        assert_eq!(parsed.width_factor, 0.25);
        assert!(parse_query("v=2&width_factor=0.24").is_err());
    }
}
