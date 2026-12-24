//! Physical cutout geometry in millimeter canvas space.
//!
//! The input and output of this module use Y-down millimeters. Projected
//! map coordinates are converted by the caller before they reach this
//! framework-independent domain module.

use clipper2_rust::core::{FillRule, Path64, Paths64, Point64};
use clipper2_rust::engine::ClipType;
use clipper2_rust::engine_public::{Clipper64, PolyTree64};
use clipper2_rust::offset::{EndType, JoinType};
use clipper2_rust::{inflate_paths_64, poly_tree_to_faces64};
use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashMap, HashSet};

use crate::error::GeoError;
use crate::mm_canvas::MmPoint;
use crate::text_paths::{TextAlign, render_text};

/// Integer coordinates use micrometers, so the smallest supported web
/// width remains well above Clipper's open-path delta threshold.
const GEOMETRY_SCALE: f64 = 1000.0;
const MAX_INPUT_PATHS: usize = 20_000;
const MAX_INPUT_POINTS: usize = 500_000;
const MAX_GRID_CELLS: u64 = 2_000_000;
const MAX_CANDIDATE_PAIRS: usize = 250_000;

/// One solid polygon, including any holes enclosed by its outer ring.
#[derive(Debug, Clone, PartialEq)]
pub struct CutoutPolygon {
    pub outer: Vec<MmPoint>,
    pub holes: Vec<Vec<MmPoint>>,
}

pub const DEFAULT_WEB_WIDTH_MM: f64 = 1.2;
pub const DEFAULT_FRAME_WIDTH_MM: f64 = 3.0;
pub const MIN_WEB_WIDTH_MM: f64 = 0.8;
pub const MAX_WEB_WIDTH_MM: f64 = 2.0;
pub const MIN_FRAME_WIDTH_MM: f64 = 2.0;
pub const MAX_FRAME_WIDTH_MM: f64 = 10.0;
pub const BACKING_INSET_MM: f64 = 1.0;
pub const MAX_BRIDGE_GAP_MM: f64 = 3.0;

const TEXT_CAP_HEIGHT_MIN_MM: f64 = 1.0;
const TEXT_CAP_HEIGHT_MAX_MM: f64 = 4.0;
const TEXT_FRAME_PADDING_MM: f64 = 1.0;

/// Physical input for one top sheet and its separate backing sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct CutoutInput {
    pub width_mm: f64,
    pub height_mm: f64,
    pub web_width_mm: f64,
    pub frame_width_mm: f64,
    pub linear_paths: Vec<Vec<MmPoint>>,
    pub island_paths: Vec<Vec<MmPoint>>,
    pub city_name: Option<String>,
}

impl CutoutInput {
    pub fn new(width_mm: f64, height_mm: f64) -> Self {
        Self {
            width_mm,
            height_mm,
            web_width_mm: DEFAULT_WEB_WIDTH_MM,
            frame_width_mm: DEFAULT_FRAME_WIDTH_MM,
            linear_paths: Vec::new(),
            island_paths: Vec::new(),
            city_name: None,
        }
    }
}

/// Non-fatal conditions that the UI must show before an export.
#[derive(Debug, Clone, PartialEq)]
pub enum CutoutWarning {
    CityNameNeedsWiderFrame { required_mm: f64 },
    CityNameExceedsCanvas { width_mm: f64, available_mm: f64 },
}

/// The generated physical geometry. Cut paths are closed MM rings; the
/// backing has its own smaller canvas and contains no engraving paths.
#[derive(Debug, Clone, PartialEq)]
pub struct CutoutGeometry {
    pub width_mm: f64,
    pub height_mm: f64,
    pub frame_width_mm: f64,
    pub top_cut_paths: Vec<Vec<MmPoint>>,
    pub retained_polygons: Vec<CutoutPolygon>,
    pub backing_width_mm: f64,
    pub backing_height_mm: f64,
    pub backing_cut_paths: Vec<Vec<MmPoint>>,
    pub text_paths: Vec<Vec<MmPoint>>,
    pub warnings: Vec<CutoutWarning>,
    pub omitted_components: usize,
    pub bridge_count: usize,
}

fn to_path64(path: &[MmPoint]) -> Result<Path64, GeoError> {
    if path.len() < 2
        || path
            .iter()
            .any(|point| !point.x.is_finite() || !point.y.is_finite())
    {
        return Err(GeoError::ExportFailed(
            "cutout paths need at least two finite points".to_string(),
        ));
    }
    Ok(path
        .iter()
        .map(|point| {
            Point64::new(
                (point.x * GEOMETRY_SCALE).round() as i64,
                (point.y * GEOMETRY_SCALE).round() as i64,
            )
        })
        .collect())
}

fn signed_area64(path: &Path64) -> f64 {
    let mut area = path
        .windows(2)
        .map(|pair| pair[0].x as f64 * pair[1].y as f64 - pair[1].x as f64 * pair[0].y as f64)
        .sum::<f64>();
    if let (Some(first), Some(last)) = (path.first(), path.last())
        && first != last
    {
        area += last.x as f64 * first.y as f64 - first.x as f64 * last.y as f64;
    }
    area / 2.0
}

fn to_ring64(path: &[MmPoint], positive: bool) -> Result<Path64, GeoError> {
    if path.len() < 3 {
        return Err(GeoError::ExportFailed(
            "cutout rings need at least three points".to_string(),
        ));
    }
    let mut ring = to_path64(path)?;
    let area = signed_area64(&ring);
    if area != 0.0 && (area > 0.0) != positive {
        ring.reverse();
    }
    Ok(ring)
}

fn from_path64(path: Path64) -> Vec<MmPoint> {
    let mut points: Vec<MmPoint> = path
        .into_iter()
        .map(|point| MmPoint {
            x: point.x as f64 / GEOMETRY_SCALE,
            y: point.y as f64 / GEOMETRY_SCALE,
        })
        .collect();
    if let Some(first) = points.first().copied()
        && points.last() != Some(&first)
    {
        points.push(first);
    }
    points
}

