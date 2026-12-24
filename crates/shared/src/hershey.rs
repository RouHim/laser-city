//! Hershey font data handling: the embedded Simplex Roman font
//! (`futural.jhf`, JHF format), its parser, and the glyph table with
//! metrics. Crate-internal; the public text API lives in
//! [`crate::text_paths`].
//!
//! # Font data and license
//!
//! The glyph data is the Hershey Simplex Roman font (`futural.jhf`, JHF
//! format), embedded via `include_str!` from `futural.jhf` next to this
//! module. The data file is byte-identical (SHA-256
//! `4958a1d06ea04709feb530deaab53d1efa1285d0d3e92a4a3edd74d279871ced`)
//! to the upstream distribution:
//!
//! - Source: <https://github.com/kamalmostafa/hershey-fonts>
//!   (`hershey-fonts/futural.jhf`, project home
//!   <http://www.whence.com/hershey-fonts/>)
//! - Original data: Dr. A. V. Hershey, U.S. National Bureau of Standards,
//!   1967; JHF format conversion by James Hurt (Cognition, Inc.).
//!
//! The Hershey font data is in the public domain. The upstream distribution
//! asks that the following acknowledgements travel with the font data,
//! so they are recorded here in the module that embeds it:
//!
//! - The Hershey Fonts were originally created by Dr. A. V. Hershey while
//!   working at the U. S. National Bureau of Standards.
//! - The format of the font data in this distribution was originally
//!   created by James Hurt, Cognition, Inc., 900 Technology Park Drive,
//!   Billerica, MA 01821.
//!
//! # JHF format
//!
//! Each line holds one glyph: 5 chars glyph number, 3 chars vertex count
//! (which counts the left/right margin pair as one vertex), 1 char left
//! margin, 1 char right margin, then coordinate pairs relative to `'R'`;
//! the pair `" R"` is a pen-up marker that splits subpaths. Line *i* of
//! the file holds the glyph for ASCII `32 + i` — the same positional
//! mapping the reference C implementation (`libhersheyfont`) uses, because
//! the glyph number field of this distribution carries no usable codes.
//!
//! # Coordinate frames
//!
//! Raw JHF coordinates grow downwards, with the baseline at raw y = 9
//! ([`BASELINE_RAW`]) and the cap top at raw y = -12, giving a cap height
//! of 21 raw units ([`CAP_HEIGHT_RAW`]). The parser converts every glyph
//! into a local frame with the left margin at x = 0 and the baseline at
//! y = 0; [`crate::text_paths`] scales that frame to millimeters.

/// Cap height in raw JHF units (baseline raw y = 9 up to cap top raw y = -12).
pub(crate) const CAP_HEIGHT_RAW: f64 = 21.0;
/// Baseline in raw JHF y units.
const BASELINE_RAW: f64 = 9.0;

/// Embedded Hershey Simplex Roman font data (JHF format), see the module
/// documentation for source and license.
const HERSHEY_SIMPLEX_JHF: &str = include_str!("futural.jhf");

/// One glyph in the local frame: left margin at x = 0, baseline at y = 0,
/// y growing downwards (cap top at y = -21).
#[derive(Debug, Default)]
pub(crate) struct Glyph {
    /// Left margin in raw JHF units.
    pub(crate) left: f64,
    /// Right margin in raw JHF units.
    pub(crate) right: f64,
    /// Stroke subpaths in the local frame.
    pub(crate) subpaths: Vec<Vec<(f64, f64)>>,
}

/// Axis-aligned bounding box of a glyph's stroke points (local frame).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Bbox {
    pub(crate) min_x: f64,
    pub(crate) min_y: f64,
    pub(crate) max_x: f64,
    pub(crate) max_y: f64,
}

impl Glyph {
    /// Horizontal advance to the next glyph, in raw units.
    pub(crate) fn advance(&self) -> f64 {
        self.right - self.left
    }

