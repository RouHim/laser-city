//! Millimeter path data shared by the export writers (SVG and XCS).
//! Both formats store SVG path syntax in millimeters, Y pointing down.

use crate::mercator::ProjectedPoint;
use crate::mm_canvas::MmCanvas;

/// Builds the path data (`M x y L x y …`) for one projected path,
/// in millimeter canvas space.
pub fn path_data(canvas: &MmCanvas, path: &[ProjectedPoint]) -> String {
    let mut data = String::new();
    for (index, point) in path.iter().enumerate() {
        let mm = canvas.project(*point);
        if index == 0 {
            data.push_str("M ");
        } else {
            data.push_str(" L ");
        }
        data.push_str(&fmt_mm(mm.x));
        data.push(' ');
        data.push_str(&fmt_mm(mm.y));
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
}
