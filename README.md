<p align="center">
  <img src=".github/readme/banner.svg" alt="laser-city" width="600">
</p>

<p align="center">
  <a href="https://github.com/RouHim/laser-city/actions/workflows/ci.yml"><img src="https://github.com/RouHim/laser-city/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
</p>

<p align="center">
  Turn OpenStreetMap data into laser-cut city maps for your xTool laser: search a place, pick an excerpt, export a ready-to-import file.
</p>

<p align="center">
  <img src="assets/screenshot.png" alt="laser-city app with search results and the map preview of the Brandenburger Tor area" width="1400">
</p>

## How it works

laser-city fetches map data from OpenStreetMap for a place you search for. It projects the selected layers onto a millimeter canvas, turns linear ways into physical webs and closed buildings/parks into solid islands, and builds the cut complement with a live preview of exactly what gets exported.

Laser pair exports contain two independent documents: a top sheet (default 3 mm linden plywood, material ID 1) and a cut-only backing sheet (corrugated cardboard, material ID 1424, 1 mm smaller per side). The top-sheet thickness is one manual mm value; choosing a catalog material only supplies an overridable preset. Linear layers become webs, short gaps are bridged, and unreachable components are reported in the preview. An optional city name is cut into the lower frame and can be moved upward with a continuous plaque extension; GPS data and ODbL text are not included in the private export files.

## Features

- Search any place worldwide
- Rectangular map excerpt around the place center, 1000 to 5000 m wide; the excerpt height follows the selected output format
- Five toggleable layers: roads, water, buildings, parks, railways
- Adjustable 2–10 mm cut frame (3 mm default), with no hatch or frame engraving
- Physical webs with adjustable 0.8–2.0 mm width (1.2 mm default)
- Optional city name only, centered in the lower frame with an adjustable upward offset
- Live preview with bridge, omitted-component, city-name, material-mismatch and small-print warnings
- Pair export as .xcs, .xs (xTool Studio 1.7+) or SVG, with distinct top/backing filenames
- STL export of the top sheet for 3D printing (binary STL in mm, using the manual thickness; optional horizontal mirror with a distinct `*-top-mirrored.stl` filename; the picture frame's backing board provides the contrast)
- Top-material picker with the xTool M1 catalog, an overridable thickness preset and fixed corrugated-cardboard backing
- Output size 100 to 1000 mm in width and height, with common picture-frame presets (300×200, 400×300, 500×400, 700×500 mm)
- German UI, light and dark mode

## Run the application

### Prerequisites

- A Rust toolchain via [rustup](https://rustup.rs)
- The wasm32 target and the trunk build tool:

```sh
rustup target add wasm32-unknown-unknown
cargo install trunk --locked
```

### Start

```sh
(cd crates/frontend && trunk build --release)
cargo run --release -p laser-city-server
```

Then open http://127.0.0.1:8787 in your browser. All static files are embedded into the server binary, and the app runs fully locally. Search and map data come from the public Nominatim and Overpass services, so an internet connection is required.

### Run with Docker

```sh
docker compose up --build
```

Then open http://127.0.0.1:8787. The Containerfile builds a static musl binary
(mimalloc allocator) and packages it in a `scratch` image, so the running
container is only the server binary. Outbound TLS uses bundled root
certificates; no volumes or secrets are needed.

New releases also publish `linux/amd64` images to GHCR:

```sh
docker run --rm -p 8787:8787 ghcr.io/rouhim/laser-city:latest
```

Use a `vX.Y.Z` tag instead of `latest` to pin a specific release. The versioned
tag is pushed during release preparation; `latest` is updated only after the
GitHub release succeeds. For anonymous pulls, check that the GHCR package is
public after its first publish; new packages default to private.

## Configuration

The server reads its configuration from environment variables:

| Name | Description | Default value | Example |
| --- | --- | --- | --- |
| `LASER_CITY_BIND` | Address the server listens on | `127.0.0.1:8787` | `0.0.0.0:8787` |
| `LASER_CITY_NOMINATIM_URL` | Base URL of the Nominatim search service | `https://nominatim.openstreetmap.org` | `https://nominatim.example.org` |
| `LASER_CITY_OVERPASS_URL` | Comma-separated Overpass mirrors in priority order | `https://overpass.private.coffee/api/interpreter,https://overpass-api.de/api/interpreter` | `https://overpass.private.coffee/api/interpreter,https://z.overpass-api.de/api/interpreter` |
| `LASER_CITY_USER_AGENT` | User-Agent sent to the map services | `laser-city/0.1 (local laser map generator)` | `my-map-app/1.0` |

The app retries a transient failure up to twice per mirror with 1 s and 2 s backoff and then fails over to the next configured mirror. HTTP error statuses fail over immediately instead of hammering an overloaded service. Map responses are cached per layer and bounding box, so enabling another layer only fetches the missing data. The frontend debounces selection changes for 500 ms and aborts stale browser requests. The backend serializes upstream map fetches and rechecks the cache after waiting, preventing overlapping checkbox changes from creating parallel mirror requests. Public instances can rate-limit requests; the app also allows one geocoding request per second.

Regional mirrors must only be used for excerpts inside their coverage. For example, Dresel covers Europe and BBBike covers Berlin/Brandenburg; outside their coverage they can return HTTP 200 with an empty `elements` array, which must not be mistaken for a successful global fallback.

## Limitations

- The map excerpt is limited to 5 km per side, and geocoding is limited to one request per second. Both protect the public map services.
- .xcs is the legacy format. xTool Studio 1.7+ opens it but shows a legacy banner and saves as .xs. Use .xs for current Studio versions.
- The material catalog covers the xTool M1. Other machines show "Unknown Material" until their catalog is added.
- SVG files use Studio's vector/image import and do not carry the XCS/XS material and operation profiles; check Cut/Score assignments before processing. Web stability, kerf and city-name legibility still require a real material test.
- Small-text print warnings use an explicit 0.4 mm nozzle / approximately 0.8 mm stroke rule of thumb, not a measurement or guarantee for the selected font; make a test print.
- Public Overpass instances can be overloaded (HTTP 502 or 504) or occasionally return an error page with HTTP 200. The app detects these responses, retries transient failures and fails over. If every configured mirror fails, it shows an actionable error; add another instance to `LASER_CITY_OVERPASS_URL` as a further fallback.

## Resources

- Map data (c) OpenStreetMap contributors, ODbL: https://www.openstreetmap.org/copyright
- xTool Studio download: https://www.xtool.com/pages/software
- Third-party licenses: `THIRD_PARTY_NOTICES.md`
