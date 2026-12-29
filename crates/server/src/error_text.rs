//! German, actionable error texts for user-visible messages.
//!
//! UI copy stays German on purpose (project rule: code and comments are
//! English, user-visible strings are German). The mappings live in one
//! place so that handlers and the upstream adapter phrase errors
//! consistently and never embed the English display text of the shared
//! error types.

use laser_city_shared::error::GeoError;
use laser_city_shared::geocoding::GeocodingError;
use laser_city_shared::osm_model::OsmParseError;

/// Maps a [`GeoError`] to an actionable German message.
///
/// Wording is aligned with the frontend so the UI sounds consistent.
pub(crate) fn geo_error_message(error: &GeoError) -> String {
    match error {
        GeoError::LatitudeOutOfRange(lat) => format!(
            "Breitengrad {lat} liegt außerhalb des Web-Mercator-Bereichs (±85,0511°). Bitte einen anderen Ausschnitt wählen."
        ),
        GeoError::InvalidBoundingBox => concat!(
            "Der Kartenausschnitt ist ungültig (Süden muss unter Norden und Westen links von ",
            "Osten liegen). Bitte den Ausschnitt anpassen."
        )
        .to_string(),
        GeoError::InvalidWidthMm(width) => {
            format!("Breite {width} mm ist ungültig: bitte eine positive Zahl eingeben.")
        }
        GeoError::InvalidHeightMm(height) => {
            format!("Höhe {height} mm ist ungültig: bitte eine positive Zahl eingeben.")
        }
        GeoError::InvalidWidthRangeMm {
            value,
            minimum,
            maximum,
        } => format!(
            "Breite {value} mm ist ungültig: bitte einen Wert zwischen {minimum} und {maximum} mm eingeben."
        ),
        GeoError::NoLayersSelected => {
            "Keine Layer ausgewählt: bitte mindestens einen Layer aktivieren.".to_string()
        }
        GeoError::FrameExceedsCanvas => concat!(
            "Der Rahmen ist für diesen Ausschnitt zu breit. ",
            "Bitte Ausgabebreite vergrößern oder Rahmenbreite verringern."
        )
        .to_string(),
        GeoError::InvalidPlaqueOffsetYMm(value) => format!(
            "Schild-Offset {value} mm ist ungültig: bitte eine nichtnegative endliche Zahl eingeben."
        ),
        GeoError::PlaqueOffsetExceedsCanvas { value, maximum } => format!(
            "Schild-Offset {value} mm ist zu groß: maximal {maximum} mm für dieses Schild. Bitte Offset verringern oder Ausgabehöhe beziehungsweise Schriftgröße anpassen."
        ),
        GeoError::ExportFailed(reason) => format!("Export fehlgeschlagen: {reason}"),
        GeoError::InvalidSpanM(span) => {
            format!("Ausschnitt-Größe {span} m ist ungültig: bitte eine positive Zahl eingeben.")
        }
        GeoError::GeometryBudgetExceeded(_) => concat!(
            "Der Kartenausschnitt ist zu komplex für die Ausschneide-Berechnung. ",
            "Bitte Layer reduzieren oder einen kleineren Ausschnitt wählen."
        )
        .to_string(),
    }
}

/// Maps a [`GeocodingError`] to an actionable German message.
///
/// The English parse detail is logged for diagnostics and deliberately not
/// embedded in the user-visible text.
pub(crate) fn geocoding_error_message(error: &GeocodingError) -> String {
    tracing::warn!("nominatim response could not be parsed: {error}");
    "Antwort der Ortssuche konnte nicht verarbeitet werden. Bitte erneut versuchen.".to_string()
}

