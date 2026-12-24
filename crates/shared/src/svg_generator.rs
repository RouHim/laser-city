//! SVG generator: produces a millimeter-exact SVG (1 unit = 1 mm,
//! Y pointing down) from projected layer paths.

use crate::layer::{CUT_FRAME_COLOR, CUT_FRAME_STROKE_MM, LayerStyle};
use crate::mercator::ProjectedPoint;
use crate::mm_canvas::MmCanvas;

/// Paths of one layer, already projected into Web Mercator meters.
pub struct LayerPaths {
    pub style: LayerStyle,
    pub paths: Vec<Vec<ProjectedPoint>>,
}

/// Options for SVG generation.
#[derive(Debug, Clone, Copy)]
pub struct SvgOptions {
    /// Whether to draw the cut frame around the map.
    pub show_frame: bool,
}

impl Default for SvgOptions {
    fn default() -> Self {
        Self { show_frame: true }
    }
}

/// Generates the SVG document for the given canvas and layers.
///
/// Layers without paths are omitted. The output uses millimeter units
/// (`width="…mm"`, viewBox in mm) so 1 user unit equals 1 mm.
pub fn generate_svg(canvas: &MmCanvas, layers: &[LayerPaths], options: &SvgOptions) -> String {
    let width = fmt_mm(canvas.width_mm());
    let height = fmt_mm(canvas.height_mm());
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}mm\" height=\"{height}mm\" viewBox=\"0 0 {width} {height}\">\n"
    );

    for layer in layers {
        if layer.paths.is_empty() {
            continue;
        }
        svg.push_str(&format!(
            "  <g id=\"layer-{}\" stroke=\"{}\" stroke-width=\"{}\" fill=\"none\" stroke-linecap=\"round\" stroke-linejoin=\"round\">\n",
            layer.style.layer.id_slug(),
            layer.style.color,
            fmt_mm(layer.style.stroke_mm)
        ));
        for path in &layer.paths {
            svg.push_str("    <path d=\"");
            svg.push_str(&path_data(canvas, path));
            svg.push_str("\"/>\n");
        }
        svg.push_str("  </g>\n");
    }

    if options.show_frame {
        svg.push_str(&format!(
            "  <rect id=\"cut-frame\" x=\"0\" y=\"0\" width=\"{width}\" height=\"{height}\" stroke=\"{CUT_FRAME_COLOR}\" stroke-width=\"{}\" fill=\"none\"/>\n",
            fmt_mm(CUT_FRAME_STROKE_MM)
        ));
    }

    svg.push_str("</svg>");
    svg
}

/// Builds the SVG path data (`M x y L x y …`) for one projected path.
fn path_data(canvas: &MmCanvas, path: &[ProjectedPoint]) -> String {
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
fn fmt_mm(value: f64) -> String {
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
    use crate::layer::{Layer, LayerStyle};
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
    fn given_single_layer_with_one_path_when_generating_svg_then_golden_svg() {
        let canvas = sample_canvas();
        let layers = vec![LayerPaths {
            style: LayerStyle::defaults(Layer::Roads),
            paths: vec![vec![
                ProjectedPoint { x: 0.0, y: 0.0 },
                ProjectedPoint {
                    x: 1024.0,
                    y: 512.0,
                },
            ]],
        }];

        let svg = generate_svg(&canvas, &layers, &SvgOptions::default());

        let expected = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"128mm\" height=\"64mm\" viewBox=\"0 0 128 64\">\n  <g id=\"layer-roads\" stroke=\"#1a1a1a\" stroke-width=\"0.3\" fill=\"none\" stroke-linecap=\"round\" stroke-linejoin=\"round\">\n    <path d=\"M 0 64 L 128 0\"/>\n  </g>\n  <rect id=\"cut-frame\" x=\"0\" y=\"0\" width=\"128\" height=\"64\" stroke=\"#ff0000\" stroke-width=\"0.1\" fill=\"none\"/>\n</svg>";
        assert_eq!(svg, expected);
    }

    fn single_road_layer() -> LayerPaths {
        LayerPaths {
            style: LayerStyle::defaults(Layer::Roads),
            paths: vec![vec![
                ProjectedPoint { x: 0.0, y: 0.0 },
                ProjectedPoint {
                    x: 1024.0,
                    y: 512.0,
                },
            ]],
        }
    }

    #[test]
    fn given_frame_disabled_when_generating_svg_then_no_frame_rect() {
        let svg = generate_svg(
            &sample_canvas(),
            &[single_road_layer()],
            &SvgOptions { show_frame: false },
        );

        assert!(!svg.contains("cut-frame"));
        assert!(svg.contains("layer-roads"));
    }

    #[test]
    fn given_layer_without_paths_when_generating_svg_then_group_is_omitted() {
        let layers = vec![
            LayerPaths {
                style: LayerStyle::defaults(Layer::Roads),
                paths: vec![],
            },
            LayerPaths {
                style: LayerStyle::defaults(Layer::Water),
                paths: vec![vec![
                    ProjectedPoint { x: 0.0, y: 0.0 },
                    ProjectedPoint { x: 512.0, y: 256.0 },
                ]],
            },
        ];

        let svg = generate_svg(&sample_canvas(), &layers, &SvgOptions::default());

        assert!(!svg.contains("layer-roads"));
        assert!(svg.contains("layer-water"));
    }

    #[test]
    fn given_multiple_layers_when_generating_svg_then_groups_appear_in_order() {
        let layers = vec![
            single_road_layer(),
            LayerPaths {
                style: LayerStyle::defaults(Layer::Water),
                paths: vec![vec![
                    ProjectedPoint { x: 0.0, y: 0.0 },
                    ProjectedPoint { x: 512.0, y: 256.0 },
                ]],
            },
        ];

        let svg = generate_svg(&sample_canvas(), &layers, &SvgOptions::default());

        let roads_pos = svg.find("layer-roads").expect("roads group present");
        let water_pos = svg.find("layer-water").expect("water group present");
        assert!(roads_pos < water_pos);
    }

    #[test]
    fn given_custom_style_when_generating_svg_then_custom_color_and_stroke_are_used() {
        let mut style = LayerStyle::defaults(Layer::Roads);
        style.color = "#123456".to_string();
        style.stroke_mm = 0.5;
        let layers = vec![LayerPaths {
            style,
            paths: vec![vec![
                ProjectedPoint { x: 0.0, y: 0.0 },
                ProjectedPoint {
                    x: 1024.0,
                    y: 512.0,
                },
            ]],
        }];

        let svg = generate_svg(&sample_canvas(), &layers, &SvgOptions::default());

        assert!(svg.contains("stroke=\"#123456\""));
        assert!(svg.contains("stroke-width=\"0.5\""));
    }
}
