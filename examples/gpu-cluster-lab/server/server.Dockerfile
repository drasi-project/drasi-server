# Copyright 2026 The Drasi Authors.
# Licensed under the Apache License, Version 2.0.
#
# The stock drasi-server with the plugins the GPU Cluster Lab's graph names.
# The build context is the lab directory of the sibling Drasi Core checkout
# (drasi-core/examples/lib/gpu-cluster-lab), whose launcher stages the current
# sources of both checkouts in embedded/.build/runtime-src.
FROM node:24-bookworm-slim AS ui
ARG NPM_REGISTRY=https://registry.npmjs.org/
ENV npm_config_registry=$NPM_REGISTRY
WORKDIR /ui
COPY embedded/.build/npm-cache/ /npm-cache/
COPY embedded/.build/runtime-src/drasi-server/ui/package.json embedded/.build/runtime-src/drasi-server/ui/package-lock.json ./
RUN --mount=type=cache,id=gpu-lab-npm,target=/root/.npm \
    set -- /npm-cache/*.tgz; \
    if [ -f "$1" ]; then npm cache add --offline --ignore-scripts "$@"; fi; \
    npm ci --no-audit --no-fund
COPY embedded/.build/runtime-src/drasi-server/ui/ ./
RUN npm run build

FROM rust:1.95-bookworm AS build
ARG TARGETARCH
ARG CARGO_BUILD_JOBS=1
ENV CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS} CARGO_INCREMENTAL=0
RUN apt-get update -qq && apt-get install -y --no-install-recommends \
    pkg-config libssl-dev libpq-dev libjq-dev libonig-dev protobuf-compiler \
    libprotobuf-dev cmake clang libclang-dev \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /workspace
COPY embedded/.build/runtime-src/ ./
COPY --from=ui /ui/dist/ /workspace/drasi-server/ui/dist/
RUN mkdir -p /workspace/out/plugins /workspace/licenses && \
    if [ -f /workspace/drasi-core/core/src/hashing/spooky.rs ]; then \
      cp /workspace/drasi-core/core/src/hashing/LICENSE-MIT /workspace/licenses/SpookyHash-LICENSE-MIT; \
    fi
# The Server, Drasi Core's plugins and the lab's plugin are three builds with
# three target directories: a plugin library and the same crate linked into
# another build must not overwrite each other.
RUN --mount=type=cache,id=gpu-lab-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=gpu-lab-server-linux-${TARGETARCH},target=/workspace/target \
    export JQ_LIB_DIR=/usr/lib/$(gcc -dumpmachine) && \
    cd /workspace/drasi-server && \
    CARGO_TARGET_DIR=/workspace/target/server cargo build --locked --release --bin drasi-server && \
    cp /workspace/target/server/release/drasi-server /workspace/out/drasi-server && \
    cd /workspace/drasi-core && \
    CARGO_TARGET_DIR=/workspace/target/plugins cargo build --locked --release --lib --features dynamic-plugin \
      -p drasi-source-postgres -p drasi-bootstrap-provider-postgres -p drasi-continuous-model-middleware \
      -p drasi-continuous-model-query -p drasi-continuous-model-policy -p drasi-continuous-model-optimizer \
      -p drasi-reaction-http -p drasi-reaction-sse && \
    for plugin in drasi_source_postgres drasi_bootstrap_provider_postgres drasi_continuous_model_middleware \
        drasi_continuous_model_query drasi_continuous_model_policy drasi_continuous_model_optimizer \
        drasi_reaction_http drasi_reaction_sse; do \
      cp "/workspace/target/plugins/release/lib$plugin.so" /workspace/out/plugins/; \
    done && \
    cd /workspace/drasi-core/examples/lib/gpu-cluster-lab/shared/crates/plugin && \
    CARGO_TARGET_DIR=/workspace/target/lab cargo build --locked --release --lib --features dynamic-plugin && \
    cp /workspace/target/lab/release/libgpu_lab.so /workspace/out/plugins/libdrasi_gpu_lab.so

FROM debian:bookworm-slim
RUN apt-get update -qq && apt-get install -y --no-install-recommends \
    ca-certificates libssl3 libpq5 libjq1 libonig5 curl \
    && rm -rf /var/lib/apt/lists/*
# The same relative layout as the two checkouts, so server.yaml's definitionFile resolves.
WORKDIR /app/drasi-server/examples/gpu-cluster-lab/server
COPY --from=build /workspace/out/drasi-server /app/bin/drasi-server
COPY --from=build /workspace/out/plugins/ /app/plugins/
COPY --from=build /workspace/drasi-server/examples/gpu-cluster-lab/server/server.yaml ./server.yaml
COPY --from=build /workspace/drasi-core/examples/lib/gpu-cluster-lab/shared/gpu-demo.yaml \
    /app/drasi-core/examples/lib/gpu-cluster-lab/shared/gpu-demo.yaml
COPY --from=build /workspace/source-manifest.json /app/source-manifest.json
COPY --from=build /workspace/licenses/ /app/licenses/
ENV GPU_STATE_DIR=/var/lib/gpu-runtime
RUN mkdir -p /var/lib/gpu-runtime && chown 65532:65532 /var/lib/gpu-runtime
USER 65532:65532
CMD ["/app/bin/drasi-server", "--config", "server.yaml", "--plugins-dir", "/app/plugins"]
