//! Text-to-path geometry for the optional text block (city name,
//! coordinates, ODbL attribution) as single-stroke engraving paths.
//!
//! # Why single-stroke
//!
//! Outlined fonts describe the *contour* of each glyph, so a laser would
//! trace every contour. Single-stroke (engraving) fonts describe the *center
//! line* of each stroke: every glyph is engraved with one pass per stroke,
//! which is the standard choice for laser engraving and keeps the export
//! importable in xTool Studio without any font installation.
//!
//! # Character set
//!
//! - ASCII 32..=126 from the embedded Hershey Simplex Roman font; the font
//!   data, its parser, and its license live in [`crate::hershey`].
//! - The German umlauts ä ö ü Ä Ö Ü are composed: the base glyph plus two
//!   short vertical dot strokes derived from the base glyph's bounding box.
//! - ß and © are self-defined single-stroke glyphs (see `sharp_s_glyph`
//!   and `copyright_glyph`); © lets the ODbL attribution render fully.
//! - Any other character renders as a fallback rectangle, so unsupported
//!   input stays visible in the preview instead of disappearing silently.
//!
//! # Coordinate frames and pipeline
//!
//! Glyphs live in a local frame (left margin x = 0, baseline y = 0, cap
//! top y = -21, y growing downwards) defined in [`crate::hershey`].
//! [`render_text`] scales that frame so the cap height equals
//! `cap_height_mm` and emits millimeter canvas points (Y down, like
//! [`MmCanvas`]). [`mm_to_projected`] maps the result back into projected
//! Web Mercator meters, so text flows through the existing export pipeline
//! (clipping, SVG, XCS) like any other layer.

use crate::hershey::{CAP_HEIGHT_RAW, Font, Glyph, load_font};
use crate::mercator::ProjectedPoint;
use crate::mm_canvas::{MmCanvas, MmPoint};
use std::fmt;

/// Line spacing as a multiple of the cap height.
const LINE_SPACING_FACTOR: f64 = 1.5;
/// Advance width of the fallback rectangle for unsupported characters.
const FALLBACK_ADVANCE_RAW: f64 = 18.0;
/// Horizontal distance of each umlaut dot from the glyph bbox center.
const UMLAUT_DOT_OFFSET_RAW: f64 = 3.0;
/// Vertical gap between the glyph bbox top and an umlaut dot.
const UMLAUT_DOT_GAP_RAW: f64 = 3.0;
/// Length of an umlaut dot stroke.
const UMLAUT_DOT_LENGTH_RAW: f64 = 3.0;
/// Probe span in projected meters used to recover the canvas scale from
/// [`MmCanvas::project`]. Large enough that differencing two project
/// outputs stays accurate at web-mercator magnitudes (~1e7 m).
const PROBE_SPAN_M: f64 = 65_536.0;

/// Horizontal alignment of a text line against the origin x coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    /// The line starts at the origin x coordinate.
    Left,
    /// The line is centered on the origin x coordinate.
    Center,
}

/// Errors that can occur while rendering text paths.
#[derive(Debug, Clone, PartialEq)]
pub enum TextPathError {
    /// The requested cap height is not positive and finite.
    InvalidCapHeight(f64),
}

impl fmt::Display for TextPathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCapHeight(height) => write!(
                f,
                "cap height of {height} mm is invalid: must be a positive finite number"
            ),
        }
    }
}

impl std::error::Error for TextPathError {}

