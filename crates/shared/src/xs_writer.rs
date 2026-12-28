//! .xs writer (xTool Studio >= 1.7): packages the generated XCS project
//! into the v2 ZIP workspace container.
//!
//! Format basis: community documentation (kerfview.com/xcs-file-format)
//! and the Python reference writer (unofficial-xcs-writer-py, xs.py:
//! `build_xs_archive`). Like the reference, the display objects are not
//! rebuilt here: [`generate_xcs`] produces the project (clipped `dPath`
//! geometry included) and this module packages it into the archive.
//! The container metadata must be verified against a real xTool
//! Studio >= 1.7 with a probe file.

use crate::error::GeoError;
use crate::layer_paths::LayerPaths;
use crate::mm_canvas::MmCanvas;
use crate::xcs_writer::{IdSource, XcsOptions, generate_xcs};
use serde_json::{Map, Value, json};

/// One file in the archive (name + content).
struct ZipEntry {
    name: String,
    data: Vec<u8>,
}

impl ZipEntry {
    fn text(name: &str, content: &str) -> Self {
        Self {
            name: name.to_string(),
            data: content.as_bytes().to_vec(),
        }
    }

    fn bytes(name: &str, data: Vec<u8>) -> Self {
        Self {
            name: name.to_string(),
            data,
        }
    }

    fn json(name: &str, value: &Value) -> Result<Self, GeoError> {
        let data =
            serde_json::to_vec(value).map_err(|error| GeoError::ExportFailed(error.to_string()))?;
        Ok(Self {
            name: name.to_string(),
            data,
        })
    }
}

/// Generates an .xs archive (ZIP bytes) for the given canvas and layers.
///
/// The display objects come from [`generate_xcs`] (clipped `dPath`
/// geometry included); this function packages that project into the v2
/// workspace container, like the Python reference's `build_xs_archive`.
/// Paths with fewer than two points are skipped. Returns
/// [`GeoError::NoLayersSelected`] when `layers` is empty.
pub fn generate_xs(
    canvas: &MmCanvas,
    layers: &[LayerPaths],
    options: &XcsOptions,
    ids: &mut dyn IdSource,
) -> Result<Vec<u8>, GeoError> {
    let project = generate_xcs(canvas, layers, options, ids)?;
    let document: Value = serde_json::from_str(&project).map_err(|error| {
        GeoError::ExportFailed(format!("generated project is not valid JSON: {error}"))
    })?;
    let entries = build_entries(&document, options, ids)?;
    write_zip(&entries)
}

/// Builds the archive entries in the order the reference writer uses.
fn build_entries(
    document: &Value,
    options: &XcsOptions,
    ids: &mut dyn IdSource,
) -> Result<Vec<ZipEntry>, GeoError> {
    let canvas_id = required_str(&document["canvasId"], "canvasId")?;
    let device_id = required_str(&document["device"]["id"], "device.id")?;
    let trace_id = required_str(&document["projectTraceID"], "projectTraceID")?;
    let canvas = &document["canvas"][0];
    let displays = canvas["displays"].as_array().ok_or_else(|| {
        GeoError::ExportFailed("generated project: canvas has no displays array".to_string())
    })?;
    let groups = processing_groups(document, canvas_id, ids)?;

    let mut entries = vec![
        ZipEntry::text(".format", "v2"),
        ZipEntry::json(
            "meta/persistence-meta.json",
            &json!({ "schemaVersion": "2.0.0", "protocol": "xcs-workspace-v2" }),
        )?,
        ZipEntry::json(
            "project.json",
            &project_json(document, options, canvas_id, device_id, trace_id),
        )?,
        ZipEntry::json("profiles.json", &profiles_json(&groups))?,
        ZipEntry::json(
            &format!("canvases/{canvas_id}.json"),
            &canvas_meta_json(canvas, canvas_id, displays.len()),
        )?,
        ZipEntry::json(
            &format!("canvases/{canvas_id}/displays-0.json"),
            &json!({ "canvasId": canvas_id, "chunkIndex": 0, "displays": displays }),
        )?,
        ZipEntry::json(
            &format!("devices/device-{device_id}.json"),
            &device_json(document, options, canvas_id, device_id, &groups)?,
        )?,
    ];
    entries.extend(cover_entries(document)?);
    Ok(entries)
}

/// Extracts a required string field from the generated project.
fn required_str<'a>(value: &'a Value, field: &str) -> Result<&'a str, GeoError> {
    value.as_str().ok_or_else(|| {
        GeoError::ExportFailed(format!("generated project: missing string field {field}"))
    })
}

/// `project.json`: the v2 workspace metadata. Fields that also exist in
/// the .xcs document (ua, version bounds) are copied from it.
fn project_json(
    document: &Value,
    options: &XcsOptions,
    canvas_id: &str,
    device_id: &str,
    trace_id: &str,
) -> Value {
    json!({
        "__v2__": true,
        "version": "2.0.0",
        "schemaMeta": { "schemaVersion": "2.1.0", "format": "directory" },
        "projectId": trace_id,
        "projectTraceID": trace_id,
        "projectName": "Untitled",
        "activeCanvasId": canvas_id,
        "activeDeviceId": device_id,
        "versionInfo": {
            "source": "web",
            "appVersion": "",
            "savedAt": options.created_ms,
            "ua": document["ua"].clone(),
            "minRequiredVersion": document["minRequiredVersion"].clone(),
            "appMinRequiredVersion": document["appMinRequiredVersion"].clone(),
            "webMinRequiredVersion": document["webMinRequiredVersion"].clone()
        },
        "created": options.created_ms,
        "modify": options.created_ms,
        "modules": { "canvases": [canvas_id], "devices": [device_id] },
        "cover": "resources/project-cover.png",
        "customProjectData": { "projectTraceID": trace_id }
    })
}

