//! MCP tools wrapping freya-api `/v1/*` routes.

use crate::api::FreyaApiClient;
use crate::guidance::{self, TargetPref};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolResult, ContentBlock, GetPromptRequestParams, GetPromptResponse, GetPromptResult,
    Implementation, ListPromptsResult, ListResourcesResult, PaginatedRequestParams, Prompt,
    PromptArgument, PromptMessage, ProtocolVersion, ReadResourceRequestParams,
    ReadResourceResponse, ReadResourceResult, Resource, ResourceContents, Role, ServerCapabilities,
    ServerConfig,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::{schemars, tool, tool_handler, tool_router, ErrorData as McpError, ServerHandler};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

fn json_ok(value: Value) -> Result<CallToolResult, McpError> {
    let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string());
    Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
}

fn map_err(err: impl std::fmt::Display) -> McpError {
    McpError::internal_error(err.to_string(), None)
}

#[derive(Clone)]
pub struct FreyaMcp {
    api: Arc<FreyaApiClient>,
    target: TargetPref,
    #[allow(dead_code)] // read by #[tool_handler] macro
    tool_router: ToolRouter<Self>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GenerateArgs {
    /// Scene prompt. Keep the user's subject words at the start, e.g. `example-red-fox on a mossy log`.
    /// Do not replace the subject with a pin name or a complaint.
    pub prompt: String,
    /// Short avoid-list for local stills. Omit on cloud if the backend ignores negatives.
    #[serde(default)]
    pub negative_prompt: Option<String>,
    /// `auto` | `on` | `off` | `prompt-prose` | `prompt-sd`. Omit for `off` (job-mode default).
    #[serde(default)]
    pub enhance: Option<String>,
    /// `local` | `cloud` | `openrouter` | `auto`. Omit to follow FREYA_MCP_GENERATE_BACKEND.
    /// Explicit `local` does not fall back to cloud. See freya://policy/generation-target.
    #[serde(default)]
    pub backend: Option<String>,
    /// Model id only, never an API key. Omit on local so the worker uses its active checkpoint.
    #[serde(default)]
    pub model: Option<String>,
    /// Style pack id from list_styles. The API may inject that pack's trigger words.
    #[serde(default)]
    pub style_ref: Option<String>,
    /// Pixel size such as `1024x1024`. Stills default toward square when omitted.
    #[serde(default)]
    pub size: Option<String>,
    #[serde(default)]
    pub seed: Option<i64>,
    #[serde(default)]
    pub steps: Option<u32>,
    #[serde(default)]
    pub cfg: Option<f64>,
    /// Sampler name, such as `Euler a`. Local worker only.
    #[serde(default)]
    pub sampler: Option<String>,
    #[serde(default)]
    pub clip_skip: Option<u32>,
    /// Image count. Omit for 1. Do not pass a huge count.
    #[serde(default)]
    pub quantity: Option<u32>,
    /// Use the last gallery sidecar (sampler, cfg, steps, clip skip, seed). Useful when iterating.
    #[serde(default)]
    pub reuse_meta: Option<bool>,
    /// LoRA weights for this render. Required, including `[]` for no pins. Omitting is an error.
    /// Pass the reviewed pins to bind that list, including a path-only card.
    /// Each item needs `name`, or a `path` whose file stem supplies the name.
    /// Optional `scale`, `baseModel`, `versionId`, `modelId`.
    /// Do not put `triggerWord` here; freya-api ignores it. Include listed triggers in `prompt` before the call.
    #[serde(default)]
    pub loras: Option<Vec<GenerateLora>>,
    /// Still kind preset: concept, bust, sprite, tile, icon, albedo. Sets size when size is omitted.
    #[serde(default)]
    pub kind: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GenerateLora {
    /// Pin or file label. Example: `example-style-pin`. Not the image subject.
    /// Omit when `path` is set; the file stem is the name.
    #[serde(default)]
    pub name: Option<String>,
    /// Worker-relative path when known, e.g. `loras/example-style-pin.safetensors`.
    #[serde(default)]
    pub path: Option<String>,
    /// Weight. Default 1.
    #[serde(default)]
    pub scale: Option<f64>,
    #[serde(default)]
    pub base_model: Option<String>,
    #[serde(default)]
    pub version_id: Option<i64>,
    #[serde(default)]
    pub model_id: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct JobPackArgs {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub still_kind: Option<String>,
    #[serde(default)]
    pub size: Option<String>,
    #[serde(default)]
    pub camera: Option<String>,
    #[serde(default)]
    pub palette: Option<String>,
    #[serde(default)]
    pub dest_prefix: Option<String>,
    #[serde(default)]
    pub checkpoint: Option<String>,
    #[serde(default)]
    pub loras: Option<Vec<GenerateLora>>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GenerationMetaArgs {
    /// Sampler name, such as `Euler a`, `Euler`, or `DPM++ 2M Karras`.
    #[serde(default)]
    pub sampler: Option<String>,
    #[serde(default)]
    pub cfg: Option<f64>,
    #[serde(default)]
    pub steps: Option<u32>,
    #[serde(default)]
    pub clip_skip: Option<u32>,
    #[serde(default)]
    pub negative_prompt: Option<String>,
    /// Omit to leave the stored seed. Null is not representable here; pass clearSeed.
    #[serde(default)]
    pub seed: Option<i64>,
    /// Next generate picks a new seed.
    #[serde(default)]
    pub clear_seed: Option<bool>,
    #[serde(default)]
    pub size: Option<String>,
    #[serde(default)]
    pub quantity: Option<u32>,
    /// `auto` | `off` | `on` | `prompt-prose` | `prompt-sd`. Use `off` when reproducing a Civitai or gallery image.
    #[serde(default)]
    pub enhance: Option<String>,
    #[serde(default)]
    pub lora_weights: Option<Vec<LoraWeightPatch>>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LoraWeightPatch {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub path: Option<String>,
    pub scale: f64,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GalleryGetArgs {
    /// Artifact UUID from gallery_list / generate_image.
    pub id: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GalleryApplyArgs {
    pub id: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CommunityApplyArgs {
    /// Community image object from civitai_images (prompt, resources, sampler, …).
    #[serde(flatten)]
    pub image: Value,
}

/// One Civitai model type. Call `civitai_search` again to search a different type.
/// `Model` is not a Civitai type (use `Checkpoint` for a base). Embedding is `TextualInversion`.
#[derive(Debug, Clone, Copy, Deserialize, schemars::JsonSchema)]
pub enum CivitaiAssetType {
    #[serde(rename = "LORA", alias = "lora", alias = "LoRA", alias = "Lora")]
    #[schemars(rename = "LORA")]
    Lora,
    #[serde(rename = "LoCon", alias = "locon", alias = "LoCON")]
    #[schemars(rename = "LoCon")]
    LoCon,
    #[serde(rename = "DoRA", alias = "dora", alias = "DORA")]
    #[schemars(rename = "DoRA")]
    DoRA,
    #[serde(
        rename = "LyCORIS",
        alias = "lycoris",
        alias = "Lycoris",
        alias = "lyco"
    )]
    #[schemars(rename = "LyCORIS")]
    LyCORIS,
    #[serde(rename = "Checkpoint", alias = "checkpoint", alias = "checkpoints")]
    #[schemars(rename = "Checkpoint")]
    Checkpoint,
    #[serde(
        rename = "TextualInversion",
        alias = "textualinversion",
        alias = "embedding",
        alias = "embeddings",
        alias = "Embedding"
    )]
    #[schemars(rename = "TextualInversion")]
    TextualInversion,
    #[serde(rename = "VAE", alias = "vae", alias = "vaes")]
    #[schemars(rename = "VAE")]
    Vae,
}

impl CivitaiAssetType {
    fn as_str(self) -> &'static str {
        match self {
            Self::Lora => "LORA",
            Self::LoCon => "LoCon",
            Self::DoRA => "DoRA",
            Self::LyCORIS => "LyCORIS",
            Self::Checkpoint => "Checkpoint",
            Self::TextualInversion => "TextualInversion",
            Self::Vae => "VAE",
        }
    }
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CivitaiSearchArgs {
    /// Short subject: character or asset name, 2–6 words. Not the whole prompt, scene, clothing, or lighting.
    pub q: String,
    /// Required. Exactly one of `LORA`, `LoCon`, `DoRA`, `LyCORIS`, `Checkpoint`, `TextualInversion`, `VAE`.
    /// Embedding is `TextualInversion`. Model is not a Civitai type.
    /// One call searches that type only; call again for a different type. Does not pin or download.
    #[serde(rename = "type")]
    pub asset_type: CivitaiAssetType,
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CivitaiImagesArgs {
    /// Civitai model id.
    pub model_id: i64,
    /// Version in context. Omit to list images for any version of the model.
    #[serde(default)]
    pub model_version_id: Option<i64>,
    /// Page size. Default 20. Capped at 100.
    #[serde(default)]
    pub limit: Option<u32>,
    /// Opaque `nextCursor` from the previous page.
    #[serde(default)]
    pub cursor: Option<String>,
    /// Page number when the previous response has `nextPage` and no cursor.
    #[serde(default)]
    pub page: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StyleRefArgs {
    /// Style pack id from list_styles.
    #[serde(alias = "id")]
    pub style_ref: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TopicArgs {
    /// Optional focus for the ideas. Does not generate an image.
    #[serde(default)]
    pub topic: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SetBaseModelArgs {
    /// Worker checkpoint path, e.g. `checkpoints/foo.safetensors`.
    pub model: String,
    /// Optional Civitai-style base family label (SDXL 1.0, Pony, …).
    #[serde(default)]
    pub base_model: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct VideoArgs {
    /// Motion prompt. Name the action. Keep an existing frame's subject; do not invent a new one.
    /// Example: `example-red-fox runs left to right, camera locked`.
    pub prompt: String,
    /// `gif` or `video`. Omit to default gif on local and video on cloud. Local video is rejected.
    #[serde(default)]
    pub modality: Option<String>,
    /// Seconds. Omit to let the API default (about 4 for GIF, 5 for video).
    #[serde(default)]
    pub duration: Option<i64>,
    /// `local` | `cloud` | `openrouter` | `auto`. Omit to follow FREYA_MCP_GENERATE_BACKEND.
    #[serde(default)]
    pub backend: Option<String>,
    /// Model id only, never an API key.
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub style_ref: Option<String>,
    /// Required, including `[]` for no pins. Omitting is an error.
    /// A path-only card uses the file stem as its name.
    #[serde(default)]
    pub loras: Option<Vec<GenerateLora>>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SeriesArgs {
    /// Shared brief for a short still batch. Include the subject and the keep-list.
    /// Example: `four stills of example-red-fox, same fox, different weather`.
    pub goal: String,
    #[serde(default)]
    pub style_ref: Option<String>,
    /// `local` | `cloud` | `openrouter` | `auto`. Omit to follow FREYA_MCP_GENERATE_BACKEND.
    #[serde(default)]
    pub backend: Option<String>,
    /// Required, including `[]` for no pins. Omitting is an error.
    /// A path-only card uses the file stem as its name.
    /// `/v1/series` accepts the same lora objects as generate.
    #[serde(default)]
    pub loras: Option<Vec<GenerateLora>>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstallArgs {
    #[serde(default)]
    pub download_url: Option<String>,
    #[serde(default)]
    pub version_id: Option<i64>,
    #[serde(default)]
    pub file_id: Option<i64>,
    pub dest_path: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub base_model: Option<String>,
    #[serde(default)]
    pub model_type: Option<String>,
    #[serde(default)]
    pub model_id: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct JobIdArgs {
    pub job_id: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClearJobsArgs {
    /// Also drop idle queued jobs. Active downloads stay.
    #[serde(default)]
    pub include_queued: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AssetPathArgs {
    /// Worker-relative path such as `loras/foo.safetensors`.
    pub path: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AssetCardArgs {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: String,
    /// `LORA`, `LoCon`, `TextualInversion`, … Checkpoints cannot be pinned.
    #[serde(default)]
    pub model_type: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub download_url: Option<String>,
    #[serde(default)]
    pub version_id: Option<i64>,
    #[serde(default)]
    pub model_id: Option<i64>,
    #[serde(default)]
    pub base_model: Option<String>,
    #[serde(default)]
    pub trigger_word: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CostTierArgs {
    /// `low` | `medium` | `high` | `max`
    pub cost_tier: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PrivacyArgs {
    #[serde(default)]
    pub zero_data_retention: Option<bool>,
    /// `allow` or `deny`
    #[serde(default)]
    pub data_collection: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AlignmentArgs {
    /// `balanced` | `safety` | `uncensored`
    #[serde(default)]
    pub model_alignment: Option<String>,
    /// Show NSFW local / Civitai assets.
    #[serde(default)]
    pub allow_nsfw_local: Option<bool>,
    /// `warm` | `direct` | `steerable`
    #[serde(default)]
    pub instruction_tone: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BackendArgs {
    /// `cloud` or `local`
    pub backend: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ModeArgs {
    /// `plan` | `auto` | `yolo`
    pub mode: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ModelPinArgs {
    /// Agent/chat model id, or `auto`.
    #[serde(default)]
    pub chat_model: Option<String>,
    #[serde(default)]
    pub image_model: Option<String>,
    #[serde(default)]
    pub router_model: Option<String>,
    #[serde(default)]
    pub video_model: Option<String>,
}

fn card_key(card: &Value) -> String {
    if let Some(p) = card.get("path").and_then(|p| p.as_str()) {
        let p = p.trim();
        if !p.is_empty() {
            return format!("path:{p}");
        }
    }
    if let Some(s) = card.get("id").and_then(|i| i.as_str()) {
        let s = s.trim();
        if !s.is_empty() {
            return s.to_string();
        }
    }
    if let Some(n) = card.get("id").and_then(|i| i.as_i64()) {
        return n.to_string();
    }
    card.get("name")
        .and_then(|n| n.as_str())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn same_name(stored: &Value, query: &Value) -> bool {
    let a = stored.get("name").and_then(|n| n.as_str()).unwrap_or("");
    let b = query.get("name").and_then(|n| n.as_str()).unwrap_or("");
    !a.is_empty() && a.eq_ignore_ascii_case(b)
}

fn resolved_lora_name(lora: &GenerateLora) -> Result<String, String> {
    if let Some(name) = lora
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Ok(name.to_string());
    }
    guidance::path_stem(lora.path.as_deref().unwrap_or("")).ok_or_else(|| {
        "each lora needs a name, or a path whose file name can supply one".to_string()
    })
}

fn lora_arg_json(lora: &GenerateLora) -> Result<Value, String> {
    let name = resolved_lora_name(lora)?;
    let mut obj = serde_json::Map::new();
    obj.insert("name".into(), json!(name));
    obj.insert("scale".into(), json!(lora.scale.unwrap_or(1.0)));
    if let Some(path) = lora
        .path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        obj.insert("path".into(), json!(path));
    }
    if let Some(base) = lora
        .base_model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        obj.insert("baseModel".into(), json!(base));
    }
    if let Some(id) = lora.version_id {
        obj.insert("versionId".into(), json!(id));
    }
    if let Some(id) = lora.model_id {
        obj.insert("modelId".into(), json!(id));
    }
    Ok(Value::Object(obj))
}

fn json_id(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    value
        .as_i64()
        .or_else(|| value.as_u64().and_then(|n| i64::try_from(n).ok()))
        .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
}

fn id_matches(pin: &Value, key: &str, wanted: i64) -> bool {
    json_id(pin.get(key)) == Some(wanted)
}

fn ids_compatible(pin: &Value, version_id: Option<i64>, model_id: Option<i64>) -> bool {
    let version_ok = match (version_id, json_id(pin.get("versionId"))) {
        (Some(wanted), Some(stored)) => wanted == stored,
        _ => true,
    };
    let model_ok = match (model_id, json_id(pin.get("modelId"))) {
        (Some(wanted), Some(stored)) => wanted == stored,
        _ => true,
    };
    version_ok && model_ok
}

fn path_compatible(pin: &Value, requested: &str) -> bool {
    if requested.is_empty() {
        return true;
    }
    let pin_path = pin
        .get("path")
        .and_then(|p| p.as_str())
        .unwrap_or("")
        .trim();
    pin_path.is_empty() || pin_path == requested
}

/// Triggers from Studio pins that match the loras being sent.
///
/// A path, version id, or model id selects that asset. A name is used only
/// when the LoRA has no stronger id and exactly one pin shares the name.
fn triggers_for_loras(pins: &Value, loras: &[Value]) -> Vec<String> {
    let Some(items) = pins.as_array() else {
        return Vec::new();
    };
    let mut matched = Vec::new();
    for lora in loras {
        let name = lora
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .trim();
        let path = lora.get("path").and_then(|p| p.as_str()).unwrap_or("");
        let version_id = json_id(lora.get("versionId"));
        let model_id = json_id(lora.get("modelId"));
        let by_path = if path.is_empty() {
            None
        } else {
            items.iter().find(|pin| {
                pin.get("path").and_then(|p| p.as_str()).unwrap_or("") == path
                    && ids_compatible(pin, version_id, model_id)
            })
        };
        let by_id = if version_id.is_some() || model_id.is_some() {
            let hits: Vec<_> = items
                .iter()
                .filter(|pin| {
                    version_id.is_none_or(|id| id_matches(pin, "versionId", id))
                        && model_id.is_none_or(|id| id_matches(pin, "modelId", id))
                        && path_compatible(pin, path)
                })
                .collect();
            // A model id alone can name more than one version. Use it only when unique.
            if hits.len() == 1 {
                hits.first().copied()
            } else {
                None
            }
        } else {
            None
        };
        let pin = if let Some(pin) = by_path.or(by_id) {
            Some(pin)
        } else if !path.is_empty() || version_id.is_some() || model_id.is_some() || name.is_empty()
        {
            None
        } else {
            let hits: Vec<_> = items
                .iter()
                .filter(|pin| {
                    pin.get("name")
                        .and_then(|n| n.as_str())
                        .is_some_and(|pin_name| pin_name.trim().eq_ignore_ascii_case(name))
                })
                .collect();
            if hits.len() == 1 {
                hits.first().copied()
            } else {
                None
            }
        };
        if let Some(pin) = pin {
            matched.push(pin.clone());
        }
    }
    guidance::pin_triggers(&Value::Array(matched))
}

fn prompt_kept_exact(enhance: Option<&str>) -> bool {
    enhance.is_some_and(|value| value.eq_ignore_ascii_case("off"))
}

fn enhance_turns_on(enhance: Option<&str>) -> bool {
    enhance.is_some_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "on" | "prompt-prose" | "prompt-sd"
        )
    })
}

/// Match freya-api `resolve_generate_enhance`: stored `off` wins unless the
/// request explicitly turns enhancement on. A failed Studio read keeps the
/// prompt unchanged so a stored `off` cannot be rewritten.
fn prompt_stays_exact(enhance: Option<&str>, studio: Option<&Value>) -> bool {
    if prompt_kept_exact(enhance) {
        return true;
    }
    if enhance_turns_on(enhance) {
        return false;
    }
    match studio {
        Some(studio) => studio
            .get("generation")
            .and_then(|generation| generation.get("enhance"))
            .and_then(|value| value.as_str())
            .is_some_and(|value| value.eq_ignore_ascii_case("off")),
        None => !enhance_turns_on(enhance),
    }
}

fn prompt_arg(request: &GetPromptRequestParams) -> String {
    request
        .arguments
        .as_ref()
        .and_then(|args| args.get("request"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn request_prompt_arg() -> PromptArgument {
    PromptArgument::new("request")
        .with_description(
            "The user's request, in their words. Example: example-red-fox on a mossy log.",
        )
        .with_required(false)
}

fn asset_card_json(args: &AssetCardArgs) -> Value {
    json!({
        "id": args.id,
        "name": args.name,
        "modelType": args.model_type,
        "path": args.path,
        "downloadUrl": args.download_url,
        "versionId": args.version_id,
        "modelId": args.model_id,
        "baseModel": args.base_model,
        "triggerWord": args.trigger_word,
    })
}

#[tool_router]
impl FreyaMcp {
    pub fn new(api: Arc<FreyaApiClient>, target: TargetPref) -> Self {
        Self {
            api,
            target,
            tool_router: Self::tool_router(),
        }
    }

    async fn resolve_generate_target(
        &self,
        explicit: Option<&str>,
    ) -> Result<guidance::ResolvedTarget, McpError> {
        let trimmed = explicit.map(str::trim).filter(|s| !s.is_empty());
        let explicit_pref = match trimmed {
            Some(raw) => Some(TargetPref::parse(raw).map_err(map_err)?),
            None => None,
        };
        // Auto is delegated to freya-api and does not need this read.
        let consult_health = match explicit_pref {
            Some(TargetPref::Auto) => false,
            Some(_) => true,
            None => self.target != TargetPref::Auto,
        };
        if !consult_health {
            return guidance::resolve_target(explicit, self.target, true, true).map_err(map_err);
        }
        match self.api.get_json("/v1/health").await {
            Ok(health) => {
                let (worker, cloud) = guidance::health_flags(&health);
                guidance::resolve_target(explicit, self.target, worker, cloud).map_err(map_err)
            }
            // An explicit local or cloud request can still be submitted. Omitted
            // defaults need health to choose local versus the cloud fallback.
            Err(_) if explicit_pref == Some(TargetPref::Local) => Ok(guidance::ResolvedTarget {
                backend: "local".into(),
                reason: "backend=local; health was unavailable, so readiness was not checked"
                    .into(),
                fallback: false,
            }),
            Err(_) if explicit_pref == Some(TargetPref::Cloud) => Ok(guidance::ResolvedTarget {
                backend: "openrouter".into(),
                reason: "backend=cloud; health was unavailable, so readiness was not checked"
                    .into(),
                fallback: false,
            }),
            Err(err) => Err(map_err(err)),
        }
    }

    async fn studio_pins(&self) -> Result<Value, McpError> {
        let studio = self.api.get_json("/v1/studio").await.map_err(map_err)?;
        Ok(studio
            .get("pinnedLoras")
            .cloned()
            .unwrap_or_else(|| json!([])))
    }

    async fn loras_for_generate(
        &self,
        explicit: Option<&[GenerateLora]>,
    ) -> Result<(Vec<Value>, Vec<String>), McpError> {
        guidance::require_explicit_loras(explicit).map_err(map_err)?;
        let items = match explicit {
            Some(items) => items,
            None => unreachable!("require_explicit_loras"),
        };
        let loras = items
            .iter()
            .map(lora_arg_json)
            .collect::<Result<Vec<_>, _>>()
            .map_err(map_err)?;
        // An empty list sends no pins and needs no trigger lookup.
        if loras.is_empty() {
            return Ok((loras, Vec::new()));
        }
        // A nonempty explicit list does not require Studio. Triggers are
        // added only when that read succeeds and the pin identity matches.
        let triggers = match self.studio_pins().await {
            Ok(pins) => triggers_for_loras(&pins, &loras),
            Err(_) => Vec::new(),
        };
        Ok((loras, triggers))
    }

    #[tool(
        description = "Health flags: openRouter, civitai, diffusionWorker (worker reachable), workerConfigured. Call this before choosing a generation target. Does not generate."
    )]
    async fn health(&self) -> Result<CallToolResult, McpError> {
        let v = self.api.get_json("/v1/health").await.map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Local vs cloud kinds, still kind presets, and agent job rules. Call before a pack. Does not generate."
    )]
    async fn capabilities(&self) -> Result<CallToolResult, McpError> {
        let v = self
            .api
            .get_json("/v1/capabilities")
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Read the stored job pack (size, kind, destPrefix, loras). Does not generate."
    )]
    async fn job_pack_get(&self) -> Result<CallToolResult, McpError> {
        let v = self.api.get_json("/v1/job-pack").await.map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Store a job pack: id, stillKind, size, camera, palette, destPrefix (relative, e.g. tiles/example), checkpoint, loras. Does not generate."
    )]
    async fn job_pack_put(
        &self,
        Parameters(args): Parameters<JobPackArgs>,
    ) -> Result<CallToolResult, McpError> {
        let loras = match args.loras {
            Some(items) => items
                .iter()
                .map(lora_arg_json)
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_err)?,
            None => Vec::new(),
        };
        let body = json!({
            "id": args.id.unwrap_or_default(),
            "stillKind": args.still_kind,
            "size": args.size,
            "camera": args.camera,
            "palette": args.palette,
            "destPrefix": args.dest_prefix,
            "checkpoint": args.checkpoint,
            "loras": loras,
        });
        let v = self
            .api
            .put_json("/v1/job-pack", &body)
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(description = "Clear the stored job pack. Does not unpin LoRAs.")]
    async fn job_pack_delete(&self) -> Result<CallToolResult, McpError> {
        let v = self
            .api
            .delete_json("/v1/job-pack", &json!({}))
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Settings summary: model ids and flags. Never returns secret values. Does not change generation."
    )]
    async fn settings(&self) -> Result<CallToolResult, McpError> {
        let v = self.api.get_json("/v1/settings").await.map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Direct still render. Skips interview (see job_still / guided_image). Keep the user's subject words at the head of prompt. loras is required, including []. Omit backend to prefer local (worker when health.diffusionWorker is true, else cloud if configured). Pass backend=cloud for OpenRouter. An explicit backend does not fall back. Include a pin's listed trigger in the prompt. Omitted enhance is off. kind is concept, bust, sprite, tile, icon, or albedo. Example: example-red-fox on a mossy log, soft morning light."
    )]
    async fn generate_image(
        &self,
        Parameters(args): Parameters<GenerateArgs>,
    ) -> Result<CallToolResult, McpError> {
        let target = self
            .resolve_generate_target(args.backend.as_deref())
            .await?;
        let (loras, triggers) = self.loras_for_generate(args.loras.as_deref()).await?;
        let enhance = guidance::mcp_enhance(args.enhance.as_deref());
        let studio = if triggers.is_empty()
            || prompt_kept_exact(Some(enhance.as_str()))
            || enhance_turns_on(Some(enhance.as_str()))
        {
            None
        } else {
            self.api.get_json("/v1/studio").await.ok()
        };
        let prompt_exact =
            triggers.is_empty() || prompt_stays_exact(Some(enhance.as_str()), studio.as_ref());
        let prompt = if prompt_exact {
            args.prompt.clone()
        } else {
            guidance::append_missing_triggers(&args.prompt, &triggers)
        };
        let body = json!({
            "prompt": prompt,
            "negativePrompt": args.negative_prompt,
            "enhance": enhance,
            "backend": target.backend,
            "model": args.model,
            "styleRef": args.style_ref,
            "kind": args.kind,
            "size": args.size,
            "seed": args.seed,
            "steps": args.steps,
            "cfg": args.cfg,
            "sampler": args.sampler,
            "clipSkip": args.clip_skip,
            "quantity": args.quantity,
            "reuseMeta": args.reuse_meta,
            "loras": loras,
            "persistMeta": args.sampler.is_some()
                || args.cfg.is_some()
                || args.steps.is_some()
                || args.clip_skip.is_some()
                || args.quantity.is_some()
                || args.negative_prompt.is_some()
                || args.seed.is_some(),
        });
        let v = self
            .api
            .post_json("/v1/generate", &body)
            .await
            .map_err(map_err)?;
        json_ok(guidance::attach_target_note(v, &target))
    }

    #[tool(
        description = "List gallery artifacts, newest first. Use an id with gallery_get before iterating on a prior image."
    )]
    async fn gallery_list(&self) -> Result<CallToolResult, McpError> {
        let v = self.api.get_json("/v1/gallery").await.map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Get one Freya gallery artifact metadata by id (full sidecar: sampler, seed, LoRA pins with scale, checkpoint, enhance flag)."
    )]
    async fn gallery_get(
        &self,
        Parameters(args): Parameters<GalleryGetArgs>,
    ) -> Result<CallToolResult, McpError> {
        let path = crate::api::bind_path_segment("/v1/gallery", &args.id, "").map_err(map_err)?;
        let v = self.api.get_json(&path).await.map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Load a gallery artifact into generation meta, session LoRA pins (installed only), and enhance:off. Returns prompt to pass verbatim to generate_image. Does not download missing files."
    )]
    async fn apply_gallery_artifact(
        &self,
        Parameters(args): Parameters<GalleryApplyArgs>,
    ) -> Result<CallToolResult, McpError> {
        let path =
            crate::api::bind_path_segment("/v1/gallery", &args.id, "/apply").map_err(map_err)?;
        let v = self
            .api
            .post_json(&path, &json!({}))
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Load a Civitai community post into generation meta, pins (installed LoRAs at post weight, default 1), and enhance:off. Pass one item from civitai_images. Then generate_image with enhance=off and the returned prompt unchanged."
    )]
    async fn apply_community_generation(
        &self,
        Parameters(args): Parameters<CommunityApplyArgs>,
    ) -> Result<CallToolResult, McpError> {
        let v = self
            .api
            .post_json("/v1/reproduction/community", &args.image)
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Search one Civitai asset type. Required type is exactly one of LORA, LoCon, DoRA, LyCORIS, Checkpoint, TextualInversion (embedding), VAE. Call again to search a different type. Model is not a Civitai type (use Checkpoint for a base). Installed matches come first, then other Civitai hits. Does not pin or download."
    )]
    async fn civitai_search(
        &self,
        Parameters(args): Parameters<CivitaiSearchArgs>,
    ) -> Result<CallToolResult, McpError> {
        let mut q = vec![
            ("q".into(), args.q),
            ("type".into(), args.asset_type.as_str().to_string()),
        ];
        if let Some(limit) = args.limit {
            q.push(("limit".into(), limit.to_string()));
        }
        let v = self
            .api
            .get_json_query("/v1/civitai/lookup", &q)
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Community images made with a Civitai model. modelId required, modelVersionId optional. One page (default 20). Pass cursor or page from nextCursor or nextPage for the next page. Each item has prompt, negative, sampler, steps, cfg, seed, resources, checkpoint, checkpointInstalled, checkpointDifferent, and missingResources. Does not download, pin, or change the base. install_asset is a separate call (versionId or modelId). Show NSFW follows Freya settings."
    )]
    async fn civitai_images(
        &self,
        Parameters(args): Parameters<CivitaiImagesArgs>,
    ) -> Result<CallToolResult, McpError> {
        let mut q = vec![("modelId".into(), args.model_id.to_string())];
        if let Some(version) = args.model_version_id.filter(|n| *n > 0) {
            q.push(("modelVersionId".into(), version.to_string()));
        }
        if let Some(limit) = args.limit {
            q.push(("limit".into(), limit.to_string()));
        }
        if let Some(cursor) = args
            .cursor
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            q.push(("cursor".into(), cursor.to_string()));
        } else if let Some(page) = args.page.filter(|n| *n > 0) {
            q.push(("page".into(), page.to_string()));
        }
        let v = self
            .api
            .get_json_query("/v1/civitai/images", &q)
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Local worker stats: reachable, VRAM, loaded model. Use when backend=local fails or the worker may be down. Does not start the worker."
    )]
    async fn worker_stats(&self) -> Result<CallToolResult, McpError> {
        let v = self
            .api
            .get_json("/v1/worker/stats")
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "List checkpoints installed on the local worker. A checkpoint is the base model, not a pin."
    )]
    async fn worker_checkpoints(&self) -> Result<CallToolResult, McpError> {
        let v = self
            .api
            .get_json("/v1/worker/checkpoints")
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Read the worker's active checkpoint. Compare its base family with a pin before a local generate."
    )]
    async fn worker_get_base_model(&self) -> Result<CallToolResult, McpError> {
        let v = self
            .api
            .get_json("/v1/worker/base-model")
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Set the worker's active checkpoint. Use a worker path such as checkpoints/example-base.safetensors. This is not pin_lora."
    )]
    async fn worker_set_base_model(
        &self,
        Parameters(args): Parameters<SetBaseModelArgs>,
    ) -> Result<CallToolResult, McpError> {
        let body = json!({
            "model": args.model,
            "baseModel": args.base_model,
        });
        let v = self
            .api
            .put_json("/v1/worker/base-model", &body)
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "List image, video, and local models. Pass a model id to generate, never a key. Local generates usually omit model and use the active checkpoint."
    )]
    async fn models(&self) -> Result<CallToolResult, McpError> {
        let v = self.api.get_json("/v1/models").await.map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "List style packs (id, displayName, tags). Pass a chosen id as styleRef on generate_image. Does not generate. The API may inject that pack's trigger words."
    )]
    async fn list_styles(&self) -> Result<CallToolResult, McpError> {
        let v = self.api.get_json("/v1/styles").await.map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Direct GIF or video render. Ask for the action before calling if it is missing. Omit modality: local targets default to gif, cloud targets default to video. modality=video is rejected when the resolved target is local, including an omitted backend while the worker is reachable; pass backend=cloud for video, or modality=gif for local motion. Omit backend to follow FREYA_MCP_GENERATE_BACKEND. loras is required, including []. See the video_or_asset prompt. Example: example-red-fox runs left to right, camera locked."
    )]
    async fn generate_video(
        &self,
        Parameters(args): Parameters<VideoArgs>,
    ) -> Result<CallToolResult, McpError> {
        let target = self
            .resolve_generate_target(args.backend.as_deref())
            .await?;
        let modality = guidance::motion_modality(args.modality.as_deref(), &target.backend)
            .map_err(map_err)?;
        let (loras, triggers) = self.loras_for_generate(args.loras.as_deref()).await?;
        let prompt = guidance::append_missing_triggers(&args.prompt, &triggers);
        let body = json!({
            "prompt": prompt,
            "modality": modality,
            "duration": args.duration,
            "backend": target.backend,
            "model": args.model,
            "styleRef": args.style_ref,
            "loras": loras,
        });
        let v = self
            .api
            .post_json("/v1/generate", &body)
            .await
            .map_err(map_err)?;
        json_ok(guidance::attach_target_note(v, &target))
    }

    #[tool(
        description = "Direct short still series from one goal. Lock count and the shared keep-list before calling. Omit backend to follow FREYA_MCP_GENERATE_BACKEND. loras is required, including []. The loras list, including [], is forwarded to every panel; freya-api may still add a style pack's LoRAs when styleRef is set and the list is empty. Missing pin triggers are appended to goal. The series planner may rewrite panel prompts, so put triggers in goal and use generate_image per panel when a trigger must stay in every prompt. See the series prompt."
    )]
    async fn generate_series(
        &self,
        Parameters(args): Parameters<SeriesArgs>,
    ) -> Result<CallToolResult, McpError> {
        let target = self
            .resolve_generate_target(args.backend.as_deref())
            .await?;
        let (loras, triggers) = self.loras_for_generate(args.loras.as_deref()).await?;
        let goal = guidance::append_missing_triggers(&args.goal, &triggers);
        let body = json!({
            "goal": goal,
            "styleRef": args.style_ref,
            "backend": target.backend,
            "loras": loras,
        });
        let v = self
            .api
            .post_json("/v1/series", &body)
            .await
            .map_err(map_err)?;
        json_ok(guidance::attach_target_note(v, &target))
    }

    #[tool(
        description = "Enqueue a worker download. Need destPath plus downloadUrl or versionId. Does not pin. After the job finishes, pin_lora if the user wants it on the next generate."
    )]
    async fn civitai_install(
        &self,
        Parameters(args): Parameters<InstallArgs>,
    ) -> Result<CallToolResult, McpError> {
        let body = json!({
            "downloadUrl": args.download_url.unwrap_or_default(),
            "versionId": args.version_id,
            "fileId": args.file_id,
            "destPath": args.dest_path,
            "name": args.name,
            "baseModel": args.base_model,
            "modelType": args.model_type,
            "modelId": args.model_id,
        });
        let v = self
            .api
            .post_json("/v1/civitai/install", &body)
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "List download jobs. Poll until the install finishes before pinning a file that was not installed yet."
    )]
    async fn civitai_jobs(&self) -> Result<CallToolResult, McpError> {
        let v = self
            .api
            .get_json("/v1/civitai/jobs")
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(description = "Cancel one queued or active download by jobId from civitai_jobs.")]
    async fn civitai_cancel_job(
        &self,
        Parameters(args): Parameters<JobIdArgs>,
    ) -> Result<CallToolResult, McpError> {
        let path = crate::api::bind_path_segment("/v1/civitai/jobs", &args.job_id, "/cancel")
            .map_err(map_err)?;
        let v = self
            .api
            .post_json(&path, &json!({}))
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(description = "Clear finished Civitai jobs. includeQueued also drops idle queued jobs.")]
    async fn civitai_clear_jobs(
        &self,
        Parameters(args): Parameters<ClearJobsArgs>,
    ) -> Result<CallToolResult, McpError> {
        let body = json!({ "includeQueued": args.include_queued.unwrap_or(false) });
        let v = self
            .api
            .post_json("/v1/civitai/jobs/clear", &body)
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "List files already on the worker. Prefer an installed match before downloading. Does not pin."
    )]
    async fn list_installed(&self) -> Result<CallToolResult, McpError> {
        let v = self
            .api
            .get_json("/v1/worker/installed")
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Delete one installed worker file by relative path. Only when the user asked to remove it."
    )]
    async fn delete_installed(
        &self,
        Parameters(args): Parameters<AssetPathArgs>,
    ) -> Result<CallToolResult, McpError> {
        let v = self
            .api
            .delete_json("/v1/worker/assets", &json!({ "path": args.path }))
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(description = "Delete one gallery generation by id when the user asked to remove it")]
    async fn gallery_delete(
        &self,
        Parameters(args): Parameters<GalleryGetArgs>,
    ) -> Result<CallToolResult, McpError> {
        let path = crate::api::bind_path_segment("/v1/gallery", &args.id, "").map_err(map_err)?;
        let v = self
            .api
            .delete_json(&path, &json!({}))
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Return the gallery file URL and filename the UI download button uses. Does not return image bytes."
    )]
    async fn gallery_download(
        &self,
        Parameters(args): Parameters<GalleryGetArgs>,
    ) -> Result<CallToolResult, McpError> {
        let path = crate::api::bind_path_segment("/v1/gallery", &args.id, "").map_err(map_err)?;
        let image =
            crate::api::bind_path_segment("/v1/gallery", &args.id, "/image").map_err(map_err)?;
        let mut v = self.api.get_json(&path).await.map_err(map_err)?;
        if let Some(obj) = v.as_object_mut() {
            obj.entry("url".to_string()).or_insert_with(|| json!(image));
            obj.insert(
                "note".into(),
                json!("The Studio download button saves this file. Bytes are not in this tool result."),
            );
        }
        json_ok(v)
    }

    #[tool(
        description = "Read Studio favorites, pins, composer backend, video pin, and mode. Composer backend is not the MCP generate default. No secrets."
    )]
    async fn studio(&self) -> Result<CallToolResult, McpError> {
        let v = self.api.get_json("/v1/studio").await.map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Favorite an asset card. Favorites are not generate pins. Use pin_lora to affect the next render."
    )]
    async fn favorite_asset(
        &self,
        Parameters(args): Parameters<AssetCardArgs>,
    ) -> Result<CallToolResult, McpError> {
        self.merge_studio_list("favorites", &asset_card_json(&args), true)
            .await
    }

    #[tool(description = "Remove a favorite by id, path, or name. Does not unpin a LoRA.")]
    async fn unfavorite_asset(
        &self,
        Parameters(args): Parameters<AssetCardArgs>,
    ) -> Result<CallToolResult, McpError> {
        self.merge_studio_list("favorites", &asset_card_json(&args), false)
            .await
    }

    #[tool(
        description = "Pin a LoRA or embedding for later generates. Include triggerWord from the lookup card when it lists one. Checkpoints cannot be pinned; use worker_set_base_model. A pin is a resource, not the subject. generate_image copies pins when loras is omitted."
    )]
    async fn pin_lora(
        &self,
        Parameters(args): Parameters<AssetCardArgs>,
    ) -> Result<CallToolResult, McpError> {
        self.merge_studio_list("pinnedLoras", &asset_card_json(&args), true)
            .await
    }

    #[tool(
        description = "Unpin by id, path, or name. The next generate omits that pin unless the caller passes it in loras."
    )]
    async fn unpin_lora(
        &self,
        Parameters(args): Parameters<AssetCardArgs>,
    ) -> Result<CallToolResult, McpError> {
        self.merge_studio_list("pinnedLoras", &asset_card_json(&args), false)
            .await
    }

    #[tool(
        description = "Set Auto cost tier: low, medium, high, or max. This affects API model fallbacks, not the local vs cloud choice."
    )]
    async fn set_cost_tier(
        &self,
        Parameters(args): Parameters<CostTierArgs>,
    ) -> Result<CallToolResult, McpError> {
        let mut st = self.api.get_json("/v1/settings").await.map_err(map_err)?;
        let fallbacks = st
            .get_mut("autoFallbacks")
            .and_then(|v| v.as_object_mut())
            .ok_or_else(|| map_err("settings missing autoFallbacks"))?;
        fallbacks.insert("costTier".into(), json!(args.cost_tier));
        let body =
            json!({ "autoFallbacks": st.get("autoFallbacks").cloned().unwrap_or(json!({})) });
        let v = self
            .api
            .put_json("/v1/settings", &body)
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Set privacy toggles: zeroDataRetention and/or dataCollection allow|deny. Not API keys."
    )]
    async fn set_privacy(
        &self,
        Parameters(args): Parameters<PrivacyArgs>,
    ) -> Result<CallToolResult, McpError> {
        let mut st = self.api.get_json("/v1/settings").await.map_err(map_err)?;
        let privacy = st
            .get_mut("privacy")
            .and_then(|v| v.as_object_mut())
            .ok_or_else(|| map_err("settings missing privacy"))?;
        if let Some(z) = args.zero_data_retention {
            privacy.insert("zeroDataRetention".into(), json!(z));
        }
        if let Some(dc) = args.data_collection {
            privacy.insert("dataCollection".into(), json!(dc));
        }
        let body = json!({ "privacy": st.get("privacy").cloned().unwrap_or(json!({})) });
        let v = self
            .api
            .put_json("/v1/settings", &body)
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Set model alignment, Show NSFW (allowNsfwLocal), and instruction tone. Does not generate."
    )]
    async fn set_alignment(
        &self,
        Parameters(args): Parameters<AlignmentArgs>,
    ) -> Result<CallToolResult, McpError> {
        let mut st = self.api.get_json("/v1/settings").await.map_err(map_err)?;
        let alignment = st
            .get_mut("alignment")
            .and_then(|v| v.as_object_mut())
            .ok_or_else(|| map_err("settings missing alignment"))?;
        if let Some(a) = args.model_alignment {
            alignment.insert("modelAlignment".into(), json!(a));
        }
        if let Some(n) = args.allow_nsfw_local {
            alignment.insert("allowNsfwLocal".into(), json!(n));
        }
        if let Some(t) = args.instruction_tone {
            alignment.insert("instructionTone".into(), json!(t));
        }
        let body = json!({ "alignment": st.get("alignment").cloned().unwrap_or(json!({})) });
        let v = self
            .api
            .put_json("/v1/settings", &body)
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Read generation meta (sampler, cfg, steps, clip skip, negative, seed, size, quantity, enhance). Combine with list_pins for LoRA weights. No secrets."
    )]
    async fn get_generation_meta(&self) -> Result<CallToolResult, McpError> {
        let v = self
            .api
            .get_json("/v1/generation-meta")
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Set generation meta and optional LoRA weights (loraWeights). Use enhance=off when reproducing. No secrets."
    )]
    async fn set_generation_meta(
        &self,
        Parameters(args): Parameters<GenerationMetaArgs>,
    ) -> Result<CallToolResult, McpError> {
        let mut body = serde_json::Map::new();
        if let Some(s) = args.sampler {
            body.insert("sampler".into(), json!(s));
        }
        if let Some(n) = args.cfg {
            body.insert("cfg".into(), json!(n));
        }
        if let Some(n) = args.steps {
            body.insert("steps".into(), json!(n));
        }
        if let Some(n) = args.clip_skip {
            body.insert("clipSkip".into(), json!(n));
        }
        if let Some(s) = args.negative_prompt {
            body.insert("negativePrompt".into(), json!(s));
        }
        if args.clear_seed.unwrap_or(false) {
            body.insert("clearSeed".into(), json!(true));
        } else if let Some(seed) = args.seed {
            body.insert("seed".into(), json!(seed));
        }
        if let Some(s) = args.size {
            body.insert("size".into(), json!(s));
        }
        if let Some(n) = args.quantity {
            body.insert("quantity".into(), json!(n));
        }
        if let Some(e) = args.enhance {
            body.insert("enhance".into(), json!(e));
        }
        if let Some(weights) = args.lora_weights {
            let arr: Vec<Value> = weights
                .iter()
                .map(|w| json!({ "name": w.name, "path": w.path, "scale": w.scale }))
                .collect();
            if !arr.is_empty() {
                body.insert("loraWeights".into(), json!(arr));
            }
        }
        let v = self
            .api
            .put_json("/v1/generation-meta", &Value::Object(body))
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Replace generation meta with the selected version's Civitai example image (sampler, cfg, steps, clip skip, negative) or the small family default when that meta is missing."
    )]
    async fn recommend_generation_meta(&self) -> Result<CallToolResult, McpError> {
        let v = self
            .api
            .post_json("/v1/generation-meta/recommend", &json!({}))
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Store Studio's composer preference as cloud or local. This does not change the MCP generate default. Generate tools use the tool backend argument, then FREYA_MCP_GENERATE_BACKEND, then local-when-reachable."
    )]
    async fn set_generate_backend(
        &self,
        Parameters(args): Parameters<BackendArgs>,
    ) -> Result<CallToolResult, McpError> {
        let v = self
            .api
            .put_json("/v1/studio", &json!({ "generateBackend": args.backend }))
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Store Studio Plan / Auto / YOLO. MCP generate tools do not read this mode. The calling agent decides when to generate."
    )]
    async fn set_automation_mode(
        &self,
        Parameters(args): Parameters<ModeArgs>,
    ) -> Result<CallToolResult, McpError> {
        let v = self
            .api
            .put_json("/v1/studio", &json!({ "automationMode": args.mode }))
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Pin chat, router, image, and/or video model ids. Never pass API keys. Local stills ignore cloud image ids and use the worker checkpoint."
    )]
    async fn set_model_pins(
        &self,
        Parameters(args): Parameters<ModelPinArgs>,
    ) -> Result<CallToolResult, McpError> {
        let mut body = serde_json::Map::new();
        if let Some(m) = args.chat_model {
            body.insert("chatModel".into(), json!(m));
        }
        if let Some(m) = args.image_model {
            body.insert("imageModel".into(), json!(m));
        }
        if let Some(m) = args.router_model {
            body.insert("routerModel".into(), json!(m));
        }
        let mut out = json!({});
        if !body.is_empty() {
            out = self
                .api
                .put_json("/v1/settings", &Value::Object(body))
                .await
                .map_err(map_err)?;
        }
        if let Some(m) = args.video_model {
            let studio = self
                .api
                .put_json("/v1/studio", &json!({ "videoModel": m }))
                .await
                .map_err(map_err)?;
            if let Some(obj) = out.as_object_mut() {
                obj.insert("studio".into(), studio);
            } else {
                out = studio;
            }
        }
        json_ok(out)
    }

    #[tool(
        description = "Start the local worker. Call health afterward and wait until diffusionWorker is true before backend=local."
    )]
    async fn worker_start(&self) -> Result<CallToolResult, McpError> {
        let v = self
            .api
            .post_json("/v1/worker/start", &json!({}))
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Stop the local worker. Later default generates fall back to cloud when OpenRouter is configured."
    )]
    async fn worker_stop(&self) -> Result<CallToolResult, McpError> {
        let v = self
            .api
            .post_json("/v1/worker/stop", &json!({}))
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    async fn merge_studio_list(
        &self,
        field: &str,
        card: &Value,
        add: bool,
    ) -> Result<CallToolResult, McpError> {
        let studio = self.api.get_json("/v1/studio").await.map_err(map_err)?;
        let mut list = studio
            .get(field)
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let key = card_key(card);
        list.retain(|item| card_key(item) != key && !same_name(item, card));
        if add {
            list.insert(0, card.clone());
        }
        let body = json!({ field: list });
        let v = self
            .api
            .put_json("/v1/studio", &body)
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "List favorite cards. Favorites are not applied on generate. Pins are list_pins."
    )]
    async fn list_favorites(&self) -> Result<CallToolResult, McpError> {
        let studio = self.api.get_json("/v1/studio").await.map_err(map_err)?;
        let favorites = studio
            .get("favorites")
            .cloned()
            .unwrap_or_else(|| json!([]));
        json_ok(json!({ "favorites": favorites }))
    }

    #[tool(
        description = "List session LoRA pins, including triggerWord when the card stored one. Call before generate so you can put listed triggers in the prompt before the call. Pass the reviewed pins on generate to bind that list, including a path-only card; a missing name is the file stem. Omitted loras copies the Studio list at generate time. Checkpoints are not pins. No secrets."
    )]
    async fn list_pins(&self) -> Result<CallToolResult, McpError> {
        let studio = self.api.get_json("/v1/studio").await.map_err(map_err)?;
        let pins = studio
            .get("pinnedLoras")
            .cloned()
            .unwrap_or_else(|| json!([]));
        json_ok(json!({ "pinnedLoras": pins }))
    }

    #[tool(
        description = "List LoRA files on the worker. A file must be installed before a local generate can apply it."
    )]
    async fn list_loras(&self) -> Result<CallToolResult, McpError> {
        let v = self
            .api
            .get_json("/v1/worker/loras")
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Look up one style pack by id. Pass that styleRef to generate_image to use it. Does not generate."
    )]
    async fn apply_style(
        &self,
        Parameters(args): Parameters<StyleRefArgs>,
    ) -> Result<CallToolResult, McpError> {
        let styles = self.api.get_json("/v1/styles").await.map_err(map_err)?;
        let id = args.style_ref.trim();
        let found = styles
            .get("items")
            .and_then(|v| v.as_array())
            .and_then(|items| {
                items
                    .iter()
                    .find(|item| item.get("id").and_then(|i| i.as_str()) == Some(id))
            })
            .cloned();
        match found {
            Some(pack) => json_ok(pack),
            None => Err(map_err(format!("unknown styleRef: {id}"))),
        }
    }

    #[tool(
        description = "Suggest scene ideas for an optional topic. Does not generate. Use after the subject is known, as optional chips, not as a replacement subject."
    )]
    async fn suggest_ideas(
        &self,
        Parameters(args): Parameters<TopicArgs>,
    ) -> Result<CallToolResult, McpError> {
        let topic = args.topic.unwrap_or_else(|| "a memorable scene".into());
        let v = self
            .api
            .post_json(
                "/v1/assist",
                &json!({ "mode": "suggest", "message": topic }),
            )
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Resolved agent, router, image, and video defaults. No API keys. Does not choose local vs cloud; that is the generate backend argument."
    )]
    async fn get_route_defaults(&self) -> Result<CallToolResult, McpError> {
        let v = self
            .api
            .get_json("/v1/route-defaults")
            .await
            .map_err(map_err)?;
        json_ok(v)
    }

    #[tool(
        description = "Cloud spend snapshot. No key material. Use before a cloud batch if the user asked about cost."
    )]
    async fn openrouter_metrics(&self) -> Result<CallToolResult, McpError> {
        let v = self
            .api
            .get_json("/v1/metrics/openrouter")
            .await
            .map_err(map_err)?;
        json_ok(v)
    }
}

