//! Geteilte Fachlogik von laser-city: OSM-Datenmodell, Geo-Mathe und
//! Export-Generierung (SVG, XCS).
//!
//! Diese Crate enthaelt keine I/O und keine Framework-Abhaengigkeiten und
//! kompiliert sowohl auf nativen Targets (Server) als auch auf wasm32
//! (Frontend). Die gesamte Fachlogik ist hier als reine Funktionen
//! testbar (TDD).