/// One processing profile plus the displays that share it. Displays
/// with identical settings (processing type and values) share one
/// profile and one device binding, as in real Studio exports.
struct ProfileGroup {
    profile_id: String,
    binding_id: String,
    processing_type: String,
    values: Value,
    display_ids: Vec<String>,
}

/// Derives the processing profiles from the .xcs processing entries:
/// the active operation block's customize parameters become the
/// profile `values`.
fn processing_groups(
    document: &Value,
    canvas_id: &str,
    ids: &mut dyn IdSource,
) -> Result<Vec<ProfileGroup>, GeoError> {
    let device_data = document["device"]["data"]["value"]
        .as_array()
        .ok_or_else(|| {
            GeoError::ExportFailed("generated project: device data is not a map".to_string())
        })?;
    let canvas_processing = device_data
        .iter()
        .find(|pair| pair[0].as_str() == Some(canvas_id))
        .map(|pair| &pair[1])
        .ok_or_else(|| {
            GeoError::ExportFailed(format!(
                "generated project: no processing data for canvas {canvas_id}"
            ))
        })?;
    let processing_entries = canvas_processing["displays"]["value"]
        .as_array()
        .ok_or_else(|| {
            GeoError::ExportFailed("generated project: no processing entries".to_string())
        })?;

    let mut groups: Vec<ProfileGroup> = Vec::new();
    for entry in processing_entries {
        let display_id = required_str(&entry[0], "display id")?.to_string();
        let processing = &entry[1];
        let processing_type = required_str(&processing["processingType"], "processingType")?;
        let values = processing["data"][processing_type]["parameter"]["customize"].clone();
        if values.is_null() {
            return Err(GeoError::ExportFailed(format!(
                "generated project: no customize values for {processing_type}"
            )));
        }
        match groups
            .iter_mut()
            .find(|group| group.processing_type == processing_type && group.values == values)
        {
            Some(group) => group.display_ids.push(display_id),
            None => groups.push(ProfileGroup {
                profile_id: format!("profile:{}", ids.next_id()),
                binding_id: format!("binding:{}", ids.next_id()),
                processing_type: processing_type.to_string(),
                values,
                display_ids: vec![display_id],
            }),
        }
    }
    Ok(groups)
}

/// `profiles.json`: one entry per distinct settings group.
fn profiles_json(groups: &[ProfileGroup]) -> Value {
    let mut profiles = Map::new();
    for group in groups {
        profiles.insert(
            group.profile_id.clone(),
            json!({
                "id": group.profile_id.clone(),
                "processingType": group.processing_type.clone(),
                "values": group.values.clone()
            }),
        );
    }
    json!({ "profiles": Value::Object(profiles) })
}

/// `canvases/<canvasId>.json`: per-canvas metadata with the chunk
/// layout. Layer and group data carry over from the .xcs canvas.
fn canvas_meta_json(canvas: &Value, canvas_id: &str, display_count: usize) -> Value {
    json!({
        "id": canvas_id,
        "title": canvas["title"].clone(),
        "hidden": false,
        "layerData": canvas["layerData"].clone(),
        "groupData": canvas["groupData"].clone(),
        "extendInfo": {
            "version": canvas["extendInfo"]["version"].clone(),
            "minCanvasVersion": canvas["extendInfo"]["minCanvasVersion"].clone(),
            "displayProcessConfigMap": {},
            "rulerPluginData": { "rulerGuide": [] },
            "type": "2d"
        },
        "chunkLayout": {
            "displayCount": display_count,
            "chunkCount": 1,
            "chunkIndexes": [0]
        }
    })
}

/// The LASER_PLANE mode data of one canvas in the generated .xcs
/// document. Single source of truth for the material binding fields:
/// [`generate_xcs`] has already computed material, thickness, diameter
/// and perimeter from `options.material` (see
/// `docs/material-xcs-report.md`).
fn laser_plane_data<'a>(document: &'a Value, canvas_id: &str) -> Result<&'a Value, GeoError> {
    let device_data = document["device"]["data"]["value"]
        .as_array()
        .ok_or_else(|| {
            GeoError::ExportFailed("generated project: device data is not a map".to_string())
        })?;
    let canvas_processing = device_data
        .iter()
        .find(|pair| pair[0].as_str() == Some(canvas_id))
        .map(|pair| &pair[1])
        .ok_or_else(|| {
            GeoError::ExportFailed(format!(
                "generated project: no processing data for canvas {canvas_id}"
            ))
        })?;
    // generate_xcs writes the mode data under the hardcoded key
    // "LASER_PLANE" next to the "mode" field.
    let plane = &canvas_processing["data"]["LASER_PLANE"];
    if plane.is_null() {
        return Err(GeoError::ExportFailed(format!(
            "generated project: no LASER_PLANE data for canvas {canvas_id}"
        )));
    }
    Ok(plane)
}

