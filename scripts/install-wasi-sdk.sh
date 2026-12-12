#!/usr/bin/env bash
# Installs the pinned WASI SDK (clang and sysroot for wasm32-wasip1), which compiles
# SQLite from source into the organization canister. Used by CI and build/Dockerfile.
#
#   scripts/install-wasi-sdk.sh [DEST]    # default /opt/wasi-sdk
#
# The download is checked against the SHA-256 below and the script stops on a mismatch.
set -euo pipefail

WASI_SDK_VERSION=27
DEST="${1:-/opt/wasi-sdk}"

case "$(uname -m)" in
  x86_64|amd64)  arch=x86_64; sha=b7d4d944c88503e4f21d84af07ac293e3440b1b6210bfd7fe78e0afd92c23bc2 ;;
  aarch64|arm64) arch=arm64;  sha=4cf4c553c4640e63e780442146f87d83fdff5737f988c06a6e3b2f0228e37665 ;;
  *) echo "unsupported architecture $(uname -m)" >&2; exit 1 ;;
esac

if [[ -x "$DEST/bin/clang" ]] && grep -q "^${WASI_SDK_VERSION}\." "$DEST/VERSION" 2>/dev/null; then
  echo "WASI SDK $WASI_SDK_VERSION already in $DEST"; exit 0
fi

name="wasi-sdk-${WASI_SDK_VERSION}.0-${arch}-linux.tar.gz"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
curl -fsSL --retry 3 -o "$tmp/$name" \
  "https://github.com/WebAssembly/wasi-sdk/releases/download/wasi-sdk-${WASI_SDK_VERSION}/${name}"
echo "$sha  $tmp/$name" | sha256sum -c --quiet -
mkdir -p "$DEST"
tar -xzf "$tmp/$name" -C "$DEST" --strip-components=1
echo "Installed WASI SDK $WASI_SDK_VERSION in $DEST"
