//! Shared domain logic of laser-city: OSM data model, geo math and
//! export generation (SVG, XCS).
//!
//! This crate contains no I/O and no framework dependencies and compiles
//! both on native targets (server) and on wasm32 (frontend). All domain
//! logic here is testable as pure functions (TDD).

pub mod bbox;
pub mod clip;
pub mod cutout_export;
pub mod cutout_geometry;
pub mod error;
pub mod extent;
pub mod geocoding;
pub mod geometry;
pub mod layer;
pub mod layer_paths;
pub mod material;
pub mod mercator;
pub mod mm_canvas;
pub mod osm_model;
pub mod outline_text;
pub mod overpass_query;
pub mod path_data;
pub mod plaque_font;
mod plaque_layout;
pub mod preview_mesh;
pub mod print_mesh;
pub mod road_class;
pub mod stl_writer;
pub mod svg_generator;
pub mod xcs_writer;
pub mod xs_writer;