/// Maps an [`OsmParseError`] to an actionable German message.
///
/// The English parse detail is logged for diagnostics and deliberately not
/// embedded in the user-visible text.
pub(crate) fn osm_error_message(error: &OsmParseError) -> String {
    tracing::warn!("overpass response could not be parsed: {error}");
    "Kartenantwort konnte nicht verarbeitet werden. Bitte erneut versuchen.".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn given_each_geo_error_when_mapping_then_german_actionable_message() {
        let cases = [
            (GeoError::LatitudeOutOfRange(89.0), "Breitengrad"),
            (GeoError::InvalidBoundingBox, "Kartenausschnitt"),
            (GeoError::InvalidWidthMm(0.0), "Breite"),
            (GeoError::InvalidHeightMm(0.0), "Höhe"),
            (
                GeoError::InvalidWidthRangeMm {
                    value: 0.5,
                    minimum: 0.8,
                    maximum: 2.0,
                },
                "zwischen 0.8 und 2",
            ),
            (GeoError::NoLayersSelected, "Keine Layer"),
            (GeoError::FrameExceedsCanvas, "Rahmen"),
            (GeoError::InvalidPlaqueOffsetYMm(-0.1), "Schild-Offset"),
            (
                GeoError::PlaqueOffsetExceedsCanvas {
                    value: 1000.0,
                    maximum: 84.136,
                },
                "maximal",
            ),
            (GeoError::ExportFailed("xyz".to_string()), "Export"),
            (GeoError::InvalidSpanM(0.0), "Ausschnitt"),
        ];

        for (error, expected_fragment) in cases {
            let message = geo_error_message(&error);
            assert!(
                message.contains(expected_fragment),
                "{error:?} should map to a message containing {expected_fragment:?}, got: {message}"
            );
        }
    }

    #[test]
    fn given_geo_error_when_mapping_then_english_display_does_not_leak() {
        let errors = [
            GeoError::LatitudeOutOfRange(89.0),
            GeoError::InvalidBoundingBox,
            GeoError::InvalidWidthMm(0.0),
            GeoError::InvalidHeightMm(0.0),
            GeoError::InvalidWidthRangeMm {
                value: 0.5,
                minimum: 0.8,
                maximum: 2.0,
            },
            GeoError::NoLayersSelected,
            GeoError::FrameExceedsCanvas,
            GeoError::InvalidPlaqueOffsetYMm(-0.1),
            GeoError::PlaqueOffsetExceedsCanvas {
                value: 1000.0,
                maximum: 84.136,
            },
            GeoError::InvalidSpanM(0.0),
            GeoError::GeometryBudgetExceeded("test"),
        ];

        for error in errors {
            let message = geo_error_message(&error);
            assert_ne!(
                message,
                error.to_string(),
                "mapping must not reuse the English Display text"
            );
            for english_fragment in [
                "must be",
                "is invalid",
                "no layers selected",
                "outside the Web Mercator",
            ] {
                assert!(
                    !message.contains(english_fragment),
                    "english fragment {english_fragment:?} leaked into: {message}"
                );
            }
        }
    }

    #[test]
    fn given_frame_exceeding_canvas_when_mapping_then_german_recovery_message() {
        let input = laser_city_shared::cutout_geometry::CutoutInput::new(5.0, 5.0);
        let error = laser_city_shared::cutout_geometry::build_cutout(&input)
            .expect_err("frame must exceed canvas");

        assert_eq!(
            geo_error_message(&error),
            "Der Rahmen ist für diesen Ausschnitt zu breit. Bitte Ausgabebreite vergrößern oder Rahmenbreite verringern."
        );
    }

    #[test]
    fn given_latitude_out_of_range_when_mapping_then_message_names_the_value() {
        let message = geo_error_message(&GeoError::LatitudeOutOfRange(89.0));

        assert!(message.contains("89"));
        assert!(message.contains("85,0511"));
    }

    #[test]
    fn given_geocoding_error_when_mapping_then_german_actionable_message() {
        let error = GeocodingError("expected value at line 1 column 1".to_string());

        let message = geocoding_error_message(&error);

        assert!(message.contains("Ortssuche"));
        assert!(message.contains("erneut versuchen"));
        assert!(
            !message.contains("could not parse") && !message.contains("expected value"),
            "english error text must not leak into the UI message: {message}"
        );
    }

    #[test]
    fn given_osm_parse_error_when_mapping_then_german_actionable_message() {
        let error = OsmParseError("expected value at line 1 column 1".to_string());

        let message = osm_error_message(&error);

        assert!(message.contains("Kartenantwort"));
        assert!(message.contains("erneut versuchen"));
        assert!(
            !message.contains("could not parse") && !message.contains("expected value"),
            "english error text must not leak into the UI message: {message}"
        );
    }
}
