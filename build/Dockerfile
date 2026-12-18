# Reproducible build image for Business OS canisters.
#
# CI, staging and the owner's production deploy all build inside this image so the
# Wasm module hash on ICP can be matched to a tagged release. Every input is pinned:
# base images by digest, npm tools by exact version, Rust by rust-toolchain.toml,
# crates by Cargo.lock and frontend packages by package-lock.json.
FROM node:22.24.0-bookworm-slim@sha256:bb1bfa8eeb0ecbb463fc52f1b689d147b73f53cc57ab6cf0d22eb27504e27070 AS node

FROM rust:1.100.0-slim-bookworm@sha256:bb875b0f8ce726053e259034848c471840e96bfe591fd52556178ae9a05e6126

COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules /usr/local/lib/node_modules
RUN ln -s /usr/local/lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \
 && ln -s /usr/local/lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx

RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl g++ git jq libdbus-1-3 libssl3 \
 && rm -rf /var/lib/apt/lists/*

ARG ICP_CLI_VERSION=1.10.0
ARG IC_WASM_VERSION=1.0.0
RUN npm install -g "@icp-sdk/icp-cli@${ICP_CLI_VERSION}" "@icp-sdk/ic-wasm@${IC_WASM_VERSION}"

# Fixed paths keep absolute paths embedded in the Wasm identical on every machine.
ENV CARGO_HOME=/usr/local/cargo \
    DO_NOT_TRACK=1 \
    SOURCE_DATE_EPOCH=0 \
    CARGO_INCREMENTAL=0
WORKDIR /build

# Install the pinned toolchain from rust-toolchain.toml into the image.
COPY rust-toolchain.toml /build/rust-toolchain.toml
RUN rustup show active-toolchain || rustup toolchain install

# SQLite for the organization canister: pinned WASI SDK (checksum-verified) and wasi2ic.
COPY scripts/install-wasi-sdk.sh /tmp/install-wasi-sdk.sh
RUN /tmp/install-wasi-sdk.sh /opt/wasi-sdk && rm /tmp/install-wasi-sdk.sh
ARG WASI2IC_VERSION=0.2.16
RUN cargo install wasi2ic --version "${WASI2IC_VERSION}" --locked \
 && rm -rf "$CARGO_HOME/registry" "$CARGO_HOME/git"
ENV WASI_SDK_PATH=/opt/wasi-sdk
