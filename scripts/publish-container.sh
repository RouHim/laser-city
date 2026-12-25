#!/bin/sh
# Builds and pushes the versioned release image given as $1.
# With "latest", pushes the local latest tag instead.
# Called by semantic-release prepareCmd and successCmd.
set -eu

image="ghcr.io/rouhim/laser-city"

if [ "${1:-}" = "latest" ]; then
  docker push "$image:latest"
  exit 0
fi

version="${1:?usage: publish-container.sh <version>|latest}"

# Link the GHCR package to its source repository.
docker build \
  --file Containerfile \
  --platform linux/amd64 \
  --label "org.opencontainers.image.source=https://github.com/RouHim/laser-city" \
  --tag "$image:v$version" \
  --tag "$image:latest" \
  .

docker push "$image:v$version"
