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

laser-city fetches map data from OpenStreetMap for a place you search for. It projects the selected layers onto a millimeter canvas, clips every path to the cut frame and shows a live preview of exactly what gets exported. The export is an SVG or an xTool project file (.xcs or .xs) that xTool Studio opens directly, with the laser parameters and an optional material already bound.

An optional text block engraves the place name, the coordinates and the ODbL attribution as single-stroke paths at the bottom of the map.

## Features

- Search any place worldwide
- Square map excerpt around the place center, 1000 to 5000 m per side
- Five toggleable layers: roads, water, buildings, parks, railways
- Optional red cut frame
- Optional text block with place name, coordinates and ODbL attribution
- Live preview in millimeters
- Export as .xcs, .xs (xTool Studio 1.7+) or SVG
- Material picker with the xTool M1 catalog
- Output width 100 to 300 mm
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

## Configuration

The server reads its configuration from environment variables:

| Name | Description | Default value | Example |
| --- | --- | --- | --- |
| `LASER_CITY_BIND` | Address the server listens on | `127.0.0.1:8787` | `0.0.0.0:8787` |
| `LASER_CITY_NOMINATIM_URL` | Base URL of the Nominatim search service | `https://nominatim.openstreetmap.org` | `https://nominatim.example.org` |
| `LASER_CITY_OVERPASS_URL` | Overpass API endpoint for map data | `https://overpass-api.de/api/interpreter` | `https://z.overpass-api.de/api/interpreter` |
| `LASER_CITY_USER_AGENT` | User-Agent sent to the map services | `laser-city/0.1 (local laser map generator)` | `my-map-app/1.0` |

Set `LASER_CITY_OVERPASS_URL` to another Overpass instance when the default one is overloaded. Public instances rate-limit requests; the app caches responses and allows one geocoding request per second.

## Limitations

- The map excerpt is limited to 5 km per side, and geocoding is limited to one request per second. Both protect the public map services.
- .xcs is the legacy format. xTool Studio 1.7+ opens it but shows a legacy banner and saves as .xs. Use .xs for current Studio versions.
- The material catalog covers the xTool M1. Other machines show "Unknown Material" until their catalog is added.
- The text block is engraved over the map area at the bottom. There is no separate text plate.
- Public Overpass instances can be overloaded (HTTP 502 or 504). The app shows the error; retry or point `LASER_CITY_OVERPASS_URL` at another instance.

## Resources

- Map data (c) OpenStreetMap contributors, ODbL: https://www.openstreetmap.org/copyright
- xTool Studio download: https://www.xtool.com/pages/software
- Third-party licenses: `THIRD_PARTY_NOTICES.md`
