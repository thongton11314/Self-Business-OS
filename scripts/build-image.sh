#!/usr/bin/env bash
# Builds the pinned build image (build/Dockerfile) and prints its tag.
#
#   scripts/build-image.sh             # build (Docker layer cache only) and print the tag
#   scripts/build-image.sh --tag-only  # print the tag without building
#
# REUSE_BUILD_IMAGE=1 skips the build when an image with this tag is already
# loaded. CI sets it after restoring the image from its cache (#139); the tag is
# a hash of every input, so a loaded image with the same tag has the same inputs.
set -euo pipefail
cd "$(dirname "$0")/.."
IMAGE="business-os-build:$(cat build/Dockerfile rust-toolchain.toml scripts/install-wasi-sdk.sh | sha256sum | cut -c1-12)"
if [[ "${1:-}" == "--tag-only" ]]; then
  echo "$IMAGE"
  exit 0
fi
if [[ "${REUSE_BUILD_IMAGE:-}" == "1" ]] && docker image inspect "$IMAGE" >/dev/null 2>&1; then
  echo "$IMAGE"
  exit 0
fi
docker build -q -t "$IMAGE" -f build/Dockerfile . >/dev/null
echo "$IMAGE"
