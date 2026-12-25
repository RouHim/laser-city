#!/bin/sh
# Builds and pushes the release image given as $1.
# Called by semantic-release (@semantic-release/exec publishCmd).
set -eu

version="${1:?usage: publish-container.sh <version>}"
image="ghcr.io/rouhim/laser-city"
revision="$(git rev-parse HEAD)"

docker build \
  --file Containerfile \
  --platform linux/amd64 \
  --label "org.opencontainers.image.source=https://github.com/RouHim/laser-city" \
  --label "org.opencontainers.image.version=$version" \
  --label "org.opencontainers.image.revision=$revision" \
  --tag "$image:v$version" \
  --tag "$image:latest" \
  .

docker push "$image:v$version"
docker push "$image:latest"
