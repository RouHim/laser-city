//! Millimeter canvas: scales a projected map extent to an output width
//! in millimeters and projects points into the millimeter space
//! (Y pointing down, as in SVG and XCS).

use crate::error::GeoError;
use crate::extent::MapExtent;
use crate::mercator::ProjectedPoint;

/// A point in millimeter canvas space, Y pointing down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MmPoint {
    pub x: f64,
    pub y: f64,
}

/// A map extent scaled to a physical output size in millimeters.
#[derive(Debug, Clone, Copy)]
pub struct MmCanvas {
    extent: MapExtent,
    width_mm: f64,
    height_mm: f64,
    /// Millimeters per projected meter.
    scale: f64,
}

impl MmCanvas {
    /// Builds a canvas that fits `extent` into `width_mm` millimeters;
    /// the height follows the extent's aspect ratio.
    pub fn new(extent: MapExtent, width_mm: f64) -> Result<Self, GeoError> {
        if !width_mm.is_finite() || width_mm <= 0.0 {
            return Err(GeoError::InvalidWidthMm(width_mm));
        }
        if extent.width_m() <= 0.0 || extent.height_m() <= 0.0 {
            return Err(GeoError::InvalidBoundingBox);
        }

        let scale = width_mm / extent.width_m();
        let height_mm = extent.height_m() * scale;
        Ok(Self {
            extent,
            width_mm,
            height_mm,
            scale,
        })
    }

    /// Output width in millimeters.
    pub fn width_mm(&self) -> f64 {
        self.width_mm
    }

    /// Output height in millimeters, derived from the extent's aspect ratio.
    pub fn height_mm(&self) -> f64 {
        self.height_mm
    }

    /// Projects a point from projected meters into millimeter canvas
    /// space. The Y axis flips: the northern edge of the extent maps
    /// to Y = 0 (top), the southern edge to Y = height.
    pub fn project(&self, point: ProjectedPoint) -> MmPoint {
        MmPoint {
            x: (point.x - self.extent.min_x) * self.scale,
            y: (self.extent.max_y - point.y) * self.scale,
        }
    }

