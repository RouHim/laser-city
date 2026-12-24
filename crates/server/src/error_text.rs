//! German, actionable error texts for user-visible messages.
//!
//! UI copy stays German on purpose (project rule: code and comments are
//! English, user-visible strings are German). The mapping lives in one
//! place so that handlers and the upstream adapter phrase errors
//! consistently and never embed the English [`GeoError`] display text.

use laser_city_shared::error::GeoError;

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
        GeoError::NoLayersSelected => {
            "Keine Layer ausgewählt: bitte mindestens einen Layer aktivieren.".to_string()
        }
        GeoError::ExportFailed(reason) => format!("Export fehlgeschlagen: {reason}"),
        GeoError::InvalidSpanM(span) => {
            format!("Ausschnitt-Größe {span} m ist ungültig: bitte eine positive Zahl eingeben.")
        }
    }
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
            (GeoError::NoLayersSelected, "Keine Layer"),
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
            GeoError::NoLayersSelected,
            GeoError::InvalidSpanM(0.0),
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
    fn given_latitude_out_of_range_when_mapping_then_message_names_the_value() {
        let message = geo_error_message(&GeoError::LatitudeOutOfRange(89.0));

        assert!(message.contains("89"));
        assert!(message.contains("85,0511"));
    }
}
