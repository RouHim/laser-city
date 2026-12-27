//! Outline (contour) text rendering from an embedded TrueType font.
//!
//! Unlike single-stroke fonts, outline fonts describe the *contour* of
//! each glyph, so the laser cuts around the letter shape and the letter
//! falls out of the material — the look of the reference picture with
//! light letters on a dark plaque. Counters (the enclosed inside of
//! letters like `o` or `a`) arrive as holes of the ink polygon; the
//! caller is responsible for keeping them connected (stencil bridges).
//! Stencil fonts ([`PlaqueFont::has_stencil_gaps`]) keep their counters
//! connected by design and produce no holes at all.
//!
//! The embedded fonts are Latin-1 subsets (see `THIRD_PARTY_NOTICES.md`),
//! parsed with `ttf-parser`. Parsing happens on every call: no global
//! state, wasm-safe.

use ttf_parser::{Face, OutlineBuilder};

use crate::cutout_geometry::{CutoutPolygon, union_rings};
use crate::error::GeoError;
use crate::mm_canvas::MmPoint;
use crate::plaque_font::PlaqueFont;

/// Flatness tolerance for curve flattening in millimeters.
const FLATTEN_TOLERANCE_MM: f64 = 0.02;
const MAX_FLATTEN_DEPTH: u32 = 16;

/// Renders one line of text as ink polygons in millimeter canvas space.
///
/// The text starts at `origin.x` with its baseline at `origin.y`;
/// glyphs extend towards smaller y (canvas is y-down). `cap_height_mm`
/// is the height of a capital `H`. The returned polygons are the glyph
/// ink: outer contours with counters as holes, resolved by winding.
pub fn render_outline_text(
    text: &str,
    cap_height_mm: f64,
    origin: MmPoint,
    font: PlaqueFont,
) -> Result<Vec<CutoutPolygon>, GeoError> {
    if !cap_height_mm.is_finite() || cap_height_mm <= 0.0 {
        return Err(GeoError::InvalidWidthMm(cap_height_mm));
    }
    let face = Face::parse(font.font_data(), 0)
        .map_err(|error| GeoError::ExportFailed(format!("embedded font is invalid: {error}")))?;
    let cap_height_units = cap_height_units(&face)?;
    let scale = cap_height_mm / cap_height_units;

    let mut builder = ContourCollector::new(scale, origin);
    let mut pen_x_units = 0.0f64;
    for character in text.chars() {
        let Some(glyph_id) = face.glyph_index(character) else {
            return Err(GeoError::ExportFailed(format!(
                "character '{character}' is not supported by the embedded font"
            )));
        };
        let advance = face.glyph_hor_advance(glyph_id).ok_or_else(|| {
            GeoError::ExportFailed(format!(
                "character '{character}' has no horizontal advance in the embedded font"
            ))
        })?;
        let _ = face.outline_glyph(glyph_id, &mut builder);
        pen_x_units += f64::from(advance);
        builder.set_pen_x(pen_x_units);
    }
    let rings = builder.finish();
    if rings.is_empty() {
        return Ok(Vec::new());
    }
    union_rings(&rings)
}

/// Returns the first character of `text` that the given font cannot
/// render, so callers can omit the text non-fatally instead of failing
/// the whole export.
pub fn unsupported_character(text: &str, font: PlaqueFont) -> Option<char> {
    let face = Face::parse(font.font_data(), 0).ok()?;
    text.chars()
        .find(|character| face.glyph_index(*character).is_none())
}

/// The cap height in font units, measured on the capital `H` so the
/// result does not depend on optional OS/2 table fields.
fn cap_height_units(face: &Face) -> Result<f64, GeoError> {
    let glyph_id = face
        .glyph_index('H')
        .ok_or_else(|| GeoError::ExportFailed("embedded font has no capital H".to_string()))?;
    let bounds = face.glyph_bounding_box(glyph_id).ok_or_else(|| {
        GeoError::ExportFailed("embedded font has no bounds for capital H".to_string())
    })?;
    let height = f64::from(bounds.y_max - bounds.y_min);
    if height <= 0.0 {
        return Err(GeoError::ExportFailed(
            "embedded font has degenerate capital H".to_string(),
        ));
    }
    Ok(height)
}