/// `devices/device-<deviceId>.json`: the device with its per-canvas
/// processing modes. Bindings tie display ids to the shared profiles.
fn device_json(
    document: &Value,
    options: &XcsOptions,
    canvas_id: &str,
    device_id: &str,
    groups: &[ProfileGroup],
) -> Result<Value, GeoError> {
    let mode = options.mode.clone();
    let plane = laser_plane_data(document, canvas_id)?;
    let profile_refs: Vec<String> = groups
        .iter()
        .map(|group| group.profile_id.clone())
        .collect();
    let bindings: Vec<Value> = groups
        .iter()
        .map(|group| {
            json!({
                "bindingId": group.binding_id.clone(),
                "canvasId": canvas_id,
                "mode": mode.clone(),
                "baseProfileId": group.profile_id.clone(),
                "displayIds": group.display_ids.clone()
            })
        })
        .collect();
    let mut device = json!({
        "id": device_id,
        // No machine-code registry exists yet; like the reference
        // writer's default, the device code equals the device id.
        "deviceCode": device_id,
        "extId": document["extId"].clone(),
        "extName": document["extName"].clone(),
        "power": [options.device_power],
        "processing": {
            (canvas_id.to_string()): {
                "id": canvas_id,
                "activeMode": mode.clone(),
                "modes": {
                    (mode.clone()): {
                        "ignoredDisplayIds": [],
                        "data": {
                            // Material binding propagates from the generated
                            // .xcs document; Studio reads material/thickness
                            // here (ground truth: docs/xs-device-ground-truth.json).
                            "material": plane["material"].clone(),
                            "thickness": plane["thickness"].clone(),
                            "perimeter": plane["perimeter"].clone(),
                            "diameter": plane["diameter"].clone(),
                            "isProcessByLayer": false,
                            "pathPlanning": "auto",
                            "fillPlanning": "separate",
                            "scanDirection": "topToBottom",
                            "enableOddEvenKerf": true,
                            "focalLen": null,
                            "focalLength": null
                        },
                        "profileRefs": profile_refs,
                        "patches": {},
                        "bindings": bindings
                    }
                }
            }
        }
    });
    // Studio writes the materialNameMap into the device-level
    // customProjectData (same ground truth). Without a material the
    // generated document carries an empty object and the key stays
    // absent — exactly the output from before the material binding.
    let custom_project_data = &document["device"]["customProjectData"];
    if custom_project_data
        .as_object()
        .is_some_and(|data| !data.is_empty())
    {
        device["customProjectData"] = custom_project_data.clone();
    }
    Ok(device)
}

/// The `resources/` entries for the cover image: the decoded PNG plus
/// its meta JSON. An absent or undecodable cover yields no entries,
/// like the reference writer.
fn cover_entries(document: &Value) -> Result<Vec<ZipEntry>, GeoError> {
    let Some(data_url) = document["cover"].as_str() else {
        return Ok(Vec::new());
    };
    let Some((mime_type, image)) = decode_data_url(data_url) else {
        return Ok(Vec::new());
    };
    let meta = json!({
        "ref": "resources/project-cover.png",
        "metadata": {
            "kind": "image",
            "source": { "type": "workspace", "value": "project-cover.png" },
            "mimeType": mime_type
        }
    });
    Ok(vec![
        ZipEntry::bytes("resources/project-cover.png", image),
        ZipEntry::json("resources/project-cover.png.meta.json", &meta)?,
    ])
}

/// Decodes a `data:<mime>;base64,<payload>` URL into its mime type and
/// bytes. Returns None for anything else.
fn decode_data_url(data_url: &str) -> Option<(String, Vec<u8>)> {
    let rest = data_url.strip_prefix("data:")?;
    let (mime_type, payload) = rest.split_once(";base64,")?;
    let bytes = base64_decode(payload)?;
    Some((mime_type.to_string(), bytes))
}

