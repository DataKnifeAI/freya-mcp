# Freya MCP

![Freya MCP](docs/hero.jpg)

**Freya MCP proxy** — agent-facing Streamable HTTP for [DataKnifeAI](https://dataknife.ai) Freya. Exposes Freya Studio tools at **`/mcp`** by calling [freya-api](https://github.com/DataKnifeAI/freya-api) `/v1/*`. This repo builds Harbor image **`library/freya-mcp`**.

Meta compose/pins, stack docs, and the channel/compat scaffold live in [freya-web](https://github.com/DataKnifeAI/freya-web) (`deploy/compose/`, `docs/stack/`, `channels/`).

## What it is

- Rust `freya-mcp` binary on `:8090` — `/healthz` + Streamable HTTP **`/mcp`**
- Thin proxy: MCP tools mirror freya-api routes (generate, gallery, models, Civitai, settings, …)
- Needs a reachable **freya-api** URL and the same **`FREYA_API_TOKEN`** bearer Studio uses (`apiTokenSecretRef`)
- Host allowlist for Streamable HTTP DNS-rebinding guard (`FREYA_MCP_ALLOWED_HOSTS`)
- Agent guidance: server instructions, MCP prompts, and `freya://policy/*` resources. The calling agent asks the questions. This server does not expose Studio chat.

## Using Freya from an agent

Point the client at `/mcp` with the Studio bearer. Read the server instructions, then the prompts `guided_image`, `series`, `iterate_refine`, and `video_or_asset`, and the resources under `freya://policy/`.

The harness does the guiding:

1. Lock the subject from the user's words. Ask only when a missing answer would change the image (at most one round of three questions). Keep the subject at the head of the prompt.
2. `list_pins` before generate. A pin is a resource, not the subject. If a pin conflicts with the subject, ask once. Include a listed `triggerWord` in the prompt. `generate_image` copies the Studio pin list at generate time when `loras` is omitted, and appends a missing pin trigger, except when `enhance=off`, or `enhance` is omitted and Studio generation meta is `off`. Those cases leave the prompt unchanged. Pass the reviewed pins in `loras` to bind that list, and put reviewed trigger words in the prompt before generate. A path-only pin may omit `name`; generate uses the file stem. Pass `[]` to send no pins and skip the Studio read. If `styleRef` is set and that list is empty, freya-api may still add the style pack's LoRAs. freya-api does not read `triggerWord` on `/v1/generate`.
3. `generate_image`, `generate_video`, and `generate_series` are direct renders. They do not run Studio's interview.
4. Omit `backend` to prefer the local worker when `/v1/health` reports `diffusionWorker: true`. That default reads health to choose local or the cloud fallback. Pass `backend=cloud` for OpenRouter, or `backend=auto` to let freya-api choose; those calls still submit if the health read fails. `backend=local` fails if health says the worker is down; it does not fall back. If health itself is unavailable, an explicit `backend=local` or `backend=cloud` is still submitted. If the default local worker is down and cloud is configured, the result falls back and includes `mcpTarget`. `generate_video` defaults omitted `modality` to `gif` on local and `video` on cloud. `modality=video` is rejected when the resolved target is local, including an omitted `backend` while the worker is reachable; pass `backend=cloud` for video. `FREYA_MCP_GENERATE_BACKEND` sets the omitted-backend default (`local`, `cloud`, or `auto`).
5. Iterate by changing one named slot. A new subject that would inherit the old draft is a fresh session: stop sending the old prompt and complaints. Pins stay until `unpin_lora`.

Examples in prompts and tests use generic names such as `example-red-fox` and `example-style-pin`.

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
src/           freya-mcp binary (main, api client, tools, agent guidance)
docs/hero.jpg  brand hero
Dockerfile     Harbor library/freya-mcp
.env.example   bind, freya-api URL/token, optional generate-backend default
```

## License

Apache-2.0 — see [LICENSE](LICENSE).