fn listed_prompts() -> Vec<Prompt> {
    let arg = Some(vec![request_prompt_arg()]);
    vec![
        Prompt::new(
            "job_still",
            Some("Job a still for a pack: capabilities, explicit loras, generate_image. No interview."),
            arg.clone(),
        ),
        Prompt::new(
            "job_pack",
            Some("Lock a job pack then generate stills with explicit loras."),
            arg.clone(),
        ),
        Prompt::new(
            "guided_image",
            Some("Guide a still: ask only for open slots, keep the subject, then generate_image."),
            arg.clone(),
        ),
        Prompt::new(
            "series",
            Some("Guide a set of stills: lock count and a keep-list, then generate_series or one still per panel."),
            arg.clone(),
        ),
        Prompt::new(
            "iterate_refine",
            Some("Change one named slot on the last image. Do not open a new interview."),
            arg.clone(),
        ),
        Prompt::new(
            "video_or_asset",
            Some("Guide GIF, video, icon, or logo requests. Local motion is a worker GIF."),
            arg,
        ),
    ]
}

fn prompt_text(name: &str, request: &str) -> Option<String> {
    let head = match name {
        "job_still" => guidance::PROMPT_JOB_STILL,
        "job_pack" => guidance::PROMPT_JOB_PACK,
        "guided_image" => guidance::PROMPT_GUIDED_IMAGE,
        "series" => guidance::PROMPT_SERIES,
        "iterate_refine" => guidance::PROMPT_ITERATE,
        "video_or_asset" => guidance::PROMPT_VIDEO_ASSET,
        _ => return None,
    };
    if request.is_empty() {
        Some(format!(
            "{head}(none given yet — ask for the subject if it is missing)"
        ))
    } else {
        Some(format!("{head}{request}"))
    }
}

