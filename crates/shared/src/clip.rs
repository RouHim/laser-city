//! Clipping of polylines to the millimeter canvas rectangle.
//!
//! Overpass returns complete ways that extend far beyond the requested
//! bounding box. Without clipping, the laser would engrave outside the
//! workpiece. Clipping happens in millimeter canvas space, after
//! projection, so SVG preview and XCS export share one implementation.

use crate::mercator::ProjectedPoint;
use crate::mm_canvas::{MmCanvas, MmPoint};

/// Distance below which two coordinates count as equal (millimeters).
const EPSILON: f64 = 1e-9;

fn same_point(a: MmPoint, b: MmPoint) -> bool {
    (a.x - b.x).abs() < EPSILON && (a.y - b.y).abs() < EPSILON
}

/// Clips one segment to the rectangle [0, width] x [0, height]
/// (Liang-Barsky). Returns the clipped endpoints, or None when the
/// segment lies completely outside.
fn clip_segment(
    start: MmPoint,
    end: MmPoint,
    width: f64,
    height: f64,
) -> Option<(MmPoint, MmPoint)> {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let mut t_min = 0.0_f64;
    let mut t_max = 1.0_f64;
    // (p, q) per edge: p = direction component, q = distance from start
    // to the edge. p < 0: the edge is entered, p > 0: the edge is left.
    let edges = [
        (-dx, start.x),         // x >= 0
        (dx, width - start.x),  // x <= width
        (-dy, start.y),         // y >= 0
        (dy, height - start.y), // y <= height
    ];
    for (p, q) in edges {
        if p == 0.0 {
            if q < 0.0 {
                // Parallel to the edge and outside.
                return None;
            }
            continue;
        }
        let r = q / p;
        if p < 0.0 {
            if r > t_max {
                return None;
            }
            if r > t_min {
                t_min = r;
            }
        } else {
            if r < t_min {
                return None;
            }
            if r < t_max {
                t_max = r;
            }
        }
    }
    Some((
        MmPoint {
            x: start.x + t_min * dx,
            y: start.y + t_min * dy,
        },
        MmPoint {
            x: start.x + t_max * dx,
            y: start.y + t_max * dy,
        },
    ))
}

/// Clips a polyline to the rectangle [0, width] x [0, height] and
/// returns the drawable subpaths. Consecutive segments that stay
/// connected inside the rectangle remain in one subpath; exits and
/// re-entries start new subpaths. Degenerate results (single touch
/// points, duplicate vertices) carry no geometry and are dropped.
pub fn clip_polyline(points: &[MmPoint], width: f64, height: f64) -> Vec<Vec<MmPoint>> {
    fn close_current(current: &mut Vec<MmPoint>, subpaths: &mut Vec<Vec<MmPoint>>) {
        if current.len() >= 2 {
            subpaths.push(std::mem::take(current));
        } else {
            current.clear();
        }
    }

    let mut subpaths: Vec<Vec<MmPoint>> = Vec::new();
    let mut current: Vec<MmPoint> = Vec::new();

    for pair in points.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        if same_point(start, end) {
            // Duplicate vertices carry no geometry; the chain stays
            // open and the next segment continues at the same point.
            continue;
        }
        match clip_segment(start, end, width, height) {
            None => close_current(&mut current, &mut subpaths),
            Some((a, b)) if same_point(a, b) => {
                // Grazing contact (e.g. a single corner point): nothing
                // drawable, so the chain is closed.
                close_current(&mut current, &mut subpaths);
            }
            Some((a, b)) => {
                let connected = current.last().is_some_and(|last| same_point(*last, a));
                if !connected {
                    close_current(&mut current, &mut subpaths);
                    current.push(a);
                }
                current.push(b);
            }
        }
    }
    close_current(&mut current, &mut subpaths);
    subpaths
}