/// Renders `lines` into single-stroke subpaths in millimeter canvas space
/// (Y pointing down, like [`MmCanvas`]).
///
/// `origin` is the baseline anchor of the first line: with
/// [`TextAlign::Left`] each line starts at `origin.x`, with
/// [`TextAlign::Center`] each line is centered on `origin.x`. Further lines
/// are placed below with a line spacing of 1.5 times the cap height.
/// `cap_height_mm` is the height of capital letters in millimeters; all
/// glyph geometry scales with it.
///
/// The returned subpaths are in millimeters and can be mapped back into
/// projected meters with [`mm_to_projected`] to flow through the export
/// pipeline like any other layer paths.
pub fn render_text(
    lines: &[&str],
    cap_height_mm: f64,
    origin: MmPoint,
    align: TextAlign,
) -> Result<Vec<Vec<MmPoint>>, TextPathError> {
    if !cap_height_mm.is_finite() || cap_height_mm <= 0.0 {
        return Err(TextPathError::InvalidCapHeight(cap_height_mm));
    }
    let font = TextFont::load();
    let scale = cap_height_mm / CAP_HEIGHT_RAW;
    let line_spacing_mm = cap_height_mm * LINE_SPACING_FACTOR;
    let mut subpaths = Vec::new();
    for (line_index, line) in lines.iter().enumerate() {
        let baseline_y = origin.y + line_index as f64 * line_spacing_mm;
        let line_width_mm = line.chars().map(|c| advance_of(&font, c)).sum::<f64>() * scale;
        let line_start_x = match align {
            TextAlign::Left => origin.x,
            TextAlign::Center => origin.x - line_width_mm / 2.0,
        };
        let mut pen_x = 0.0;
        for c in line.chars() {
            let (plan, advance) = plan_char(&font, c);
            match plan {
                CharPlan::Single(glyph) => {
                    push_glyph_subpaths(
                        glyph,
                        pen_x,
                        line_start_x,
                        baseline_y,
                        scale,
                        &mut subpaths,
                    );
                }
                CharPlan::Umlaut(glyph) => {
                    push_glyph_subpaths(
                        glyph,
                        pen_x,
                        line_start_x,
                        baseline_y,
                        scale,
                        &mut subpaths,
                    );
                    push_umlaut_dots(glyph, pen_x, line_start_x, baseline_y, scale, &mut subpaths);
                }
                CharPlan::Fallback => {
                    push_fallback_rect(pen_x, line_start_x, baseline_y, scale, &mut subpaths);
                }
            }
            pen_x += advance;
        }
    }
    Ok(subpaths)
}

/// Inverse of [`MmCanvas::project`]: maps a millimeter canvas point back
/// into projected Web Mercator meters.
///
/// [`MmCanvas`] keeps its extent and scale private, so the affine
/// projection is recovered from two support points of `project` itself:
/// `project((0, 0))` = (-min_x * scale, max_y * scale) and the difference
/// `project((span, 0))` - `project((0, 0))` = (span * scale, 0). The probe
/// span is large (2^16 m) so that recovering the scale by differencing
/// stays accurate at web-mercator magnitudes (~1e7 m); the remaining
/// round-trip error is at nanometer scale, far below the micrometer
/// precision of the export writers.
pub fn mm_to_projected(canvas: &MmCanvas, point: MmPoint) -> ProjectedPoint {
    let origin_mm = canvas.project(ProjectedPoint { x: 0.0, y: 0.0 });
    let probe_mm = canvas.project(ProjectedPoint {
        x: PROBE_SPAN_M,
        y: 0.0,
    });
    let scale = (probe_mm.x - origin_mm.x) / PROBE_SPAN_M;
    debug_assert!(scale > 0.0, "a valid canvas has a positive scale");
    ProjectedPoint {
        x: (point.x - origin_mm.x) / scale,
        y: (origin_mm.y - point.y) / scale,
    }
}

/// The font used for rendering: the parsed Hershey glyph table plus the
/// self-defined glyphs (sharp s and copyright sign), which are defined in
/// this module rather than in the font data.
struct TextFont {
    font: Font,
    sharp_s: Glyph,
    copyright: Glyph,
}

impl TextFont {
    fn load() -> Self {
        Self {
            font: load_font(),
            sharp_s: sharp_s_glyph(),
            copyright: copyright_glyph(),
        }
    }

    /// Looks up the glyph for an ASCII character (32..=126).
    fn glyph_for(&self, c: char) -> Option<&Glyph> {
        self.font.glyph_for(c)
    }
}

