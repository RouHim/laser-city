//! Watertight triangle mesh of the retained top sheet for 3D printing.
//!
//! The mesh extrudes the exact [`CutoutGeometry`] the laser export uses
//! into a solid of the given thickness. Model space is millimeters with
//! x right, y up (north) and z up from the print bed, so the printed map
//! reads exactly like the 2D preview when viewed from above. Canvas
//! points (y down) map to model points as `(x, height_mm - y, z)`.

use std::collections::{HashMap, HashSet};

use earcut::Earcut;

use crate::cutout_geometry::{CutoutGeometry, CutoutPolygon};
use crate::error::GeoError;
use crate::mm_canvas::MmPoint;

/// Tolerance for equality and degeneracy tests; far below the micron
/// grid (GRID_MM), so quantized-distinct points never compare equal.
const AREA_EPSILON: f64 = 1e-9;
/// earcut reports its own triangulation deviation; above this the cap
/// triangulation cannot be trusted.
const MAX_TRIANGULATION_DEVIATION: f64 = 1e-9;
/// Relative tolerance between the cap triangles' total area and the
/// ring area; catches dropped or duplicated cap triangles.
const MAX_MESH_AREA_DEVIATION: f64 = 1e-4;
/// Memory safety cap for the wasm build (~200 MB of f32 vertex data at
/// 4M triangles, far beyond any real map); exceeding it is an error,
/// not a silently truncated export.
const MAX_PRINT_TRIANGLES: usize = 4_000_000;
/// Model coordinates are quantized to this grid (micrometers, like the
/// SVG/XCS writers). The grid is coarser than the f32 epsilon at the
/// maximum output size, so distinct grid points stay distinct after the
/// STL writer's f32 conversion and identical points stay bit-identical.
const GRID_MM: f64 = 1e-3;

/// One triangle of the print mesh; vertices in millimeters.
pub type Triangle = [[f64; 3]; 3];

/// The solid top sheet as a triangle soup. STL has no shared vertices,
/// so watertightness means every edge is shared by exactly two
/// triangles with identical vertex coordinates.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PrintMesh {
    pub triangles: Vec<Triangle>,
}

fn same_point(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() <= AREA_EPSILON && (a[1] - b[1]).abs() <= AREA_EPSILON
}

fn signed_area(ring: &[[f64; 2]]) -> f64 {
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .take(ring.len())
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum::<f64>()
        / 2.0
}

/// Quantizes a coordinate to the micron grid. Adding 0.0 normalizes
/// negative zero, which would otherwise produce bit-different f32
/// vertices for the same point.
fn quantize(value: f64) -> f64 {
    (value / GRID_MM).round() * GRID_MM + 0.0
}

/// Bit-exact vertex key for edge pairing.
type VertexKey = (u64, u64, u64);

/// Returns the bit-exact key of a vertex. Negative zero is normalized
/// so equivalent coordinates share a key (quantize already normalizes
/// -0.0; this also covers hand-built meshes in tests).
fn vertex_key(vertex: [f64; 3]) -> VertexKey {
    let bits = |value: f64| {
        if value == 0.0 {
            0.0f64.to_bits()
        } else {
            value.to_bits()
        }
    };
    (bits(vertex[0]), bits(vertex[1]), bits(vertex[2]))
}

/// Transforms canvas points (y down) into model plane points (y up),
/// quantized to the micron grid, without duplicate points, and orients
/// the ring: outer rings get positive (counter-clockwise) area, holes
/// negative (clockwise) area.
fn normalized_ring(
    points: &[MmPoint],
    height_mm: f64,
    positive_area: bool,
) -> Result<Vec<[f64; 2]>, GeoError> {
    let invalid = |reason: &str| GeoError::ExportFailed(format!("print mesh ring: {reason}"));
    let mut ring: Vec<[f64; 2]> = Vec::with_capacity(points.len());
    for point in points {
        if !point.x.is_finite() || !point.y.is_finite() {
            return Err(invalid("contains a non-finite point"));
        }
        let candidate = [quantize(point.x), quantize(height_mm - point.y)];
        if ring
            .last()
            .is_some_and(|previous| same_point(*previous, candidate))
        {
            continue;
        }
        ring.push(candidate);
    }
    if ring.len() > 1 && same_point(ring[0], ring[ring.len() - 1]) {
        ring.pop();
    }
    if ring.len() < 3 {
        return Err(invalid("has fewer than three distinct points"));
    }
    let area = signed_area(&ring);
    if !area.is_finite() || area.abs() <= AREA_EPSILON {
        return Err(invalid("has no measurable area"));
    }
    if (area > 0.0) != positive_area {
        ring.reverse();
    }
    Ok(ring)
}