/// Collects glyph contours as millimeter rings, flattening curves
/// adaptively. Font units are y-up; the canvas is y-down, so y is
/// negated while scaling.
struct ContourCollector {
    scale: f64,
    origin: MmPoint,
    pen_x_units: f64,
    rings: Vec<Vec<MmPoint>>,
    current: Vec<MmPoint>,
    position_units: (f64, f64),
}

impl ContourCollector {
    fn new(scale: f64, origin: MmPoint) -> Self {
        Self {
            scale,
            origin,
            pen_x_units: 0.0,
            rings: Vec::new(),
            current: Vec::new(),
            position_units: (0.0, 0.0),
        }
    }

    fn set_pen_x(&mut self, pen_x_units: f64) {
        self.pen_x_units = pen_x_units;
    }

    fn to_mm(&self, point_units: (f64, f64)) -> MmPoint {
        MmPoint {
            x: self.origin.x + (self.pen_x_units + point_units.0) * self.scale,
            y: self.origin.y - point_units.1 * self.scale,
        }
    }

    fn push_flattened(&mut self, points: &[(f64, f64)]) {
        for &point in points {
            self.current.push(self.to_mm(point));
        }
    }

    fn finish(mut self) -> Vec<Vec<MmPoint>> {
        self.close_contour();
        self.rings
    }

    fn close_contour(&mut self) {
        if self.current.len() >= 3 {
            let first = self.current[0];
            if self.current.last() != Some(&first) {
                self.current.push(first);
            }
            self.rings.push(std::mem::take(&mut self.current));
        } else {
            self.current.clear();
        }
    }
}

impl OutlineBuilder for ContourCollector {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close_contour();
        let point = (f64::from(x), f64::from(y));
        self.position_units = point;
        self.current.push(self.to_mm(point));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let point = (f64::from(x), f64::from(y));
        self.current.push(self.to_mm(point));
        self.position_units = point;
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let control = (f64::from(x1), f64::from(y1));
        let end = (f64::from(x), f64::from(y));
        let start = self.position_units;
        let tolerance_units = FLATTEN_TOLERANCE_MM / self.scale;
        let mut flattened = Vec::new();
        flatten_quad(start, control, end, tolerance_units, 0, &mut flattened);
        self.push_flattened(&flattened);
        self.position_units = end;
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let control_a = (f64::from(x1), f64::from(y1));
        let control_b = (f64::from(x2), f64::from(y2));
        let end = (f64::from(x), f64::from(y));
        let start = self.position_units;
        let tolerance_units = FLATTEN_TOLERANCE_MM / self.scale;
        let mut flattened = Vec::new();
        flatten_cubic(
            start,
            control_a,
            control_b,
            end,
            tolerance_units,
            0,
            &mut flattened,
        );
        self.push_flattened(&flattened);
        self.position_units = end;
    }

    fn close(&mut self) {
        // Rings are closed implicitly by `close_contour` (called here,
        // on the next `move_to`, and in `finish`); repeated calls are
        // no-ops because the current contour is taken after pushing.
        self.close_contour();
    }
}

fn distance_to_line(point: (f64, f64), start: (f64, f64), end: (f64, f64)) -> f64 {
    let dx = end.0 - start.0;
    let dy = end.1 - start.1;
    let length = dx.hypot(dy);
    if length <= f64::EPSILON {
        return (point.0 - start.0).hypot(point.1 - start.1);
    }
    ((point.0 - start.0) * dy - (point.1 - start.1) * dx).abs() / length
}