/// How one character is rendered.
enum CharPlan<'a> {
    /// A plain font glyph.
    Single(&'a Glyph),
    /// A base glyph plus two composed umlaut dots.
    Umlaut(&'a Glyph),
    /// The fallback rectangle for unsupported characters.
    Fallback,
}

/// Resolves a character to its render plan and advance width (raw units).
fn plan_char<'a>(font: &'a TextFont, c: char) -> (CharPlan<'a>, f64) {
    let umlaut_glyph = umlaut_base(c).and_then(|base| font.glyph_for(base));
    if let Some(glyph) = umlaut_glyph {
        return (CharPlan::Umlaut(glyph), glyph.advance());
    }
    if c == 'ß' {
        return (CharPlan::Single(&font.sharp_s), font.sharp_s.advance());
    }
    if c == '©' {
        return (CharPlan::Single(&font.copyright), font.copyright.advance());
    }
    if let Some(glyph) = font.glyph_for(c) {
        return (CharPlan::Single(glyph), glyph.advance());
    }
    (CharPlan::Fallback, FALLBACK_ADVANCE_RAW)
}

/// Advance width of one character in raw units.
fn advance_of(font: &TextFont, c: char) -> f64 {
    plan_char(font, c).1
}

/// Maps a German umlaut to its base letter.
fn umlaut_base(c: char) -> Option<char> {
    match c {
        'ä' => Some('a'),
        'ö' => Some('o'),
        'ü' => Some('u'),
        'Ä' => Some('A'),
        'Ö' => Some('O'),
        'Ü' => Some('U'),
        _ => None,
    }
}

/// The self-defined single-stroke sharp s in the local frame (baseline
/// y = 0, cap top y = -21, y growing downwards), shaped after a
/// sans-serif ß that matches the Simplex Roman style: a full-height stem,
/// a small upper bowl rejoining the stem, and a lower bowl sweeping into
/// a left-pointing tail below the baseline.
fn sharp_s_glyph() -> Glyph {
    Glyph {
        left: -10.0,
        right: 9.0,
        subpaths: vec![vec![
            (4.0, 0.0),   // stem foot on the baseline
            (4.0, -21.0), // stem top at cap height
            (7.0, -21.0), // upper bowl
            (10.0, -20.0),
            (12.0, -18.0),
            (13.0, -15.0),
            (12.0, -12.0),
            (10.0, -10.0),
            (7.0, -9.0),
            (4.0, -9.0), // upper bowl rejoins the stem
            (8.0, -8.0), // lower bowl
            (11.0, -7.0),
            (14.0, -5.0),
            (15.0, -2.0),
            (14.0, 0.0),
            (12.0, 2.0), // tail below the baseline
            (9.0, 4.0),
            (6.0, 5.0),
            (3.0, 5.0), // tail tip pointing left
        ]],
    }
}

/// The self-defined single-stroke copyright sign in the local frame
/// (baseline y = 0, cap top y = -21, y growing downwards): an outer
/// circle spanning the cap height with a small open "c" arc inside.
/// Points are already in the local frame; `left`/`right` only define the
/// advance (20 raw units, comparable to other capital letters).
fn copyright_glyph() -> Glyph {
    const CENTER_X: f64 = 10.0;
    const CENTER_Y: f64 = -10.5; // mid cap height
    const OUTER_RADIUS: f64 = 9.0;
    const INNER_RADIUS: f64 = 4.5;
    const CIRCLE_SEGMENTS: usize = 16;
    const ARC_SEGMENTS: usize = 8;
    // The inner "c" opens to the right: the arc omits the sector around
    // angle 0 and runs the long way around the left.
    const ARC_START_DEG: f64 = 40.0;
    const ARC_END_DEG: f64 = 320.0;

    let mut circle: Vec<(f64, f64)> = (0..CIRCLE_SEGMENTS)
        .map(|k| {
            let angle = k as f64 * std::f64::consts::TAU / CIRCLE_SEGMENTS as f64;
            (
                CENTER_X + OUTER_RADIUS * angle.cos(),
                CENTER_Y + OUTER_RADIUS * angle.sin(),
            )
        })
        .collect();
    if let Some(&first) = circle.first() {
        circle.push(first); // close the circle
    }
    let arc: Vec<(f64, f64)> = (0..=ARC_SEGMENTS)
        .map(|k| {
            let deg =
                ARC_START_DEG + (ARC_END_DEG - ARC_START_DEG) * k as f64 / ARC_SEGMENTS as f64;
            let angle = deg.to_radians();
            (
                CENTER_X + INNER_RADIUS * angle.cos(),
                CENTER_Y + INNER_RADIUS * angle.sin(),
            )
        })
        .collect();
    Glyph {
        left: 0.0,
        right: 20.0,
        subpaths: vec![circle, arc],
    }
}

