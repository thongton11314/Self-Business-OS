#!/usr/bin/env bash
# Builds the organization canister, which embeds SQLite (ic-rusqlite), for ICP:
# compile for wasm32-wasip1 with the WASI SDK's clang, then wasi2ic replaces the
# WASI imports with the ic-wasi-polyfill so ICP can run it.
#
#   scripts/build-organization.sh [OUTPUT.wasm]
#
# ORGANIZATION_FEATURES=bench builds the benchmark variant (CI only; set
# CARGO_TARGET_DIR too so it doesn't replace the normal build).
# ORGANIZATION_FEATURES=staging-tools builds the staging-only variant (decision
# 0087), and only with BOS_STAGING_TOOLS=1, which only the manual "Staging: make
# owner now" workflow sets. Releases and normal deploys never set either.
#
# Needs: scripts/install-wasi-sdk.sh (WASI_SDK_PATH, default /opt/wasi-sdk) and
# `cargo install wasi2ic --version 0.2.16 --locked`. Without OUTPUT the module is
# left at target/wasm32-wasip1/release/organization_ic.wasm (used by the PocketIC tests).
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ ",${ORGANIZATION_FEATURES:-}," == *",staging-tools,"* && "${BOS_STAGING_TOOLS:-}" != "1" ]]; then
  echo "The staging-tools variant is for scripts/staging-make-owner.sh and scripts/staging-create-assistant.sh only (decision 0087 and decision 0093)." >&2
  exit 1
fi

WASI_SDK_PATH="${WASI_SDK_PATH:-/opt/wasi-sdk}"
[[ -x "$WASI_SDK_PATH/bin/clang" ]] || { echo "WASI SDK not found in $WASI_SDK_PATH: run scripts/install-wasi-sdk.sh" >&2; exit 1; }
command -v wasi2ic >/dev/null || { echo "wasi2ic not found: cargo install wasi2ic --version 0.2.16 --locked" >&2; exit 1; }

export WASI_SDK_PATH
export CC_wasm32_wasip1="$WASI_SDK_PATH/bin/clang"
export AR_wasm32_wasip1="$WASI_SDK_PATH/bin/llvm-ar"
export CFLAGS_wasm32_wasip1="--sysroot=$WASI_SDK_PATH/share/wasi-sysroot"

features=()
[[ -n "${ORGANIZATION_FEATURES:-}" ]] && features=(--features "$ORGANIZATION_FEATURES")
cargo build -p organization --target wasm32-wasip1 --release --locked "${features[@]}"

target_dir="$(cargo metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
out_dir="$target_dir/wasm32-wasip1/release"
wasi2ic "$out_dir/organization.wasm" "$out_dir/organization_ic.wasm"

if [[ -n "${1:-}" ]]; then
  cp "$out_dir/organization_ic.wasm" "$1"
fi