    /// Bounding box over all stroke points, or `None` for an empty glyph.
    pub(crate) fn bbox(&self) -> Option<Bbox> {
        let mut bbox: Option<Bbox> = None;
        for subpath in &self.subpaths {
            for &(x, y) in subpath {
                bbox = Some(match bbox {
                    None => Bbox {
                        min_x: x,
                        min_y: y,
                        max_x: x,
                        max_y: y,
                    },
                    Some(b) => Bbox {
                        min_x: b.min_x.min(x),
                        min_y: b.min_y.min(y),
                        max_x: b.max_x.max(x),
                        max_y: b.max_y.max(y),
                    },
                });
            }
        }
        bbox
    }
}

/// The parsed font: one glyph per line of the JHF data.
#[derive(Debug)]
pub(crate) struct Font {
    /// Line *i* holds the glyph for ASCII `32 + i`.
    glyphs: Vec<Glyph>,
}

impl Font {
    /// Looks up the glyph for an ASCII character (32..=126).
    pub(crate) fn glyph_for(&self, c: char) -> Option<&Glyph> {
        let code = c as u32;
        if (32..=126).contains(&code) {
            self.glyphs.get((code - 32) as usize)
        } else {
            None
        }
    }
}

/// Parses the embedded JHF data into a [`Font`]. Lines that do not parse
/// degrade to an empty glyph so the positional ASCII mapping stays stable.
pub(crate) fn load_font() -> Font {
    let glyphs = HERSHEY_SIMPLEX_JHF
        .lines()
        .map(|line| parse_glyph_line(line).unwrap_or_default())
        .collect();
    Font { glyphs }
}

/// Parses one JHF glyph line into a [`Glyph`] (local frame).
///
/// JHF layout: 5 chars glyph number, 3 chars vertex count (which counts
/// the left/right margin pair as one vertex), 1 char left margin, 1 char
/// right margin, then coordinate pairs relative to `'R'`; the pair `" R"`
/// is a pen-up marker that splits subpaths.
fn parse_glyph_line(line: &str) -> Option<Glyph> {
    let bytes = line.as_bytes();
    if bytes.len() < 10 {
        return None;
    }
    let vertex_count = parse_fixed_uint(&bytes[5..8])?;
    let left = char_value(bytes[8]);
    let right = char_value(bytes[9]);
    if left > right {
        return None;
    }
    let data = &bytes[10..];
    if !data.len().is_multiple_of(2) || data.len() / 2 + 1 != vertex_count {
        return None;
    }
    let mut subpaths: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut current: Vec<(f64, f64)> = Vec::new();
    let (pairs, _) = data.as_chunks::<2>();
    for pair in pairs {
        if pair[0] == b' ' && pair[1] == b'R' {
            // Pen-up marker: finishes the current subpath.
            if !current.is_empty() {
                subpaths.push(std::mem::take(&mut current));
            }
        } else {
            // Shift into the local frame: left margin at x = 0,
            // baseline at y = 0 (raw y grows downwards).
            current.push((
                char_value(pair[0]) - left,
                char_value(pair[1]) - BASELINE_RAW,
            ));
        }
    }
    if !current.is_empty() {
        subpaths.push(current);
    }
    Some(Glyph {
        left,
        right,
        subpaths,
    })
}

/// Parses a space-padded decimal field of a JHF header.
fn parse_fixed_uint(field: &[u8]) -> Option<usize> {
    let mut value = 0usize;
    let mut seen_digit = false;
    for &byte in field {
        match byte {
            b'0'..=b'9' => {
                seen_digit = true;
                value = value * 10 + usize::from(byte - b'0');
            }
            b' ' if !seen_digit => {}
            _ => return None,
        }
    }
    seen_digit.then_some(value)
}

