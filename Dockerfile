# freya-mcp Harbor image (library/freya-mcp).
# Build: docker build -t freya-mcp:local .
#
# Distroless nonroot (UID 65532) — matches monorepo mcp stage.
# cargo-chef: cook deps when Cargo.lock unchanged.
# Stay on rust:1.88 — do not COPY rust-toolchain.toml (stable+components)
# into planner/builder or rustup re-downloads on every src-only prepare.
# Do NOT add a `# syntax=docker/dockerfile:…` line (GitLab rootless buildkit).

FROM rust:1.88-bookworm AS chef
WORKDIR /src
RUN cargo install cargo-chef --locked --version 0.1.72

FROM chef AS planner
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /src/recipe.json recipe.json
RUN cargo chef cook --release --recipe-path recipe.json
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release

FROM gcr.io/distroless/cc-debian12:nonroot AS mcp
COPY --from=builder /src/target/release/freya-mcp /usr/local/bin/freya-mcp
USER nonroot:nonroot
ENV FREYA_MCP_BIND=0.0.0.0:8090
EXPOSE 8090
ENTRYPOINT ["/usr/local/bin/freya-mcp"]
