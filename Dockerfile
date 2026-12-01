# freya-mcp Harbor image (library/freya-mcp).
# Build: docker build -t freya-mcp:local .
#
# Distroless nonroot (UID 65532) — matches monorepo mcp stage.
# Do NOT add a `# syntax=docker/dockerfile:…` line (GitLab rootless buildkit).

FROM rust:1.88-bookworm AS builder
WORKDIR /src
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY src ./src
RUN cargo build --release

FROM gcr.io/distroless/cc-debian12:nonroot AS mcp
COPY --from=builder /src/target/release/freya-mcp /usr/local/bin/freya-mcp
USER nonroot:nonroot
ENV FREYA_MCP_BIND=0.0.0.0:8090
EXPOSE 8090
ENTRYPOINT ["/usr/local/bin/freya-mcp"]