fn flatten_quad(
    start: (f64, f64),
    control: (f64, f64),
    end: (f64, f64),
    tolerance: f64,
    depth: u32,
    out: &mut Vec<(f64, f64)>,
) {
    if depth >= MAX_FLATTEN_DEPTH || distance_to_line(control, start, end) <= tolerance {
        out.push(end);
        return;
    }
    let start_control = midpoint(start, control);
    let control_end = midpoint(control, end);
    let middle = midpoint(start_control, control_end);
    flatten_quad(start, start_control, middle, tolerance, depth + 1, out);
    flatten_quad(middle, control_end, end, tolerance, depth + 1, out);
}

fn flatten_cubic(
    start: (f64, f64),
    control_a: (f64, f64),
    control_b: (f64, f64),
    end: (f64, f64),
    tolerance: f64,
    depth: u32,
    out: &mut Vec<(f64, f64)>,
) {
    let flat_enough = distance_to_line(control_a, start, end) <= tolerance
        && distance_to_line(control_b, start, end) <= tolerance;
    if depth >= MAX_FLATTEN_DEPTH || flat_enough {
        out.push(end);
        return;
    }
    let start_a = midpoint(start, control_a);
    let a_b = midpoint(control_a, control_b);
    let b_end = midpoint(control_b, end);
    let left_middle = midpoint(start_a, a_b);
    let right_middle = midpoint(a_b, b_end);
    let middle = midpoint(left_middle, right_middle);
    flatten_cubic(
        start,
        start_a,
        left_middle,
        middle,
        tolerance,
        depth + 1,
        out,
    );
    flatten_cubic(middle, right_middle, b_end, end, tolerance, depth + 1, out);
}