/// Buffers an open polyline into solid round-capped, round-joined webs.
pub fn buffer_open_path(path: &[MmPoint], width_mm: f64) -> Result<Vec<CutoutPolygon>, GeoError> {
    if !width_mm.is_finite() || width_mm <= 0.0 {
        return Err(GeoError::InvalidWidthMm(width_mm));
    }
    let paths: Paths64 = vec![to_path64(path)?];
    let inflated = inflate_paths_64(
        &paths,
        width_mm * 0.5 * GEOMETRY_SCALE,
        JoinType::Round,
        EndType::Round,
        2.0,
        0.0,
    );
    // Keep Clipper's winding intact here: outer and hole contours arrive
    // as a flat list, and only the tree assigns their ownership correctly.
    boolean_tree(ClipType::Union, &inflated, &Paths64::new())
}

fn push_polygon_paths(polygon: &CutoutPolygon, paths: &mut Paths64) -> Result<(), GeoError> {
    paths.push(to_ring64(&polygon.outer, true)?);
    for hole in &polygon.holes {
        paths.push(to_ring64(hole, false)?);
    }
    Ok(())
}

fn faces_from_tree(tree: &PolyTree64) -> Vec<CutoutPolygon> {
    poly_tree_to_faces64(tree)
        .into_iter()
        .map(|face| CutoutPolygon {
            outer: from_path64(face.outer),
            holes: face.holes.into_iter().map(from_path64).collect(),
        })
        .collect()
}

fn boolean_tree(
    clip_type: ClipType,
    subjects: &Paths64,
    clips: &Paths64,
) -> Result<Vec<CutoutPolygon>, GeoError> {
    let mut clipper = Clipper64::new();
    clipper.add_subject(subjects);
    clipper.add_clip(clips);
    let mut tree = PolyTree64::new();
    let mut open_paths = Paths64::new();
    let succeeded = clipper.execute_tree(clip_type, FillRule::NonZero, &mut tree, &mut open_paths);
    if !succeeded || clipper.error_code() != 0 {
        return Err(GeoError::ExportFailed(format!(
            "clipper boolean operation failed with error code {}",
            clipper.error_code()
        )));
    }
    Ok(faces_from_tree(&tree))
}

/// Unions solid polygons and preserves enclosed holes.
pub fn union_polygons(polygons: &[CutoutPolygon]) -> Result<Vec<CutoutPolygon>, GeoError> {
    let mut subjects = Paths64::new();
    for polygon in polygons {
        push_polygon_paths(polygon, &mut subjects)?;
    }
    boolean_tree(ClipType::Union, &subjects, &Paths64::new())
}

/// Subtracts clip polygons from subject polygons, retaining hole ownership.
pub fn difference_polygons(
    subjects: &[CutoutPolygon],
    clips: &[CutoutPolygon],
) -> Result<Vec<CutoutPolygon>, GeoError> {
    let mut subject_paths = Paths64::new();
    for polygon in subjects {
        push_polygon_paths(polygon, &mut subject_paths)?;
    }
    let mut clip_paths = Paths64::new();
    for polygon in clips {
        push_polygon_paths(polygon, &mut clip_paths)?;
    }
    boolean_tree(ClipType::Difference, &subject_paths, &clip_paths)
}

fn intersection_polygons(
    subjects: &[CutoutPolygon],
    clips: &[CutoutPolygon],
) -> Result<Vec<CutoutPolygon>, GeoError> {
    let mut subject_paths = Paths64::new();
    for polygon in subjects {
        push_polygon_paths(polygon, &mut subject_paths)?;
    }
    let mut clip_paths = Paths64::new();
    for polygon in clips {
        push_polygon_paths(polygon, &mut clip_paths)?;
    }
    boolean_tree(ClipType::Intersection, &subject_paths, &clip_paths)
}

fn rectangle_ring(left: f64, top: f64, right: f64, bottom: f64) -> Vec<MmPoint> {
    vec![
        MmPoint { x: left, y: top },
        MmPoint { x: right, y: top },
        MmPoint {
            x: right,
            y: bottom,
        },
        MmPoint { x: left, y: bottom },
        MmPoint { x: left, y: top },
    ]
}

fn rectangle_polygon(left: f64, top: f64, right: f64, bottom: f64) -> CutoutPolygon {
    CutoutPolygon {
        outer: rectangle_ring(left, top, right, bottom),
        holes: Vec::new(),
    }
}

fn validate_dimension(value: f64) -> Result<(), GeoError> {
    if value.is_finite() && value > 0.0 {
        Ok(())
    } else {
        Err(GeoError::InvalidWidthMm(value))
    }
}

fn validate_range(value: f64, minimum: f64, maximum: f64) -> Result<(), GeoError> {
    validate_dimension(value)?;
    if value < minimum || value > maximum {
        Err(GeoError::InvalidWidthRangeMm {
            value,
            minimum,
            maximum,
        })
    } else {
        Ok(())
    }
}

fn validate_input_budget(input: &CutoutInput) -> Result<(), GeoError> {
    let path_count = input.linear_paths.len() + input.island_paths.len();
    let point_count = input
        .linear_paths
        .iter()
        .chain(&input.island_paths)
        .map(|path| path.len())
        .sum::<usize>();
    if path_count > MAX_INPUT_PATHS || point_count > MAX_INPUT_POINTS {
        return Err(GeoError::GeometryBudgetExceeded(
            "too many input paths or points",
        ));
    }
    Ok(())
}

