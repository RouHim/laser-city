//! SVG generator: produces a millimeter-exact SVG (1 unit = 1 mm,
//! Y pointing down) from projected layer paths.

use crate::layer::{CUT_FRAME_COLOR, CUT_FRAME_STROKE_MM, Layer};
use crate::mm_canvas::MmCanvas;
use crate::path_data::{fmt_mm, path_data};

pub use crate::layer_paths::LayerPaths;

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
        // Paths with nothing drawable left after clipping are dropped;
        // without any remainder the group is omitted as well.
        let clipped: Vec<String> = layer
            .paths
            .iter()
            .map(|path| path_data(canvas, path))
            .filter(|data| !data.is_empty())
            .collect();
        if clipped.is_empty() {
            continue;
        }
        svg.push_str(&format!(
            "  <g id=\"layer-{}\" stroke=\"{}\" stroke-width=\"{}\" fill=\"none\" stroke-linecap=\"round\" stroke-linejoin=\"round\">\n",
            layer.style.layer.id_slug(),
            layer.style.color,
            fmt_mm(layer.style.stroke_mm)
        ));
        for data in &clipped {
            svg.push_str("    <path d=\"");
            svg.push_str(data);
            svg.push_str("\"/>\n");
        }
        svg.push_str("  </g>\n");
    }

    if options.show_frame
        && !layers
            .iter()
            .any(|layer| layer.style.layer == Layer::Cutout)
    {
        svg.push_str(&format!(
            "  <rect id=\"cut-frame\" x=\"0\" y=\"0\" width=\"{width}\" height=\"{height}\" stroke=\"{CUT_FRAME_COLOR}\" stroke-width=\"{}\" fill=\"none\"/>\n",
            fmt_mm(CUT_FRAME_STROKE_MM)
        ));
    }

    svg.push_str("</svg>");
    svg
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
        MmCanvas::new(extent, 128.0, 64.0).expect("valid canvas")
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
    fn given_paths_outside_the_canvas_when_generating_svg_then_they_are_omitted() {
        let outside = vec![
            ProjectedPoint {
                x: -100.0,
                y: -100.0,
            },
            ProjectedPoint { x: -50.0, y: -50.0 },
        ];
        let inside = vec![
            ProjectedPoint { x: 0.0, y: 0.0 },
            ProjectedPoint {
                x: 1024.0,
                y: 512.0,
            },
        ];
        let mixed = vec![LayerPaths {
            style: LayerStyle::defaults(Layer::Roads),
            paths: vec![outside.clone(), inside],
        }];

        let svg = generate_svg(&sample_canvas(), &mixed, &SvgOptions::default());

        assert_eq!(svg.matches("<path ").count(), 1);
        assert!(!svg.contains("d=\"\""));

        let only_outside = vec![LayerPaths {
            style: LayerStyle::defaults(Layer::Roads),
            paths: vec![outside],
        }];
        let svg = generate_svg(&sample_canvas(), &only_outside, &SvgOptions::default());
        assert!(!svg.contains("layer-roads"));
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

    #[test]
    fn given_closed_mm_ring_when_generating_svg_then_path_is_explicitly_closed() {
        let canvas = sample_canvas();
        let ring = [
            crate::mm_canvas::MmPoint { x: 10.0, y: 10.0 },
            crate::mm_canvas::MmPoint { x: 20.0, y: 10.0 },
            crate::mm_canvas::MmPoint { x: 20.0, y: 20.0 },
            crate::mm_canvas::MmPoint { x: 10.0, y: 20.0 },
            crate::mm_canvas::MmPoint { x: 10.0, y: 10.0 },
        ];
        let layers = vec![LayerPaths {
            style: LayerStyle::defaults(Layer::Roads),
            paths: vec![
                ring.into_iter()
                    .map(|point| canvas.unproject(point))
                    .collect(),
            ],
        }];

        let svg = generate_svg(&canvas, &layers, &SvgOptions { show_frame: false });

        assert!(svg.contains("M 10 10 L 20 10 L 20 20 L 10 20 L 10 10 Z"));
    }

    #[test]
    fn given_generated_cutout_layer_and_default_frame_option_when_generating_svg_then_no_duplicate_frame()
     {
        let mut layers = vec![single_road_layer()];
        layers[0].style.layer = Layer::Cutout;

        let svg = generate_svg(&sample_canvas(), &layers, &SvgOptions::default());

        assert!(svg.contains("layer-cutout"));
        assert!(!svg.contains("id=\"cut-frame\""));
    }
}
