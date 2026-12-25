#!/bin/sh
# Builds and pushes the versioned release image given as $1.
# Called by semantic-release prepareCmd before the Git release commit.
# The local latest tag is pushed by successCmd after the release succeeds.
set -eu

version="${1:?usage: publish-container.sh <version>}"
image="ghcr.io/rouhim/laser-city"

docker build \
  --file Containerfile \
  --platform linux/amd64 \
  --label "org.opencontainers.image.source=https://github.com/RouHim/laser-city" \
  --tag "$image:v$version" \
  --tag "$image:latest" \
  .

docker push "$image:v$version"