/// Converts one local-frame point to millimeter canvas space.
fn to_mm(line_start_x: f64, baseline_y: f64, scale: f64, pen_x: f64, point: (f64, f64)) -> MmPoint {
    MmPoint {
        x: line_start_x + (pen_x + point.0) * scale,
        y: baseline_y + point.1 * scale,
    }
}

/// Appends a glyph's stroke subpaths, transformed to millimeters.
fn push_glyph_subpaths(
    glyph: &Glyph,
    pen_x: f64,
    line_start_x: f64,
    baseline_y: f64,
    scale: f64,
    out: &mut Vec<Vec<MmPoint>>,
) {
    for subpath in &glyph.subpaths {
        out.push(
            subpath
                .iter()
                .map(|&point| to_mm(line_start_x, baseline_y, scale, pen_x, point))
                .collect(),
        );
    }
}

/// Appends the two composed umlaut dots of a base glyph: short vertical
/// strokes above the base glyph's bounding box, symmetric about its
/// horizontal center.
fn push_umlaut_dots(
    glyph: &Glyph,
    pen_x: f64,
    line_start_x: f64,
    baseline_y: f64,
    scale: f64,
    out: &mut Vec<Vec<MmPoint>>,
) {
    let Some(bbox) = glyph.bbox() else {
        return;
    };
    let center_x = (bbox.min_x + bbox.max_x) / 2.0;
    let dot_top = bbox.min_y - UMLAUT_DOT_GAP_RAW - UMLAUT_DOT_LENGTH_RAW;
    let dot_bottom = bbox.min_y - UMLAUT_DOT_GAP_RAW;
    for side in [-1.0, 1.0] {
        let x = center_x + side * UMLAUT_DOT_OFFSET_RAW;
        out.push(vec![
            to_mm(line_start_x, baseline_y, scale, pen_x, (x, dot_top)),
            to_mm(line_start_x, baseline_y, scale, pen_x, (x, dot_bottom)),
        ]);
    }
}