/// Decodes one JHF coordinate character; values are relative to `'R'`.
fn char_value(byte: u8) -> f64 {
    f64::from(i32::from(byte) - i32::from(b'R'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1e-9,
            "expected {expected}, got {actual}"
        );
    }

    fn assert_raw_points_close(actual: &[(f64, f64)], expected: &[(f64, f64)]) {
        assert_eq!(actual.len(), expected.len(), "point count mismatch");
        for (a, e) in actual.iter().zip(expected) {
            assert_close(a.0, e.0);
            assert_close(a.1, e.1);
        }
    }

    #[test]
    fn given_jhf_line_for_capital_a_when_parsing_then_margins_and_local_subpaths() {
        // Line 34 of futural.jhf (ASCII 'A'): two diagonals and a crossbar.
        // Raw points are relative to 'R' with the baseline at raw y = 9;
        // the parser shifts them into the local frame (left margin x = 0,
        // baseline y = 0).
        let glyph = parse_glyph_line("12345  9I[RFJ[ RRFZ[ RMTWT").expect("valid glyph line");

        assert_close(glyph.left, -9.0);
        assert_close(glyph.right, 9.0);
        assert_close(glyph.advance(), 18.0);
        assert_eq!(glyph.subpaths.len(), 3);
        assert_raw_points_close(&glyph.subpaths[0], &[(9.0, -21.0), (1.0, 0.0)]);
        assert_raw_points_close(&glyph.subpaths[1], &[(9.0, -21.0), (17.0, 0.0)]);
        assert_raw_points_close(&glyph.subpaths[2], &[(4.0, -7.0), (14.0, -7.0)]);
    }

    #[test]
    fn given_jhf_line_with_pen_up_when_parsing_then_subpaths_split() {
        // Line 2 of futural.jhf (ASCII '!'): a vertical stroke, pen up,
        // then the dot as a small diamond.
        let glyph = parse_glyph_line("12345  9MWRFRT RRYQZR[SZRY").expect("valid glyph line");

        assert_close(glyph.left, -5.0);
        assert_close(glyph.right, 5.0);
        assert_eq!(glyph.subpaths.len(), 2);
        assert_raw_points_close(&glyph.subpaths[0], &[(5.0, -21.0), (5.0, -7.0)]);
        assert_raw_points_close(
            &glyph.subpaths[1],
            &[
                (5.0, -2.0),
                (4.0, -1.0),
                (5.0, 0.0),
                (6.0, -1.0),
                (5.0, -2.0),
            ],
        );
    }

    #[test]
    fn given_malformed_jhf_lines_when_parsing_then_returns_none() {
        assert!(parse_glyph_line("").is_none());
        assert!(parse_glyph_line("garbage").is_none());
        // Truncated vertex data: 7 pairs but the header announces 9 vertices.
        assert!(parse_glyph_line("12345  9MWRFRT RRYQZR[SZ").is_none());
        // Left margin right of the right margin.
        assert!(parse_glyph_line("12345  9WMRFRT RRYQZR[SZRY").is_none());
        // Non-numeric vertex count.
        assert!(parse_glyph_line("12345  xMWRFRT RRYQZR[SZRY").is_none());
    }

    #[test]
    fn given_embedded_font_data_when_parsing_then_all_lines_valid_and_ascii_mapped() {
        let lines: Vec<&str> = HERSHEY_SIMPLEX_JHF.lines().collect();
        assert_eq!(lines.len(), 96);
        for line in &lines {
            assert!(
                parse_glyph_line(line).is_some(),
                "line must parse: {line:?}"
            );
        }

        let font = load_font();
        assert_eq!(font.glyphs.len(), 96);

        let space = font.glyph_for(' ').expect("space glyph");
        assert_close(space.advance(), 16.0);
        assert!(space.subpaths.is_empty());

        let capital_a = font.glyph_for('A').expect("A glyph");
        assert_close(capital_a.left, -9.0);
        assert_close(capital_a.right, 9.0);
        assert_eq!(capital_a.subpaths.len(), 3);

        let lower_a = font.glyph_for('a').expect("a glyph");
        assert_close(lower_a.left, -9.0);
        assert_close(lower_a.right, 10.0);
        assert_eq!(lower_a.subpaths.len(), 2);

        assert!(font.glyph_for('\u{7f}').is_none());
        assert!(font.glyph_for('€').is_none());
    }
}
