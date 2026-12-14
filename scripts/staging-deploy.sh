#!/usr/bin/env bash
# CI only: builds main in the pinned image and deploys it to staging.
#
# Needs: ICP_STAGING_DEPLOYER_PEM (GitHub secret in the staging environment).
# The key is written to a temporary file inside the throwaway container and is
# never printed. That identity controls staging canisters only.
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ ! -s .icp/data/mappings/staging.ids.json ]]; then
  echo "::notice::Staging canisters are not created yet (docs/hosting-runbook.md step 5). Skipping deploy."
  exit 0
fi
: "${ICP_STAGING_DEPLOYER_PEM:?missing secret ICP_STAGING_DEPLOYER_PEM (runbook step 3)}"

IMAGE="$(scripts/build-image.sh)"
mkdir -p .budget artifacts
summary="${GITHUB_STEP_SUMMARY:-/dev/null}"

# A Candid break the owner approved (#346): until the time in
# build/staging-candid-break-until (UTC, ISO 8601), staging deploys skip icp's
# interface check. Production never reads this file.
DEPLOY_FLAGS=""
allow_file=build/staging-candid-break-until
if [[ -s "$allow_file" ]]; then
  until_s=$(date -u -d "$(head -n 1 "$allow_file")" +%s)
  if (( $(date -u +%s) < until_s )); then
    DEPLOY_FLAGS="--yes"
    echo "::warning::Owner-approved Candid break: the interface check is skipped until $(head -n 1 "$allow_file") (#346)."
  fi
fi
export DEPLOY_FLAGS

git archive --format=tar HEAD | docker run --rm -i \
  -e ICP_STAGING_DEPLOYER_PEM \
  -e STAGING_MONTHLY_CYCLES_CAP \
  -e DEPLOY_FLAGS \
  -e BUDGET_STATE_DIR=/budget \
  -e GITHUB_STEP_SUMMARY=/summary.md \
  -v "$PWD/.budget:/budget" \
  -v "$PWD/artifacts:/out" \
  -v "$(realpath "$summary"):/summary.md" \
  "$IMAGE" bash -euo pipefail -c '
    mkdir -p /build/src && cd /build/src && tar -x
    export ICP_HOME="$(mktemp -d)"
    umask 077
    printf "%s\n" "$ICP_STAGING_DEPLOYER_PEM" > "$ICP_HOME/deployer.pem"
    unset ICP_STAGING_DEPLOYER_PEM
    icp identity import ci-deployer --from-pem "$ICP_HOME/deployer.pem" --storage plaintext >/dev/null
    rm -f "$ICP_HOME/deployer.pem"
    icp identity default ci-deployer
    echo "Deploying as $(icp identity principal)"

    scripts/staging-budget-guard.sh
    scripts/table-counts.sh staging > /tmp/tables-before
    icp deploy -e staging $DEPLOY_FLAGS
    scripts/smoke-test.sh staging --before /tmp/tables-before

    for ref in .icp/cache/artifacts/.refs/*; do
      cp ".icp/cache/artifacts/.modules/$(cat "$ref").wasm" "/out/$(basename "$ref").wasm"
    done
    (cd /out && sha256sum ./*.wasm | sed "s# \./# #" | sort -k2 > SHA256SUMS)
    chown -R '"$(id -u):$(id -g)"' /out /budget
  '
echo "Staging deployed from $(git rev-parse --short HEAD):"
cat artifacts/SHA256SUMS