fn closed_island(path: &[MmPoint]) -> Result<CutoutPolygon, GeoError> {
    if path.len() < 3 {
        return Err(GeoError::ExportFailed(
            "cutout islands need at least three points".to_string(),
        ));
    }
    let mut outer = path.to_vec();
    if let Some(first) = outer.first().copied()
        && outer.last() != Some(&first)
    {
        outer.push(first);
    }
    Ok(CutoutPolygon {
        outer,
        holes: Vec::new(),
    })
}

fn touches_outer_canvas(polygon: &CutoutPolygon, width_mm: f64, height_mm: f64) -> bool {
    const EPSILON_MM: f64 = 0.001;
    polygon.outer.iter().any(|point| {
        point.x.abs() <= EPSILON_MM
            || point.y.abs() <= EPSILON_MM
            || (point.x - width_mm).abs() <= EPSILON_MM
            || (point.y - height_mm).abs() <= EPSILON_MM
    })
}

#[derive(Clone, Copy, Debug)]
struct Connection {
    from: MmPoint,
    to: MmPoint,
    distance: f64,
}

impl Connection {
    fn reversed(self) -> Self {
        Self {
            from: self.to,
            to: self.from,
            distance: self.distance,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Candidate {
    from: usize,
    to: usize,
    connection: Connection,
}

impl PartialEq for Candidate {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Candidate {}

impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Candidate {
    fn cmp(&self, other: &Self) -> Ordering {
        self.connection
            .distance
            .total_cmp(&other.connection.distance)
            .then_with(|| self.from.cmp(&other.from))
            .then_with(|| self.to.cmp(&other.to))
    }
}

#[derive(Clone, Copy)]
struct Bounds {
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
}

fn polygon_bounds(polygon: &CutoutPolygon) -> Bounds {
    let mut bounds = Bounds {
        min_x: f64::INFINITY,
        min_y: f64::INFINITY,
        max_x: f64::NEG_INFINITY,
        max_y: f64::NEG_INFINITY,
    };
    for point in &polygon.outer {
        bounds.min_x = bounds.min_x.min(point.x);
        bounds.min_y = bounds.min_y.min(point.y);
        bounds.max_x = bounds.max_x.max(point.x);
        bounds.max_y = bounds.max_y.max(point.y);
    }
    bounds
}

fn bounds_distance(first: Bounds, second: Bounds) -> f64 {
    let dx = (first.min_x - second.max_x)
        .max(second.min_x - first.max_x)
        .max(0.0);
    let dy = (first.min_y - second.max_y)
        .max(second.min_y - first.max_y)
        .max(0.0);
    dx.hypot(dy)
}

fn point_segment_connection(point: MmPoint, start: MmPoint, end: MmPoint) -> (f64, MmPoint) {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let length_squared = dx * dx + dy * dy;
    if length_squared <= f64::EPSILON {
        return ((point.x - start.x).hypot(point.y - start.y), start);
    }
    let t =
        (((point.x - start.x) * dx + (point.y - start.y) * dy) / length_squared).clamp(0.0, 1.0);
    let projection = MmPoint {
        x: start.x + t * dx,
        y: start.y + t * dy,
    };
    (
        (point.x - projection.x).hypot(point.y - projection.y),
        projection,
    )
}

fn consider_connection(best: &mut Option<Connection>, from: MmPoint, to: MmPoint, distance: f64) {
    if best.is_none_or(|current| distance < current.distance) {
        *best = Some(Connection { from, to, distance });
    }
}

/// Finds the closest boundary points when the gap can be bridged. The
/// bounding-box check avoids quadratic segment work for distant components.
fn nearest_connection(
    first: &CutoutPolygon,
    second: &CutoutPolygon,
    first_bounds: Bounds,
    second_bounds: Bounds,
    max_gap_mm: f64,
) -> Option<Connection> {
    if bounds_distance(first_bounds, second_bounds) > max_gap_mm {
        return None;
    }
    let first_rings = std::iter::once(&first.outer).chain(first.holes.iter());
    let second_rings: Vec<&Vec<MmPoint>> = std::iter::once(&second.outer)
        .chain(second.holes.iter())
        .collect();
    let mut best = None;
    for first_ring in first_rings {
        for second_ring in &second_rings {
            for first_segment in first_ring.windows(2) {
                for second_segment in second_ring.windows(2) {
                    for point in [first_segment[0], first_segment[1]] {
                        let (distance, projection) =
                            point_segment_connection(point, second_segment[0], second_segment[1]);
                        consider_connection(&mut best, point, projection, distance);
                    }
                    for point in [second_segment[0], second_segment[1]] {
                        let (distance, projection) =
                            point_segment_connection(point, first_segment[0], first_segment[1]);
                        consider_connection(&mut best, projection, point, distance);
                    }
                }
            }
        }
    }
    best.filter(|connection| connection.distance <= max_gap_mm + 0.000_001)
}

fn expanded_cell_range(bounds: Bounds) -> (i32, i32, i32, i32) {
    let cell = MAX_BRIDGE_GAP_MM;
    (
        (bounds.min_x - cell).div_euclid(cell) as i32,
        (bounds.min_y - cell).div_euclid(cell) as i32,
        (bounds.max_x + cell).div_euclid(cell) as i32,
        (bounds.max_y + cell).div_euclid(cell) as i32,
    )
}

/// Returns each potentially bridgeable pair once. Expanded bounds share a
/// grid cell whenever their real gap can be at most MAX_BRIDGE_GAP_MM.
fn candidate_pairs(bounds: &[Bounds]) -> Result<Vec<(usize, usize)>, GeoError> {
    let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    let mut cell_count = 0_u64;
    for (index, bound) in bounds.iter().enumerate() {
        let (min_x, min_y, max_x, max_y) = expanded_cell_range(*bound);
        let width = i64::from(max_x) - i64::from(min_x) + 1;
        let height = i64::from(max_y) - i64::from(min_y) + 1;
        if width <= 0 || height <= 0 {
            return Err(GeoError::GeometryBudgetExceeded("invalid grid range"));
        }
        cell_count = cell_count.saturating_add((width as u64).saturating_mul(height as u64));
        if cell_count > MAX_GRID_CELLS {
            return Err(GeoError::GeometryBudgetExceeded("too many grid cells"));
        }
        for x in min_x..=max_x {
            for y in min_y..=max_y {
                grid.entry((x, y)).or_default().push(index);
            }
        }
    }

    let mut seen = HashSet::new();
    let mut pairs = Vec::new();
    for indices in grid.values() {
        for (position, first) in indices.iter().enumerate() {
            for second in indices.iter().skip(position + 1) {
                let pair = if first < second {
                    (*first, *second)
                } else {
                    (*second, *first)
                };
                if seen.insert(pair) {
                    if pairs.len() >= MAX_CANDIDATE_PAIRS {
                        return Err(GeoError::GeometryBudgetExceeded(
                            "too many nearby component pairs",
                        ));
                    }
                    pairs.push(pair);
                }
            }
        }
    }
    pairs.sort_unstable();
    Ok(pairs)
}

type ConnectedComponents = (Vec<CutoutPolygon>, usize, Vec<Vec<MmPoint>>);

/// Adds a spanning set of short connections reachable from the frame and
/// omits components that remain disconnected from it.
fn connect_components(
    components: &[CutoutPolygon],
    anchor_index: usize,
    web_width_mm: f64,
    outer: &CutoutPolygon,
) -> Result<ConnectedComponents, GeoError> {
    let count = components.len();
    if count == 0 || anchor_index >= count {
        return Err(GeoError::ExportFailed(
            "cutout frame component is missing".to_string(),
        ));
    }
    let bounds: Vec<Bounds> = components.iter().map(polygon_bounds).collect();
    let mut adjacency: Vec<Vec<(usize, Connection)>> = vec![Vec::new(); count];
    for (first, second) in candidate_pairs(&bounds)? {
        if let Some(connection) = nearest_connection(
            &components[first],
            &components[second],
            bounds[first],
            bounds[second],
            MAX_BRIDGE_GAP_MM,
        ) {
            adjacency[first].push((second, connection));
            adjacency[second].push((first, connection.reversed()));
        }
    }
    let mut reachable = vec![false; count];
    let mut candidates = BinaryHeap::new();
    reachable[anchor_index] = true;
    for &(second, connection) in &adjacency[anchor_index] {
        candidates.push(Reverse(Candidate {
            from: anchor_index,
            to: second,
            connection,
        }));
    }

    let mut bridge_paths = Vec::new();
    while let Some(Reverse(candidate)) = candidates.pop() {
        if reachable[candidate.to] {
            continue;
        }
        reachable[candidate.to] = true;
        bridge_paths.push(vec![candidate.connection.from, candidate.connection.to]);
        for &(second, connection) in &adjacency[candidate.to] {
            if !reachable[second] {
                candidates.push(Reverse(Candidate {
                    from: candidate.to,
                    to: second,
                    connection,
                }));
            }
        }
    }

    let omitted_components = reachable.iter().filter(|reachable| !**reachable).count();
    let mut retained_input: Vec<CutoutPolygon> = components
        .iter()
        .zip(&reachable)
        .filter(|(_, reachable)| **reachable)
        .map(|(polygon, _)| polygon.clone())
        .collect();
    for path in &bridge_paths {
        let bridge = buffer_open_path(path, web_width_mm)?;
        retained_input.extend(intersection_polygons(&bridge, std::slice::from_ref(outer))?);
    }
    let retained = union_polygons(&retained_input)?;
    Ok((retained, omitted_components, bridge_paths))
}

struct CityNameLayout {
    frame_width_mm: f64,
    text_paths: Vec<Vec<MmPoint>>,
    warnings: Vec<CutoutWarning>,
}

fn text_bounds(paths: &[Vec<MmPoint>]) -> Option<(f64, f64, f64, f64)> {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for point in paths.iter().flatten() {
        min_x = min_x.min(point.x);
        min_y = min_y.min(point.y);
        max_x = max_x.max(point.x);
        max_y = max_y.max(point.y);
    }
    (min_x.is_finite() && min_y.is_finite() && max_x.is_finite() && max_y.is_finite())
        .then_some((min_x, min_y, max_x, max_y))
}

fn layout_city_name(input: &CutoutInput) -> Result<CityNameLayout, GeoError> {
    let Some(name) = input
        .city_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
    else {
        return Ok(CityNameLayout {
            frame_width_mm: input.frame_width_mm,
            text_paths: Vec::new(),
            warnings: Vec::new(),
        });
    };
    let available_width_mm = (input.width_mm - 2.0 * TEXT_FRAME_PADDING_MM).max(0.0);
    let mut cap_height_mm =
        (input.width_mm * 0.02).clamp(TEXT_CAP_HEIGHT_MIN_MM, TEXT_CAP_HEIGHT_MAX_MM);
    let mut rendered = render_text(
        &[name],
        cap_height_mm,
        MmPoint { x: 0.0, y: 0.0 },
        TextAlign::Left,
    )
    .map_err(|error| GeoError::ExportFailed(error.to_string()))?;
    let Some((mut min_x, mut min_y, mut max_x, mut max_y)) = text_bounds(&rendered) else {
        return Ok(CityNameLayout {
            frame_width_mm: input.frame_width_mm,
            text_paths: Vec::new(),
            warnings: Vec::new(),
        });
    };
    let mut ink_width_mm = max_x - min_x;

    // Shrink long names instead of letting a writer clip them at the canvas
    // edge. The physical minimum remains legible; below it the name is
    // omitted and reported to the caller.
    if ink_width_mm > available_width_mm + 0.000_001 && cap_height_mm > TEXT_CAP_HEIGHT_MIN_MM {
        let shrunk_cap_height_mm = (cap_height_mm * available_width_mm / ink_width_mm)
            .clamp(TEXT_CAP_HEIGHT_MIN_MM, cap_height_mm);
        if shrunk_cap_height_mm < cap_height_mm - 0.000_001 {
            cap_height_mm = shrunk_cap_height_mm;
            rendered = render_text(
                &[name],
                cap_height_mm,
                MmPoint { x: 0.0, y: 0.0 },
                TextAlign::Left,
            )
            .map_err(|error| GeoError::ExportFailed(error.to_string()))?;
            let Some((new_min_x, new_min_y, new_max_x, new_max_y)) = text_bounds(&rendered) else {
                return Ok(CityNameLayout {
                    frame_width_mm: input.frame_width_mm,
                    text_paths: Vec::new(),
                    warnings: Vec::new(),
                });
            };
            min_x = new_min_x;
            min_y = new_min_y;
            max_x = new_max_x;
            max_y = new_max_y;
            ink_width_mm = max_x - min_x;
        }
    }

    let ink_height_mm = max_y - min_y;
    let required_frame_mm = ink_height_mm + 2.0 * TEXT_FRAME_PADDING_MM;
    let mut warnings = Vec::new();
    if ink_width_mm > available_width_mm + 0.000_001 {
        warnings.push(CutoutWarning::CityNameExceedsCanvas {
            width_mm: ink_width_mm,
            available_mm: available_width_mm,
        });
        return Ok(CityNameLayout {
            frame_width_mm: input.frame_width_mm,
            text_paths: Vec::new(),
            warnings,
        });
    }
    if required_frame_mm > MAX_FRAME_WIDTH_MM + 0.000_001 {
        warnings.push(CutoutWarning::CityNameNeedsWiderFrame {
            required_mm: required_frame_mm,
        });
        return Ok(CityNameLayout {
            frame_width_mm: input.frame_width_mm,
            text_paths: Vec::new(),
            warnings,
        });
    }

    let frame_width_mm = input.frame_width_mm.max(required_frame_mm);
    let lower_frame_top = input.height_mm - frame_width_mm;
    let offset_x = (input.width_mm - ink_width_mm) / 2.0 - min_x;
    let offset_y = lower_frame_top + (frame_width_mm - ink_height_mm) / 2.0 - min_y;
    let text_paths = rendered
        .into_iter()
        .map(|path| {
            path.into_iter()
                .map(|point| MmPoint {
                    x: point.x + offset_x,
                    y: point.y + offset_y,
                })
                .collect()
        })
        .collect();
    Ok(CityNameLayout {
        frame_width_mm,
        text_paths,
        warnings,
    })
}

/// Builds the top cutout and the separate cut-only backing geometry.
pub fn build_cutout(input: &CutoutInput) -> Result<CutoutGeometry, GeoError> {
    validate_input_budget(input)?;
    validate_dimension(input.width_mm)?;
    validate_dimension(input.height_mm)?;
    validate_range(input.web_width_mm, MIN_WEB_WIDTH_MM, MAX_WEB_WIDTH_MM)?;
    validate_range(input.frame_width_mm, MIN_FRAME_WIDTH_MM, MAX_FRAME_WIDTH_MM)?;
    let CityNameLayout {
        frame_width_mm,
        text_paths,
        warnings,
    } = layout_city_name(input)?;
    if frame_width_mm * 2.0 >= input.width_mm || frame_width_mm * 2.0 >= input.height_mm {
        return Err(GeoError::FrameExceedsCanvas);
    }

    let outer = rectangle_polygon(0.0, 0.0, input.width_mm, input.height_mm);
    let inner = rectangle_polygon(
        frame_width_mm,
        frame_width_mm,
        input.width_mm - frame_width_mm,
        input.height_mm - frame_width_mm,
    );
    let frame = difference_polygons(std::slice::from_ref(&outer), std::slice::from_ref(&inner))?;
    let mut interior = Vec::new();
    for path in &input.linear_paths {
        let buffered = buffer_open_path(path, input.web_width_mm)?;
        interior.extend(intersection_polygons(
            &buffered,
            std::slice::from_ref(&inner),
        )?);
    }
    for path in &input.island_paths {
        let island = closed_island(path)?;
        interior.extend(intersection_polygons(
            &[island],
            std::slice::from_ref(&inner),
        )?);
    }
    let mut retained_input = frame;
    retained_input.extend(interior);
    let components = union_polygons(&retained_input)?;
    let anchor_index = components
        .iter()
        .position(|polygon| touches_outer_canvas(polygon, input.width_mm, input.height_mm))
        .ok_or_else(|| GeoError::ExportFailed("cutout frame component is missing".to_string()))?;
    let (retained, omitted_components, bridge_paths) =
        connect_components(&components, anchor_index, input.web_width_mm, &outer)?;
    let waste = difference_polygons(std::slice::from_ref(&outer), &retained)?;
    let mut top_cut_paths = vec![outer.outer.clone()];
    for polygon in &waste {
        top_cut_paths.push(polygon.outer.clone());
        top_cut_paths.extend(polygon.holes.clone());
    }

    let backing_width_mm = input.width_mm - 2.0 * BACKING_INSET_MM;
    let backing_height_mm = input.height_mm - 2.0 * BACKING_INSET_MM;
    validate_dimension(backing_width_mm)?;
    validate_dimension(backing_height_mm)?;
    let backing = rectangle_polygon(0.0, 0.0, backing_width_mm, backing_height_mm);
    Ok(CutoutGeometry {
        width_mm: input.width_mm,
        height_mm: input.height_mm,
        frame_width_mm,
        top_cut_paths,
        retained_polygons: retained,
        backing_width_mm,
        backing_height_mm,
        backing_cut_paths: vec![backing.outer],
        text_paths,
        warnings,
        omitted_components,
        bridge_count: bridge_paths.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: f64, y: f64) -> MmPoint {
        MmPoint { x, y }
    }

    #[test]
    fn given_open_horizontal_path_when_buffering_then_round_capped_closed_web() {
        let polygons = buffer_open_path(&[point(10.0, 10.0), point(20.0, 10.0)], 2.0)
            .expect("valid web width");

        assert_eq!(polygons.len(), 1);
        let outer = &polygons[0].outer;
        assert_eq!(outer.first(), outer.last(), "outer ring must be closed");
        assert!(outer.len() > 8, "round caps need arc points");
        let min_x = outer.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
        let max_x = outer.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
        let min_y = outer.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
        let max_y = outer.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max);
        assert!((min_x - 9.0).abs() < 0.002);
        assert!((max_x - 21.0).abs() < 0.002);
        assert!((min_y - 9.0).abs() < 0.002);
        assert!((max_y - 11.0).abs() < 0.002);
        assert!(polygons[0].holes.is_empty());
    }

    #[test]
    fn given_closed_linear_ring_when_buffering_then_annulus_keeps_its_hole() {
        let polygons = buffer_open_path(
            &[
                point(10.0, 10.0),
                point(20.0, 10.0),
                point(20.0, 20.0),
                point(10.0, 20.0),
                point(10.0, 10.0),
            ],
            2.0,
        )
        .expect("closed linear ring");

        assert_eq!(polygons.len(), 1, "polygons: {polygons:?}");
        assert_eq!(polygons[0].holes.len(), 1, "polygons: {polygons:?}");
    }

    fn rectangle(left: f64, top: f64, right: f64, bottom: f64) -> CutoutPolygon {
        CutoutPolygon {
            outer: vec![
                point(left, top),
                point(right, top),
                point(right, bottom),
                point(left, bottom),
                point(left, top),
            ],
            holes: Vec::new(),
        }
    }

    fn signed_area(ring: &[MmPoint]) -> f64 {
        ring.windows(2)
            .map(|pair| pair[0].x * pair[1].y - pair[1].x * pair[0].y)
            .sum::<f64>()
            / 2.0
    }

    fn solid_area(polygon: &CutoutPolygon) -> f64 {
        signed_area(&polygon.outer).abs()
            - polygon
                .holes
                .iter()
                .map(|hole| signed_area(hole).abs())
                .sum::<f64>()
    }

    fn bounds(ring: &[MmPoint]) -> (f64, f64, f64, f64) {
        (
            ring.iter().map(|p| p.x).fold(f64::INFINITY, f64::min),
            ring.iter().map(|p| p.y).fold(f64::INFINITY, f64::min),
            ring.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max),
            ring.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max),
        )
    }

    #[test]
    fn given_overlapping_rectangles_when_unifying_then_one_solid_without_internal_edges() {
        let polygons = union_polygons(&[
            rectangle(0.0, 0.0, 10.0, 10.0),
            rectangle(5.0, 0.0, 15.0, 10.0),
        ])
        .expect("valid rectangles");

        assert_eq!(polygons.len(), 1);
        assert!(polygons[0].holes.is_empty());
        assert!((signed_area(&polygons[0].outer).abs() - 150.0).abs() < 0.001);
        assert!(
            polygons[0]
                .outer
                .iter()
                .all(|point| point.x != 5.0 || point.y == 0.0 || point.y == 10.0),
            "the overlap edge must not remain as an internal cut line"
        );
    }

    #[test]
    fn given_opposite_wound_overlaps_when_unifying_then_they_do_not_cancel() {
        let mut second = rectangle(5.0, 0.0, 15.0, 10.0);
        second.outer.reverse();

        let polygons = union_polygons(&[rectangle(0.0, 0.0, 10.0, 10.0), second])
            .expect("opposite-wound rectangles");

        assert_eq!(polygons.len(), 1);
        assert!(polygons[0].holes.is_empty());
        assert!((solid_area(&polygons[0]) - 150.0).abs() < 0.001);
    }

    #[test]
    fn given_sheet_and_centered_island_when_differencing_then_hole_is_preserved() {
        let result = difference_polygons(
            &[rectangle(0.0, 0.0, 20.0, 20.0)],
            &[rectangle(5.0, 5.0, 15.0, 15.0)],
        )
        .expect("valid difference");

        assert_eq!(result.len(), 1);
        assert_eq!(result[0].holes.len(), 1);
        assert!((signed_area(&result[0].outer).abs() - 400.0).abs() < 0.001);
        assert!((signed_area(&result[0].holes[0]).abs() - 100.0).abs() < 0.001);
    }

    #[test]
    fn given_empty_sheet_when_building_cutout_then_frame_and_smaller_backing_are_cut() {
        let geometry = build_cutout(&CutoutInput::new(40.0, 30.0)).expect("valid empty sheet");

        assert_eq!(geometry.top_cut_paths.len(), 2);
        let outer = bounds(&geometry.top_cut_paths[0]);
        let inner = bounds(&geometry.top_cut_paths[1]);
        assert_eq!(outer, (0.0, 0.0, 40.0, 30.0));
        assert_eq!(inner, (3.0, 3.0, 37.0, 27.0));
        assert_eq!(geometry.backing_width_mm, 38.0);
        assert_eq!(geometry.backing_height_mm, 28.0);
        assert_eq!(geometry.backing_cut_paths.len(), 1);
        assert_eq!(
            bounds(&geometry.backing_cut_paths[0]),
            (0.0, 0.0, 38.0, 28.0)
        );
        assert_eq!(geometry.omitted_components, 0);
        assert_eq!(geometry.bridge_count, 0);
    }

    #[test]
    fn given_web_connecting_opposite_frame_edges_when_building_cutout_then_one_connected_retained_surface()
     {
        let mut input = CutoutInput::new(40.0, 30.0);
        input.web_width_mm = 2.0;
        input.linear_paths = vec![vec![point(3.0, 15.0), point(37.0, 15.0)]];

        let geometry = build_cutout(&input).expect("connected web");

        assert_eq!(geometry.retained_polygons.len(), 1);
        assert_eq!(
            geometry.top_cut_paths.len(),
            3,
            "outer cut plus two waste regions"
        );
        assert_eq!(geometry.omitted_components, 0);
        assert_eq!(geometry.bridge_count, 0);
        assert!(
            geometry
                .top_cut_paths
                .iter()
                .all(|ring| ring.first() == ring.last()),
            "every exported cut ring must be closed"
        );
    }

    #[test]
    fn given_closed_island_touching_frame_when_building_cutout_then_solid_area_is_retained() {
        let mut input = CutoutInput::new(40.0, 30.0);
        input.island_paths = vec![vec![
            point(3.0, 10.0),
            point(10.0, 10.0),
            point(10.0, 20.0),
            point(3.0, 20.0),
            point(3.0, 10.0),
        ]];

        let geometry = build_cutout(&input).expect("frame-connected island");

        assert_eq!(geometry.retained_polygons.len(), 1);
        assert_eq!(geometry.omitted_components, 0);
        assert_eq!(geometry.bridge_count, 0);
        // Frame: 40*30 - 34*24 = 384; island: 7*10 = 70.
        assert!((solid_area(&geometry.retained_polygons[0]) - 454.0).abs() < 0.001);
    }

    #[test]
    fn given_isolated_island_beyond_bridge_gap_when_building_cutout_then_it_is_omitted_and_counted()
    {
        let mut input = CutoutInput::new(40.0, 30.0);
        input.island_paths = vec![vec![
            point(15.0, 10.0),
            point(20.0, 10.0),
            point(20.0, 15.0),
            point(15.0, 15.0),
            point(15.0, 10.0),
        ]];

        let geometry = build_cutout(&input).expect("far island can be omitted");

        assert_eq!(geometry.retained_polygons.len(), 1);
        assert!((solid_area(&geometry.retained_polygons[0]) - 384.0).abs() < 0.001);
        assert_eq!(geometry.omitted_components, 1);
        assert_eq!(geometry.bridge_count, 0);
        assert_eq!(geometry.top_cut_paths.len(), 2);
    }

    #[test]
    fn given_island_three_mm_from_frame_when_building_cutout_then_straight_bridge_connects_it() {
        let mut input = CutoutInput::new(40.0, 30.0);
        input.web_width_mm = 2.0;
        input.island_paths = vec![vec![
            point(6.0, 10.0),
            point(10.0, 10.0),
            point(10.0, 15.0),
            point(6.0, 15.0),
            point(6.0, 10.0),
        ]];

        let geometry = build_cutout(&input).expect("near island can be bridged");

        assert_eq!(geometry.retained_polygons.len(), 1);
        assert_eq!(geometry.omitted_components, 0);
        assert_eq!(geometry.bridge_count, 1);
        let area = solid_area(&geometry.retained_polygons[0]);
        assert!(area > 404.0, "bridge must add material: {area}");
        // A 3 mm long, 2 mm wide round-capped capsule has at most
        // 3*2 + pi*1^2 mm² before overlaps with frame and island.
        let maximum_added_area = 3.0 * 2.0 + std::f64::consts::PI;
        assert!(
            area <= 404.0 + maximum_added_area + 0.01,
            "bridge must remain a narrow web: {area}"
        );
    }

    #[test]
    fn given_chained_islands_when_building_cutout_then_reachable_chain_is_retained() {
        let mut input = CutoutInput::new(100.0, 80.0);
        input.island_paths = vec![
            rectangle(6.0, 20.0, 10.0, 25.0).outer,
            rectangle(13.0, 20.0, 17.0, 25.0).outer,
        ];

        let geometry = build_cutout(&input).expect("chained islands can be bridged");

        assert_eq!(geometry.retained_polygons.len(), 1);
        assert_eq!(geometry.omitted_components, 0);
        assert_eq!(geometry.bridge_count, 2);
    }

    #[test]
    fn given_component_inside_a_hole_when_connecting_then_hole_edge_can_anchor_bridge() {
        let outer = rectangle(0.0, 0.0, 40.0, 30.0);
        let mut frame = rectangle(0.0, 0.0, 40.0, 30.0);
        frame.holes = vec![rectangle(3.0, 3.0, 37.0, 27.0).outer];
        let mut annulus = rectangle(5.0, 5.0, 15.0, 15.0);
        annulus.holes = vec![rectangle(7.0, 7.0, 13.0, 13.0).outer];
        let island = rectangle(9.0, 9.0, 11.0, 11.0);
        let components = vec![frame, annulus, island];

        let (retained, omitted, bridge_paths) =
            connect_components(&components, 0, 1.2, &outer).expect("hole-edge bridge");

        assert_eq!(retained.len(), 1);
        assert_eq!(omitted, 0);
        assert_eq!(bridge_paths.len(), 2);
    }

    #[test]
    fn given_multiple_reachable_components_when_connecting_then_each_bridge_uses_nearest_reachable_edge()
     {
        let outer = rectangle(0.0, 0.0, 100.0, 100.0);
        let mut frame = rectangle(0.0, 0.0, 100.0, 100.0);
        frame.holes = vec![rectangle(3.0, 3.0, 97.0, 97.0).outer];
        let first = rectangle(5.0, 50.0, 25.0, 55.0);
        let second = rectangle(4.0, 60.0, 25.0, 65.0);
        let third = rectangle(20.0, 56.0, 25.0, 57.0);
        let components = vec![frame, first, second, third];

        let (retained, omitted, bridge_paths) =
            connect_components(&components, 0, 1.2, &outer).expect("nearest bridges");
        let mut distances: Vec<f64> = bridge_paths
            .iter()
            .map(|path| {
                assert_eq!(path.len(), 2);
                (path[0].x - path[1].x).hypot(path[0].y - path[1].y)
            })
            .collect();
        distances.sort_by(|first, second| first.total_cmp(second));

        assert_eq!(retained.len(), 1);
        assert_eq!(omitted, 0);
        assert_eq!(distances.len(), 3);
        for (actual, expected) in distances.iter().zip([1.0, 1.0, 2.0]) {
            assert!(
                (actual - expected).abs() < 0.001,
                "distances: {distances:?}"
            );
        }
    }

    #[test]
    fn given_city_name_when_building_cutout_then_name_fits_in_widened_lower_frame() {
        let mut input = CutoutInput::new(200.0, 100.0);
        input.city_name = Some("Berlin".to_string());

        let geometry = build_cutout(&input).expect("city name layout");

        assert!(geometry.frame_width_mm > 3.0);
        assert!(!geometry.text_paths.is_empty());
        assert!(geometry.warnings.is_empty());
        let lower_frame_top = geometry.height_mm - geometry.frame_width_mm;
        for path in &geometry.text_paths {
            for point in path {
                assert!(point.y >= lower_frame_top - 0.001);
                assert!(point.y <= geometry.height_mm + 0.001);
                assert!(point.x >= -0.001 && point.x <= geometry.width_mm + 0.001);
            }
        }
    }

    #[test]
    fn given_long_but_fittable_city_name_when_building_cutout_then_text_is_shrunk_to_fit() {
        let name = "Ein mittel langer Ortsname mit zusätzlichem Text für den Regressionstest";
        let mut input = CutoutInput::new(200.0, 100.0);
        input.city_name = Some(name.to_string());
        let default_cap_height_mm =
            (input.width_mm * 0.02).clamp(TEXT_CAP_HEIGHT_MIN_MM, TEXT_CAP_HEIGHT_MAX_MM);
        let default_rendered = render_text(
            &[name],
            default_cap_height_mm,
            MmPoint { x: 0.0, y: 0.0 },
            TextAlign::Left,
        )
        .expect("default text rendering");
        let (default_min_x, _, default_max_x, _) =
            text_bounds(&default_rendered).expect("default text bounds");
        let available_width_mm = input.width_mm - 2.0 * TEXT_FRAME_PADDING_MM;
        assert!(default_max_x - default_min_x > available_width_mm);

        let geometry = build_cutout(&input).expect("shrunk city name layout");

        assert!(!geometry.text_paths.is_empty());
        assert!(geometry.warnings.is_empty());
        let (min_x, _, max_x, _) = text_bounds(&geometry.text_paths).expect("fitted text bounds");
        assert!(max_x - min_x <= available_width_mm + 0.000_001);
    }

    #[test]
    fn given_web_width_below_physical_range_when_building_cutout_then_input_is_rejected() {
        let mut input = CutoutInput::new(40.0, 30.0);
        input.web_width_mm = 0.5;

        assert_eq!(
            build_cutout(&input),
            Err(GeoError::InvalidWidthRangeMm {
                value: 0.5,
                minimum: MIN_WEB_WIDTH_MM,
                maximum: MAX_WEB_WIDTH_MM,
            })
        );
    }

    #[test]
    fn given_frame_width_above_physical_range_when_building_cutout_then_input_is_rejected() {
        let mut input = CutoutInput::new(40.0, 30.0);
        input.frame_width_mm = 11.0;

        assert_eq!(
            build_cutout(&input),
            Err(GeoError::InvalidWidthRangeMm {
                value: 11.0,
                minimum: MIN_FRAME_WIDTH_MM,
                maximum: MAX_FRAME_WIDTH_MM,
            })
        );
    }

    #[test]
    fn given_frame_exceeding_canvas_when_building_cutout_then_dedicated_error_is_returned() {
        let input = CutoutInput::new(5.0, 5.0);

        assert_eq!(build_cutout(&input), Err(GeoError::FrameExceedsCanvas));
    }

    #[test]
    fn given_two_thousand_disjoint_islands_when_building_cutout_then_sparse_search_finishes() {
        let mut input = CutoutInput::new(1000.0, 1000.0);
        for index in 0..2000 {
            let x = 10.0 + (index % 40) as f64 * 20.0;
            let y = 10.0 + (index / 40) as f64 * 20.0;
            input
                .island_paths
                .push(rectangle(x, y, x + 1.0, y + 1.0).outer);
        }

        let started = std::time::Instant::now();
        let geometry = build_cutout(&input).expect("2000 disjoint islands");
        let elapsed = started.elapsed();

        assert_eq!(geometry.omitted_components, 2000);
        assert!(
            elapsed < std::time::Duration::from_secs(10),
            "sparse connection search took {elapsed:?}"
        );
    }

    #[test]
    fn given_input_above_path_budget_when_building_cutout_then_budget_error_is_early() {
        let input = CutoutInput {
            linear_paths: vec![vec![point(1.0, 1.0), point(2.0, 2.0)]; MAX_INPUT_PATHS + 1],
            ..CutoutInput::new(40.0, 30.0)
        };

        assert!(matches!(
            build_cutout(&input),
            Err(GeoError::GeometryBudgetExceeded(_))
        ));
    }

    #[test]
    fn given_overlong_city_name_when_building_cutout_then_text_is_omitted_with_warning() {
        let mut input = CutoutInput::new(40.0, 30.0);
        input.city_name =
            Some("Ein sehr langer Ortsname der nicht in den Rahmen passt".to_string());

        let geometry = build_cutout(&input).expect("overlong name is non-fatal");

        assert!(geometry.text_paths.is_empty());
        assert!(
            geometry
                .warnings
                .iter()
                .any(|warning| matches!(warning, CutoutWarning::CityNameExceedsCanvas { .. }))
        );
    }
}
