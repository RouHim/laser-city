//! Millimeter path data shared by the export writers (SVG and XCS).
//! Both formats store SVG path syntax in millimeters, Y pointing down.
//! Paths are clipped to the canvas rectangle, so one input path can
//! yield several subpaths (multiple `M` commands) or none at all.

use crate::clip::clip_path;
use crate::mercator::ProjectedPoint;
use crate::mm_canvas::MmCanvas;

/// Builds the path data (`M x y L x y …`) for one projected path,
/// in millimeter canvas space, clipped to the canvas rectangle.
/// Returns an empty string when nothing of the path lies inside.
pub fn path_data(canvas: &MmCanvas, path: &[ProjectedPoint]) -> String {
    let subpaths = clip_path(canvas, path);
    let mut data = String::new();
    for subpath in &subpaths {
        if !data.is_empty() {
            data.push(' ');
        }
        for (index, point) in subpath.iter().enumerate() {
            if index == 0 {
                data.push_str("M ");
            } else {
                data.push_str(" L ");
            }
            data.push_str(&fmt_mm(point.x));
            data.push(' ');
            data.push_str(&fmt_mm(point.y));
        }
    }
    data
}

/// Formats a millimeter value with micron precision (3 decimals),
/// trimming trailing zeros. `-0` is normalized to `0`.
pub fn fmt_mm(value: f64) -> String {
    let formatted = format!("{value:.3}");
    let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extent::MapExtent;
    use crate::mercator::ProjectedPoint;
    use crate::mm_canvas::MmCanvas;

    fn sample_canvas() -> MmCanvas {
        let extent = MapExtent {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 1024.0,
            max_y: 512.0,
        };
        MmCanvas::new(extent, 128.0).expect("valid canvas")
    }

    #[test]
    fn given_number_when_formatting_mm_then_rounds_to_microns_and_trims_zeros() {
        assert_eq!(fmt_mm(128.0), "128");
        assert_eq!(fmt_mm(0.3), "0.3");
        assert_eq!(fmt_mm(1.23456), "1.235");
        assert_eq!(fmt_mm(0.0), "0");
        assert_eq!(fmt_mm(-0.0), "0");
        assert_eq!(fmt_mm(1000.0), "1000");
    }

    #[test]
    fn given_canvas_and_path_when_building_path_data_then_mm_coordinates() {
        let path = vec![
            ProjectedPoint { x: 0.0, y: 0.0 },
            ProjectedPoint {
                x: 1024.0,
                y: 512.0,
            },
        ];

        assert_eq!(path_data(&sample_canvas(), &path), "M 0 64 L 128 0");
    }

    #[test]
    fn given_path_crossing_the_canvas_when_building_path_data_then_clipped_to_edges() {
        // y = 256 m -> 32 mm; x von -12.5 mm bis 140.5 mm.
        let path = vec![
            ProjectedPoint {
                x: -100.0,
                y: 256.0,
            },
            ProjectedPoint {
                x: 1124.0,
                y: 256.0,
            },
        ];

        assert_eq!(path_data(&sample_canvas(), &path), "M 0 32 L 128 32");
    }

    #[test]
    fn given_path_fully_outside_when_building_path_data_then_empty_string() {
        let path = vec![
            ProjectedPoint {
                x: -100.0,
                y: -100.0,
            },
            ProjectedPoint { x: -50.0, y: -50.0 },
        ];

        assert_eq!(path_data(&sample_canvas(), &path), "");
    }

    #[test]
    fn given_path_leaving_and_reentering_when_building_path_data_then_two_subpaths() {
        // mm-Verlauf: (-12.5,32) -> (64,32) -> (140.5,32) -> (140.5,51.5)
        // -> (-12.5,51.5). Der Ausflug bei x=140.5 liegt außerhalb.
        let path = vec![
            ProjectedPoint {
                x: -100.0,
                y: 256.0,
            },
            ProjectedPoint { x: 512.0, y: 256.0 },
            ProjectedPoint {
                x: 1124.0,
                y: 256.0,
            },
            ProjectedPoint {
                x: 1124.0,
                y: 100.0,
            },
            ProjectedPoint {
                x: -100.0,
                y: 100.0,
            },
        ];

        assert_eq!(
            path_data(&sample_canvas(), &path),
            "M 0 32 L 64 32 L 128 32 M 128 51.5 L 0 51.5"
        );
    }
}
