//! Geteilte Fachlogik von laser-city: OSM-Datenmodell, Geo-Mathe und
//! Export-Generierung (SVG, XCS).
//!
//! Diese Crate enthaelt keine I/O und keine Framework-Abhaengigkeiten und
//! kompiliert sowohl auf nativen Targets (Server) als auch auf wasm32
//! (Frontend). Die gesamte Fachlogik ist hier als reine Funktionen
//! testbar (TDD).

pub mod bbox;
pub mod clip;
pub mod error;
pub mod extent;
pub mod geocoding;
pub mod geometry;
pub mod hershey;
pub mod layer;
pub mod layer_paths;
pub mod material;
pub mod mercator;
pub mod mm_canvas;
pub mod osm_model;
pub mod overpass_query;
pub mod path_data;
pub mod svg_generator;
pub mod text_paths;
pub mod xcs_writer;
pub mod xs_writer;
