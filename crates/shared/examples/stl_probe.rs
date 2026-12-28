//! Generates a probe STL print file (`probe.stl`) from the real Overpass
//! test fixture, for verification in OrcaSlicer.
//!
//! Run: cargo run -p laser-city-shared --example stl_probe -- <output-dir>

use laser_city_shared::bbox::LatLonBbox;
use laser_city_shared::cutout_geometry::{CutoutInput, LinearPath, build_cutout};
use laser_city_shared::geometry::project_path;
use laser_city_shared::mm_canvas::MmCanvas;
use laser_city_shared::osm_model::OverpassResponse;
use laser_city_shared::print_mesh::build_print_mesh;
use laser_city_shared::road_class;
use laser_city_shared::stl_writer::write_binary_stl;
use std::error::Error;

const FIXTURE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/overpass_sample.json"
));

fn main() -> Result<(), Box<dyn Error>> {
    let output_dir = std::env::args().nth(1).unwrap_or_else(|| ".".to_string());
    std::fs::create_dir_all(&output_dir)?;

    // Fixture area: Berlin near Alexanderplatz. The 200 x 150 mm output
    // deliberately differs from the bbox aspect, exercising the
    // per-axis canvas scaling of the selectable output dimensions.
    let bbox = LatLonBbox::new(52.5200, 13.4040, 52.5210, 13.4050)?;
    let canvas = MmCanvas::new(bbox.to_extent(), 200.0, 150.0)?;

    let response = OverpassResponse::parse(FIXTURE)?;
    let mut input = CutoutInput::new(canvas.width_mm(), canvas.height_mm());
    input.city_name = Some("Berlin".to_string());
    for way in response.ways() {
        let Some(geometry) = way.geometry.as_ref() else {
            continue;
        };
        let mm_path: Vec<_> = project_path(geometry)
            .iter()
            .map(|point| canvas.project(*point))
            .collect();
        if mm_path.len() >= 2 {
            input.linear_paths.push(LinearPath {
                points: mm_path,
                width_mm: road_class::RESIDENTIAL_WEB_WIDTH_MM,
            });
        }
    }

    let geometry = build_cutout(&input)?;
    let mesh = build_print_mesh(&geometry, 3.0)?;
    let stl_path = format!("{output_dir}/probe.stl");
    std::fs::write(&stl_path, write_binary_stl(&mesh.triangles))?;

    println!("written: {stl_path} ({} triangles)", mesh.triangles.len());
    Ok(())
}
