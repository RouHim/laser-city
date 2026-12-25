//! Material catalog and material binding for the XCS export.
//!
//! The catalog is embedded at compile time from `m1_materials.json`
//! (reduced from the xTool Studio catalog verified in
//! `docs/material-xcs-report.md`). Parsing happens on every call, like
//! the embedded font in [`crate::outline_text`]: no global state,
//! wasm-safe.
//!
//! Format facts (verified against xTool Studio 36.2.0): `material: 0` is
//! the "Unknown Material" sentinel. A real material needs the numeric id
//! in `LASER_PLANE.material`, the thickness in `LASER_PLANE.thickness`
//! and a `customProjectData.materialNameMap` entry.

use crate::error::GeoError;
use serde::Deserialize;

/// One selectable material of the embedded M1 catalog.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct XcsMaterial {
    /// Numeric xTool material id (e.g. 1 for 3 mm basswood plywood).
    pub id: u32,
    /// English name; goes into `materialNameMap.name.en`.
    pub name_en: String,
    /// German name; goes into `materialNameMap.name.de`.
    pub name_de: String,
    /// Thickness in millimeters; goes into `LASER_PLANE.thickness`.
    pub thickness_mm: f64,
    /// Diameter in millimeters for round material; `None` for flat sheets.
    pub diameter_mm: Option<f64>,
}

const M1_MATERIALS_JSON: &str = include_str!("m1_materials.json");

/// Parses the embedded M1 material catalog.
///
/// The catalog is small (a few dozen entries), so parsing on every call
/// is cheap and keeps the module free of global state — the same pattern
/// as the embedded font in [`crate::outline_text`].
pub fn m1_material_catalog() -> Result<Vec<XcsMaterial>, GeoError> {
    serde_json::from_str(M1_MATERIALS_JSON).map_err(|error| {
        GeoError::ExportFailed(format!("embedded material catalog is invalid: {error}"))
    })
}

/// Finds a catalog material by its numeric id.
pub fn find_material(id: u32) -> Option<XcsMaterial> {
    m1_material_catalog()
        .ok()?
        .into_iter()
        .find(|material| material.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn given_embedded_catalog_when_parsing_then_it_contains_basswood_id_1() {
        let catalog = m1_material_catalog().expect("embedded catalog parses");

        let basswood = catalog
            .iter()
            .find(|material| material.id == 1)
            .expect("catalog contains id 1");
        assert_eq!(basswood.name_en, "1/8\"(3mm) Basswood Plywood");
        assert_eq!(basswood.name_de, "3mm Lindensperrholz");
        assert_eq!(basswood.thickness_mm, 3.0);
        assert_eq!(basswood.diameter_mm, None);
    }

    #[test]
    fn given_embedded_catalog_when_parsing_then_every_entry_has_names_and_thickness() {
        let catalog = m1_material_catalog().expect("embedded catalog parses");

        assert!(!catalog.is_empty(), "catalog must not be empty");
        for material in &catalog {
            assert!(
                !material.name_en.is_empty(),
                "id {} needs a name_en",
                material.id
            );
            assert!(
                !material.name_de.is_empty(),
                "id {} needs a name_de",
                material.id
            );
            assert!(
                material.thickness_mm >= 0.0,
                "id {} has negative thickness",
                material.id
            );
        }
    }

    #[test]
    fn given_embedded_catalog_when_parsing_then_ids_are_unique() {
        let catalog = m1_material_catalog().expect("embedded catalog parses");

        let mut ids: Vec<u32> = catalog.iter().map(|material| material.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), catalog.len(), "material ids must be unique");
    }

    #[test]
    fn given_existing_id_when_finding_material_then_it_returns_the_material() {
        let material = find_material(1).expect("id 1 exists in the catalog");

        assert_eq!(material.name_de, "3mm Lindensperrholz");
        assert_eq!(material.thickness_mm, 3.0);
    }

    #[test]
    fn given_unknown_id_when_finding_material_then_it_returns_none() {
        assert_eq!(find_material(999_999), None);
    }

    #[test]
    fn given_round_material_id_when_finding_material_then_diameter_is_set() {
        let dog_tag = find_material(174).expect("id 174 exists in the catalog");

        assert_eq!(dog_tag.diameter_mm, Some(38.0));
        assert_eq!(dog_tag.thickness_mm, 1.5);
    }
}
