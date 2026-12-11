#!/usr/bin/env bash
# Builds every canister inside the pinned Docker image and writes their Wasm
# modules plus a SHA-256 manifest to ./artifacts.
#
#   scripts/reproducible-build.sh            # build
#   scripts/reproducible-build.sh --verify artifacts-from-release/SHA256SUMS
#
# The same commit always produces the same hashes, so anyone can check that the
# code running on ICP is the code in a tagged release.
set -euo pipefail
cd "$(dirname "$0")/.."

IMAGE="$(scripts/build-image.sh)"

rm -rf artifacts && mkdir -p artifacts
# Copy the tracked tree into the container so local untracked files cannot leak into the build.
git archive --format=tar HEAD | docker run --rm -i \
  -v "$PWD/artifacts:/out" \
  "$IMAGE" bash -euo pipefail -c '
    mkdir -p /build/src && cd /build/src && tar -x
    icp build
    for ref in .icp/cache/artifacts/.refs/*; do
      name=$(basename "$ref")
      cp ".icp/cache/artifacts/.modules/$(cat "$ref").wasm" "/out/${name}.wasm"
    done
    cd /out && sha256sum ./*.wasm | sed "s# \./# #" | sort -k2 > SHA256SUMS
    chown -R '"$(id -u):$(id -g)"' /out
  '

echo "Built from commit $(git rev-parse HEAD):"
cat artifacts/SHA256SUMS

if [[ "${1:-}" == "--verify" ]]; then
  expected="${2:?path to SHA256SUMS to compare against}"
  if diff -u "$expected" artifacts/SHA256SUMS; then
    echo "OK: local build matches $expected"
  else
    echo "MISMATCH: local build differs from $expected" >&2
    exit 1
  fi
fi
