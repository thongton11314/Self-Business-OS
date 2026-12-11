# Business OS

A back-office app for running a small multi-location business: books, payroll, expenses, time and documents. It runs on the Internet Computer (ICP) confidential subnet.

> Status: hosting and CI/CD scaffold. Product features have not been built yet.

## Layout

| Path | What |
|---|---|
| `canisters/directory` | Directory canister (Rust): users and organizations → Organization canisters |
| `canisters/organization` | Organization canister (Rust), one per organization, with SQLite on stable memory |
| `canisters/files` | Files canister (Rust): receipts and documents |
| `frontend/` | Web app (React, Vite, Tailwind), served by the certified static-site canister |
| `icp.yaml` | Canisters and the `staging` and `production` environments |
| `build/Dockerfile` | Pinned image for reproducible builds |
| `scripts/` | Build, deploy, rollback, budget guard and setup scripts |
| `docs/hosting-runbook.md` | Setup, release, rollback, keys and costs; start here |

## Develop

Requirements: the Rust toolchain (pinned by `rust-toolchain.toml`), Node.js 22+, and `npm i -g @icp-sdk/icp-cli@1.10.0 @icp-sdk/ic-wasm@1.0.0`.

```bash
cargo test --workspace                  # canister unit tests + Candid interface check
(cd frontend && npm ci && npm test)     # web app tests
icp network start -d && icp deploy      # full local deploy
scripts/smoke-test.sh local
scripts/update-candid.sh                # after changing a canister's public methods
```

## Ship

Each PR runs CI. A merge to `main` deploys to staging automatically. Production goes out only after the owner approves a release and deploys it from their own computer. See [docs/hosting-runbook.md](docs/hosting-runbook.md).
