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
use crate::plaque_font::PlaqueFont;
use crate::plaque_layout::layout_plaque;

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

/// Baseline width for bridges between retained components at width
/// factor 1.0. Bridges scale with the global width factor like webs do.
pub const BRIDGE_BASE_WIDTH_MM: f64 = 1.2;
pub const DEFAULT_FRAME_WIDTH_MM: f64 = 6.0;
pub const MIN_FRAME_WIDTH_MM: f64 = 2.0;
pub const MAX_FRAME_WIDTH_MM: f64 = 10.0;
/// Global scaling factor for all web and bridge widths.
pub const DEFAULT_WIDTH_FACTOR: f64 = 1.0;
pub const MIN_WIDTH_FACTOR: f64 = 0.25;
pub const MAX_WIDTH_FACTOR: f64 = 2.0;
/// Physical limits for one effective web width after factor scaling.
pub const MIN_EFFECTIVE_WEB_WIDTH_MM: f64 = 0.5;
pub const MAX_EFFECTIVE_WEB_WIDTH_MM: f64 = 6.0;
pub const MAX_BRIDGE_WIDTH_MM: f64 = 3.0;
pub const BACKING_INSET_MM: f64 = 1.0;
pub const MAX_BRIDGE_GAP_MM: f64 = 3.0;

/// Bridge width that keeps letter counters (a, o, h, m …) attached to
/// the plaque after the letter ink is cut out.
const TEXT_BRIDGE_WIDTH_MM: f64 = 0.6;

/// One linear map feature (road, railway) with its base web width.
#[derive(Debug, Clone, PartialEq)]
pub struct LinearPath {
    pub points: Vec<MmPoint>,
    /// Base web width in millimeters at width factor 1.0, e.g. from
    /// [`crate::road_class::base_web_width_mm`].
    pub width_mm: f64,
}

/// Physical input for one top sheet and its separate backing sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct CutoutInput {
    pub width_mm: f64,
    pub height_mm: f64,
    /// Global scaling factor for all web and bridge widths.
    pub width_factor: f64,
    pub frame_width_mm: f64,
    pub linear_paths: Vec<LinearPath>,
    pub island_paths: Vec<Vec<MmPoint>>,
    /// Closed rings whose area is cut out of retained islands (water,
    /// parks). They never touch the frame or the linear webs.
    pub negative_paths: Vec<Vec<MmPoint>>,
    pub city_name: Option<String>,
    /// Font of the city-name plaque outline text.
    pub plaque_font: PlaqueFont,
    /// Upward offset of the plaque top and lettering in mm; the plaque
    /// remains connected to the bottom canvas edge and grows by this amount.
    pub plaque_offset_y_mm: f64,
}

impl CutoutInput {
    pub fn new(width_mm: f64, height_mm: f64) -> Self {
        Self {
            width_mm,
            height_mm,
            width_factor: DEFAULT_WIDTH_FACTOR,
            frame_width_mm: DEFAULT_FRAME_WIDTH_MM,
            linear_paths: Vec::new(),
            island_paths: Vec::new(),
            negative_paths: Vec::new(),
            city_name: None,
            plaque_font: PlaqueFont::default(),
            plaque_offset_y_mm: 0.0,
        }
    }
}

/// Non-fatal conditions that the UI must show before an export.
#[derive(Debug, Clone, PartialEq)]
pub enum CutoutWarning {
    /// The city name does not fit on the canvas even at the smallest
    /// legible size; `width_mm`/`available_mm` describe the constraining
    /// dimension (width or height).
    CityNameExceedsCanvas { width_mm: f64, available_mm: f64 },
    /// The name contains a character the embedded font cannot render;
    /// the plaque is omitted non-fatally.
    CityNameUnsupportedCharacter(char),
    /// A positive offset moves the growing plaque into the inner map.
    PlaqueEntersMap { offset_y_mm: f64 },
}

/// The generated physical geometry. Cut paths are closed MM rings; the
/// backing has its own smaller canvas and contains no engraving paths.
/// The city-name plaque is part of the retained top sheet; its letter
/// ink is cut out, so the letters appear in the backing material.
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
    /// Actual plaque cap height after shrink-to-fit, if a plaque was laid out.
    pub plaque_cap_height_mm: Option<f64>,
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