/// Appends the fallback rectangle for an unsupported character: a closed
/// box spanning the cap height, inset by one raw unit.
fn push_fallback_rect(
    pen_x: f64,
    line_start_x: f64,
    baseline_y: f64,
    scale: f64,
    out: &mut Vec<Vec<MmPoint>>,
) {
    let inset = 1.0;
    let left = inset;
    let right = FALLBACK_ADVANCE_RAW - inset;
    let top = inset - CAP_HEIGHT_RAW;
    let bottom = -inset;
    let rect = [
        (left, top),
        (right, top),
        (right, bottom),
        (left, bottom),
        (left, top),
    ];
    out.push(
        rect.iter()
            .map(|&point| to_mm(line_start_x, baseline_y, scale, pen_x, point))
            .collect(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extent::MapExtent;
    use crate::mercator::ProjectedPoint;
    use crate::mm_canvas::MmCanvas;

    fn origin() -> MmPoint {
        MmPoint { x: 0.0, y: 0.0 }
    }

    fn mm(x: f64, y: f64) -> MmPoint {
        MmPoint { x, y }
    }

    fn subpath(points: &[(f64, f64)]) -> Vec<MmPoint> {
        points.iter().map(|&(x, y)| mm(x, y)).collect()
    }

    fn assert_close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1e-9,
            "expected {expected}, got {actual}"
        );
    }

    fn sample_canvas() -> MmCanvas {
        let extent = MapExtent {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 1024.0,
            max_y: 512.0,
        };
        MmCanvas::new(extent, 128.0).expect("valid canvas")
    }

    // ---------- Rendering ----------

    #[test]
    fn given_capital_a_when_rendering_then_expected_subpaths_in_mm() {
        // Cap height 21 mm makes the scale exactly 1 mm per raw unit, so
        // millimeter coordinates equal the local glyph frame.
        let rendered = render_text(&["A"], 21.0, origin(), TextAlign::Left).expect("render");

        assert_eq!(
            rendered,
            vec![
                subpath(&[(9.0, -21.0), (1.0, 0.0)]),
                subpath(&[(9.0, -21.0), (17.0, 0.0)]),
                subpath(&[(4.0, -7.0), (14.0, -7.0)]),
            ]
        );
    }

    #[test]
    fn given_half_cap_height_when_rendering_then_coordinates_scale() {
        let rendered = render_text(&["A"], 10.5, origin(), TextAlign::Left).expect("render");

        assert_eq!(
            rendered,
            vec![
                subpath(&[(4.5, -10.5), (0.5, 0.0)]),
                subpath(&[(4.5, -10.5), (8.5, 0.0)]),
                subpath(&[(2.0, -3.5), (7.0, -3.5)]),
            ]
        );
    }

    #[test]
    fn given_left_align_when_rendering_then_line_starts_at_origin_x() {
        let rendered = render_text(&["A"], 21.0, mm(100.0, 50.0), TextAlign::Left).expect("render");

        assert_eq!(
            rendered,
            vec![
                subpath(&[(109.0, 29.0), (101.0, 50.0)]),
                subpath(&[(109.0, 29.0), (117.0, 50.0)]),
                subpath(&[(104.0, 43.0), (114.0, 43.0)]),
            ]
        );
    }

    #[test]
    fn given_center_align_when_rendering_then_line_is_centered_on_origin_x() {
        let rendered =
            render_text(&["A"], 21.0, mm(100.0, 50.0), TextAlign::Center).expect("render");

        assert_eq!(
            rendered,
            vec![
                subpath(&[(100.0, 29.0), (92.0, 50.0)]),
                subpath(&[(100.0, 29.0), (108.0, 50.0)]),
                subpath(&[(95.0, 43.0), (105.0, 43.0)]),
            ]
        );

        // The drawn bounding box is centered on the origin x.
        let min_x = rendered
            .iter()
            .flatten()
            .map(|p| p.x)
            .fold(f64::INFINITY, f64::min);
        let max_x = rendered
            .iter()
            .flatten()
            .map(|p| p.x)
            .fold(f64::NEG_INFINITY, f64::max);
        assert_close((min_x + max_x) / 2.0, 100.0);
    }

    #[test]
    fn given_two_lines_when_rendering_then_second_baseline_lies_below_first() {
        let rendered = render_text(&["A", "A"], 21.0, origin(), TextAlign::Left).expect("render");

        assert_eq!(rendered.len(), 6);
        // Line spacing is 1.5 × cap height = 31.5 mm.
        assert_eq!(
            &rendered[3..],
            &[
                subpath(&[(9.0, 10.5), (1.0, 31.5)]),
                subpath(&[(9.0, 10.5), (17.0, 31.5)]),
                subpath(&[(4.0, 24.5), (14.0, 24.5)]),
            ]
        );
    }

    #[test]
    fn given_space_between_letters_when_rendering_then_space_advances_without_subpaths() {
        let with_space = render_text(&["A A"], 21.0, origin(), TextAlign::Left).expect("render");
        let without_space = render_text(&["AA"], 21.0, origin(), TextAlign::Left).expect("render");

        assert_eq!(with_space.len(), without_space.len());
        // The space glyph draws nothing but advances by 16 raw units.
        assert_eq!(without_space[3], subpath(&[(27.0, -21.0), (19.0, 0.0)]));
        assert_eq!(with_space[3], subpath(&[(43.0, -21.0), (35.0, 0.0)]));
    }

    #[test]
    fn given_lowercase_umlaut_when_rendering_then_base_glyph_plus_two_dots() {
        let base = render_text(&["a"], 21.0, origin(), TextAlign::Left).expect("render");
        let umlaut = render_text(&["ä"], 21.0, origin(), TextAlign::Left).expect("render");

        assert_eq!(umlaut.len(), base.len() + 2);
        assert_eq!(&umlaut[..base.len()], &base[..]);
        // Two short vertical dot strokes above the base glyph's bounding
        // box (top at y = -14), symmetric about its center x = 9.
        assert_eq!(umlaut[base.len()], subpath(&[(6.0, -20.0), (6.0, -17.0)]));
        assert_eq!(
            umlaut[base.len() + 1],
            subpath(&[(12.0, -20.0), (12.0, -17.0)])
        );
    }

    #[test]
    fn given_uppercase_umlaut_when_rendering_then_dots_lie_above_cap_height() {
        let base = render_text(&["A"], 21.0, origin(), TextAlign::Left).expect("render");
        let umlaut = render_text(&["Ä"], 21.0, origin(), TextAlign::Left).expect("render");

        assert_eq!(umlaut.len(), base.len() + 2);
        assert_eq!(&umlaut[..base.len()], &base[..]);
        // Cap top is y = -21; the dots sit above it.
        assert_eq!(umlaut[base.len()], subpath(&[(6.0, -27.0), (6.0, -24.0)]));
        assert_eq!(
            umlaut[base.len() + 1],
            subpath(&[(12.0, -27.0), (12.0, -24.0)])
        );
    }

    #[test]
    fn given_word_with_umlaut_when_rendering_then_more_subpaths_than_without() {
        let with_umlaut =
            render_text(&["München"], 21.0, origin(), TextAlign::Left).expect("render");
        let without_umlaut =
            render_text(&["Munchen"], 21.0, origin(), TextAlign::Left).expect("render");

        assert!(!without_umlaut.is_empty());
        // 'ü' is 'u' plus exactly two dot strokes.
        assert_eq!(with_umlaut.len(), without_umlaut.len() + 2);
    }

    #[test]
    fn given_sharp_s_when_rendering_then_own_stroke_glyph() {
        let rendered = render_text(&["ß"], 21.0, origin(), TextAlign::Left).expect("render");

        assert_eq!(
            rendered,
            vec![subpath(&[
                (4.0, 0.0),
                (4.0, -21.0),
                (7.0, -21.0),
                (10.0, -20.0),
                (12.0, -18.0),
                (13.0, -15.0),
                (12.0, -12.0),
                (10.0, -10.0),
                (7.0, -9.0),
                (4.0, -9.0),
                (8.0, -8.0),
                (11.0, -7.0),
                (14.0, -5.0),
                (15.0, -2.0),
                (14.0, 0.0),
                (12.0, 2.0),
                (9.0, 4.0),
                (6.0, 5.0),
                (3.0, 5.0),
            ])]
        );
    }

    #[test]
    fn given_sharp_s_after_letter_when_rendering_then_it_advances_the_pen() {
        let rendered = render_text(&["Aß"], 21.0, origin(), TextAlign::Left).expect("render");

        assert_eq!(rendered.len(), 4);
        // 'A' advances by 18 raw units; the sharp s stem foot (local x = 4)
        // lands at x = 22 mm on the baseline.
        assert_eq!(rendered[3][0], mm(22.0, 0.0));
        assert_eq!(rendered[3].len(), 19);
    }

    #[test]
    fn given_copyright_sign_when_rendering_then_real_glyph_instead_of_fallback() {
        let rendered = render_text(&["©"], 21.0, origin(), TextAlign::Left).expect("render");

        // Two subpaths (outer circle + inner "c" arc), not the 5-point
        // fallback rectangle an unsupported character would produce.
        assert_eq!(rendered.len(), 2);
        let fallback = render_text(&["€"], 21.0, origin(), TextAlign::Left).expect("render");
        assert_ne!(rendered, fallback);

        // Outer circle: 16 segments plus the closing point, closed, every
        // point on a circle of radius 9 around (10, -10.5) — at cap height
        // 21 mm the scale is 1, so mm coordinates equal the local frame.
        let circle = &rendered[0];
        assert_eq!(circle.len(), 17);
        assert_eq!(circle.first(), circle.last());
        for p in circle {
            let distance = ((p.x - 10.0).powi(2) + (p.y + 10.5).powi(2)).sqrt();
            assert!(
                (distance - 9.0).abs() < 1e-9,
                "circle point off radius: {p:?}"
            );
            assert!(p.x >= 0.0 && p.x <= 20.0, "circle exceeds advance: {p:?}");
        }

        // Inner "c": 9 arc points on a circle of radius 4.5 around the same
        // center, leaving the right side open.
        let arc = &rendered[1];
        assert_eq!(arc.len(), 9);
        for p in arc {
            let distance = ((p.x - 10.0).powi(2) + (p.y + 10.5).powi(2)).sqrt();
            assert!((distance - 4.5).abs() < 1e-9, "arc point off radius: {p:?}");
        }
        let max_x = arc.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
        assert!(max_x < 10.0 + 4.5, "arc must not close on the right");
    }

    #[test]
    fn given_copyright_sign_before_letter_when_rendering_then_it_advances_the_pen() {
        let rendered = render_text(&["©A"], 21.0, origin(), TextAlign::Left).expect("render");

        // © advances by 20 raw units; the 'A' first point (local x = 9)
        // lands at x = 29 mm.
        assert_eq!(rendered.len(), 5);
        assert_eq!(rendered[2], subpath(&[(29.0, -21.0), (21.0, 0.0)]));
    }

    #[test]
    fn given_odbl_attribution_string_when_rendering_then_renders_without_error() {
        let with_copyright = render_text(
            &["Kartendaten © OpenStreetMap contributors (ODbL)"],
            21.0,
            origin(),
            TextAlign::Left,
        )
        .expect("render");
        assert!(!with_copyright.is_empty());

        // The © contributes its two glyph subpaths (circle + inner c) where
        // an unsupported character would contribute exactly one fallback
        // rectangle; every other character is identical in both strings.
        let with_fallback = render_text(
            &["Kartendaten € OpenStreetMap contributors (ODbL)"],
            21.0,
            origin(),
            TextAlign::Left,
        )
        .expect("render");
        assert_eq!(with_copyright.len(), with_fallback.len() + 1);
    }

    #[test]
    fn given_unknown_char_when_rendering_then_fallback_rectangle() {
        let rendered = render_text(&["€"], 21.0, origin(), TextAlign::Left).expect("render");

        assert_eq!(
            rendered,
            vec![subpath(&[
                (1.0, -20.0),
                (17.0, -20.0),
                (17.0, -1.0),
                (1.0, -1.0),
                (1.0, -20.0),
            ])]
        );

        // Any other unsupported character falls back the same way.
        let accented = render_text(&["é"], 21.0, origin(), TextAlign::Left).expect("render");
        assert_eq!(accented, rendered);
    }

    #[test]
    fn given_unknown_char_before_letter_when_rendering_then_letter_shifts_by_fallback_advance() {
        let rendered = render_text(&["€A"], 21.0, origin(), TextAlign::Left).expect("render");

        assert_eq!(rendered.len(), 4);
        // The fallback rectangle advances by 18 raw units, so the 'A'
        // starts at pen x = 18.
        assert_eq!(rendered[1], subpath(&[(27.0, -21.0), (19.0, 0.0)]));
    }

    #[test]
    fn given_empty_input_when_rendering_then_no_subpaths() {
        assert_eq!(
            render_text(&[], 21.0, origin(), TextAlign::Left).expect("render"),
            Vec::<Vec<MmPoint>>::new()
        );
        assert_eq!(
            render_text(&[""], 21.0, origin(), TextAlign::Left).expect("render"),
            Vec::<Vec<MmPoint>>::new()
        );
        assert_eq!(
            render_text(&[" "], 21.0, origin(), TextAlign::Left).expect("render"),
            Vec::<Vec<MmPoint>>::new()
        );
    }

    #[test]
    fn given_invalid_cap_height_when_rendering_then_returns_error() {
        assert_eq!(
            render_text(&["A"], 0.0, origin(), TextAlign::Left),
            Err(TextPathError::InvalidCapHeight(0.0))
        );
        assert_eq!(
            render_text(&["A"], -5.0, origin(), TextAlign::Left),
            Err(TextPathError::InvalidCapHeight(-5.0))
        );
        assert!(matches!(
            render_text(&["A"], f64::NAN, origin(), TextAlign::Left),
            Err(TextPathError::InvalidCapHeight(v)) if v.is_nan()
        ));
        assert!(matches!(
            render_text(&["A"], f64::INFINITY, origin(), TextAlign::Left),
            Err(TextPathError::InvalidCapHeight(v)) if v.is_infinite()
        ));
    }

    #[test]
    fn given_invalid_cap_height_when_displaying_error_then_message_is_actionable() {
        let message = TextPathError::InvalidCapHeight(0.0).to_string();

        assert!(message.contains("cap height"));
        assert!(message.contains('0'));
        assert!(message.contains("positive finite"));
    }

    // ---------- Inverse projection ----------

    #[test]
    fn given_canvas_when_inverting_mm_point_then_exact_projected_point() {
        let canvas = sample_canvas();
        // Scale is 128 mm / 1024 m = 0.125 mm/m (binary exact), so these
        // inversions are exact: the canvas center is the extent center and
        // the top-left mm corner is the north-west extent corner.
        assert_eq!(
            mm_to_projected(&canvas, mm(64.0, 32.0)),
            ProjectedPoint { x: 512.0, y: 256.0 }
        );
        assert_eq!(
            mm_to_projected(&canvas, mm(0.0, 0.0)),
            ProjectedPoint { x: 0.0, y: 512.0 }
        );
        assert_eq!(
            mm_to_projected(&canvas, mm(128.0, 64.0)),
            ProjectedPoint { x: 1024.0, y: 0.0 }
        );
    }

    #[test]
    fn given_canvas_when_projecting_round_trip_then_identity() {
        let canvas = sample_canvas();

        for point in [
            mm(0.0, 0.0),
            mm(128.0, 64.0),
            mm(64.0, 32.0),
            mm(13.7, 59.1),
        ] {
            let back = canvas.project(mm_to_projected(&canvas, point));
            assert_close(back.x, point.x);
            assert_close(back.y, point.y);
        }
    }

    #[test]
    fn given_mercator_canvas_when_projecting_round_trip_then_identity_within_micrometers() {
        let extent = MapExtent::from_lat_lon_bbox(52.3, 13.0, 52.7, 13.5).expect("valid bbox");
        let canvas = MmCanvas::new(extent, 200.0).expect("valid canvas");

        // At web-mercator magnitudes (~1e7 m) f64 cancellation limits the
        // round trip to nanometer scale (measured ~1e-11 mm here). The
        // tolerance of 1e-6 mm is still a thousand times tighter than the
        // micrometer precision of the export writers (fmt_mm), while
        // leaving room for platform libm differences in the projection.
        for point in [
            mm(0.0, 0.0),
            mm(200.0, canvas.height_mm()),
            mm(100.0, canvas.height_mm() / 2.0),
            mm(13.7, 59.1),
        ] {
            let back = canvas.project(mm_to_projected(&canvas, point));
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
