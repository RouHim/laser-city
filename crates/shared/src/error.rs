//! Error types of the domain logic, with actionable messages for the UI.

use std::fmt;

/// Errors that can occur while building domain objects from user input.
#[derive(Debug, Clone, PartialEq)]
pub enum GeoError {
    /// A latitude outside the Web Mercator range was supplied.
    LatitudeOutOfRange(f64),
    /// The bounding box is degenerate or inverted.
    InvalidBoundingBox,
    /// The requested output width in millimeters is not positive and finite.
    InvalidWidthMm(f64),
    /// No layers were selected for a query or export.
    NoLayersSelected,
    /// Serialization of an export document failed.
    ExportFailed(String),
    /// A map span in meters is not positive and finite.
    InvalidSpanM(f64),
}

impl fmt::Display for GeoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LatitudeOutOfRange(lat) => write!(
                f,
                "latitude {lat} is outside the Web Mercator range of +/-85.0511 degrees"
            ),
            Self::InvalidBoundingBox => write!(
                f,
                "bounding box is invalid: south must be below north and west must be left of east"
            ),
            Self::InvalidWidthMm(width) => write!(
                f,
                "width of {width} mm is invalid: must be a positive finite number"
            ),
            Self::NoLayersSelected => {
                write!(f, "no layers selected: choose at least one layer")
            }
            Self::ExportFailed(reason) => write!(f, "export failed: {reason}"),
            Self::InvalidSpanM(span) => write!(
                f,
                "span of {span} m is invalid: must be a positive finite number"
            ),
        }
    }
}

impl std::error::Error for GeoError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn given_latitude_out_of_range_when_displaying_error_then_message_is_actionable() {
        let message = GeoError::LatitudeOutOfRange(86.0).to_string();

        assert!(message.contains("86"));
        assert!(message.contains("85.0511"));
    }

    #[test]
    fn given_invalid_width_when_displaying_error_then_message_names_the_value() {
        let message = GeoError::InvalidWidthMm(0.0).to_string();

        assert!(message.contains('0'));
    }

    #[test]
    fn given_no_layers_selected_when_displaying_error_then_message_is_actionable() {
        let message = GeoError::NoLayersSelected.to_string();

        assert!(message.contains("at least one layer"));
    }
}