#[tool_handler]
impl ServerHandler for FreyaMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_prompts()
                .enable_resources()
                .build(),
        )
        .with_server_info(Implementation::new("freya-mcp", env!("CARGO_PKG_VERSION")))
        .with_protocol_version(ProtocolVersion::V_2025_03_26)
        .with_instructions(guidance::SERVER_INSTRUCTIONS.to_string())
    }

    fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<ListPromptsResult, McpError>> + Send + '_ {
        std::future::ready(Ok(ListPromptsResult::with_all_items(listed_prompts())))
    }

    fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<GetPromptResponse, McpError>> + Send + '_ {
        let text = prompt_text(&request.name, &prompt_arg(&request));
        std::future::ready(match text {
            Some(body) => {
                Ok(GetPromptResult::new(vec![PromptMessage::new_text(Role::User, body)]).into())
            }
            None => Err(McpError::invalid_params(
                format!("unknown prompt: {}", request.name),
                None,
            )),
        })
    }

    fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<ListResourcesResult, McpError>> + Send + '_ {
        let resources = guidance::resource_catalog()
            .iter()
            .map(|(uri, name, title, body)| {
                Resource::new(*uri, *name)
                    .with_title(*title)
                    .with_description(*title)
                    .with_mime_type("text/markdown")
                    .with_size(body.len() as u64)
            })
            .collect();
        std::future::ready(Ok(ListResourcesResult::with_all_items(resources)))
    }

    fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<ReadResourceResponse, McpError>> + Send + '_ {
        std::future::ready(match guidance::resource_body(&request.uri) {
            Some(body) => {
                Ok(ReadResourceResult::new(vec![ResourceContents::text(body, request.uri)]).into())
            }
            None => Err(McpError::resource_not_found(
                format!("unknown resource: {}", request.uri),
                None,
            )),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompts_teach_the_harness_without_a_chat_tool() {
        let names: Vec<_> = listed_prompts().into_iter().map(|p| p.name).collect();
        assert_eq!(
            names,
            vec![
                "job_still".to_string(),
                "job_pack".into(),
                "guided_image".into(),
                "series".into(),
                "iterate_refine".into(),
                "video_or_asset".into()
            ]
        );
        let text = prompt_text("guided_image", "example-red-fox").unwrap();
        assert!(text.contains("example-red-fox"));
        assert!(text.contains("generate_image"));
        let trigger_at = text
            .find("add it now, before generate_image")
            .expect("trigger step");
        let call_at = text.find("Call generate_image").expect("generate call");
        assert!(trigger_at < call_at);
        assert!(!text.to_ascii_lowercase().contains("/v1/chat"));
        assert!(prompt_text("missing", "").is_none());
    }

    #[test]
    fn path_only_explicit_lora_uses_file_stem() {
        let lora: GenerateLora = serde_json::from_value(json!({
            "path": "loras/example-style-pin.safetensors",
            "scale": 0.8,
            "triggerWord": "example-trigger"
        }))
        .unwrap();
        let sent = lora_arg_json(&lora).unwrap();
        assert_eq!(sent["name"], "example-style-pin");
        assert_eq!(sent["path"], "loras/example-style-pin.safetensors");
        assert_eq!(sent["scale"], 0.8);
        assert!(sent.get("triggerWord").is_none());

        let named: GenerateLora = serde_json::from_value(json!({
            "name": "kept-name",
            "path": "loras/other.safetensors"
        }))
        .unwrap();
        assert_eq!(lora_arg_json(&named).unwrap()["name"], "kept-name");

        let blank: GenerateLora = serde_json::from_value(json!({
            "name": "  ",
            "path": "loras/example-style-pin.safetensors"
        }))
        .unwrap();
        assert_eq!(lora_arg_json(&blank).unwrap()["name"], "example-style-pin");

        let neither: GenerateLora = serde_json::from_value(json!({})).unwrap();
        assert!(lora_arg_json(&neither).is_err());

        if !cfg!(windows) {
            let backslash: GenerateLora = serde_json::from_value(json!({
                "path": "loras/weird\\name.safetensors"
            }))
            .unwrap();
            let sent = lora_arg_json(&backslash).unwrap();
            assert_eq!(sent["name"], "weird\\name");
            assert_eq!(sent["path"], "loras/weird\\name.safetensors");
        }
    }

    #[test]
    fn explicit_loras_pick_matching_pin_triggers() {
        let pins = json!([
            {"name": "example-style-pin", "path": "loras/example-style-pin.safetensors", "triggerWord": "example-trigger"},
            {"name": "example-other-pin", "triggerWord": "example-other-trigger"}
        ]);
        let loras = vec![json!({"name": "example-style-pin", "scale": 1.0})];
        assert_eq!(
            triggers_for_loras(&pins, &loras),
            vec!["example-trigger".to_string()]
        );
        let other_path = vec![json!({
            "name": "example-style-pin",
            "path": "loras/example-style-pin-v2.safetensors",
            "scale": 1.0
        })];
        assert!(triggers_for_loras(&pins, &other_path).is_empty());
        let id_pins = json!([
            {"name": "example-style-pin", "versionId": 11, "triggerWord": "example-trigger"},
            {"name": "example-style-pin", "versionId": 22, "triggerWord": "example-other-trigger"}
        ]);
        let same_version =
            vec![json!({"name": "example-style-pin", "versionId": 11, "scale": 1.0})];
        assert_eq!(
            triggers_for_loras(&id_pins, &same_version),
            vec!["example-trigger".to_string()]
        );
        let other_version =
            vec![json!({"name": "example-style-pin", "versionId": 33, "scale": 1.0})];
        assert!(triggers_for_loras(&id_pins, &other_version).is_empty());
        let shared_model = json!([
            {"name": "example-old-pin", "modelId": 7, "versionId": 11, "triggerWord": "example-old-trigger"},
            {"name": "example-new-pin", "modelId": 7, "versionId": 22, "triggerWord": "example-new-trigger"}
        ]);
        let model_only = vec![json!({"name": "example-new-pin", "modelId": 7, "scale": 1.0})];
        assert!(triggers_for_loras(&shared_model, &model_only).is_empty());
        let old_path_pin = json!([
            {"name": "example-old-pin", "path": "loras/old.safetensors", "modelId": 7, "triggerWord": "example-old-trigger"}
        ]);
        let new_path = vec![json!({
            "name": "example-new-pin",
            "path": "loras/new.safetensors",
            "modelId": 7,
            "scale": 1.0
        })];
        assert!(triggers_for_loras(&old_path_pin, &new_path).is_empty());
        let model_and_version =
            vec![json!({"name": "example-new-pin", "modelId": 7, "versionId": 22, "scale": 1.0})];
        assert_eq!(
            triggers_for_loras(&shared_model, &model_and_version),
            vec!["example-new-trigger".to_string()]
        );
        let id_only_pin = json!([
            {"name": "example-style-pin", "versionId": 11, "triggerWord": "example-trigger"}
        ]);
        let path_and_id = vec![json!({
            "name": "example-style-pin",
            "path": "loras/example-style-pin.safetensors",
            "versionId": 11,
            "scale": 1.0
        })];
        assert_eq!(
            triggers_for_loras(&id_only_pin, &path_and_id),
            vec!["example-trigger".to_string()]
        );
        let padded = json!([
            {"name": " example-style-pin ", "triggerWord": "example-trigger"}
        ]);
        let named = vec![json!({"name": "example-style-pin", "scale": 1.0})];
        assert_eq!(
            triggers_for_loras(&padded, &named),
            vec!["example-trigger".to_string()]
        );
        let ambiguous = vec![json!({"name": "example-style-pin", "scale": 1.0})];
        assert!(triggers_for_loras(&id_pins, &ambiguous).is_empty());
        assert!(!prompt_kept_exact(Some("on")));
        assert!(prompt_kept_exact(Some("off")));
        let stored_off = json!({"generation": {"enhance": "off"}});
        assert!(prompt_stays_exact(None, Some(&stored_off)));
        assert!(!prompt_stays_exact(Some("on"), Some(&stored_off)));
        assert!(prompt_stays_exact(None, None));
        assert!(prompt_stays_exact(Some("auto"), None));
        assert!(!prompt_stays_exact(Some("on"), None));
        let same_path = json!([
            {"name": "example-style-pin", "path": "loras/example-style-pin.safetensors", "versionId": 22, "triggerWord": "example-other-trigger"}
        ]);
        let older_version = vec![json!({
            "name": "example-style-pin",
            "path": "loras/example-style-pin.safetensors",
            "versionId": 11,
            "scale": 1.0
        })];
        assert!(triggers_for_loras(&same_path, &older_version).is_empty());
        let skipped = json!([
            {"name": "example-style-pin", "path": "loras/example-style-pin.safetensors", "triggerWord": "example-trigger"},
            {"name": "example-base", "path": "checkpoints/example-base.safetensors", "triggerWord": "example-base-trigger"}
        ]);
        let sent = guidance::pins_to_loras(&skipped);
        assert_eq!(
            triggers_for_loras(&skipped, &sent),
            vec!["example-trigger".to_string()]
        );
    }
}
