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
    /// The requested output height in millimeters is not positive and finite.
    InvalidHeightMm(f64),
    /// A positive width is outside the supported physical range.
    InvalidWidthRangeMm {
        value: f64,
        minimum: f64,
        maximum: f64,
    },
    /// No layers were selected for a query or export.
    NoLayersSelected,
    /// The frame consumes the entire requested output canvas.
    FrameExceedsCanvas,
    /// A plaque offset is negative or not finite.
    InvalidPlaqueOffsetYMm(f64),
    /// A plaque offset would grow the plaque into or beyond the top frame.
    PlaqueOffsetExceedsCanvas { value: f64, maximum: f64 },
    /// Serialization of an export document failed.
    ExportFailed(String),
    /// A map span in meters is not positive and finite.
    InvalidSpanM(f64),
    /// The requested geometry exceeds the interactive calculation budget.
    GeometryBudgetExceeded(&'static str),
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
            Self::InvalidHeightMm(height) => write!(
                f,
                "height of {height} mm is invalid: must be a positive finite number"
            ),
            Self::InvalidWidthRangeMm {
                value,
                minimum,
                maximum,
            } => write!(
                f,
                "width of {value} mm is outside the supported range {minimum}..={maximum} mm"
            ),
            Self::NoLayersSelected => {
                write!(f, "no layers selected: choose at least one layer")
            }
            Self::FrameExceedsCanvas => write!(f, "frame width leaves no interior canvas"),
            Self::InvalidPlaqueOffsetYMm(value) => write!(
                f,
                "plaque offset {value} mm is invalid: must be nonnegative and finite"
            ),
            Self::PlaqueOffsetExceedsCanvas { value, maximum } => write!(
                f,
                "plaque offset {value} mm exceeds the dynamic maximum {maximum} mm"
            ),
            Self::ExportFailed(reason) => write!(f, "export failed: {reason}"),
            Self::InvalidSpanM(span) => write!(
                f,
                "span of {span} m is invalid: must be a positive finite number"
            ),
            Self::GeometryBudgetExceeded(reason) => {
                write!(f, "geometry budget exceeded: {reason}")
            }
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
    fn given_invalid_height_when_displaying_error_then_message_names_the_value() {
        let message = GeoError::InvalidHeightMm(0.0).to_string();

        assert!(message.contains('0'));
        assert!(message.contains("height"));
    }

    #[test]
    fn given_out_of_range_width_when_displaying_error_then_message_names_the_range() {
        let message = GeoError::InvalidWidthRangeMm {
            value: 0.5,
            minimum: 0.8,
            maximum: 2.0,
        }
        .to_string();

        assert!(message.contains("0.5"));
        assert!(message.contains("0.8"));
        assert!(message.contains("2"));
    }

    #[test]
    fn given_no_layers_selected_when_displaying_error_then_message_is_actionable() {
        let message = GeoError::NoLayersSelected.to_string();

        assert!(message.contains("at least one layer"));
    }
}