fn cross_dot(a: [f64; 3], b: [f64; 3], c: [f64; 3], normal: [f64; 3]) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let cross = [
        ab[1] * ac[2] - ab[2] * ac[1],
        ab[2] * ac[0] - ab[0] * ac[2],
        ab[0] * ac[1] - ab[1] * ac[0],
    ];
    cross[0] * normal[0] + cross[1] * normal[1] + cross[2] * normal[2]
}

/// Pushes one triangle, fixing the winding so the geometric normal
/// matches the intended outward `normal`. Degenerate triangles are
/// skipped.
fn push_oriented(
    mesh: &mut PrintMesh,
    a: [f64; 3],
    b: [f64; 3],
    c: [f64; 3],
    normal: [f64; 3],
) -> Result<(), GeoError> {
    if mesh.triangles.len() >= MAX_PRINT_TRIANGLES {
        return Err(GeoError::ExportFailed(format!(
            "print mesh exceeds the triangle budget of {MAX_PRINT_TRIANGLES}"
        )));
    }
    let direction = cross_dot(a, b, c, normal);
    if direction.abs() <= AREA_EPSILON {
        return Ok(());
    }
    let (b, c) = if direction < 0.0 { (c, b) } else { (b, c) };
    mesh.triangles.push([a, b, c]);
    Ok(())
}

