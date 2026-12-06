# Freya MCP

![Freya MCP](docs/hero.jpg)

**Freya MCP proxy** — agent-facing Streamable HTTP for [DataKnifeAI](https://dataknife.ai) Freya. Exposes Freya Studio tools at **`/mcp`** by calling [freya-api](https://github.com/DataKnifeAI/freya-api) `/v1/*`. This repo builds Harbor image **`library/freya-mcp`**.

Meta compose/pins, stack docs, and the channel/compat scaffold live in [freya-web](https://github.com/DataKnifeAI/freya-web) (`deploy/compose/`, `docs/stack/`, `channels/`).

## What it is

- Rust `freya-mcp` binary on `:8090` — `/healthz` + Streamable HTTP **`/mcp`**
- Thin proxy: MCP tools mirror freya-api routes (generate, gallery, models, Civitai, settings, …)
- Needs a reachable **freya-api** URL and the same **`FREYA_API_TOKEN`** bearer Studio uses (`apiTokenSecretRef`)
- Host allowlist for Streamable HTTP DNS-rebinding guard (`FREYA_MCP_ALLOWED_HOSTS`)

## Relation to other components

| Component | Role vs this MCP |
|-----------|------------------|
| [freya-api](https://github.com/DataKnifeAI/freya-api) | Upstream `/v1` contract this proxy calls |
| [freya-web](https://github.com/DataKnifeAI/freya-web) | Studio UI — same API; also hosts Compose pins, stack docs, channels |
| [freya-worker](https://github.com/DataKnifeAI/freya-worker) | GPU path reached only via freya-api |
| [freya-operator](https://github.com/DataKnifeAI/freya-operator) | Pins `mcpImage` on FreyaStudio |

**Compat:** keep **mcp ↔ api** aligned (prefer same minor while MCP stays a thin proxy). Treat as **mcp ^0.1 requires api ^0.1** until the FOO-48 matrix lands in [freya-web `channels/`](https://github.com/DataKnifeAI/freya-web/tree/main/channels). New `/v1` tools need a follow-up MCP PR; Phase 5 draft/tool parity is cross-repo work gated on that matrix.

## Quick start

```bash
cp .env.example .env   # set FREYA_API_URL + FREYA_API_TOKEN
cargo build --release
./target/release/freya-mcp --bind 127.0.0.1:8090
# curl -sS http://127.0.0.1:8090/healthz
# Point an MCP client at http://127.0.0.1:8090/mcp with the same bearer
```

Local/dev only: `--allow-unauthenticated` / `FREYA_MCP_ALLOW_UNAUTHENTICATED=true` accepts `/mcp` without a bearer (off by default).

## Docker / Harbor

```bash
docker build -t freya-mcp:local .
docker run --rm -p 8090:8090 \
  -e FREYA_API_URL=http://host.docker.internal:8080 \
  -e FREYA_API_TOKEN=… \
  freya-mcp:local
```

Published image name: **`library/freya-mcp`** (Harbor). Operator / [freya-web Compose](https://github.com/DataKnifeAI/freya-web/tree/main/deploy/compose) pin the tag; this repo does not own cluster manifests.

## Layout

```
src/           freya-mcp binary (main, api client, tools)
docs/hero.jpg  brand hero
Dockerfile     Harbor library/freya-mcp
.env.example   bind + freya-api URL/token
```

## License

Apache-2.0 — see [LICENSE](LICENSE).