fn midpoint(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(polygons: &[CutoutPolygon]) -> (f64, f64, f64, f64) {
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for polygon in polygons {
            for point in &polygon.outer {
                min_x = min_x.min(point.x);
                min_y = min_y.min(point.y);
                max_x = max_x.max(point.x);
                max_y = max_y.max(point.y);
            }
        }
        (min_x, min_y, max_x, max_y)
    }

    #[test]
    fn given_capital_when_rendering_then_ink_matches_cap_height() {
        let polygons = render_outline_text(
            "H",
            10.0,
            MmPoint { x: 0.0, y: 0.0 },
            PlaqueFont::DejaVuSerif,
        )
        .expect("capital renders");

        assert_eq!(polygons.len(), 1);
        assert!(polygons[0].holes.is_empty());
        let (min_x, min_y, max_x, max_y) = bounds(&polygons);
        assert!(
            (max_y - min_y - 10.0).abs() < 0.05,
            "bounds: {min_y}..{max_y}"
        );
        assert!(max_x - min_x > 5.0, "capital H needs width");
        assert!(min_y < 0.0, "glyph extends above the baseline");
        assert!(min_x >= -0.001, "text starts at the origin");
    }

    #[test]
    fn given_letter_with_counter_when_rendering_then_counter_is_a_hole() {
        let polygons = render_outline_text(
            "O",
            10.0,
            MmPoint { x: 0.0, y: 0.0 },
            PlaqueFont::DejaVuSerif,
        )
        .expect("O renders");

        assert_eq!(polygons.len(), 1);
        assert_eq!(
            polygons[0].holes.len(),
            1,
            "O must keep its counter as a hole: {polygons:?}"
        );
    }

    #[test]
    fn given_stencil_font_when_rendering_counter_letter_then_counter_stays_connected_by_design() {
        for font in [
            PlaqueFont::StardosStencilBold,
            PlaqueFont::StardosStencilRegular,
            PlaqueFont::AllertaStencil,
        ] {
            // Stencil glyphs split into several solid arc polygons whose
            // designed gaps keep every counter connected to the outside;
            // the invariant is that no counter ever becomes a hole (which
            // would strand a retained island after the ink is cut out).
            for text in ["O", "o", "e", "A", "B", "8", "g", "a", "d", "Ö"] {
                let polygons = render_outline_text(text, 10.0, MmPoint { x: 0.0, y: 0.0 }, font)
                    .expect("stencil glyph renders");

                assert!(!polygons.is_empty(), "{font:?} {text:?}");
                assert!(
                    polygons.iter().all(|polygon| polygon.holes.is_empty()),
                    "stencil counters must not become holes: {font:?} {text:?}"
                );
            }
        }
    }

    #[test]
    fn given_two_letters_when_rendering_then_they_are_separate_polygons() {
        let polygons = render_outline_text(
            "HI",
            10.0,
            MmPoint { x: 0.0, y: 0.0 },
            PlaqueFont::DejaVuSerif,
        )
        .expect("two letters render");

        assert_eq!(polygons.len(), 2);
    }

    #[test]
    fn given_umlauts_when_rendering_then_they_are_supported() {
        let polygons = render_outline_text(
            "Müller",
            8.0,
            MmPoint { x: 0.0, y: 0.0 },
            PlaqueFont::DejaVuSerif,
        )
        .expect("umlauts render");

        assert!(!polygons.is_empty());
    }

    #[test]
    fn given_unsupported_character_when_rendering_then_error_names_the_character() {
        let error = render_outline_text(
            "Łódź",
            8.0,
            MmPoint { x: 0.0, y: 0.0 },
            PlaqueFont::DejaVuSerif,
        )
        .expect_err("Ł is outside the Latin-1 subset");

        assert!(error.to_string().contains('Ł'));
    }

    #[test]
    fn given_text_when_checking_support_then_first_unsupported_character_is_found() {
        assert_eq!(
            unsupported_character("Berlin", PlaqueFont::DejaVuSerif),
            None
        );
        assert_eq!(
            unsupported_character("Müller", PlaqueFont::DejaVuSerif),
            None
        );
        assert_eq!(
            unsupported_character("Łódź", PlaqueFont::DejaVuSerif),
            Some('Ł')
        );
        assert_eq!(
            unsupported_character("Gdańsk", PlaqueFont::DejaVuSerif),
            Some('ń')
        );
    }

    #[test]
    fn given_cap_height_when_rendering_then_text_scales_linearly() {
        let small = render_outline_text(
            "H",
            5.0,
            MmPoint { x: 0.0, y: 0.0 },
            PlaqueFont::DejaVuSerif,
        )
        .expect("small");
        let large = render_outline_text(
            "H",
            10.0,
            MmPoint { x: 0.0, y: 0.0 },
            PlaqueFont::DejaVuSerif,
        )
        .expect("large");

        let (_, small_min_y, _, small_max_y) = bounds(&small);
        let (_, large_min_y, _, large_max_y) = bounds(&large);
        let small_height = small_max_y - small_min_y;
        let large_height = large_max_y - large_min_y;
        assert!(
            (large_height / small_height - 2.0).abs() < 0.01,
            " heights: {small_height} vs {large_height}"
        );
    }

    #[test]
    fn given_blank_text_when_rendering_then_no_polygons() {
        let polygons = render_outline_text(
            "   ",
            8.0,
            MmPoint { x: 0.0, y: 0.0 },
            PlaqueFont::DejaVuSerif,
        )
        .expect("spaces render empty");

        assert!(polygons.is_empty());
    }

    #[test]
    fn given_invalid_cap_height_when_rendering_then_input_is_rejected() {
        assert_eq!(
            render_outline_text(
                "H",
                0.0,
                MmPoint { x: 0.0, y: 0.0 },
                PlaqueFont::DejaVuSerif
            ),
            Err(GeoError::InvalidWidthMm(0.0))
        );
    }

    #[test]
    fn given_rendered_glyph_when_checking_rings_then_all_rings_are_closed() {
        let polygons = render_outline_text(
            "B",
            10.0,
            MmPoint { x: 0.0, y: 0.0 },
            PlaqueFont::DejaVuSerif,
        )
        .expect("B renders");

        for polygon in &polygons {
            assert_eq!(polygon.outer.first(), polygon.outer.last());
            for hole in &polygon.holes {
                assert_eq!(hole.first(), hole.last());
            }
        }
        assert_eq!(polygons[0].holes.len(), 2, "B has two counters");
    }
}