fn validate_cap_area(
    mesh: &PrintMesh,
    cap_start: usize,
    expected_area: f64,
) -> Result<(), GeoError> {
    if !expected_area.is_finite() || expected_area <= AREA_EPSILON {
        return Err(GeoError::ExportFailed(
            "print mesh polygon has no measurable material area".to_string(),
        ));
    }
    let actual_area: f64 = mesh.triangles[cap_start..]
        .iter()
        .map(|triangle| {
            let [a, b, c] = triangle;
            let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let cross = [
                ab[1] * ac[2] - ab[2] * ac[1],
                ab[2] * ac[0] - ab[0] * ac[2],
                ab[0] * ac[1] - ab[1] * ac[0],
            ];
            (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt() / 2.0
        })
        .sum();
    let deviation = (actual_area - expected_area).abs() / expected_area;
    if !deviation.is_finite() || deviation > MAX_MESH_AREA_DEVIATION {
        return Err(GeoError::ExportFailed(format!(
            "print mesh cap area {actual_area} deviates from expected {expected_area}"
        )));
    }
    Ok(())
}

/// Triangulates one retained polygon and pushes its top cap (z =
/// `thickness_mm`) into `top` and its bottom cap (z = 0) into `bottom`.
/// Walls are emitted later from the repaired cap boundary, see
/// [`emit_walls`].
fn extrude_caps(
    top: &mut PrintMesh,
    bottom: &mut PrintMesh,
    polygon: &CutoutPolygon,
    height_mm: f64,
    thickness_mm: f64,
) -> Result<(), GeoError> {
    let outer = normalized_ring(&polygon.outer, height_mm, true)?;
    let holes = polygon
        .holes
        .iter()
        .map(|hole| normalized_ring(hole, height_mm, false))
        .collect::<Result<Vec<_>, _>>()?;
    let rings = std::iter::once(outer).chain(holes).collect::<Vec<_>>();
    let expected_area: f64 = rings.iter().map(|ring| signed_area(ring)).sum();

    let mut points: Vec<[f64; 2]> = Vec::new();
    let mut hole_indices: Vec<usize> = Vec::new();
    for (index, ring) in rings.iter().enumerate() {
        if index > 0 {
            hole_indices.push(points.len());
        }
        points.extend(ring.iter().copied());
    }

    let mut indices = Vec::new();
    let mut earcut = Earcut::<f64>::new();
    earcut.earcut_slice(&points, &hole_indices, &mut indices);
    let deviation = earcut.last_deviation();
    if indices.is_empty() || !deviation.is_finite() || deviation > MAX_TRIANGULATION_DEVIATION {
        return Err(GeoError::ExportFailed(
            "print mesh triangulation failed".to_string(),
        ));
    }

    let vertex = |index: usize, z: f64| -> Result<[f64; 3], GeoError> {
        let point = points.get(index).ok_or_else(|| {
            GeoError::ExportFailed("print mesh triangulation returned an invalid index".to_string())
        })?;
        Ok([point[0], point[1], z])
    };

    let top_start = top.triangles.len();
    for triangle in indices.as_chunks::<3>().0 {
        push_oriented(
            top,
            vertex(triangle[0], thickness_mm)?,
            vertex(triangle[1], thickness_mm)?,
            vertex(triangle[2], thickness_mm)?,
            [0.0, 0.0, 1.0],
        )?;
    }
    validate_cap_area(top, top_start, expected_area)?;

    let bottom_start = bottom.triangles.len();
    for triangle in indices.as_chunks::<3>().0 {
        push_oriented(
            bottom,
            vertex(triangle[0], 0.0)?,
            vertex(triangle[1], 0.0)?,
            vertex(triangle[2], 0.0)?,
            [0.0, 0.0, -1.0],
        )?;
    }
    validate_cap_area(bottom, bottom_start, expected_area)?;
    Ok(())
}

/// Emits the wall quad along one cap boundary edge `pa`–`pb`; the cap
/// triangle's opposite vertex `opposite` determines the outward side.
fn emit_wall(
    mesh: &mut PrintMesh,
    pa: [f64; 2],
    pb: [f64; 2],
    opposite: [f64; 2],
    thickness_mm: f64,
) -> Result<(), GeoError> {
    let dx = pb[0] - pa[0];
    let dy = pb[1] - pa[1];
    let length = dx.hypot(dy);
    if length <= AREA_EPSILON {
        return Ok(());
    }
    let (mut nx, mut ny) = (dy / length, -dx / length);
    let midpoint = [(pa[0] + pb[0]) / 2.0, (pa[1] + pb[1]) / 2.0];
    if nx * (opposite[0] - midpoint[0]) + ny * (opposite[1] - midpoint[1]) > 0.0 {
        nx = -nx;
        ny = -ny;
    }
    let normal = [nx, ny, 0.0];
    let a_bottom = [pa[0], pa[1], 0.0];
    let b_bottom = [pb[0], pb[1], 0.0];
    let a_top = [pa[0], pa[1], thickness_mm];
    let b_top = [pb[0], pb[1], thickness_mm];
    push_oriented(mesh, a_bottom, b_bottom, a_top, normal)?;
    push_oriented(mesh, b_bottom, b_top, a_top, normal)?;
    Ok(())
}

/// Emits the wall quads along the boundary edges of the repaired top
/// cap (edges used by exactly one cap triangle). Because the cap is
/// already repaired, no cap edge has an interior vertex, so wall and
/// cap edges pair exactly. Emitting walls before the repair would put
/// walls on edges that only look like boundary because a T-junction
/// hides the second cap triangle.
fn emit_walls(
    mesh: &mut PrintMesh,
    top_cap: &PrintMesh,
    thickness_mm: f64,
) -> Result<(), GeoError> {
    let mut edge_use: HashMap<(VertexKey, VertexKey), usize> = HashMap::new();
    for triangle in &top_cap.triangles {
        for (a, b) in [
            (triangle[0], triangle[1]),
            (triangle[1], triangle[2]),
            (triangle[2], triangle[0]),
        ] {
            let (a, b) = (vertex_key(a), vertex_key(b));
            let key = if a <= b { (a, b) } else { (b, a) };
            *edge_use.entry(key).or_insert(0) += 1;
        }
    }
    for triangle in &top_cap.triangles {
        for (a, b, opposite) in [
            (triangle[0], triangle[1], triangle[2]),
            (triangle[1], triangle[2], triangle[0]),
            (triangle[2], triangle[0], triangle[1]),
        ] {
            let (ka, kb) = (vertex_key(a), vertex_key(b));
            let key = if ka <= kb { (ka, kb) } else { (kb, ka) };
            if edge_use.get(&key) == Some(&1) {
                emit_wall(
                    mesh,
                    [a[0], a[1]],
                    [b[0], b[1]],
                    [opposite[0], opposite[1]],
                    thickness_mm,
                )?;
            }
        }
    }
    Ok(())
}

/// Finds a mesh vertex lying strictly inside the segment `a`–`b`
/// (within `eps_mm`), preferring the one nearest to `a`. The spatial
/// grid indexes vertices by their xy cell; vertical edges query a
/// single cell column.
fn find_interior_vertex(
    a: [f64; 3],
    b: [f64; 3],
    verts: &[[f64; 3]],
    grid: &HashMap<(i32, i32), Vec<usize>>,
    cell_mm: f64,
    eps_mm: f64,
) -> Option<[f64; 3]> {
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len_sq = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
    if len_sq <= eps_mm * eps_mm {
        return None;
    }
    let len = len_sq.sqrt();
    let steps = (len / (cell_mm * 0.5)).ceil() as usize + 1;
    let mut cells: HashSet<(i32, i32)> = HashSet::new();
    for step in 0..=steps {
        let t = step as f64 / steps as f64;
        let cx = ((a[0] + ab[0] * t) / cell_mm).floor() as i32;
        let cy = ((a[1] + ab[1] * t) / cell_mm).floor() as i32;
        for dx in -1..=1 {
            for dy in -1..=1 {
                cells.insert((cx + dx, cy + dy));
            }
        }
    }
    let mut best: Option<(f64, [f64; 3])> = None;
    for cell in cells {
        let Some(indices) = grid.get(&cell) else {
            continue;
        };
        for &index in indices {
            let p = verts[index];
            if p == a || p == b {
                continue;
            }
            let ap = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
            let cross = [
                ab[1] * ap[2] - ab[2] * ap[1],
                ab[2] * ap[0] - ab[0] * ap[2],
                ab[0] * ap[1] - ab[1] * ap[0],
            ];
            let distance =
                (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt() / len;
            if distance > eps_mm {
                continue;
            }
            let t = (ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / len_sq;
            // Strictly inside the segment: exclude the endpoints.
            if t <= 1e-9 || t >= 1.0 - 1e-9 {
                continue;
            }
            if best.is_none_or(|(best_t, _)| t < best_t) {
                best = Some((t, p));
            }
        }
    }
    best.map(|(_, p)| p)
}

/// Repairs T-junctions: mesh vertices lying strictly inside another
/// triangle's edge. Earcut can emit cap edges that skip collinear ring
/// vertices (or degenerate bridge triangles that get dropped) while
/// wall or other cap triangles still use those vertices; slicers
/// report the resulting unpaired edges as open edges. Each affected
/// triangle is split at the interior vertex, which restores exact edge
/// pairing. Vertices never change, only triangle connectivity, so the
/// volume is preserved.
fn repair_t_junctions(mesh: &mut PrintMesh) {
    /// Spatial-grid cell size for the vertex lookup; half-cell steps
    /// along each edge keep the candidate sets small.
    const CELL_MM: f64 = 0.5;
    /// Coordinates are micron-quantized, so "on the edge" is exact;
    /// this only guards float noise in the distance computation.
    const EPS_MM: f64 = 1e-9;
    /// Split budget; exhaustion leaves triangles untouched and the
    /// watertightness gate in build_print_mesh turns it into an error.
    const MAX_SPLITS: usize = 1_000_000;

    let mut verts: Vec<[f64; 3]> = Vec::new();
    let mut seen: HashSet<(u64, u64, u64)> = HashSet::new();
    let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for triangle in &mesh.triangles {
        for vertex in triangle {
            let key = (
                vertex[0].to_bits(),
                vertex[1].to_bits(),
                vertex[2].to_bits(),
            );
            if !seen.insert(key) {
                continue;
            }
            let index = verts.len();
            verts.push(*vertex);
            let cell = (
                (vertex[0] / CELL_MM).floor() as i32,
                (vertex[1] / CELL_MM).floor() as i32,
            );
            grid.entry(cell).or_default().push(index);
        }
    }

    let mut stack: Vec<Triangle> = std::mem::take(&mut mesh.triangles);
    let mut out: Vec<Triangle> = Vec::with_capacity(stack.len());
    let mut splits = 0usize;
    while let Some(triangle) = stack.pop() {
        if splits >= MAX_SPLITS {
            out.push(triangle);
            continue;
        }
        let mut split = false;
        for (a, b, c) in [
            (triangle[0], triangle[1], triangle[2]),
            (triangle[1], triangle[2], triangle[0]),
            (triangle[2], triangle[0], triangle[1]),
        ] {
            if let Some(p) = find_interior_vertex(a, b, &verts, &grid, CELL_MM, EPS_MM) {
                stack.push([a, p, c]);
                stack.push([p, b, c]);
                splits += 1;
                split = true;
                break;
            }
        }
        if !split {
            out.push(triangle);
        }
    }
    mesh.triangles = out;
}

/// Fails unless every edge is shared by exactly two triangles with
/// bit-identical vertices — the same criterion slicers apply when they
/// report a mesh as not manifold. Runs as a final gate so no silent
/// degradation inside the builder (dropped degenerate triangles,
/// skipped walls, exhausted repair budget) can hand the user a broken
/// STL.
fn validate_watertight(mesh: &PrintMesh) -> Result<(), GeoError> {
    let mut edges: HashMap<(VertexKey, VertexKey), usize> = HashMap::new();
    for triangle in &mesh.triangles {
        for (a, b) in [
            (triangle[0], triangle[1]),
            (triangle[1], triangle[2]),
            (triangle[2], triangle[0]),
        ] {
            let (a, b) = (vertex_key(a), vertex_key(b));
            let key = if a <= b { (a, b) } else { (b, a) };
            *edges.entry(key).or_insert(0) += 1;
        }
    }
    let open = edges.values().filter(|count| **count != 2).count();
    if open > 0 {
        return Err(GeoError::ExportFailed(format!(
            "print mesh is not watertight: {open} edges are not shared by exactly two triangles"
        )));
    }
    Ok(())
}

/// Builds the watertight print mesh of the retained top sheet polygons
/// extruded to `thickness_mm`.
pub fn build_print_mesh(
    geometry: &CutoutGeometry,
    thickness_mm: f64,
) -> Result<PrintMesh, GeoError> {
    if !thickness_mm.is_finite() || thickness_mm <= 0.0 {
        return Err(GeoError::ExportFailed(format!(
            "print thickness {thickness_mm} mm is not positive and finite"
        )));
    }
    let mut top = PrintMesh::default();
    let mut bottom = PrintMesh::default();
    for polygon in &geometry.retained_polygons {
        extrude_caps(
            &mut top,
            &mut bottom,
            polygon,
            geometry.height_mm,
            thickness_mm,
        )?;
    }
    if top.triangles.is_empty() {
        return Err(GeoError::ExportFailed(
            "print mesh has no retained polygons".to_string(),
        ));
    }
    // Repair the caps first, then derive the walls from the repaired
    // boundary: caps and walls share exact edges by construction.
    repair_t_junctions(&mut top);
    repair_t_junctions(&mut bottom);
    let mut mesh = PrintMesh::default();
    emit_walls(&mut mesh, &top, thickness_mm)?;
    mesh.triangles.extend_from_slice(&top.triangles);
    mesh.triangles.extend_from_slice(&bottom.triangles);
    validate_watertight(&mesh)?;
    Ok(mesh)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::cutout_geometry::{CutoutInput, LinearPath, build_cutout};

    fn ring(points: &[(f64, f64)]) -> Vec<MmPoint> {
        points.iter().map(|&(x, y)| MmPoint { x, y }).collect()
    }

    fn square(size: f64) -> Vec<MmPoint> {
        ring(&[
            (0.0, 0.0),
            (size, 0.0),
            (size, size),
            (0.0, size),
            (0.0, 0.0),
        ])
    }

    fn geometry(polygons: Vec<CutoutPolygon>, width_mm: f64, height_mm: f64) -> CutoutGeometry {
        CutoutGeometry {
            width_mm,
            height_mm,
            frame_width_mm: 6.0,
            top_cut_paths: Vec::new(),
            retained_polygons: polygons,
            backing_width_mm: width_mm - 2.0,
            backing_height_mm: height_mm - 2.0,
            backing_cut_paths: Vec::new(),
            plaque_cap_height_mm: None,
            warnings: Vec::new(),
            omitted_components: 0,
            bridge_count: 0,
        }
    }

    fn assert_watertight(mesh: &PrintMesh) {
        let mut edges: HashMap<(VertexKey, VertexKey), usize> = HashMap::new();
        for triangle in &mesh.triangles {
            for (a, b) in [
                (triangle[0], triangle[1]),
                (triangle[1], triangle[2]),
                (triangle[2], triangle[0]),
            ] {
                let (a, b) = (vertex_key(a), vertex_key(b));
                let key = if a <= b { (a, b) } else { (b, a) };
                *edges.entry(key).or_insert(0) += 1;
            }
        }
        let open: Vec<_> = edges.iter().filter(|(_, count)| **count != 2).collect();
        assert!(
            open.is_empty(),
            "mesh is not watertight, {open:?} edges are not shared by exactly two triangles"
        );
    }

    /// Every triangle edge must not have another vertex lying strictly
    /// inside it (T-junction): slicers report those as open edges even
    /// when every edge is shared by exactly two triangles.
    fn assert_no_t_junctions(mesh: &PrintMesh) {
        let mut seen = std::collections::HashSet::new();
        let vertices: Vec<[f64; 3]> = mesh
            .triangles
            .iter()
            .flatten()
            .copied()
            .filter(|vertex| seen.insert(vertex_key(*vertex)))
            .collect();
        for triangle in &mesh.triangles {
            for (a, b) in [
                (triangle[0], triangle[1]),
                (triangle[1], triangle[2]),
                (triangle[2], triangle[0]),
            ] {
                let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let len_sq = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
                if len_sq <= 1e-18 {
                    continue;
                }
                for vertex in &vertices {
                    if *vertex == a || *vertex == b {
                        continue;
                    }
                    let ap = [vertex[0] - a[0], vertex[1] - a[1], vertex[2] - a[2]];
                    let t = (ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / len_sq;
                    if t <= 1e-9 || t >= 1.0 - 1e-9 {
                        continue;
                    }
                    let closest = [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t];
                    let distance_sq = (vertex[0] - closest[0]).powi(2)
                        + (vertex[1] - closest[1]).powi(2)
                        + (vertex[2] - closest[2]).powi(2);
                    assert!(
                        distance_sq > 1e-12,
                        "T-junction: vertex {vertex:?} lies inside edge {a:?}..{b:?}"
                    );
                }
            }
        }
    }

    fn signed_volume(mesh: &PrintMesh) -> f64 {
        mesh.triangles
            .iter()
            .map(|triangle| {
                let [a, b, c] = triangle;
                (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]))
                    / 6.0
            })
            .sum()
    }

    fn axis_bounds(mesh: &PrintMesh, axis: usize) -> (f64, f64) {
        mesh.triangles.iter().flatten().fold(
            (f64::INFINITY, f64::NEG_INFINITY),
            |(minimum, maximum), vertex| (minimum.min(vertex[axis]), maximum.max(vertex[axis])),
        )
    }

    fn contains_vertex(mesh: &PrintMesh, expected: [f64; 3]) -> bool {
        mesh.triangles
            .iter()
            .flatten()
            .any(|vertex| *vertex == expected)
    }

    #[test]
    fn given_square_when_building_print_mesh_then_watertight_solid_with_exact_volume() {
        let geometry = geometry(
            vec![CutoutPolygon {
                outer: square(20.0),
                holes: Vec::new(),
            }],
            20.0,
            20.0,
        );

        let mesh = build_print_mesh(&geometry, 3.0).expect("print mesh");

        assert_watertight(&mesh);
        assert_no_t_junctions(&mesh);
        assert!((signed_volume(&mesh) - 20.0 * 20.0 * 3.0).abs() < 1e-6);
        assert_eq!(axis_bounds(&mesh, 0), (0.0, 20.0));
        assert_eq!(axis_bounds(&mesh, 1), (0.0, 20.0));
        assert_eq!(axis_bounds(&mesh, 2), (0.0, 3.0));
        // Two cap triangles per face plus two wall triangles per edge.
        assert_eq!(mesh.triangles.len(), 12);
    }

    #[test]
    fn given_square_with_hole_when_building_print_mesh_then_hole_is_a_void() {
        let geometry = geometry(
            vec![CutoutPolygon {
                outer: square(20.0),
                holes: vec![ring(&[
                    (5.0, 5.0),
                    (15.0, 5.0),
                    (15.0, 15.0),
                    (5.0, 15.0),
                    (5.0, 5.0),
                ])],
            }],
            20.0,
            20.0,
        );

        let mesh = build_print_mesh(&geometry, 3.0).expect("print mesh");

        assert_watertight(&mesh);
        assert_no_t_junctions(&mesh);
        assert!((signed_volume(&mesh) - (400.0 - 100.0) * 3.0).abs() < 1e-6);
    }

    #[test]
    fn given_canvas_geometry_when_building_print_mesh_then_north_edge_maps_to_max_y() {
        // Canvas y points down; the model must flip it so the printed
        // map reads like the 2D preview when viewed from above.
        let geometry = geometry(
            vec![CutoutPolygon {
                outer: ring(&[(0.0, 0.0), (40.0, 0.0), (0.0, 30.0), (0.0, 0.0)]),
                holes: Vec::new(),
            }],
            40.0,
            30.0,
        );

        let mesh = build_print_mesh(&geometry, 2.0).expect("print mesh");

        assert_watertight(&mesh);
        assert_no_t_junctions(&mesh);
        // Canvas (40, 0) is on the northern edge and must land at the
        // maximum model y; canvas (0, 30) is the southern corner.
        assert!(contains_vertex(&mesh, [40.0, 30.0, 0.0]));
        assert!(contains_vertex(&mesh, [40.0, 30.0, 2.0]));
        assert!(contains_vertex(&mesh, [0.0, 0.0, 0.0]));
        assert_eq!(axis_bounds(&mesh, 1), (0.0, 30.0));
    }

    #[test]
    fn given_real_cutout_when_building_print_mesh_then_watertight_with_matching_volume() {
        let geometry = build_cutout(&CutoutInput::new(40.0, 30.0)).expect("cutout geometry");
        let retained_area: f64 = geometry
            .retained_polygons
            .iter()
            .map(|polygon| {
                let area = |ring: &Vec<MmPoint>| {
                    ring.iter()
                        .zip(ring.iter().cycle().skip(1))
                        .take(ring.len())
                        .map(|(a, b)| a.x * b.y - b.x * a.y)
                        .sum::<f64>()
                        / 2.0
                };
                area(&polygon.outer).abs()
                    - polygon
                        .holes
                        .iter()
                        .map(|hole| area(hole).abs())
                        .sum::<f64>()
            })
            .sum();

        let mesh = build_print_mesh(&geometry, 3.0).expect("print mesh");

        assert_watertight(&mesh);
        assert_no_t_junctions(&mesh);
        let expected_volume = retained_area * 3.0;
        assert!(
            (signed_volume(&mesh) - expected_volume).abs() < expected_volume * 0.001,
            "volume {} deviates from expected {expected_volume}",
            signed_volume(&mesh)
        );
        assert_eq!(axis_bounds(&mesh, 0), (0.0, 40.0));
        assert_eq!(axis_bounds(&mesh, 1), (0.0, 30.0));
        assert_eq!(axis_bounds(&mesh, 2), (0.0, 3.0));
    }

    #[test]
    fn given_open_and_closed_rings_when_building_print_mesh_then_results_are_identical() {
        let closed = geometry(
            vec![CutoutPolygon {
                outer: square(20.0),
                holes: Vec::new(),
            }],
            20.0,
            20.0,
        );
        let mut open = closed.clone();
        open.retained_polygons[0].outer.pop();

        let closed_mesh = build_print_mesh(&closed, 3.0).expect("closed ring");
        let open_mesh = build_print_mesh(&open, 3.0).expect("open ring");

        assert_eq!(closed_mesh, open_mesh);
    }

    #[test]
    fn given_collinear_way_points_when_building_print_mesh_then_no_t_junctions() {
        // A straight way with intermediate nodes: without the collinear
        // removal pass, earcut skips those points and the cap edges no
        // longer match the wall edges (T-junctions, open edges in the
        // slicer).
        let mut input = CutoutInput::new(40.0, 30.0);
        input.linear_paths.push(LinearPath {
            points: ring(&[
                (10.0, 15.0),
                (15.0, 15.0),
                (20.0, 15.0),
                (25.0, 15.0),
                (30.0, 15.0),
            ]),
            width_mm: 2.0,
        });
        let geometry = build_cutout(&input).expect("cutout geometry");

        let mesh = build_print_mesh(&geometry, 3.0).expect("print mesh");

        assert_watertight(&mesh);
        assert_no_t_junctions(&mesh);
    }

    #[test]
    fn given_t_junction_when_repairing_then_edges_pair_and_volume_is_preserved() {
        // Cap triangles with the direct edge (0,0)-(4,0), while the wall
        // along that edge uses the interior vertex M=(2,0): a T-junction.
        let m = [2.0, 0.0, 0.0];
        let mut mesh = PrintMesh {
            triangles: vec![
                // bottom and top caps with the direct edge
                [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0]],
                [[0.0, 0.0, 3.0], [4.0, 0.0, 3.0], [0.0, 4.0, 3.0]],
                // wall along y=0 using M
                [[0.0, 0.0, 0.0], m, [0.0, 0.0, 3.0]],
                [m, [2.0, 0.0, 3.0], [0.0, 0.0, 3.0]],
                [m, [4.0, 0.0, 0.0], [2.0, 0.0, 3.0]],
                [[4.0, 0.0, 0.0], [4.0, 0.0, 3.0], [2.0, 0.0, 3.0]],
                // walls along the other two edges
                [[0.0, 0.0, 0.0], [0.0, 4.0, 0.0], [0.0, 0.0, 3.0]],
                [[0.0, 4.0, 0.0], [0.0, 4.0, 3.0], [0.0, 0.0, 3.0]],
                [[4.0, 0.0, 0.0], [0.0, 4.0, 0.0], [4.0, 0.0, 3.0]],
                [[0.0, 4.0, 0.0], [0.0, 4.0, 3.0], [4.0, 0.0, 3.0]],
            ],
        };
        let volume_before = signed_volume(&mesh);

        // The final gate must catch the T-junction before the repair.
        assert!(validate_watertight(&mesh).is_err());

        repair_t_junctions(&mut mesh);

        assert_watertight(&mesh);
        assert_no_t_junctions(&mesh);
        assert!(validate_watertight(&mesh).is_ok());
        assert!((signed_volume(&mesh) - volume_before).abs() < 1e-9);
        assert!(mesh.triangles.len() > 10, "repair must split triangles");
    }

    #[test]
    fn given_open_mesh_when_validating_watertight_then_error() {
        // A single triangle has three edges used only once.
        let mesh = PrintMesh {
            triangles: vec![[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]],
        };

        let error = validate_watertight(&mesh).expect_err("open mesh must fail");

        assert!(error.to_string().contains("not watertight"));
    }

    #[test]
    fn given_zero_thickness_when_building_print_mesh_then_error() {
        let geometry = geometry(
            vec![CutoutPolygon {
                outer: square(20.0),
                holes: Vec::new(),
            }],
            20.0,
            20.0,
        );

        assert!(build_print_mesh(&geometry, 0.0).is_err());
        assert!(build_print_mesh(&geometry, -1.0).is_err());
    }

    #[test]
    fn given_degenerate_ring_when_building_print_mesh_then_error() {
        let mut geometry = geometry(
            vec![CutoutPolygon {
                outer: square(20.0),
                holes: Vec::new(),
            }],
            20.0,
            20.0,
        );
        geometry.retained_polygons[0].outer =
            ring(&[(0.0, 0.0), (1.0, 1.0), (2.0, 2.0), (0.0, 0.0)]);

        assert!(build_print_mesh(&geometry, 3.0).is_err());
    }

    #[test]
    fn given_no_retained_polygons_when_building_print_mesh_then_error() {
        let geometry = geometry(Vec::new(), 20.0, 20.0);

        assert!(build_print_mesh(&geometry, 3.0).is_err());
    }
}