/// Decodes standard base64 (RFC 4648, with padding). Returns None on
/// invalid characters, a bad length or misplaced padding.
fn base64_decode(input: &str) -> Option<Vec<u8>> {
    fn sextet(byte: u8) -> Option<u32> {
        match byte {
            b'A'..=b'Z' => Some(u32::from(byte - b'A')),
            b'a'..=b'z' => Some(u32::from(byte - b'a') + 26),
            b'0'..=b'9' => Some(u32::from(byte - b'0') + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }

    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if !cleaned.len().is_multiple_of(4) {
        return None;
    }
    let chunk_count = cleaned.len() / 4;
    let mut decoded = Vec::with_capacity(chunk_count * 3);
    for (index, chunk) in cleaned.chunks(4).enumerate() {
        let padding = chunk.iter().filter(|&&byte| byte == b'=').count();
        if padding > 2 {
            return None;
        }
        // Padding only in the final chunk, only as trailing characters.
        let is_last = index + 1 == chunk_count;
        if padding > 0 && (!is_last || !chunk[4 - padding..].iter().all(|&byte| byte == b'=')) {
            return None;
        }
        let mut accumulator = 0u32;
        for &byte in chunk {
            let value = if byte == b'=' { 0 } else { sextet(byte)? };
            accumulator = (accumulator << 6) | value;
        }
        decoded.push((accumulator >> 16) as u8);
        if padding < 2 {
            decoded.push((accumulator >> 8) as u8);
        }
        if padding < 1 {
            decoded.push(accumulator as u8);
        }
    }
    Some(decoded)
}

/// Fixed DOS timestamp (1980-01-01 00:00:00, the ZIP epoch) so the
/// output is deterministic for a given input.
const DOS_TIME: u16 = 0;
const DOS_DATE: u16 = 0x0021;
/// General purpose bit flag: bit 11 marks the entry names as UTF-8.
const FLAG_UTF8: u16 = 0x0800;
/// Version needed to extract (2.0) and version made by (Unix, 2.0).
const VERSION_NEEDED: u16 = 20;
const VERSION_MADE_BY: u16 = (3 << 8) | 20;
/// External attributes: regular file with 0644 permissions.
const EXTERNAL_ATTRS: u32 = 0o100644_u32 << 16;

/// Writes the entries as a ZIP archive with the store method (no
/// compression): local file headers, central directory, EOCD. All
/// multi-byte fields are little-endian.
fn write_zip(entries: &[ZipEntry]) -> Result<Vec<u8>, GeoError> {
    let entry_count = u16::try_from(entries.len())
        .map_err(|_| GeoError::ExportFailed("too many entries for a ZIP archive".to_string()))?;
    let mut archive = Vec::new();
    let mut central = Vec::new();
    for entry in entries {
        let name = entry.name.as_bytes();
        let name_len = u16::try_from(name.len())
            .map_err(|_| GeoError::ExportFailed(format!("entry name too long: {}", entry.name)))?;
        let size = u32::try_from(entry.data.len())
            .map_err(|_| GeoError::ExportFailed(format!("entry too large: {}", entry.name)))?;
        let offset = u32::try_from(archive.len())
            .map_err(|_| GeoError::ExportFailed("archive exceeds 4 GiB".to_string()))?;
        let crc = crc32(&entry.data);

        // Local file header.
        archive.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        archive.extend_from_slice(&VERSION_NEEDED.to_le_bytes());
        archive.extend_from_slice(&FLAG_UTF8.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes()); // method: store
        archive.extend_from_slice(&DOS_TIME.to_le_bytes());
        archive.extend_from_slice(&DOS_DATE.to_le_bytes());
        archive.extend_from_slice(&crc.to_le_bytes());
        archive.extend_from_slice(&size.to_le_bytes()); // compressed size
        archive.extend_from_slice(&size.to_le_bytes()); // uncompressed size
        archive.extend_from_slice(&name_len.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes()); // extra field length
        archive.extend_from_slice(name);
        archive.extend_from_slice(&entry.data);

        // Central directory header.
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&VERSION_MADE_BY.to_le_bytes());
        central.extend_from_slice(&VERSION_NEEDED.to_le_bytes());
        central.extend_from_slice(&FLAG_UTF8.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // method: store
        central.extend_from_slice(&DOS_TIME.to_le_bytes());
        central.extend_from_slice(&DOS_DATE.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra field length
        central.extend_from_slice(&0u16.to_le_bytes()); // comment length
        central.extend_from_slice(&0u16.to_le_bytes()); // disk number
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attributes
        central.extend_from_slice(&EXTERNAL_ATTRS.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name);
    }

    let central_offset = u32::try_from(archive.len())
        .map_err(|_| GeoError::ExportFailed("archive exceeds 4 GiB".to_string()))?;
    let central_size = u32::try_from(central.len())
        .map_err(|_| GeoError::ExportFailed("central directory exceeds 4 GiB".to_string()))?;
    archive.extend_from_slice(&central);

    // End of central directory (no comment).
    archive.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    archive.extend_from_slice(&0u16.to_le_bytes()); // disk number
    archive.extend_from_slice(&0u16.to_le_bytes()); // disk with central directory
    archive.extend_from_slice(&entry_count.to_le_bytes());
    archive.extend_from_slice(&entry_count.to_le_bytes());
    archive.extend_from_slice(&central_size.to_le_bytes());
    archive.extend_from_slice(&central_offset.to_le_bytes());
    archive.extend_from_slice(&0u16.to_le_bytes()); // comment length
    Ok(archive)
}

/// CRC-32 lookup table (IEEE 802.3, reflected polynomial 0xEDB88320),
/// computed at compile time.
const CRC_TABLE: [u32; 256] = build_crc_table();

const fn build_crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut index = 0usize;
    while index < 256 {
        let mut crc = index as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
            bit += 1;
        }
        table[index] = crc;
        index += 1;
    }
    table
}

/// Computes the CRC-32 of `data` (init 0xFFFFFFFF, final XOR
/// 0xFFFFFFFF), as used by ZIP.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc = (crc >> 8) ^ CRC_TABLE[((crc ^ u32::from(byte)) & 0xFF) as usize];
    }
    crc ^ 0xFFFF_FFFF
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extent::MapExtent;
    use crate::layer::{Layer, LayerStyle};
    use crate::material::XcsMaterial;
    use crate::mercator::ProjectedPoint;

    struct SequentialIds {
        counter: usize,
    }

    impl SequentialIds {
        fn new() -> Self {
            Self { counter: 0 }
        }
    }

    impl IdSource for SequentialIds {
        fn next_id(&mut self) -> String {
            self.counter += 1;
            format!("test-id-{}", self.counter)
        }
    }

    fn sample_canvas() -> MmCanvas {
        let extent = MapExtent {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 1024.0,
            max_y: 512.0,
        };
        MmCanvas::new(extent, 128.0, 64.0).expect("valid canvas")
    }

    fn sample_options() -> XcsOptions {
        XcsOptions::new("P2S", 55, 1_798_100_259_339)
    }

    fn road_path() -> Vec<ProjectedPoint> {
        vec![
            ProjectedPoint { x: 512.0, y: 256.0 },
            ProjectedPoint {
                x: 1024.0,
                y: 512.0,
            },
        ]
    }

    fn one_road_path() -> Vec<LayerPaths> {
        vec![LayerPaths {
            style: LayerStyle::defaults(Layer::Roads),
            paths: vec![road_path()],
        }]
    }

    /// One parsed ZIP entry; [`parse_zip`] validates the container
    /// structure (signatures, store method, CRCs, sizes, offsets).
    struct ParsedEntry {
        name: String,
        data: Vec<u8>,
    }

    fn read_u16(bytes: &[u8], offset: usize) -> u16 {
        u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
    }

    fn read_u32(bytes: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes(bytes[offset..offset + 4].try_into().expect("four bytes"))
    }

    /// Minimal ZIP reader for the archives this module writes (no
    /// compression, no extra fields, no comment). Asserts the container
    /// invariants while parsing.
    fn parse_zip(bytes: &[u8]) -> Vec<ParsedEntry> {
        assert!(bytes.len() >= 22, "archive too small for an EOCD");
        let eocd = bytes.len() - 22;
        assert_eq!(read_u32(bytes, eocd), 0x0605_4b50, "EOCD signature");
        let entry_count = read_u16(bytes, eocd + 10) as usize;
        assert_eq!(read_u16(bytes, eocd + 8) as usize, entry_count);
        let central_size = read_u32(bytes, eocd + 12) as usize;
        let central_offset = read_u32(bytes, eocd + 16) as usize;
        assert_eq!(
            central_offset + central_size,
            eocd,
            "central directory must end where the EOCD starts"
        );

        let mut entries = Vec::new();
        let mut position = central_offset;
        for _ in 0..entry_count {
            assert_eq!(
                read_u32(bytes, position),
                0x0201_4b50,
                "central header signature"
            );
            let method = read_u16(bytes, position + 10);
            let crc = read_u32(bytes, position + 16);
            let compressed_size = read_u32(bytes, position + 20);
            let size = read_u32(bytes, position + 24);
            let name_len = read_u16(bytes, position + 28) as usize;
            let extra_len = read_u16(bytes, position + 30) as usize;
            let comment_len = read_u16(bytes, position + 32) as usize;
            let local_offset = read_u32(bytes, position + 42) as usize;
            let name = String::from_utf8(bytes[position + 46..position + 46 + name_len].to_vec())
                .expect("entry name is UTF-8");

            assert_eq!(method, 0, "entries are stored, not compressed");
            assert_eq!(compressed_size, size, "stored entries have equal sizes");

            assert_eq!(
                read_u32(bytes, local_offset),
                0x0403_4b50,
                "local header signature at the recorded offset"
            );
            assert_eq!(read_u16(bytes, local_offset + 8), method);
            assert_eq!(read_u32(bytes, local_offset + 14), crc);
            assert_eq!(read_u32(bytes, local_offset + 18), compressed_size);
            assert_eq!(read_u32(bytes, local_offset + 22), size);
            let local_name_len = read_u16(bytes, local_offset + 26) as usize;
            let local_extra_len = read_u16(bytes, local_offset + 28) as usize;
            assert_eq!(
                &bytes[local_offset + 30..local_offset + 30 + local_name_len],
                name.as_bytes(),
                "local and central names match"
            );

            let data_start = local_offset + 30 + local_name_len + local_extra_len;
            let data = bytes[data_start..data_start + size as usize].to_vec();
            assert_eq!(crc32(&data), crc, "CRC of the data matches the header");

            entries.push(ParsedEntry { name, data });
            position += 46 + name_len + extra_len + comment_len;
        }
        assert_eq!(
            position,
            central_offset + central_size,
            "central directory fully consumed"
        );
        entries
    }

    fn entry<'a>(entries: &'a [ParsedEntry], name: &str) -> &'a ParsedEntry {
        entries
            .iter()
            .find(|entry| entry.name == name)
            .unwrap_or_else(|| panic!("missing entry {name}"))
    }

    fn entry_json(entries: &[ParsedEntry], name: &str) -> Value {
        serde_json::from_slice(&entry(entries, name).data).expect("entry is valid JSON")
    }

    fn generate(layers: &[LayerPaths]) -> Vec<ParsedEntry> {
        generate_with(layers, &sample_options())
    }

    fn generate_with(layers: &[LayerPaths], options: &XcsOptions) -> Vec<ParsedEntry> {
        let bytes = generate_xs(&sample_canvas(), layers, options, &mut SequentialIds::new())
            .expect("generation succeeds");
        parse_zip(&bytes)
    }

    fn active_canvas_id(entries: &[ParsedEntry]) -> String {
        entry_json(entries, "project.json")["activeCanvasId"]
            .as_str()
            .expect("active canvas id")
            .to_string()
    }

    fn device_json(entries: &[ParsedEntry]) -> Value {
        let device_id = entry_json(entries, "project.json")["activeDeviceId"]
            .as_str()
            .expect("active device id")
            .to_string();
        entry_json(entries, &format!("devices/device-{device_id}.json"))
    }

    fn displays_chunk(entries: &[ParsedEntry]) -> Value {
        let canvas_id = active_canvas_id(entries);
        entry_json(entries, &format!("canvases/{canvas_id}/displays-0.json"))
    }

    #[test]
    fn given_check_vector_when_computing_crc32_then_ieee_result() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn given_rfc4648_vectors_when_decoding_base64_then_expected_bytes() {
        assert_eq!(base64_decode(""), Some(Vec::new()));
        assert_eq!(base64_decode("Zg=="), Some(b"f".to_vec()));
        assert_eq!(base64_decode("Zm8="), Some(b"fo".to_vec()));
        assert_eq!(base64_decode("Zm9v"), Some(b"foo".to_vec()));
        assert_eq!(base64_decode("Zm9vYg=="), Some(b"foob".to_vec()));
        assert_eq!(base64_decode("Zm9vYmE="), Some(b"fooba".to_vec()));
        assert_eq!(base64_decode("Zm9vYmFy"), Some(b"foobar".to_vec()));
    }

    #[test]
    fn given_invalid_base64_when_decoding_then_none() {
        assert_eq!(base64_decode("!!!"), None);
        assert_eq!(base64_decode("Zg="), None, "length not a multiple of 4");
        assert_eq!(base64_decode("Z==="), None, "too much padding");
        assert_eq!(base64_decode("=AAA"), None, "misplaced padding");
        assert_eq!(
            base64_decode("Zg==Zm9v"),
            None,
            "padding before the last chunk"
        );
    }

    #[test]
    fn given_two_entries_when_writing_zip_then_roundtrip_preserves_names_and_data() {
        let entries = vec![
            ZipEntry::text(".format", "v2"),
            ZipEntry::bytes("dir/file.bin", vec![0u8, 159, 146, 150]),
        ];

        let archive = write_zip(&entries).expect("zip writes");
        let parsed = parse_zip(&archive);

        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].name, ".format");
        assert_eq!(parsed[0].data, b"v2".to_vec());
        assert_eq!(parsed[1].name, "dir/file.bin");
        assert_eq!(parsed[1].data, vec![0u8, 159, 146, 150]);
    }

    #[test]
    fn given_one_road_path_when_generating_xs_then_archive_contains_required_entries() {
        let entries = generate(&one_road_path());
        let canvas_id = active_canvas_id(&entries);
        let device_id = entry_json(&entries, "project.json")["activeDeviceId"]
            .as_str()
            .expect("device id")
            .to_string();

        assert_eq!(entry(&entries, ".format").data, b"v2".to_vec());
        entry(&entries, "meta/persistence-meta.json");
        entry(&entries, "project.json");
        entry(&entries, "profiles.json");
        entry(&entries, &format!("canvases/{canvas_id}.json"));
        entry(&entries, &format!("canvases/{canvas_id}/displays-0.json"));
        entry(&entries, &format!("devices/device-{device_id}.json"));
        entry(&entries, "resources/project-cover.png");
        entry(&entries, "resources/project-cover.png.meta.json");
    }

    #[test]
    fn given_generated_xs_when_reading_project_json_then_v2_workspace_metadata() {
        let entries = generate(&one_road_path());
        let project = entry_json(&entries, "project.json");
        let canvas_id = active_canvas_id(&entries);

        assert_eq!(project["__v2__"].as_bool(), Some(true));
        assert_eq!(project["version"], "2.0.0");
        assert_eq!(project["schemaMeta"]["format"], "directory");
        assert_eq!(project["modules"]["canvases"], json!([canvas_id.as_str()]));
        assert_eq!(project["modules"]["devices"], json!(["P2S"]));
        assert_eq!(project["cover"], "resources/project-cover.png");
        assert_eq!(project["created"], json!(1_798_100_259_339_i64));
        assert_eq!(project["projectTraceID"], project["projectId"]);

        let persistence = entry_json(&entries, "meta/persistence-meta.json");
        assert_eq!(persistence["protocol"], "xcs-workspace-v2");

        let chunk = displays_chunk(&entries);
        assert_eq!(chunk["canvasId"], json!(canvas_id.as_str()));
        assert_eq!(chunk["chunkIndex"], 0);
    }

    #[test]
    fn given_one_road_path_when_generating_xs_then_displays_chunk_carries_clipped_dpath() {
        let entries = generate(&one_road_path());
        let chunk = displays_chunk(&entries);
        let displays = chunk["displays"].as_array().expect("displays array");

        // Road path plus cut frame (show_frame defaults to true).
        assert_eq!(displays.len(), 2);
        assert_eq!(displays[0]["type"], "PATH");
        // Same clipped, bounding-box-local geometry as the .xcs export.
        assert_eq!(displays[0]["dPath"], "M 0 32 L 64 0");
        assert_eq!(displays[0]["graphicX"], 64.0);
        assert_eq!(displays[0]["graphicY"], 0.0);
    }

    #[test]
    fn given_path_crossing_canvas_when_generating_xs_then_dpath_is_clipped_to_canvas() {
        let mut options = sample_options();
        options.show_frame = false;
        let layers = vec![LayerPaths {
            style: LayerStyle::defaults(Layer::Roads),
            paths: vec![vec![
                ProjectedPoint {
                    x: -100.0,
                    y: 256.0,
                },
                ProjectedPoint {
                    x: 1124.0,
                    y: 256.0,
                },
            ]],
        }];

        let entries = generate_with(&layers, &options);
        let chunk = displays_chunk(&entries);
        let display = &chunk["displays"][0];

        assert_eq!(display["dPath"], "M 0 0 L 128 0");
        assert_eq!(display["graphicX"], 0.0);
        assert_eq!(display["graphicY"], 32.0);
    }

    #[test]
    fn given_path_fully_outside_canvas_when_generating_xs_then_display_is_skipped() {
        let mut options = sample_options();
        options.show_frame = false;
        let layers = vec![LayerPaths {
            style: LayerStyle::defaults(Layer::Roads),
            paths: vec![
                vec![
                    ProjectedPoint {
                        x: -100.0,
                        y: -100.0,
                    },
                    ProjectedPoint { x: -50.0, y: -50.0 },
                ],
                road_path(),
            ],
        }];

        let entries = generate_with(&layers, &options);
        let chunk = displays_chunk(&entries);
        let displays = chunk["displays"].as_array().expect("displays array");
        assert_eq!(displays.len(), 1, "only the inside path remains");

        let device = device_json(&entries);
        let canvas_id = active_canvas_id(&entries);
        let bindings = device["processing"][canvas_id.as_str()]["modes"]["LASER_PLANE"]["bindings"]
            .as_array()
            .expect("bindings");
        assert_eq!(
            bindings[0]["displayIds"].as_array().expect("ids").len(),
            1,
            "the binding references exactly the remaining display"
        );
    }

    #[test]
    fn given_canvas_when_generating_xs_then_canvas_meta_declares_chunk_layout() {
        let entries = generate(&one_road_path());
        let canvas_id = active_canvas_id(&entries);
        let meta = entry_json(&entries, &format!("canvases/{canvas_id}.json"));
        let chunk = displays_chunk(&entries);
        let display_count = chunk["displays"].as_array().expect("displays").len();

        assert_eq!(meta["id"], json!(canvas_id.as_str()));
        assert_eq!(meta["hidden"].as_bool(), Some(false));
        assert_eq!(meta["chunkLayout"]["displayCount"], json!(display_count));
        assert_eq!(meta["chunkLayout"]["chunkCount"], 1);
        assert_eq!(meta["chunkLayout"]["chunkIndexes"], json!([0]));
        assert_eq!(
            meta["layerData"]["#1a1a1a"]["visible"].as_bool(),
            Some(true)
        );
        assert_eq!(meta["extendInfo"]["type"], "2d");
    }

    #[test]
    fn given_two_paths_with_same_settings_and_frame_when_generating_xs_then_profiles_are_shared() {
        let layers = vec![LayerPaths {
            style: LayerStyle::defaults(Layer::Roads),
            paths: vec![
                road_path(),
                vec![
                    ProjectedPoint { x: 0.0, y: 0.0 },
                    ProjectedPoint { x: 512.0, y: 256.0 },
                ],
            ],
        }];

        let entries = generate(&layers);
        let canvas_id = active_canvas_id(&entries);
        let chunk = displays_chunk(&entries);
        let displays = chunk["displays"].as_array().expect("displays");
        assert_eq!(displays.len(), 3, "two road paths plus frame");

        // Identical settings share one profile: engraving for both road
        // paths, cutting for the frame.
        let profiles_doc = entry_json(&entries, "profiles.json");
        let profiles = profiles_doc["profiles"].as_object().expect("profiles map");
        assert_eq!(profiles.len(), 2);
        for (key, profile) in profiles {
            assert_eq!(profile["id"], json!(key));
        }
        let engrave = profiles
            .values()
            .find(|profile| profile["processingType"] == "VECTOR_ENGRAVING")
            .expect("engraving profile");
        assert_eq!(engrave["values"]["power"], 30);
        assert_eq!(engrave["values"]["speed"], 100.0);
        let cut = profiles
            .values()
            .find(|profile| profile["processingType"] == "VECTOR_CUTTING")
            .expect("cutting profile");
        assert_eq!(cut["values"]["power"], 80);
        assert_eq!(cut["values"]["speed"], 10.0);

        let device = device_json(&entries);
        let mode = &device["processing"][canvas_id.as_str()]["modes"]["LASER_PLANE"];
        let profile_refs = mode["profileRefs"].as_array().expect("profile refs");
        assert_eq!(profile_refs.len(), 2);
        let bindings = mode["bindings"].as_array().expect("bindings");
        assert_eq!(bindings.len(), 2);
        // The first binding groups both road displays, the second the frame.
        assert_eq!(
            bindings[0]["displayIds"],
            json!([displays[0]["id"].clone(), displays[1]["id"].clone()])
        );
        assert_eq!(
            bindings[1]["displayIds"],
            json!([displays[2]["id"].clone()])
        );
        for binding in bindings {
            assert_eq!(binding["canvasId"], json!(canvas_id.as_str()));
            assert_eq!(binding["mode"], "LASER_PLANE");
            assert!(
                binding["bindingId"]
                    .as_str()
                    .is_some_and(|id| !id.is_empty())
            );
            let profile_id = binding["baseProfileId"].as_str().expect("profile id");
            assert!(profiles.contains_key(profile_id));
            assert!(profile_refs.contains(&json!(profile_id)));
        }
    }

    #[test]
    fn given_two_layers_with_identical_operations_when_generating_xs_then_one_shared_profile() {
        let mut options = sample_options();
        options.show_frame = false;
        let layers = vec![
            LayerPaths {
                style: LayerStyle::defaults(Layer::Roads),
                paths: vec![road_path()],
            },
            LayerPaths {
                style: LayerStyle::defaults(Layer::Water),
                paths: vec![road_path()],
            },
        ];

        let entries = generate_with(&layers, &options);

        let profiles_doc = entry_json(&entries, "profiles.json");
        assert_eq!(
            profiles_doc["profiles"]
                .as_object()
                .expect("profiles")
                .len(),
            1,
            "same processing type and values share one profile"
        );
        let device = device_json(&entries);
        let canvas_id = active_canvas_id(&entries);
        let bindings = device["processing"][canvas_id.as_str()]["modes"]["LASER_PLANE"]["bindings"]
            .as_array()
            .expect("bindings");
        assert_eq!(bindings.len(), 1);
        assert_eq!(
            bindings[0]["displayIds"].as_array().expect("ids").len(),
            2,
            "one binding covers the displays of both layers"
        );
    }

    #[test]
    fn given_cover_when_generating_xs_then_resources_hold_png_and_meta() {
        let entries = generate(&one_road_path());

        let png = &entry(&entries, "resources/project-cover.png").data;
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));

        let meta = entry_json(&entries, "resources/project-cover.png.meta.json");
        assert_eq!(meta["ref"], "resources/project-cover.png");
        assert_eq!(meta["metadata"]["kind"], "image");
        assert_eq!(meta["metadata"]["mimeType"], "image/png");
        assert_eq!(meta["metadata"]["source"]["value"], "project-cover.png");
    }

    #[test]
    fn given_no_layers_when_generating_xs_then_returns_error() {
        let result = generate_xs(
            &sample_canvas(),
            &[],
            &sample_options(),
            &mut SequentialIds::new(),
        );

        assert_eq!(result, Err(GeoError::NoLayersSelected));
    }

    fn basswood_material() -> XcsMaterial {
        XcsMaterial {
            id: 1,
            name_en: "1/8\"(3mm) Basswood Plywood".to_string(),
            name_de: "3mm Lindensperrholz".to_string(),
            thickness_mm: 3.0,
            diameter_mm: None,
            cut_power: None,
            cut_speed_mm_s: None,
        }
    }

    fn mode_data<'a>(device: &'a Value, canvas_id: &str) -> &'a Value {
        &device["processing"][canvas_id]["modes"]["LASER_PLANE"]["data"]
    }

    #[test]
    fn given_material_when_generating_xs_then_device_mode_carries_material_and_thickness() {
        let mut options = sample_options();
        options.material = Some(basswood_material());

        let entries = generate_with(&one_road_path(), &options);
        let canvas_id = active_canvas_id(&entries);
        let device = device_json(&entries);
        let data = mode_data(&device, &canvas_id);

        assert_eq!(data["material"], json!(1));
        assert_eq!(data["thickness"], json!(3.0));
        assert_eq!(data["diameter"], Value::Null);
        assert_eq!(data["perimeter"], Value::Null);
    }

    #[test]
    fn given_material_when_generating_xs_then_device_custom_project_data_has_name_map() {
        let mut options = sample_options();
        options.material = Some(basswood_material());

        let entries = generate_with(&one_road_path(), &options);
        let canvas_id = active_canvas_id(&entries);
        let device = device_json(&entries);

        // Ground truth (docs/xs-device-ground-truth.json):
        // Studio writes the materialNameMap into the device-level
        // customProjectData, not into project.json.
        let entry = &device["customProjectData"]["materialNameMap"][canvas_id.as_str()];
        assert_eq!(entry["id"], json!(1));
        assert_eq!(entry["name"]["en"], json!("1/8\"(3mm) Basswood Plywood"));
        assert_eq!(entry["name"]["de"], json!("3mm Lindensperrholz"));
        assert_eq!(entry["thickness"], json!(3.0));

        // project.json keeps only the projectTraceID.
        let project = entry_json(&entries, "project.json");
        assert!(project["customProjectData"]["materialNameMap"].is_null());
    }

    #[test]
    fn given_no_material_when_generating_xs_then_device_keeps_sentinel_without_name_map() {
        let entries = generate(&one_road_path());
        let canvas_id = active_canvas_id(&entries);
        let device = device_json(&entries);
        let data = mode_data(&device, &canvas_id);

        assert_eq!(data["material"], json!(0));
        assert_eq!(data["thickness"], Value::Null);
        assert_eq!(data["diameter"], Value::Null);
        assert_eq!(data["perimeter"], Value::Null);
        // Previous behavior: no customProjectData key on the device file.
        assert!(device["customProjectData"].is_null());
    }

    #[test]
    fn given_round_material_when_generating_xs_then_diameter_and_perimeter_propagate() {
        let mut options = sample_options();
        options.material = Some(XcsMaterial {
            id: 174,
            name_en: "1.8mm Round Stainless Steel Dog Tag".to_string(),
            name_de: "1,8 mm Runde Edelstahl Erkennungsmarke".to_string(),
            thickness_mm: 1.5,
            diameter_mm: Some(38.0),
            cut_power: None,
            cut_speed_mm_s: None,
        });

        let entries = generate_with(&one_road_path(), &options);
        let canvas_id = active_canvas_id(&entries);
        let device = device_json(&entries);
        let data = mode_data(&device, &canvas_id);

        assert_eq!(data["material"], json!(174));
        assert_eq!(data["thickness"], json!(1.5));
        assert_eq!(data["diameter"], json!(38.0));
        assert_eq!(data["perimeter"], json!(119.4));
    }
}