/// Unions raw closed rings, resolving outer/hole ownership from the
/// ring winding via the non-zero fill rule. Unlike
/// [`union_polygons`], the input winding is preserved, which outline
/// font rendering relies on to tell counters from outer contours.
pub(crate) fn union_rings(rings: &[Vec<MmPoint>]) -> Result<Vec<CutoutPolygon>, GeoError> {
    let mut subjects = Paths64::new();
    for ring in rings {
        subjects.push(to_path64(ring)?);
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

pub(crate) fn rectangle_polygon(left: f64, top: f64, right: f64, bottom: f64) -> CutoutPolygon {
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
    let path_count =
        input.linear_paths.len() + input.island_paths.len() + input.negative_paths.len();
    let point_count = input
        .linear_paths
        .iter()
        .map(|path| path.points.len())
        .chain(input.island_paths.iter().map(Vec::len))
        .chain(input.negative_paths.iter().map(Vec::len))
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

/// Cell capacity of one segment's bounding box in the connection search
/// grid; segments spanning more cells are scanned directly per query.
const MAX_SEGMENT_GRID_CELLS: i64 = 64;

/// Grid cell edge length for the connection search: the bridge gap, so a
/// query square around a point covers at most 3x3 cells.
const CONNECTION_GRID_CELL_MM: f64 = MAX_BRIDGE_GAP_MM;

/// Endpoint count up to which a side is scanned linearly instead of via
/// its endpoint grid; below this a grid query costs more than the scan.
const LINEAR_SCAN_ENDPOINT_LIMIT: usize = 128;

/// Uniform-grid index over one component's boundary rings. Built once per
/// `connect_components` call; nearest-connection queries then only visit
/// endpoints and segments that can actually lie within the bridge gap
/// instead of scanning every segment pair.
struct ComponentIndex {
    bounds: Bounds,
    endpoints: Vec<MmPoint>,
    segments: Vec<(MmPoint, MmPoint)>,
    /// Cell -> indices of segments whose bounding box touches the cell.
    segment_grid: HashMap<(i32, i32), Vec<u32>>,
    /// Segments whose bounding box spans more than MAX_SEGMENT_GRID_CELLS
    /// cells; they are scanned directly on every query.
    long_segments: Vec<u32>,
    /// Cell -> indices of endpoints inside the cell.
    endpoint_grid: HashMap<(i32, i32), Vec<u32>>,
}

fn grid_cell(coordinate: f64) -> i32 {
    (coordinate / CONNECTION_GRID_CELL_MM).floor() as i32
}

fn grid_cell_range(min: f64, max: f64) -> (i32, i32) {
    (grid_cell(min), grid_cell(max))
}

impl ComponentIndex {
    fn new(polygon: &CutoutPolygon) -> Self {
        let mut endpoints = Vec::new();
        let mut segments = Vec::new();
        for ring in std::iter::once(&polygon.outer).chain(polygon.holes.iter()) {
            endpoints.extend(ring.iter().copied());
            segments.extend(ring.windows(2).map(|pair| (pair[0], pair[1])));
        }
        let mut index = Self {
            bounds: polygon_bounds(polygon),
            endpoints,
            segments,
            segment_grid: HashMap::new(),
            long_segments: Vec::new(),
            endpoint_grid: HashMap::new(),
        };
        for (segment_index, &(start, end)) in index.segments.iter().enumerate() {
            let (min_x, max_x) = (start.x.min(end.x), start.x.max(end.x));
            let (min_y, max_y) = (start.y.min(end.y), start.y.max(end.y));
            let (cell_min_x, cell_max_x) = grid_cell_range(min_x, max_x);
            let (cell_min_y, cell_max_y) = grid_cell_range(min_y, max_y);
            let width = i64::from(cell_max_x) - i64::from(cell_min_x) + 1;
            let height = i64::from(cell_max_y) - i64::from(cell_min_y) + 1;
            if width * height > MAX_SEGMENT_GRID_CELLS {
                index.long_segments.push(segment_index as u32);
                continue;
            }
            for x in cell_min_x..=cell_max_x {
                for y in cell_min_y..=cell_max_y {
                    index
                        .segment_grid
                        .entry((x, y))
                        .or_default()
                        .push(segment_index as u32);
                }
            }
        }
        for (endpoint_index, point) in index.endpoints.iter().enumerate() {
            index
                .endpoint_grid
                .entry((grid_cell(point.x), grid_cell(point.y)))
                .or_default()
                .push(endpoint_index as u32);
        }
        index
    }
}

/// Distance from a point to a bounding box; zero when inside.
fn point_bounds_distance(point: MmPoint, bounds: Bounds) -> f64 {
    let dx = (bounds.min_x - point.x)
        .max(point.x - bounds.max_x)
        .max(0.0);
    let dy = (bounds.min_y - point.y)
        .max(point.y - bounds.max_y)
        .max(0.0);
    dx.hypot(dy)
}

/// Calls `visit` for every segment of `index` that can lie within `limit`
/// of `point`: the grid cells around the point plus the long-segment list.
fn for_each_near_segment(
    point: MmPoint,
    index: &ComponentIndex,
    limit: f64,
    visit: &mut impl FnMut(MmPoint, (MmPoint, MmPoint)),
) {
    let (cell_min_x, cell_max_x) = grid_cell_range(point.x - limit, point.x + limit);
    let (cell_min_y, cell_max_y) = grid_cell_range(point.y - limit, point.y + limit);
    for x in cell_min_x..=cell_max_x {
        for y in cell_min_y..=cell_max_y {
            if let Some(indices) = index.segment_grid.get(&(x, y)) {
                for &segment_index in indices {
                    visit(point, index.segments[segment_index as usize]);
                }
            }
        }
    }
    for &segment_index in &index.long_segments {
        visit(point, index.segments[segment_index as usize]);
    }
}

/// Calls `visit` for every (endpoint of `endpoints_side`, segment of
/// `segments_side`) pair that can lie within `limit`: endpoints near the
/// other bounding box, segments near the endpoint. Both directions
/// together cover every pair whose distance can win the nearest
/// connection, so pruning never changes the result.
fn for_each_reachable_pair(
    endpoints_side: &ComponentIndex,
    segments_side: &ComponentIndex,
    limit: f64,
    mut visit: impl FnMut(MmPoint, (MmPoint, MmPoint)),
) {
    // Small sides are scanned linearly; large sides use their endpoint
    // grid so a huge counterpart bounding box does not cost a full scan.
    if endpoints_side.endpoints.len() <= LINEAR_SCAN_ENDPOINT_LIMIT {
        for &point in &endpoints_side.endpoints {
            if point_bounds_distance(point, segments_side.bounds) > limit {
                continue;
            }
            for_each_near_segment(point, segments_side, limit, &mut visit);
        }
        return;
    }
    let (cell_min_x, cell_max_x) = grid_cell_range(
        segments_side.bounds.min_x - limit,
        segments_side.bounds.max_x + limit,
    );
    let (cell_min_y, cell_max_y) = grid_cell_range(
        segments_side.bounds.min_y - limit,
        segments_side.bounds.max_y + limit,
    );
    for x in cell_min_x..=cell_max_x {
        for y in cell_min_y..=cell_max_y {
            let Some(indices) = endpoints_side.endpoint_grid.get(&(x, y)) else {
                continue;
            };
            for &endpoint_index in indices {
                let point = endpoints_side.endpoints[endpoint_index as usize];
                if point_bounds_distance(point, segments_side.bounds) > limit {
                    continue;
                }
                for_each_near_segment(point, segments_side, limit, &mut visit);
            }
        }
    }
}

/// Finds the closest boundary points when the gap can be bridged. The
/// per-component grids keep the segment work proportional to the pairs
/// that can actually lie within the bridge gap.
fn nearest_connection(
    first: &ComponentIndex,
    second: &ComponentIndex,
    max_gap_mm: f64,
) -> Option<Connection> {
    if bounds_distance(first.bounds, second.bounds) > max_gap_mm {
        return None;
    }
    let limit = max_gap_mm + 0.000_001;
    let mut best = None;
    for_each_reachable_pair(first, second, limit, |point, segment| {
        let (distance, projection) = point_segment_connection(point, segment.0, segment.1);
        consider_connection(&mut best, point, projection, distance);
    });
    for_each_reachable_pair(second, first, limit, |point, segment| {
        let (distance, projection) = point_segment_connection(point, segment.0, segment.1);
        consider_connection(&mut best, projection, point, distance);
    });
    best.filter(|connection| connection.distance <= limit)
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
    let indices: Vec<ComponentIndex> = components.iter().map(ComponentIndex::new).collect();
    let bounds: Vec<Bounds> = indices.iter().map(|index| index.bounds).collect();
    let mut adjacency: Vec<Vec<(usize, Connection)>> = vec![Vec::new(); count];
    for (first, second) in candidate_pairs(&bounds)? {
        if let Some(connection) =
            nearest_connection(&indices[first], &indices[second], MAX_BRIDGE_GAP_MM)
        {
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

/// Builds the top cutout and the separate cut-only backing geometry.
pub fn build_cutout(input: &CutoutInput) -> Result<CutoutGeometry, GeoError> {
    validate_input_budget(input)?;
    validate_dimension(input.width_mm)?;
    validate_dimension(input.height_mm)?;
    validate_range(input.width_factor, MIN_WIDTH_FACTOR, MAX_WIDTH_FACTOR)?;
    validate_range(input.frame_width_mm, MIN_FRAME_WIDTH_MM, MAX_FRAME_WIDTH_MM)?;
    for path in &input.linear_paths {
        validate_dimension(path.width_mm)?;
    }
    if !input.plaque_offset_y_mm.is_finite() || input.plaque_offset_y_mm < 0.0 {
        return Err(GeoError::InvalidPlaqueOffsetYMm(input.plaque_offset_y_mm));
    }
    let plaque = layout_plaque(input)?;
    let warnings = plaque
        .as_ref()
        .map(|layout| layout.warnings.clone())
        .unwrap_or_default();
    let plaque_cap_height_mm = plaque.as_ref().and_then(|layout| layout.cap_height_mm);
    let frame_width_mm = input.frame_width_mm;
    if frame_width_mm * 2.0 >= input.width_mm || frame_width_mm * 2.0 >= input.height_mm {
        return Err(GeoError::FrameExceedsCanvas);
    }
    let bridge_width_mm = (BRIDGE_BASE_WIDTH_MM * input.width_factor)
        .clamp(MIN_EFFECTIVE_WEB_WIDTH_MM, MAX_BRIDGE_WIDTH_MM);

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
        let width_mm = (path.width_mm * input.width_factor)
            .clamp(MIN_EFFECTIVE_WEB_WIDTH_MM, MAX_EFFECTIVE_WEB_WIDTH_MM);
        let buffered = buffer_open_path(&path.points, width_mm)?;
        interior.extend(intersection_polygons(
            &buffered,
            std::slice::from_ref(&inner),
        )?);
    }
    let mut islands = Vec::new();
    for path in &input.island_paths {
        let island = closed_island(path)?;
        islands.extend(intersection_polygons(
            &[island],
            std::slice::from_ref(&inner),
        )?);
    }
    if !input.negative_paths.is_empty() && !islands.is_empty() {
        let mut negatives = Vec::new();
        for path in &input.negative_paths {
            let negative = closed_island(path)?;
            negatives.extend(intersection_polygons(
                &[negative],
                std::slice::from_ref(&inner),
            )?);
        }
        islands = difference_polygons(&islands, &negatives)?;
    }
    interior.extend(islands);
    let mut retained_input = frame;
    if let Some(layout) = &plaque
        && let Some(rect) = &layout.rect
    {
        retained_input.push(rect.clone());
    }
    retained_input.extend(interior);
    let components = union_polygons(&retained_input)?;
    let anchor_index = components
        .iter()
        .position(|polygon| touches_outer_canvas(polygon, input.width_mm, input.height_mm))
        .ok_or_else(|| GeoError::ExportFailed("cutout frame component is missing".to_string()))?;
    let (mut retained, mut omitted_components, bridge_paths) =
        connect_components(&components, anchor_index, bridge_width_mm, &outer)?;
    let mut bridge_count = bridge_paths.len();

    // Second pass: cut the letter ink out of the plaque. Counters
    // (the enclosed insides of letters like a, o, h) become separate
    // retained islands and are re-connected with thin stencil bridges.
    // Stencil fonts keep their counters connected by design, so this
    // pass finds nothing to bridge for them; it stays as a safety net
    // for fonts with enclosed counters (e.g. DejaVu Serif).
    if let Some(layout) = &plaque
        && !layout.ink.is_empty()
    {
        let cut = difference_polygons(&retained, &layout.ink)?;
        let components = union_polygons(&cut)?;
        let anchor_index = components
            .iter()
            .position(|polygon| touches_outer_canvas(polygon, input.width_mm, input.height_mm))
            .ok_or_else(|| {
                GeoError::ExportFailed("cutout frame component is missing".to_string())
            })?;
        let (ret, omitted, bridges) =
            connect_components(&components, anchor_index, TEXT_BRIDGE_WIDTH_MM, &outer)?;
        retained = ret;
        omitted_components += omitted;
        bridge_count += bridges.len();
    }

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
        plaque_cap_height_mm,
        warnings,
        omitted_components,
        bridge_count,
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

    fn point_in_ring(point: MmPoint, ring: &[MmPoint]) -> bool {
        let mut inside = false;
        for pair in ring.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if (a.y > point.y) != (b.y > point.y) {
                let crossing_x = a.x + (point.y - a.y) * (b.x - a.x) / (b.y - a.y);
                if crossing_x > point.x {
                    inside = !inside;
                }
            }
        }
        inside
    }

    fn point_in_polygon(point: MmPoint, polygon: &CutoutPolygon) -> bool {
        point_in_ring(point, &polygon.outer)
            && !polygon.holes.iter().any(|hole| point_in_ring(point, hole))
    }

    fn plaque_letter_bounds(geometry: &CutoutGeometry) -> Vec<(f64, f64, f64, f64)> {
        let mut bounds: Vec<_> = geometry
            .top_cut_paths
            .iter()
            .map(|ring| bounds(ring))
            .filter(|(min_x, min_y, max_x, max_y)| {
                max_x - min_x < 40.0
                    && max_y - min_y < 20.0
                    && *min_x > 20.0
                    && *max_x < 180.0
                    && *min_y > 40.0
            })
            .collect();
        bounds.sort_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then_with(|| a.1.total_cmp(&b.1))
                .then_with(|| a.2.total_cmp(&b.2))
                .then_with(|| a.3.total_cmp(&b.3))
        });
        bounds
    }

    fn sorted_waste_heights(geometry: &CutoutGeometry) -> Vec<f64> {
        let mut heights: Vec<f64> = geometry.top_cut_paths[1..]
            .iter()
            .map(|ring| {
                let (_, min_y, _, max_y) = bounds(ring);
                max_y - min_y
            })
            .collect();
        heights.sort_by(f64::total_cmp);
        heights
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

        assert_eq!(geometry.frame_width_mm, DEFAULT_FRAME_WIDTH_MM);
        assert_eq!(geometry.top_cut_paths.len(), 2);
        let outer = bounds(&geometry.top_cut_paths[0]);
        let inner = bounds(&geometry.top_cut_paths[1]);
        assert_eq!(outer, (0.0, 0.0, 40.0, 30.0));
        assert_eq!(inner, (6.0, 6.0, 34.0, 24.0));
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
        input.linear_paths = vec![LinearPath {
            points: vec![point(3.0, 15.0), point(37.0, 15.0)],
            width_mm: 2.0,
        }];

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
    fn given_paths_with_different_base_widths_when_building_cutout_then_webs_differ_in_width() {
        let mut input = CutoutInput::new(40.0, 30.0);
        input.linear_paths = vec![
            LinearPath {
                points: vec![point(6.0, 10.0), point(34.0, 10.0)],
                width_mm: 2.4,
            },
            LinearPath {
                points: vec![point(6.0, 20.0), point(34.0, 20.0)],
                width_mm: 1.0,
            },
        ];

        let geometry = build_cutout(&input).expect("two weighted webs");

        // Waste rings between frame and webs, sorted top to bottom:
        // 6..8.8 (2.8), 11.2..19.5 (8.3), 20.5..24 (3.5).
        let waste_heights = sorted_waste_heights(&geometry);
        assert_eq!(waste_heights.len(), 3);
        for (actual, expected) in waste_heights.iter().zip([2.8, 3.5, 8.3]) {
            assert!(
                (actual - expected).abs() < 0.01,
                "waste heights: {waste_heights:?}"
            );
        }
    }

    #[test]
    fn given_width_factor_when_building_cutout_then_web_widths_scale() {
        let mut input = CutoutInput::new(40.0, 30.0);
        input.width_factor = 2.0;
        input.linear_paths = vec![LinearPath {
            points: vec![point(6.0, 15.0), point(34.0, 15.0)],
            width_mm: 1.4,
        }];

        let geometry = build_cutout(&input).expect("scaled web");

        // Effective width 2.8 mm: waste above and below are both 7.6 mm.
        let waste_heights = sorted_waste_heights(&geometry);
        assert_eq!(waste_heights.len(), 2);
        for height in &waste_heights {
            assert!(
                (height - 7.6).abs() < 0.01,
                "waste heights: {waste_heights:?}"
            );
        }
    }

    #[test]
    fn given_negative_path_inside_island_when_building_cutout_then_negative_area_is_cut_out() {
        let mut input = CutoutInput::new(40.0, 30.0);
        input.island_paths = vec![rectangle(6.0, 10.0, 30.0, 20.0).outer];
        input.negative_paths = vec![rectangle(15.0, 12.0, 25.0, 18.0).outer];

        let geometry = build_cutout(&input).expect("island with negative area");

        // Frame 696 + island 24*10=240 - negative 10*6=60.
        assert_eq!(geometry.retained_polygons.len(), 1);
        assert!((solid_area(&geometry.retained_polygons[0]) - 876.0).abs() < 0.001);
        assert_eq!(geometry.omitted_components, 0);
        let negative_ring = geometry
            .top_cut_paths
            .iter()
            .find(|ring| bounds(ring) == (15.0, 12.0, 25.0, 18.0));
        assert!(
            negative_ring.is_some(),
            "negative area must appear as its own cut ring: {:?}",
            geometry.top_cut_paths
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
        // Frame: 40*30 - 28*18 = 696; island clipped to inner: 4*10 = 40.
        assert!((solid_area(&geometry.retained_polygons[0]) - 736.0).abs() < 0.001);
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
        assert!((solid_area(&geometry.retained_polygons[0]) - 696.0).abs() < 0.001);
        assert_eq!(geometry.omitted_components, 1);
        assert_eq!(geometry.bridge_count, 0);
        assert_eq!(geometry.top_cut_paths.len(), 2);
    }

    #[test]
    fn given_island_three_mm_from_frame_when_building_cutout_then_straight_bridge_connects_it() {
        let mut input = CutoutInput::new(40.0, 30.0);
        input.island_paths = vec![vec![
            point(9.0, 10.0),
            point(13.0, 10.0),
            point(13.0, 15.0),
            point(9.0, 15.0),
            point(9.0, 10.0),
        ]];

        let geometry = build_cutout(&input).expect("near island can be bridged");

        assert_eq!(geometry.retained_polygons.len(), 1);
        assert_eq!(geometry.omitted_components, 0);
        assert_eq!(geometry.bridge_count, 1);
        // Frame 696 + island 4*5 = 716 before the bridge.
        let area = solid_area(&geometry.retained_polygons[0]);
        assert!(area > 716.0, "bridge must add material: {area}");
        // A 3 mm long, 1.2 mm wide round-capped capsule has at most
        // 3*1.2 + pi*0.6^2 mm² before overlaps with frame and island.
        let maximum_added_area = 3.0 * 1.2 + std::f64::consts::PI * 0.36;
        assert!(
            area <= 716.0 + maximum_added_area + 0.01,
            "bridge must remain a narrow web: {area}"
        );
    }

    #[test]
    fn given_chained_islands_when_building_cutout_then_reachable_chain_is_retained() {
        let mut input = CutoutInput::new(100.0, 80.0);
        input.island_paths = vec![
            rectangle(9.0, 20.0, 13.0, 25.0).outer,
            rectangle(16.0, 20.0, 20.0, 25.0).outer,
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
    fn given_city_name_when_building_cutout_then_plaque_widens_lower_frame_inwards() {
        let mut input = CutoutInput::new(200.0, 100.0);
        input.city_name = Some("Berlin".to_string());

        let geometry = build_cutout(&input).expect("city name layout");

        // The frame keeps its configured width; the plaque adds
        // retained material above the lower frame bar instead.
        assert_eq!(geometry.frame_width_mm, 6.0);
        assert!(geometry.warnings.is_empty());
        assert_eq!(geometry.omitted_components, 0);
        let frame_only_area = 200.0 * 100.0 - 188.0 * 88.0;
        let retained_area: f64 = geometry.retained_polygons.iter().map(solid_area).sum();
        assert!(
            retained_area > frame_only_area,
            "plaque must add material: {retained_area} vs {frame_only_area}"
        );
        // The letter ink is cut out: cut rings appear inside the plaque
        // zone above the lower frame bar (y > 100 - 6 - plaque height).
        let letter_rings = geometry
            .top_cut_paths
            .iter()
            .filter(|ring| ring.iter().all(|point| point.y > 85.0 && point.y < 100.0))
            .count();
        assert!(
            letter_rings >= 5,
            "expected letter cut rings in the plaque zone, got {letter_rings}"
        );
    }

    #[test]
    fn given_plaque_offset_when_building_cutout_then_plaque_grows_and_lettering_moves_up() {
        let mut input = CutoutInput::new(200.0, 100.0);
        input.city_name = Some("Berlin".to_string());
        let baseline = build_cutout(&input).expect("baseline plaque");
        input.plaque_offset_y_mm = 20.0;

        let shifted = build_cutout(&input).expect("offset plaque");

        assert_eq!(shifted.omitted_components, 0);
        assert_eq!(
            shifted.bridge_count, 0,
            "the growing plaque needs no bridge"
        );
        assert_eq!(shifted.retained_polygons.len(), 1);
        let center_of_extension = MmPoint { x: 100.0, y: 90.0 };
        assert!(
            shifted
                .retained_polygons
                .iter()
                .any(|polygon| point_in_polygon(center_of_extension, polygon)),
            "the plaque must remain continuous down to the bottom edge"
        );
        let baseline_letters = plaque_letter_bounds(&baseline);
        let shifted_letters = plaque_letter_bounds(&shifted);
        assert_eq!(baseline_letters.len(), shifted_letters.len());
        assert!(!baseline_letters.is_empty());
        for (before, after) in baseline_letters.iter().zip(&shifted_letters) {
            assert!((before.0 - after.0).abs() < 0.002, "{before:?} {after:?}");
            assert!((before.2 - after.2).abs() < 0.002, "{before:?} {after:?}");
            assert!(
                (after.1 - (before.1 - 20.0)).abs() < 0.002,
                "{before:?} {after:?}"
            );
            assert!(
                (after.3 - (before.3 - 20.0)).abs() < 0.002,
                "{before:?} {after:?}"
            );
        }
    }

    #[test]
    fn given_invalid_plaque_offset_when_building_cutout_then_input_is_rejected() {
        for value in [-0.1, f64::NAN, f64::INFINITY] {
            let mut input = CutoutInput::new(200.0, 100.0);
            input.city_name = Some("Berlin".to_string());
            input.plaque_offset_y_mm = value;

            assert!(
                matches!(
                    build_cutout(&input),
                    Err(GeoError::InvalidPlaqueOffsetYMm(_))
                ),
                "{value} must be rejected"
            );
        }
    }

    #[test]
    fn given_excessive_plaque_offset_when_building_cutout_then_dynamic_maximum_is_actionable() {
        let mut input = CutoutInput::new(200.0, 100.0);
        input.city_name = Some("Berlin".to_string());
        input.plaque_offset_y_mm = 1_000.0;

        let error = build_cutout(&input).expect_err("excessive offset must fail");
        let maximum = match error {
            GeoError::PlaqueOffsetExceedsCanvas { value, maximum } => {
                assert_eq!(value, 1_000.0);
                maximum
            }
            other => panic!("unexpected error: {other:?}"),
        };
        assert!(maximum > 0.0 && maximum < 100.0);

        input.plaque_offset_y_mm = maximum;
        let at_maximum = build_cutout(&input).expect("the exact maximum remains printable");
        for ring in &at_maximum.top_cut_paths {
            for point in ring {
                assert!(point.y >= -0.001 && point.y <= 100.001);
            }
        }
        input.plaque_offset_y_mm = maximum + 0.01;
        assert!(matches!(
            build_cutout(&input),
            Err(GeoError::PlaqueOffsetExceedsCanvas { .. })
        ));
    }

    #[test]
    fn given_offset_entering_inner_map_when_building_cutout_then_warning_is_nonfatal() {
        let mut input = CutoutInput::new(200.0, 100.0);
        input.city_name = Some("Berlin".to_string());
        input.frame_width_mm = 10.0;
        input.plaque_offset_y_mm = 0.1;
        let before_entering = build_cutout(&input).expect("small offset");
        assert!(
            !before_entering
                .warnings
                .iter()
                .any(|warning| matches!(warning, CutoutWarning::PlaqueEntersMap { .. }))
        );

        input.plaque_offset_y_mm = 1.0;
        let entering = build_cutout(&input).expect("map overlap is nonfatal");
        assert!(entering.warnings.iter().any(|warning| matches!(
            warning,
            CutoutWarning::PlaqueEntersMap { offset_y_mm } if *offset_y_mm == 1.0
        )));
        assert_eq!(entering.omitted_components, 0);
    }

    #[test]
    fn given_name_with_counters_when_building_cutout_then_counters_are_bridged() {
        let mut input = CutoutInput::new(200.0, 100.0);
        input.city_name = Some("Walthamstow".to_string());
        // Fonts with enclosed counters (unlike the stencil default) need
        // the second connect pass to keep their counters attached.
        input.plaque_font = PlaqueFont::DejaVuSerif;

        let geometry = build_cutout(&input).expect("counter name layout");

        // a, h, a, m, o enclose counters; each must stay connected
        // through a thin stencil bridge instead of being omitted.
        assert_eq!(geometry.omitted_components, 0);
        assert!(
            geometry.bridge_count >= 3,
            "counters need bridges: {}",
            geometry.bridge_count
        );
        assert_eq!(geometry.retained_polygons.len(), 1);
        assert!(geometry.warnings.is_empty());
    }

    #[test]
    fn given_stencil_font_when_building_cutout_then_counters_need_no_bridges() {
        for font in [
            PlaqueFont::StardosStencilBold,
            PlaqueFont::StardosStencilRegular,
            PlaqueFont::AllertaStencil,
        ] {
            // 100x100 mm puts the cap height at 2.8 mm, the small-text
            // scenario where bridged counters used to tear letters apart.
            let mut input = CutoutInput::new(100.0, 100.0);
            input.city_name = Some("Walthamstow".to_string());
            input.plaque_font = font;

            let geometry = build_cutout(&input).expect("stencil counter name layout");

            assert_eq!(geometry.omitted_components, 0, "{font:?}");
            assert_eq!(
                geometry.bridge_count, 0,
                "stencil counters stay connected by design: {font:?}"
            );
            assert_eq!(geometry.retained_polygons.len(), 1, "{font:?}");
            assert!(geometry.warnings.is_empty(), "{font:?}");
        }
    }

    #[test]
    fn given_long_but_fittable_city_name_when_building_cutout_then_text_is_shrunk_to_fit() {
        let name = "Ein mittel langer Ortsname mit zusätzlichem Text für den Regressionstest";
        let mut input = CutoutInput::new(200.0, 100.0);
        input.city_name = Some(name.to_string());

        let geometry = build_cutout(&input).expect("shrunk city name layout");

        assert!(geometry.warnings.is_empty());
        assert_eq!(geometry.omitted_components, 0);
        let frame_only_area = 200.0 * 100.0 - 188.0 * 88.0;
        let retained_area: f64 = geometry.retained_polygons.iter().map(solid_area).sum();
        assert!(
            retained_area > frame_only_area,
            "shrunk plaque must still be present: {retained_area}"
        );
        // Every cut ring stays on the canvas.
        for ring in &geometry.top_cut_paths {
            for point in ring {
                assert!(point.x >= -0.001 && point.x <= 200.0 + 0.001);
                assert!(point.y >= -0.001 && point.y <= 100.0 + 0.001);
            }
        }
    }

    #[test]
    fn given_minimum_width_factor_when_building_cutout_then_physical_web_floor_is_kept() {
        let mut input = CutoutInput::new(40.0, 30.0);
        input.width_factor = 0.25;
        input.linear_paths = vec![LinearPath {
            points: vec![point(6.0, 15.0), point(34.0, 15.0)],
            width_mm: 1.0,
        }];

        let geometry = build_cutout(&input).expect("minimum width factor");

        // The effective width stays at the physical 0.5 mm floor, leaving
        // two 8.75 mm waste regions inside the 18 mm-high frame opening.
        let waste_heights = sorted_waste_heights(&geometry);
        assert_eq!(waste_heights.len(), 2);
        for height in &waste_heights {
            assert!(
                (height - 8.75).abs() < 0.01,
                "waste heights: {waste_heights:?}"
            );
        }
    }

    #[test]
    fn given_minimum_width_factor_when_building_cutout_then_bridge_matches_physical_floor() {
        let mut input = CutoutInput::new(40.0, 30.0);
        input.island_paths = vec![vec![point(9.0, 10.0), point(13.0, 13.0), point(12.0, 16.0)]];
        input.width_factor = 0.25;

        let geometry = build_cutout(&input).expect("minimum factor bridge");

        assert_eq!(geometry.bridge_count, 1);
        assert_eq!(geometry.omitted_components, 0);

        // The triangle's closest corner forces a horizontal bridge from x=6
        // to x=9. At x=7.5 only that bridge crosses the frame opening.
        let x = 7.5;
        let mut inner_crossings: Vec<f64> = geometry
            .retained_polygons
            .iter()
            .flat_map(|polygon| std::iter::once(&polygon.outer).chain(polygon.holes.iter()))
            .flat_map(|ring| ring.windows(2))
            .filter_map(|pair| {
                let start = pair[0];
                let end = pair[1];
                ((start.x <= x && end.x > x) || (end.x <= x && start.x > x))
                    .then_some(start.y + (x - start.x) * (end.y - start.y) / (end.x - start.x))
            })
            .filter(|y| *y > 6.0 && *y < 24.0)
            .collect();
        inner_crossings.sort_by(f64::total_cmp);

        assert_eq!(inner_crossings.len(), 2, "{inner_crossings:?}");
        let bridge_width = inner_crossings[1] - inner_crossings[0];
        // Keep the literal: it pins the physical requirement independently
        // of the constant used by the implementation.
        assert!(
            (bridge_width - 0.5).abs() < 0.001,
            "bridge width: {bridge_width}, crossings: {inner_crossings:?}"
        );
    }

    #[test]
    fn given_width_factor_below_range_when_building_cutout_then_input_is_rejected() {
        let mut input = CutoutInput::new(40.0, 30.0);
        input.width_factor = 0.2;

        assert_eq!(
            build_cutout(&input),
            Err(GeoError::InvalidWidthRangeMm {
                value: 0.2,
                minimum: MIN_WIDTH_FACTOR,
                maximum: MAX_WIDTH_FACTOR,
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
            let x = 20.0 + (index % 40) as f64 * 19.0;
            let y = 20.0 + (index / 40) as f64 * 19.0;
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
    fn given_dense_map_with_large_component_when_building_cutout_then_connection_search_finishes_quickly()
     {
        // Mirrors the real-world failure pattern: a road network that
        // unions into one component with thousands of segments, plus
        // many small islands inside the bridge gap. The nearest-connection
        // search must not scan every segment pair of every candidate pair.
        let mut input = CutoutInput::new(200.0, 200.0);
        for index in 0..12 {
            let offset = 14.0 + index as f64 * 15.0;
            let mut horizontal = Vec::new();
            let mut vertical = Vec::new();
            for step in 0..60 {
                let along = 6.0 + step as f64 * 3.2;
                let wobble = if step % 2 == 0 { -1.5 } else { 1.5 };
                horizontal.push(point(along, offset + wobble));
                vertical.push(point(offset + wobble, along));
            }
            input.linear_paths.push(LinearPath {
                points: horizontal,
                width_mm: 1.4,
            });
            input.linear_paths.push(LinearPath {
                points: vertical,
                width_mm: 1.4,
            });
        }
        for row in 0..36 {
            for column in 0..36 {
                let x = 9.0 + column as f64 * 5.0;
                let y = 9.0 + row as f64 * 5.0;
                input
                    .island_paths
                    .push(rectangle(x, y, x + 2.5, y + 2.5).outer);
            }
        }

        let started = std::time::Instant::now();
        let geometry = build_cutout(&input).expect("dense cutout");
        let elapsed = started.elapsed();

        assert!(!geometry.retained_polygons.is_empty());
        assert!(
            elapsed < std::time::Duration::from_secs(5),
            "dense connection search took {elapsed:?}"
        );
    }

    #[test]
    fn given_input_above_path_budget_when_building_cutout_then_budget_error_is_early() {
        let input = CutoutInput {
            linear_paths: vec![
                LinearPath {
                    points: vec![point(1.0, 1.0), point(2.0, 2.0)],
                    width_mm: 1.0,
                };
                MAX_INPUT_PATHS + 1
            ],
            ..CutoutInput::new(40.0, 30.0)
        };

        assert!(matches!(
            build_cutout(&input),
            Err(GeoError::GeometryBudgetExceeded(_))
        ));
    }

    #[test]
    fn given_overlong_city_name_when_building_cutout_then_plaque_is_omitted_with_warning() {
        let mut input = CutoutInput::new(40.0, 30.0);
        input.city_name =
            Some("Ein sehr langer Ortsname der nicht in den Rahmen passt".to_string());

        let geometry = build_cutout(&input).expect("overlong name is non-fatal");

        // No plaque material is added: only the frame remains, and the
        // only cut rings are the canvas border and the frame inner edge.
        assert_eq!(geometry.top_cut_paths.len(), 2);
        let retained_area: f64 = geometry.retained_polygons.iter().map(solid_area).sum();
        assert!((retained_area - 696.0).abs() < 0.001);
        assert!(
            geometry
                .warnings
                .iter()
                .any(|warning| matches!(warning, CutoutWarning::CityNameExceedsCanvas { .. }))
        );
    }

    #[test]
    fn given_name_with_unsupported_character_when_building_cutout_then_plaque_is_omitted_with_warning()
     {
        let mut input = CutoutInput::new(200.0, 100.0);
        input.city_name = Some("Łódź".to_string());

        let geometry = build_cutout(&input).expect("unsupported name is non-fatal");

        assert_eq!(
            geometry.top_cut_paths.len(),
            2,
            "no plaque material is added"
        );
        assert!(
            geometry
                .warnings
                .iter()
                .any(|warning| matches!(warning, CutoutWarning::CityNameUnsupportedCharacter('Ł')))
        );
    }
}
