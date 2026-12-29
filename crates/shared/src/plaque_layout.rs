//! City-name plaque layout for the picture-look cutout.
//!
//! The plaque is the retained rectangle that widens the lower frame bar
//! inwards, flush with the bottom canvas edge; the letter ink is cut out
//! of it so the backing material shows through as light letters. This
//! module owns the layout math (size, shrink-to-fit, centering) and the
//! non-fatal omission warnings; [`crate::cutout_geometry::build_cutout`]
//! unions the rectangle into the retained sheet and cuts the ink out in
//! a second connect pass.

use crate::cutout_geometry::{CutoutInput, CutoutPolygon, CutoutWarning, rectangle_polygon};
use crate::error::GeoError;
use crate::mm_canvas::MmPoint;
use crate::outline_text::{render_outline_text, unsupported_character};

const TEXT_CAP_HEIGHT_MIN_MM: f64 = 2.5;
const TEXT_CAP_HEIGHT_MAX_MM: f64 = 9.0;
const TEXT_CAP_HEIGHT_ABSOLUTE_MIN_MM: f64 = 1.0;
const CAP_HEIGHT_WIDTH_RATIO: f64 = 0.028;
const PLAQUE_PADDING_X_MM: f64 = 2.5;
const PLAQUE_PADDING_Y_MM: f64 = 2.0;
const PLAQUE_SIDE_MARGIN_MM: f64 = 2.0;

/// The laid-out city-name plaque: the retained rectangle that widens
/// the lower frame bar inwards, and the letter ink that is cut out of
/// it so the backing material shows through as light letters.
pub(crate) struct PlaqueLayout {
    /// `None` when the name was omitted (see `warnings`).
    pub(crate) rect: Option<CutoutPolygon>,
    pub(crate) ink: Vec<CutoutPolygon>,
    pub(crate) warnings: Vec<CutoutWarning>,
    /// Actual cap height after the existing shrink-to-fit pass.
    pub(crate) cap_height_mm: Option<f64>,
}

fn omitted(warning: CutoutWarning) -> Option<PlaqueLayout> {
    Some(PlaqueLayout {
        rect: None,
        ink: Vec::new(),
        warnings: vec![warning],
        cap_height_mm: None,
    })
}

fn ink_bounds(polygons: &[CutoutPolygon]) -> Option<(f64, f64, f64, f64)> {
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
    (min_x < max_x && min_y < max_y).then_some((min_x, min_y, max_x, max_y))
}

fn translate_ink(ink: &[CutoutPolygon], offset_x: f64, offset_y: f64) -> Vec<CutoutPolygon> {
    ink.iter()
        .map(|polygon| CutoutPolygon {
            outer: polygon
                .outer
                .iter()
                .map(|point| MmPoint {
                    x: point.x + offset_x,
                    y: point.y + offset_y,
                })
                .collect(),
            holes: polygon
                .holes
                .iter()
                .map(|hole| {
                    hole.iter()
                        .map(|point| MmPoint {
                            x: point.x + offset_x,
                            y: point.y + offset_y,
                        })
                        .collect()
                })
                .collect(),
        })
        .collect()
}

