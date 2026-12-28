#!/bin/sh
# Verifies the STL print export with OrcaSlicer: generates the probe
# file from the real Overpass fixture and checks that OrcaSlicer
# imports it as a single manifold solid with the exact output
# dimensions (200 x 150 x 3 mm, see examples/stl_probe.rs).
#
# Requires OrcaSlicer on PATH (orca-slicer). A full G-code slice needs
# the printer profiles from the OrcaSlicer GUI; this script checks
# everything that can fail at import time (format, watertightness,
# orientation, dimensions).
#
# Run: scripts/verify-stl.sh
set -e
cd "$(dirname "$0")/.."

cargo run -p laser-city-shared --example stl_probe -- probe

info=$(orca-slicer --datadir /tmp/laser-city-orca --info probe/probe.stl)
echo "$info"

echo "$info" | grep -q "manifold = yes" || {
    echo "FAIL: STL is not manifold"
    exit 1
}
echo "$info" | grep -q "number_of_parts =  1" || {
    echo "FAIL: expected exactly one part"
    exit 1
}
echo "$info" | grep -q "size_x = 200.000000" || {
    echo "FAIL: unexpected output width"
    exit 1
}
echo "$info" | grep -q "size_y = 150.000000" || {
    echo "FAIL: unexpected output height"
    exit 1
}
echo "$info" | grep -q "size_z = 3.000000" || {
    echo "FAIL: unexpected thickness"
    exit 1
}
echo "STL verification passed"
