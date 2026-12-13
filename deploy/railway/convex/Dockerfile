# syntax=docker/dockerfile:1
# Builds upstream get-convex/convex-backend at a pinned commit with our minimal
# OTLP fastrace reporter patch (`otel.patch`), then swaps only the binary onto
# the official runtime image so scripts, Node runtime, and /convex/data stay intact.

ARG CONVEX_COMMIT=17e3bda173888c344348b785d8bc454a6c6e96c4

FROM lukemathwalker/cargo-chef:latest-rust-1-bookworm@sha256:fc04067c9b19eb7da7e5055327fcdb050cf8802ea653ded9b68c59708033f8a5 AS build
SHELL ["/bin/bash", "-e", "-o", "pipefail", "-c"]

ARG CONVEX_COMMIT

RUN <<EOF
printf 'APT::Acquire::Retries "10";\n' > /etc/apt/apt.conf.d/80retries
printf 'APT::Get::Assume-Yes "true";\n' > /etc/apt/apt.conf.d/90forceyes
printf 'DPkg::Lock::Timeout "30";\n' > /etc/apt/apt.conf.d/85timeout
echo 'DEBIAN_FRONTEND=noninteractive' > /etc/environment
apt-get update
apt-get install -y --no-install-recommends cmake libclang-dev libstdc++6 libc6 git curl ca-certificates
EOF

RUN cargo install just

WORKDIR /convex
RUN <<EOF
git init
git remote add origin https://github.com/get-convex/convex-backend.git
git fetch --depth 1 origin "${CONVEX_COMMIT}"
git checkout FETCH_HEAD
EOF

# Install Node.js matching upstream .nvmrc
RUN <<EOF
NODE_MAJOR=$(cut -d. -f1 .nvmrc | tr -d 'v\n')
NODE_VERSION=$(tr -d 'v\n' < .nvmrc)
curl -fsSL "https://deb.nodesource.com/setup_${NODE_MAJOR}.x" | bash -
apt-get install -y --no-install-recommends "nodejs=${NODE_VERSION}-1nodesource1"
EOF

# Install upstream Rust toolchain from rust-toolchain
RUN rustup self update && rustup toolchain install

# Build JS bundles required by isolate's build.rs
RUN npm ci --prefix scripts/
RUN --mount=type=cache,id=s/83af5873-11ee-4f9f-af97-5313d5ba2f93-pnpm,target=/root/.local/share/pnpm/store,sharing=locked just install-js

# Provision protoc and uv via mise (matches upstream Dockerfile.backend)
ENV MISE_INSTALL_PATH="/usr/local/bin/mise" \
    MISE_DATA_DIR="/mise" \
    MISE_CONFIG_DIR="/mise" \
    MISE_CACHE_DIR="/mise/cache"
RUN curl -fsSL https://mise.run | MISE_VERSION="v$(sed -nE 's/^min_version = "([^"]+)"/\1/p' mise.toml)" sh \
    && mise trust && mise install --locked protoc uv

# Apply our OTLP tracing patch after heavy base layers so patch edits reuse caches
COPY otel.patch /tmp/otel.patch
RUN git apply --check /tmp/otel.patch && git apply /tmp/otel.patch

ENV VERGEN_GIT_SHA=${CONVEX_COMMIT}
RUN --mount=type=cache,id=s/83af5873-11ee-4f9f-af97-5313d5ba2f93-pnpm,target=/root/.local/share/pnpm/store,sharing=locked \
    --mount=type=cache,id=s/83af5873-11ee-4f9f-af97-5313d5ba2f93-convex-target,target=/convex/target \
    --mount=type=cache,id=s/83af5873-11ee-4f9f-af97-5313d5ba2f93-cargo-git,target=/usr/local/cargo/git/db \
    --mount=type=cache,id=s/83af5873-11ee-4f9f-af97-5313d5ba2f93-cargo-reg,target=/usr/local/cargo/registry <<EOF
export PROTOC="$(mise which protoc)"
export PATH="$(dirname "$(mise which uv)"):$PATH"
cargo build --release -p local_backend --bin convex-local-backend
mkdir -p /out
cp target/release/convex-local-backend /out/convex-local-backend
strip /out/convex-local-backend
EOF

FROM ghcr.io/convex/convex-backend@sha256:2b4141b902e6557e4f238f0dd40d2cd5ab77f5094995d4d0339570a186549bf4
COPY --from=build --chmod=755 /out/convex-local-backend /convex/convex-local-backend
COPY start.sh /convex/start.sh
RUN chmod +x /convex/start.sh
ENTRYPOINT ["/convex/start.sh"]