fn round_mm(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

/// Projects a path into millimeter canvas space and clips it to the
/// canvas rectangle. Coordinates are rounded before clipping so an affine
/// round trip cannot push an outer edge a few ulps outside the canvas.
pub fn clip_path(canvas: &MmCanvas, path: &[ProjectedPoint]) -> Vec<Vec<MmPoint>> {
    let points: Vec<MmPoint> = path
        .iter()
        .map(|point| {
            let projected = canvas.project(*point);
            MmPoint {
                x: round_mm(projected.x),
                y: round_mm(projected.y),
            }
        })
        .collect();
    clip_polyline(
        &points,
        round_mm(canvas.width_mm()),
        round_mm(canvas.height_mm()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extent::MapExtent;

    fn point(x: f64, y: f64) -> MmPoint {
        MmPoint { x, y }
    }

    fn assert_subpaths_close(actual: &[Vec<MmPoint>], expected: &[&[(f64, f64)]]) {
        assert_eq!(actual.len(), expected.len(), "subpath count mismatch");
        for (subpath, expected_points) in actual.iter().zip(expected.iter()) {
            assert_eq!(
                subpath.len(),
                expected_points.len(),
                "point count mismatch in subpath"
            );
            for (actual_point, (expected_x, expected_y)) in
                subpath.iter().zip(expected_points.iter())
            {
                assert!(
                    (actual_point.x - expected_x).abs() < 1e-9
                        && (actual_point.y - expected_y).abs() < 1e-9,
                    "expected ({expected_x}, {expected_y}), got ({}, {})",
                    actual_point.x,
                    actual_point.y
                );
            }
        }
    }

    #[test]
    fn given_polyline_fully_inside_when_clipping_then_unchanged_single_subpath() {
        let points = vec![point(1.0, 1.0), point(5.0, 5.0), point(9.0, 9.0)];

        let result = clip_polyline(&points, 10.0, 10.0);

        assert_subpaths_close(&result, &[&[(1.0, 1.0), (5.0, 5.0), (9.0, 9.0)]]);
    }

    #[test]
    fn given_polyline_fully_outside_when_clipping_then_no_subpaths() {
        let left = vec![point(-5.0, 5.0), point(-1.0, 5.0)];
        let diagonal = vec![point(20.0, 20.0), point(30.0, 30.0)];

        assert!(clip_polyline(&left, 10.0, 10.0).is_empty());
        assert!(clip_polyline(&diagonal, 10.0, 10.0).is_empty());
    }

    #[test]
    fn given_segment_crossing_the_canvas_when_clipping_then_endpoints_on_edges() {
        let points = vec![point(-10.0, 5.0), point(20.0, 5.0)];

        let result = clip_polyline(&points, 10.0, 10.0);

        assert_subpaths_close(&result, &[&[(0.0, 5.0), (10.0, 5.0)]]);
    }

    #[test]
    fn given_continuous_polyline_through_canvas_when_clipping_then_one_subpath() {
        let points = vec![point(-10.0, 5.0), point(5.0, 5.0), point(15.0, 5.0)];

        let result = clip_polyline(&points, 10.0, 10.0);

        assert_subpaths_close(&result, &[&[(0.0, 5.0), (5.0, 5.0), (10.0, 5.0)]]);
    }

    #[test]
    fn given_polyline_leaving_and_reentering_when_clipping_then_two_subpaths() {
        let points = vec![
            point(-5.0, 2.0),
            point(5.0, 2.0),
            point(15.0, 2.0),
            point(15.0, 8.0),
            point(-5.0, 8.0),
        ];

        let result = clip_polyline(&points, 10.0, 10.0);

        assert_subpaths_close(
            &result,
            &[
                &[(0.0, 2.0), (5.0, 2.0), (10.0, 2.0)],
                &[(10.0, 8.0), (0.0, 8.0)],
            ],
        );
    }

    #[test]
    fn given_polyline_grazing_the_corner_when_clipping_then_nothing_drawable() {
        let points = vec![point(-5.0, -5.0), point(0.0, 0.0), point(-5.0, 5.0)];

        let result = clip_polyline(&points, 10.0, 10.0);

        assert!(result.is_empty());
    }

    #[test]
    fn given_duplicate_vertices_when_clipping_then_duplicate_removed_chain_kept() {
        let points = vec![point(2.0, 2.0), point(2.0, 2.0), point(8.0, 8.0)];

        let result = clip_polyline(&points, 10.0, 10.0);

        assert_subpaths_close(&result, &[&[(2.0, 2.0), (8.0, 8.0)]]);
    }

    #[test]
    fn given_segment_along_the_edge_when_clipping_then_clipped_to_edge_segment() {
        let points = vec![point(0.0, -5.0), point(0.0, 15.0)];

        let result = clip_polyline(&points, 10.0, 10.0);

        assert_subpaths_close(&result, &[&[(0.0, 0.0), (0.0, 10.0)]]);
    }

    #[test]
    fn given_single_point_when_clipping_then_no_subpaths() {
        let points = vec![point(5.0, 5.0)];

        assert!(clip_polyline(&points, 10.0, 10.0).is_empty());
    }

    #[test]
    fn given_diagonal_crossing_when_clipping_then_exact_corner_to_corner() {
        let points = vec![point(-10.0, -10.0), point(20.0, 20.0)];

        let result = clip_polyline(&points, 10.0, 10.0);

        assert_subpaths_close(&result, &[&[(0.0, 0.0), (10.0, 10.0)]]);
    }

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
    fn given_projected_path_crossing_canvas_when_clip_path_then_mm_subpath_on_edges() {
        // Extent 1024x512 m at 128 mm width: scale 0.125, height 64 mm.
        // y = 256 m -> y_mm = (512 - 256) * 0.125 = 32.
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

        let result = clip_path(&sample_canvas(), &path);

        assert_subpaths_close(&result, &[&[(0.0, 32.0), (128.0, 32.0)]]);
    }
}
