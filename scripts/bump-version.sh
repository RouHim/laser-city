#!/bin/sh
# Sets the workspace crate versions to the release version given as $1.
# Called by semantic-release (@semantic-release/exec prepareCmd).
set -eu

version="${1:?usage: bump-version.sh <version>}"

for manifest in crates/shared/Cargo.toml crates/server/Cargo.toml crates/frontend/Cargo.toml; do
  sed -i "s/^version = \".*\"/version = \"$version\"/" "$manifest"
done

# Refresh Cargo.lock entries for the renamed versions without building.
cargo metadata --format-version 1 >/dev/null