/// Layouts the city-name plaque centered on the lower frame bar.
///
/// The plaque is a rectangle flush with the bottom canvas edge that
/// widens the frame bar inwards; the letter ink is centered inside it.
/// Long names are shrunk to fit; names that still do not fit, or that
/// contain characters the embedded font cannot render, are omitted with
/// a warning (non-fatal, like every plaque problem). Returns `Ok(None)`
/// when no name is set.
pub(crate) fn layout_plaque(input: &CutoutInput) -> Result<Option<PlaqueLayout>, GeoError> {
    let Some(name) = input
        .city_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
    else {
        return Ok(None);
    };
    if let Some(character) = unsupported_character(name, input.plaque_font) {
        return Ok(omitted(CutoutWarning::CityNameUnsupportedCharacter(
            character,
        )));
    }
    let frame_width_mm = input.frame_width_mm;
    let available_width_mm = input.width_mm
        - 2.0 * frame_width_mm
        - 2.0 * PLAQUE_SIDE_MARGIN_MM
        - 2.0 * PLAQUE_PADDING_X_MM;
    // Ink height stays below ~1.5x the cap height (ascenders plus
    // descenders), so this guard keeps the plaque inside the inner
    // canvas height.
    let max_cap_by_height_mm =
        (input.height_mm - 2.0 * frame_width_mm - 2.0 * PLAQUE_PADDING_Y_MM) / 1.5;
    let mut cap_height_mm = (input.width_mm * CAP_HEIGHT_WIDTH_RATIO)
        .clamp(TEXT_CAP_HEIGHT_MIN_MM, TEXT_CAP_HEIGHT_MAX_MM)
        .min(max_cap_by_height_mm);
    if cap_height_mm < TEXT_CAP_HEIGHT_ABSOLUTE_MIN_MM {
        return Ok(omitted(CutoutWarning::CityNameExceedsCanvas {
            width_mm: TEXT_CAP_HEIGHT_ABSOLUTE_MIN_MM,
            available_mm: max_cap_by_height_mm.max(0.0),
        }));
    }

    let mut ink = render_outline_text(
        name,
        cap_height_mm,
        MmPoint { x: 0.0, y: 0.0 },
        input.plaque_font,
    )
    .map_err(|error| GeoError::ExportFailed(error.to_string()))?;
    let Some((mut min_x, mut min_y, mut max_x, mut max_y)) = ink_bounds(&ink) else {
        return Ok(None);
    };
    let mut ink_width_mm = max_x - min_x;

    // Shrink long names once; outline text scales linearly with the
    // cap height, so a single step lands on the available width.
    if ink_width_mm > available_width_mm + 0.000_001 {
        let shrunk_cap_height_mm = cap_height_mm * available_width_mm / ink_width_mm;
        if shrunk_cap_height_mm < TEXT_CAP_HEIGHT_ABSOLUTE_MIN_MM {
            return Ok(omitted(CutoutWarning::CityNameExceedsCanvas {
                width_mm: ink_width_mm,
                available_mm: available_width_mm.max(0.0),
            }));
        }
        cap_height_mm = shrunk_cap_height_mm;
        ink = render_outline_text(
            name,
            cap_height_mm,
            MmPoint { x: 0.0, y: 0.0 },
            input.plaque_font,
        )
        .map_err(|error| GeoError::ExportFailed(error.to_string()))?;
        let Some((new_min_x, new_min_y, new_max_x, new_max_y)) = ink_bounds(&ink) else {
            return Ok(None);
        };
        min_x = new_min_x;
        min_y = new_min_y;
        max_x = new_max_x;
        max_y = new_max_y;
        ink_width_mm = max_x - min_x;
    }

    let ink_height_mm = max_y - min_y;
    let plaque_width_mm = ink_width_mm + 2.0 * PLAQUE_PADDING_X_MM;
    let plaque_height_mm = ink_height_mm + 2.0 * PLAQUE_PADDING_Y_MM;
    if plaque_height_mm > input.height_mm - 2.0 * frame_width_mm + 0.000_001 {
        return Ok(omitted(CutoutWarning::CityNameExceedsCanvas {
            width_mm: plaque_height_mm,
            available_mm: (input.height_mm - 2.0 * frame_width_mm).max(0.0),
        }));
    }

    let plaque_left = (input.width_mm - plaque_width_mm) / 2.0;
    let baseline_plaque_top = input.height_mm - plaque_height_mm;
    let plaque_offset_y_mm = input.plaque_offset_y_mm;
    // Keep the top frame intact. The lower edge stays on the canvas, so
    // the maximum is derived from the actual (possibly shrunk) plaque.
    let maximum_offset_y_mm = (input.height_mm - frame_width_mm - plaque_height_mm).max(0.0);
    if plaque_offset_y_mm > maximum_offset_y_mm + 0.000_001 {
        return Err(GeoError::PlaqueOffsetExceedsCanvas {
            value: plaque_offset_y_mm,
            maximum: maximum_offset_y_mm,
        });
    }
    let plaque_top = baseline_plaque_top - plaque_offset_y_mm;
    let rect = rectangle_polygon(
        plaque_left,
        plaque_top,
        plaque_left + plaque_width_mm,
        input.height_mm,
    );
    let offset_x = plaque_left + plaque_width_mm / 2.0 - (min_x + max_x) / 2.0;
    // Keep the lettering at the same padding below the moving top edge;
    // the additional rectangle height remains below it as a continuous
    // connection to the bottom frame.
    let ink_center_y = baseline_plaque_top + plaque_height_mm / 2.0 - plaque_offset_y_mm;
    let offset_y = ink_center_y - (min_y + max_y) / 2.0;
    let enters_inner_map =
        plaque_offset_y_mm > 0.0 && plaque_top < input.height_mm - frame_width_mm - 0.000_001;
    let warnings = if enters_inner_map {
        vec![CutoutWarning::PlaqueEntersMap {
            offset_y_mm: plaque_offset_y_mm,
        }]
    } else {
        Vec::new()
    };
    Ok(Some(PlaqueLayout {
        rect: Some(rect),
        ink: translate_ink(&ink, offset_x, offset_y),
        warnings,
        cap_height_mm: Some(cap_height_mm),
    }))
}
