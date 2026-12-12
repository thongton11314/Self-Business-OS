#!/usr/bin/env bash
# Builds the pinned build image (build/Dockerfile) and prints its tag.
set -euo pipefail
cd "$(dirname "$0")/.."
IMAGE="business-os-build:$(cat build/Dockerfile rust-toolchain.toml scripts/install-wasi-sdk.sh | sha256sum | cut -c1-12)"
docker build -q -t "$IMAGE" -f build/Dockerfile . >/dev/null
echo "$IMAGE"
