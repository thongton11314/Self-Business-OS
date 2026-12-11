#!/usr/bin/env bash
# Regenerates each canister's committed .did file from its Rust code.
# Run after changing any #[query]/#[update] signature, then commit the .did files.
set -euo pipefail
cd "$(dirname "$0")/.."
UPDATE_CANDID=1 cargo test --workspace --lib candid_interface_matches_committed_file -- --quiet
git --no-pager diff --stat -- 'canisters/*/*.did' || true
