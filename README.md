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

Each PR runs CI. Staging deploys `main` once per finished phase, from the Deploy staging button. Production goes out only when the owner deploys a published release from their own computer. See [docs/hosting-runbook.md](docs/hosting-runbook.md).

## Plan and track

Work is tracked on the [Self-Business-OS project board](https://github.com/users/thongton11314/projects/15). Open issues from the forms (Feature, Bug, Owner decision, Chore); they are labeled and added to the board automatically. Releases are milestones. Anything that needs the owner is labeled `needs-owner`, assigned to the owner, and waits in the board's Needs owner column. PRs say `Closes #<issue>` so the board moves the card on merge. Current state is in [docs/STATUS.md](docs/STATUS.md) and approved decisions in [docs/decisions/](docs/decisions/README.md). Claude sessions follow [CLAUDE.md](CLAUDE.md), and the `PR and issue metadata` workflow checks the required fields.
