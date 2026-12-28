//! Binary STL writer for the print mesh.
//!
//! STL carries no units; slicers assume millimeters, which matches the
//! millimeter model space of [`crate::print_mesh`].

use crate::print_mesh::Triangle;

/// Writes the triangles as a binary STL file: 80-byte header, u32
/// little-endian triangle count, then 50 bytes per triangle (unit
/// normal, three vertices, zero attribute count).
pub fn write_binary_stl(triangles: &[Triangle]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(84 + 50 * triangles.len());
    let mut header = [0u8; 80];
    let title = b"laser-city STL export (mm)";
    header[..title.len()].copy_from_slice(title);
    bytes.extend_from_slice(&header);
    let count = u32::try_from(triangles.len()).unwrap_or(u32::MAX);
    bytes.extend_from_slice(&count.to_le_bytes());
    for triangle in triangles {
        for value in triangle_normal(triangle)
            .iter()
            .chain(triangle.iter().flatten())
        {
            bytes.extend_from_slice(&(*value as f32).to_le_bytes());
        }
        bytes.extend_from_slice(&0u16.to_le_bytes());
    }
    bytes
}

fn triangle_normal(triangle: &Triangle) -> [f64; 3] {
    let [a, b, c] = triangle;
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let cross = [
        ab[1] * ac[2] - ab[2] * ac[1],
        ab[2] * ac[0] - ab[0] * ac[2],
        ab[0] * ac[1] - ab[1] * ac[0],
    ];
    let length = (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
    // Degenerate triangle: emit a zero normal instead of dividing by ~0.
    if length <= 1e-12 {
        [0.0, 0.0, 0.0]
    } else {
        [cross[0] / length, cross[1] / length, cross[2] / length]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_f32(bytes: &[u8], offset: usize) -> f32 {
        f32::from_le_bytes(bytes[offset..offset + 4].try_into().expect("four bytes"))
    }

    #[test]
    fn given_no_triangles_when_writing_stl_then_empty_file_with_zero_count() {
        let bytes = write_binary_stl(&[]);

        assert_eq!(bytes.len(), 84);
        assert_eq!(&bytes[80..84], &0u32.to_le_bytes());
    }

    #[test]
    fn given_one_triangle_when_writing_stl_then_binary_layout_matches_spec() {
        let triangle: Triangle = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];

        let bytes = write_binary_stl(&[triangle]);

        assert_eq!(bytes.len(), 84 + 50);
        assert_eq!(&bytes[80..84], &1u32.to_le_bytes());
        // Unit normal of the counter-clockwise xy triangle is +z.
        assert_eq!(read_f32(&bytes, 84), 0.0);
        assert_eq!(read_f32(&bytes, 88), 0.0);
        assert_eq!(read_f32(&bytes, 92), 1.0);
        // First vertex follows the normal.
        assert_eq!(read_f32(&bytes, 96), 0.0);
        assert_eq!(read_f32(&bytes, 100), 0.0);
        assert_eq!(read_f32(&bytes, 104), 0.0);
        // Second vertex x coordinate.
        assert_eq!(read_f32(&bytes, 108), 1.0);
        // Attribute count is zero.
        assert_eq!(&bytes[132..134], &0u16.to_le_bytes());
    }

    #[test]
    fn given_slanted_triangle_when_writing_stl_then_normal_is_unit_length() {
        let triangle: Triangle = [[0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [0.0, 4.0, 1.0]];

        let bytes = write_binary_stl(&[triangle]);

        let nx = read_f32(&bytes, 84) as f64;
        let ny = read_f32(&bytes, 88) as f64;
        let nz = read_f32(&bytes, 92) as f64;
        let length = (nx * nx + ny * ny + nz * nz).sqrt();
        assert!((length - 1.0).abs() < 1e-6, "normal length {length}");
    }
}