    /// Inverse of [`MmCanvas::project`]: maps a millimeter canvas point
    /// back into projected Web Mercator meters. This is the exact affine
    /// inverse, computed from the canvas extent and scale.
    pub fn unproject(&self, point: MmPoint) -> ProjectedPoint {
        ProjectedPoint {
            x: self.extent.min_x + point.x / self.scale,
            y: self.extent.max_y - point.y / self.scale,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::GeoError;
    use crate::extent::MapExtent;
    use crate::mercator::ProjectedPoint;

    /// Extent with binary-exact values: 1024 m x 512 m.
    fn sample_extent() -> MapExtent {
        MapExtent {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 1024.0,
            max_y: 512.0,
        }
    }

    fn assert_close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1e-9,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn given_extent_and_width_when_building_canvas_then_height_follows_aspect_ratio() {
        let canvas = MmCanvas::new(sample_extent(), 128.0).expect("valid width");

        assert_close(canvas.width_mm(), 128.0);
        assert_close(canvas.height_mm(), 64.0);
    }

    #[test]
    fn given_canvas_when_projecting_corners_then_points_scale_and_y_flips() {
        let canvas = MmCanvas::new(sample_extent(), 128.0).expect("valid width");

        let south_west = canvas.project(ProjectedPoint { x: 0.0, y: 0.0 });
        let north_east = canvas.project(ProjectedPoint {
            x: 1024.0,
            y: 512.0,
        });
        assert_close(south_west.x, 0.0);
        assert_close(south_west.y, 64.0);
        assert_close(north_east.x, 128.0);
        assert_close(north_east.y, 0.0);
    }

    #[test]
    fn given_canvas_when_projecting_center_then_point_lands_at_center() {
        let canvas = MmCanvas::new(sample_extent(), 128.0).expect("valid width");

        let center = canvas.project(ProjectedPoint { x: 512.0, y: 256.0 });
        assert_close(center.x, 64.0);
        assert_close(center.y, 32.0);
    }

    fn expect_invalid_width(result: Result<MmCanvas, GeoError>, expected: f64) {
        match result {
            Err(GeoError::InvalidWidthMm(width)) => assert_close(width, expected),
            other => panic!("expected InvalidWidthMm({expected}), got {other:?}"),
        }
    }

    #[test]
    fn given_zero_width_when_building_canvas_then_returns_error() {
        expect_invalid_width(MmCanvas::new(sample_extent(), 0.0), 0.0);
    }

    #[test]
    fn given_negative_width_when_building_canvas_then_returns_error() {
        expect_invalid_width(MmCanvas::new(sample_extent(), -5.0), -5.0);
    }

    #[test]
    fn given_degenerate_extent_when_building_canvas_then_returns_error() {
        let degenerate = MapExtent {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 0.0,
            max_y: 512.0,
        };

        assert!(matches!(
            MmCanvas::new(degenerate, 128.0),
            Err(GeoError::InvalidBoundingBox)
        ));
    }

    #[test]
    fn given_canvas_when_unprojecting_mm_points_then_exact_projected_points() {
        let canvas = MmCanvas::new(sample_extent(), 128.0).expect("valid width");

        // Scale is 128 mm / 1024 m = 0.125 mm/m (binary exact), so these
        // inversions are exact: the canvas center is the extent center and
        // the top-left mm corner is the north-west extent corner.
        assert_eq!(
            canvas.unproject(MmPoint { x: 64.0, y: 32.0 }),
            ProjectedPoint { x: 512.0, y: 256.0 }
        );
        assert_eq!(
            canvas.unproject(MmPoint { x: 0.0, y: 0.0 }),
            ProjectedPoint { x: 0.0, y: 512.0 }
        );
        assert_eq!(
            canvas.unproject(MmPoint { x: 128.0, y: 64.0 }),
            ProjectedPoint { x: 1024.0, y: 0.0 }
        );
    }

    #[test]
    fn given_canvas_when_projecting_after_unprojecting_then_round_trip_is_identity() {
        let canvas = MmCanvas::new(sample_extent(), 128.0).expect("valid width");

        for point in [
            MmPoint { x: 0.0, y: 0.0 },
            MmPoint { x: 128.0, y: 64.0 },
            MmPoint { x: 64.0, y: 32.0 },
            MmPoint { x: 13.7, y: 59.1 },
        ] {
            let back = canvas.project(canvas.unproject(point));
            assert_close(back.x, point.x);
            assert_close(back.y, point.y);
        }
    }

    #[test]
    fn given_canvas_when_unprojecting_after_projecting_then_round_trip_is_identity() {
        let canvas = MmCanvas::new(sample_extent(), 128.0).expect("valid width");

        for point in [
            ProjectedPoint { x: 0.0, y: 0.0 },
            ProjectedPoint {
                x: 1024.0,
                y: 512.0,
            },
            ProjectedPoint { x: 512.0, y: 256.0 },
            ProjectedPoint { x: 13.7, y: 59.1 },
        ] {
            let back = canvas.unproject(canvas.project(point));
            assert_close(back.x, point.x);
            assert_close(back.y, point.y);
        }
    }

    #[test]
    fn given_mercator_canvas_when_unprojecting_round_trip_then_identity_within_micrometers() {
        let extent = MapExtent::from_lat_lon_bbox(52.3, 13.0, 52.7, 13.5).expect("valid bbox");
        let canvas = MmCanvas::new(extent, 200.0).expect("valid width");

        // At web-mercator magnitudes (~1e7 m) f64 cancellation limits the
        // round trip to nanometer scale. The tolerance of 1e-6 mm is still a
        // thousand times tighter than the micrometer precision of the export
        // writers (fmt_mm), while leaving room for platform libm differences.
        for point in [
            MmPoint { x: 0.0, y: 0.0 },
            MmPoint {
                x: 200.0,
                y: canvas.height_mm(),
            },
            MmPoint {
                x: 100.0,
                y: canvas.height_mm() / 2.0,
            },
            MmPoint { x: 13.7, y: 59.1 },
        ] {
            let back = canvas.project(canvas.unproject(point));
            assert!(
                (back.x - point.x).abs() < 1e-6,
                "x round trip failed for {point:?}: got {back:?}"
            );
            assert!(
                (back.y - point.y).abs() < 1e-6,
                "y round trip failed for {point:?}: got {back:?}"
            );
        }
    }
}
