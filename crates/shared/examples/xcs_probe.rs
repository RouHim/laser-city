//! Generates probe export files (`probe.xcs` and `probe.svg`) from the
//! real Overpass test fixture, for verification in xTool Studio.
//!
//! Run: cargo run -p laser-city-shared --example xcs_probe -- <output-dir>

use laser_city_shared::bbox::LatLonBbox;
use laser_city_shared::geometry::project_path;
use laser_city_shared::layer::{Layer, LayerStyle};
use laser_city_shared::layer_paths::LayerPaths;
use laser_city_shared::mercator::ProjectedPoint;
use laser_city_shared::mm_canvas::MmCanvas;
use laser_city_shared::osm_model::OverpassResponse;
use laser_city_shared::svg_generator::{SvgOptions, generate_svg};
use laser_city_shared::xcs_writer::{UuidIdSource, XcsOptions, generate_xcs};
use std::error::Error;
use std::time::{SystemTime, UNIX_EPOCH};

const FIXTURE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/overpass_sample.json"
));

fn main() -> Result<(), Box<dyn Error>> {
    let output_dir = std::env::args().nth(1).unwrap_or_else(|| ".".to_string());
    std::fs::create_dir_all(&output_dir)?;

    // Fixture area: Berlin near Alexanderplatz, 100 mm output width.
    let bbox = LatLonBbox::new(52.5200, 13.4040, 52.5210, 13.4050)?;
    let extent = bbox.to_extent();
    let height_mm = 100.0 * extent.height_m() / extent.width_m();
    let canvas = MmCanvas::new(extent, 100.0, height_mm)?;

    let response = OverpassResponse::parse(FIXTURE)?;
    let paths: Vec<Vec<ProjectedPoint>> = response
        .ways()
        .filter_map(|way| way.geometry.as_ref().map(|geometry| project_path(geometry)))
        .collect();
    let layers = vec![LayerPaths {
        style: LayerStyle::defaults(Layer::Roads),
        paths,
    }];

    let created_ms = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as i64;

    // xTool M1 (10W diode): the LASER_PLANE mode is verified against a real
    // M1 .xcs file (community analysis, see project notes).
    let options = XcsOptions::new("M1", 10, created_ms);
    let xcs = generate_xcs(&canvas, &layers, &options, &mut UuidIdSource)?;
    let xcs_path = format!("{output_dir}/probe.xcs");
    std::fs::write(&xcs_path, xcs)?;

    let svg = generate_svg(&canvas, &layers, &SvgOptions::default());
    let svg_path = format!("{output_dir}/probe.svg");
    std::fs::write(&svg_path, svg)?;

    println!("written: {xcs_path}");
    println!("written: {svg_path}");
    Ok(())
}
