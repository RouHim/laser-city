//! Triangle meshes for the interactive physical cutout preview.

use earcut::Earcut;

use crate::cutout_geometry::CutoutGeometry;
use crate::mm_canvas::MmPoint;

const MAX_MESH_VERTICES: usize = 1_000_000;
const MAX_MESH_INDICES: usize = 3_000_000;
const AREA_EPSILON: f64 = 1e-9;
const MAX_TRIANGULATION_DEVIATION: f64 = 1e-9;
const MAX_MESH_AREA_DEVIATION: f64 = 1e-4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewSheet {
    Top,
    Backing,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PreviewMeshError {
    InvalidThickness { sheet: PreviewSheet, value: f64 },
    InvalidGeometry(String),
    TriangulationFailed(PreviewSheet),
    BudgetExceeded(&'static str),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PreviewMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PreviewMeshes {
    pub top: PreviewMesh,
    pub backing: PreviewMesh,
}

#[derive(Clone, Copy)]
struct Extrusion {
    sheet: PreviewSheet,
    base_y_mm: f64,
    thickness_mm: f64,
    center_x_mm: f64,
    center_z_mm: f64,
}

fn validate_thickness(sheet: PreviewSheet, value: f64) -> Result<f64, PreviewMeshError> {
    if !value.is_finite() || value <= 0.0 {
        return Err(PreviewMeshError::InvalidThickness { sheet, value });
    }
    Ok(value)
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

fn normalized_ring(
    points: &[MmPoint],
    sheet: PreviewSheet,
    positive_area: bool,
) -> Result<Vec<[f64; 2]>, PreviewMeshError> {
    let mut ring = Vec::with_capacity(points.len());
    for point in points {
        if !point.x.is_finite() || !point.y.is_finite() {
            return Err(PreviewMeshError::InvalidGeometry(format!(
                "{sheet:?} ring contains a non-finite point"
            )));
        }
        let candidate = [point.x, point.y];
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
        return Err(PreviewMeshError::InvalidGeometry(format!(
            "{sheet:?} ring has fewer than three distinct points"
        )));
    }
    let area = signed_area(&ring);
    if !area.is_finite() || area.abs() <= AREA_EPSILON {
        return Err(PreviewMeshError::InvalidGeometry(format!(
            "{sheet:?} ring has no measurable area"
        )));
    }
    if (area > 0.0) != positive_area {
        ring.reverse();
    }
    Ok(ring)
}

fn push_vertex(
    mesh: &mut PreviewMesh,
    position: [f64; 3],
    normal: [f64; 3],
) -> Result<u32, PreviewMeshError> {
    if mesh.positions.len() >= MAX_MESH_VERTICES {
        return Err(PreviewMeshError::BudgetExceeded(
            "3D preview vertex budget exceeded",
        ));
    }
    let position = position.map(|value| value as f32);
    let normal = normal.map(|value| value as f32);
    if position
        .iter()
        .chain(normal.iter())
        .any(|value| !value.is_finite())
    {
        return Err(PreviewMeshError::InvalidGeometry(
            "mesh vertex is outside the finite f32 range".to_string(),
        ));
    }
    let index = u32::try_from(mesh.positions.len())
        .map_err(|_| PreviewMeshError::BudgetExceeded("3D preview index exceeds the u32 range"))?;
    mesh.positions.push(position);
    mesh.normals.push(normal);
    Ok(index)
}

fn cross_dot(mesh: &PreviewMesh, a: u32, b: u32, c: u32, normal: [f64; 3]) -> f64 {
    let a = mesh.positions[a as usize].map(f64::from);
    let b = mesh.positions[b as usize].map(f64::from);
    let c = mesh.positions[c as usize].map(f64::from);
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let cross = [
        ab[1] * ac[2] - ab[2] * ac[1],
        ab[2] * ac[0] - ab[0] * ac[2],
        ab[0] * ac[1] - ab[1] * ac[0],
    ];
    cross[0] * normal[0] + cross[1] * normal[1] + cross[2] * normal[2]
}

fn push_triangle(
    mesh: &mut PreviewMesh,
    a: u32,
    b: u32,
    c: u32,
    normal: [f64; 3],
) -> Result<(), PreviewMeshError> {
    if mesh.indices.len() + 3 > MAX_MESH_INDICES {
        return Err(PreviewMeshError::BudgetExceeded(
            "3D preview index budget exceeded",
        ));
    }
    let direction = cross_dot(mesh, a, b, c, normal);
    if direction.abs() <= AREA_EPSILON {
        return Ok(());
    }
    let (b, c) = if direction < 0.0 { (c, b) } else { (b, c) };
    mesh.indices.extend_from_slice(&[a, b, c]);
    Ok(())
}

fn validate_cap_area(
    mesh: &PreviewMesh,
    indices: &[u32],
    expected_area: f64,
    sheet: PreviewSheet,
) -> Result<(), PreviewMeshError> {
    if !expected_area.is_finite() || expected_area <= AREA_EPSILON {
        return Err(PreviewMeshError::InvalidGeometry(format!(
            "{sheet:?} polygon has no measurable material area"
        )));
    }
    let actual_area = indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|triangle| {
            triangle
                .iter()
                .all(|&index| mesh.normals[index as usize] == [0.0, 1.0, 0.0])
        })
        .map(|triangle| {
            cross_dot(mesh, triangle[0], triangle[1], triangle[2], [0.0, 1.0, 0.0]).abs() / 2.0
        })
        .sum::<f64>();
    let deviation = (actual_area - expected_area).abs() / expected_area;
    if !deviation.is_finite() || deviation > MAX_MESH_AREA_DEVIATION {
        return Err(PreviewMeshError::TriangulationFailed(sheet));
    }
    Ok(())
}

fn extrude_rings(
    mesh: &mut PreviewMesh,
    outer: &[MmPoint],
    holes: &[Vec<MmPoint>],
    extrusion: Extrusion,
) -> Result<(), PreviewMeshError> {
    let outer = normalized_ring(outer, extrusion.sheet, true)?;
    let holes = holes
        .iter()
        .map(|hole| normalized_ring(hole, extrusion.sheet, false))
        .collect::<Result<Vec<_>, _>>()?;
    let rings = std::iter::once(outer).chain(holes).collect::<Vec<_>>();
    let expected_area = rings.iter().map(|ring| signed_area(ring)).sum::<f64>();
    let mut points = Vec::new();
    let mut hole_indices = Vec::new();
    for (index, ring) in rings.iter().enumerate() {
        if index > 0 {
            hole_indices.push(points.len());
        }
        points.extend(ring.iter().copied());
    }
    if points.len() > MAX_MESH_VERTICES / 6 {
        return Err(PreviewMeshError::BudgetExceeded(
            "3D preview ring point budget exceeded",
        ));
    }

    let mut triangles = Vec::new();
    let mut earcut = Earcut::<f64>::new();
    earcut.earcut_slice(&points, &hole_indices, &mut triangles);
    let deviation = earcut.last_deviation();
    if triangles.is_empty() || !deviation.is_finite() || deviation > MAX_TRIANGULATION_DEVIATION {
        return Err(PreviewMeshError::TriangulationFailed(extrusion.sheet));
    }

    let mut bottom = Vec::with_capacity(points.len());
    let mut top = Vec::with_capacity(points.len());
    for point in &points {
        bottom.push(push_vertex(
            mesh,
            [
                point[0] - extrusion.center_x_mm,
                extrusion.base_y_mm,
                point[1] - extrusion.center_z_mm,
            ],
            [0.0, -1.0, 0.0],
        )?);
    }
    for point in &points {
        top.push(push_vertex(
            mesh,
            [
                point[0] - extrusion.center_x_mm,
                extrusion.base_y_mm + extrusion.thickness_mm,
                point[1] - extrusion.center_z_mm,
            ],
            [0.0, 1.0, 0.0],
        )?);
    }
    let cap_indices_start = mesh.indices.len();
    for triangle in triangles.as_chunks::<3>().0 {
        if triangle.iter().any(|&index| index >= points.len()) {
            return Err(PreviewMeshError::TriangulationFailed(extrusion.sheet));
        }
        push_triangle(
            mesh,
            bottom[triangle[0]],
            bottom[triangle[1]],
            bottom[triangle[2]],
            [0.0, -1.0, 0.0],
        )?;
        push_triangle(
            mesh,
            top[triangle[0]],
            top[triangle[1]],
            top[triangle[2]],
            [0.0, 1.0, 0.0],
        )?;
    }
    validate_cap_area(
        mesh,
        &mesh.indices[cap_indices_start..],
        expected_area,
        extrusion.sheet,
    )?;

    for ring in &rings {
        let area = signed_area(ring);
        for index in 0..ring.len() {
            let a = ring[index];
            let b = ring[(index + 1) % ring.len()];
            let dx = b[0] - a[0];
            let dz = b[1] - a[1];
            let length = dx.hypot(dz);
            if length <= AREA_EPSILON {
                continue;
            }
            let normal = if area > 0.0 {
                [dz / length, 0.0, -dx / length]
            } else {
                [-dz / length, 0.0, dx / length]
            };
            let bottom_a = push_vertex(
                mesh,
                [
                    a[0] - extrusion.center_x_mm,
                    extrusion.base_y_mm,
                    a[1] - extrusion.center_z_mm,
                ],
                normal,
            )?;
            let bottom_b = push_vertex(
                mesh,
                [
                    b[0] - extrusion.center_x_mm,
                    extrusion.base_y_mm,
                    b[1] - extrusion.center_z_mm,
                ],
                normal,
            )?;
            let top_a = push_vertex(
                mesh,
                [
                    a[0] - extrusion.center_x_mm,
                    extrusion.base_y_mm + extrusion.thickness_mm,
                    a[1] - extrusion.center_z_mm,
                ],
                normal,
            )?;
            let top_b = push_vertex(
                mesh,
                [
                    b[0] - extrusion.center_x_mm,
                    extrusion.base_y_mm + extrusion.thickness_mm,
                    b[1] - extrusion.center_z_mm,
                ],
                normal,
            )?;
            push_triangle(mesh, bottom_a, bottom_b, top_a, normal)?;
            push_triangle(mesh, bottom_b, top_b, top_a, normal)?;
        }
    }
    Ok(())
}

pub fn build_preview_meshes(
    geometry: &CutoutGeometry,
    top_thickness_mm: f64,
    backing_thickness_mm: f64,
) -> Result<PreviewMeshes, PreviewMeshError> {
    let top_thickness_mm = validate_thickness(PreviewSheet::Top, top_thickness_mm)?;
    let backing_thickness_mm = validate_thickness(PreviewSheet::Backing, backing_thickness_mm)?;
    let mut meshes = PreviewMeshes::default();
    for polygon in &geometry.retained_polygons {
        extrude_rings(
            &mut meshes.top,
            &polygon.outer,
            &polygon.holes,
            Extrusion {
                sheet: PreviewSheet::Top,
                base_y_mm: backing_thickness_mm,
                thickness_mm: top_thickness_mm,
                center_x_mm: geometry.width_mm / 2.0,
                center_z_mm: geometry.height_mm / 2.0,
            },
        )?;
    }
    for path in &geometry.backing_cut_paths {
        extrude_rings(
            &mut meshes.backing,
            path,
            &[],
            Extrusion {
                sheet: PreviewSheet::Backing,
                base_y_mm: 0.0,
                thickness_mm: backing_thickness_mm,
                center_x_mm: geometry.backing_width_mm / 2.0,
                center_z_mm: geometry.backing_height_mm / 2.0,
            },
        )?;
    }
    Ok(meshes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cutout_geometry::CutoutPolygon;
    use crate::mm_canvas::MmPoint;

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

    fn geometry(top: Vec<CutoutPolygon>) -> CutoutGeometry {
        CutoutGeometry {
            width_mm: 20.0,
            height_mm: 20.0,
            frame_width_mm: 6.0,
            top_cut_paths: Vec::new(),
            retained_polygons: top,
            backing_width_mm: 18.0,
            backing_height_mm: 18.0,
            backing_cut_paths: vec![ring(&[
                (0.0, 0.0),
                (18.0, 0.0),
                (18.0, 18.0),
                (0.0, 18.0),
                (0.0, 0.0),
            ])],
            plaque_cap_height_mm: None,
            warnings: Vec::new(),
            omitted_components: 0,
            bridge_count: 0,
        }
    }

    fn cross_y(mesh: &PreviewMesh, triangle: &[u32]) -> f64 {
        let a = mesh.positions[triangle[0] as usize];
        let b = mesh.positions[triangle[1] as usize];
        let c = mesh.positions[triangle[2] as usize];
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        (ab[2] * ac[0] - ab[0] * ac[2]) as f64
    }

    fn cap_area(mesh: &PreviewMesh, normal_y: f32) -> f64 {
        mesh.indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|triangle| {
                triangle
                    .iter()
                    .all(|&index| mesh.normals[index as usize] == [0.0, normal_y, 0.0])
            })
            .map(|triangle| cross_y(mesh, triangle).abs() / 2.0)
            .sum()
    }

    fn axis_bounds(mesh: &PreviewMesh, axis: usize) -> (f32, f32) {
        mesh.positions.iter().fold(
            (f32::INFINITY, f32::NEG_INFINITY),
            |(minimum, maximum), position| {
                (minimum.min(position[axis]), maximum.max(position[axis]))
            },
        )
    }

    #[test]
    fn given_square_with_hole_when_building_top_mesh_then_caps_preserve_material_area() {
        let geometry = geometry(vec![CutoutPolygon {
            outer: square(20.0),
            holes: vec![ring(&[
                (5.0, 5.0),
                (5.0, 15.0),
                (15.0, 15.0),
                (15.0, 5.0),
                (5.0, 5.0),
            ])],
        }]);

        let meshes = build_preview_meshes(&geometry, 3.0, 3.5).expect("preview meshes");

        assert!((cap_area(&meshes.top, 1.0) - 300.0).abs() < 0.001);
        assert!((cap_area(&meshes.top, -1.0) - 300.0).abs() < 0.001);
    }

    #[test]
    fn given_caps_when_reading_triangle_winding_then_top_faces_up_and_bottom_faces_down() {
        let geometry = geometry(vec![CutoutPolygon {
            outer: square(20.0),
            holes: Vec::new(),
        }]);
        let meshes = build_preview_meshes(&geometry, 3.0, 3.5).expect("preview meshes");

        for triangle in meshes.top.indices.as_chunks::<3>().0 {
            let normals = triangle
                .iter()
                .map(|&index| meshes.top.normals[index as usize])
                .collect::<Vec<_>>();
            if normals.iter().all(|normal| *normal == [0.0, 1.0, 0.0]) {
                assert!(cross_y(&meshes.top, triangle) > 0.0);
            }
            if normals.iter().all(|normal| *normal == [0.0, -1.0, 0.0]) {
                assert!(cross_y(&meshes.top, triangle) < 0.0);
            }
        }
    }

    #[test]
    fn given_two_sheets_when_building_meshes_then_thickness_and_centering_match_export() {
        let geometry = geometry(vec![CutoutPolygon {
            outer: square(20.0),
            holes: Vec::new(),
        }]);

        let meshes = build_preview_meshes(&geometry, 3.0, 3.5).expect("preview meshes");

        assert_eq!(axis_bounds(&meshes.backing, 1), (0.0, 3.5));
        assert_eq!(axis_bounds(&meshes.top, 1), (3.5, 6.5));
        assert_eq!(axis_bounds(&meshes.top, 0), (-10.0, 10.0));
        assert_eq!(axis_bounds(&meshes.top, 2), (-10.0, 10.0));
        assert_eq!(axis_bounds(&meshes.backing, 0), (-9.0, 9.0));
        assert_eq!(axis_bounds(&meshes.backing, 2), (-9.0, 9.0));
    }

    #[test]
    fn given_zero_top_thickness_when_building_meshes_then_error_names_the_top_sheet() {
        let geometry = geometry(vec![CutoutPolygon {
            outer: square(20.0),
            holes: Vec::new(),
        }]);

        let error = build_preview_meshes(&geometry, 0.0, 3.5).expect_err("invalid thickness");

        assert!(matches!(
            error,
            PreviewMeshError::InvalidThickness {
                sheet: PreviewSheet::Top,
                value: 0.0,
            }
        ));
    }

    #[test]
    fn given_open_and_closed_rings_when_building_meshes_then_results_are_identical() {
        let closed = geometry(vec![CutoutPolygon {
            outer: square(20.0),
            holes: Vec::new(),
        }]);
        let mut open = closed.clone();
        open.retained_polygons[0].outer.pop();

        let closed_meshes = build_preview_meshes(&closed, 3.0, 3.5).expect("closed ring");
        let open_meshes = build_preview_meshes(&open, 3.0, 3.5).expect("open ring");

        assert_eq!(closed_meshes, open_meshes);
    }

    #[test]
    fn given_meaningful_triangulation_deviation_when_building_mesh_then_it_is_rejected() {
        let geometry = geometry(vec![CutoutPolygon {
            outer: ring(&[
                (-8.07, 1.59),
                (3.97, -6.82),
                (6.36, -6.07),
                (5.03, -6.5),
                (-4.14, 7.06),
                (-8.07, 1.59),
            ]),
            holes: Vec::new(),
        }]);

        let error = build_preview_meshes(&geometry, 3.0, 3.5)
            .expect_err("meaningful triangulation deviation must not be rendered");

        assert!(matches!(
            error,
            PreviewMeshError::TriangulationFailed(PreviewSheet::Top)
        ));
    }

    #[test]
    fn given_cap_areas_when_validating_mesh_then_only_meaningful_mismatch_is_rejected() {
        let mesh = PreviewMesh {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
            normals: vec![[0.0, 1.0, 0.0]; 3],
            indices: vec![0, 1, 2],
        };

        assert!(
            validate_cap_area(&mesh, &mesh.indices, 0.5, PreviewSheet::Top).is_ok(),
            "the generated triangle has an area of 0.5"
        );
        assert!(matches!(
            validate_cap_area(&mesh, &mesh.indices, 2.0, PreviewSheet::Top),
            Err(PreviewMeshError::TriangulationFailed(PreviewSheet::Top))
        ));
    }

    #[test]
    fn given_degenerate_ring_when_building_meshes_then_invalid_geometry_is_returned() {
        let mut geometry = geometry(vec![CutoutPolygon {
            outer: square(20.0),
            holes: Vec::new(),
        }]);
        geometry.retained_polygons[0].outer =
            ring(&[(0.0, 0.0), (1.0, 1.0), (2.0, 2.0), (0.0, 0.0)]);

        let error = build_preview_meshes(&geometry, 3.0, 3.5).expect_err("degenerate ring");

        assert!(matches!(
            error,
            PreviewMeshError::InvalidGeometry(message) if message.contains("area")
        ));
    }

    #[test]
    fn given_real_cutout_when_building_meshes_then_frame_and_backing_areas_match() {
        let geometry = crate::cutout_geometry::build_cutout(
            &crate::cutout_geometry::CutoutInput::new(40.0, 30.0),
        )
        .expect("real cutout geometry");

        let meshes = build_preview_meshes(&geometry, 3.0, 3.5).expect("real preview meshes");

        assert!((cap_area(&meshes.top, 1.0) - 696.0).abs() < 0.001);
        assert!((cap_area(&meshes.backing, 1.0) - 1_064.0).abs() < 0.001);
        assert!(meshes.top.indices.iter().all(|&index| {
            (index as usize) < meshes.top.positions.len()
                && (index as usize) < meshes.top.normals.len()
        }));
        assert!(meshes.backing.indices.iter().all(|&index| {
            (index as usize) < meshes.backing.positions.len()
                && (index as usize) < meshes.backing.normals.len()
        }));
    }
}
