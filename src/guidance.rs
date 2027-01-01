//! Agent-facing guidance and generate-request helpers.
//!
//! The calling harness does the interview. This module only teaches that
//! harness and shapes `/v1/generate` bodies the API already accepts.

use serde_json::{json, Value};

pub const SERVER_INSTRUCTIONS: &str = "\
Freya MCP proxies freya-api. You (the calling agent) guide the user. \
This server does not run Studio's chat interview. Read the MCP prompts and \
the freya://policy resources before the first generate.

Ask only when a missing answer would change the image. Keep the user's subject \
words at the head of the prompt. A pin is a resource, not the subject. \
generate_image, generate_video, and generate_series are direct renders: they \
skip any interview. Call plan only in your own reasoning, then generate.

Generation target: an omitted backend follows FREYA_MCP_GENERATE_BACKEND, \
which defaults to local. The local default uses the worker when /v1/health \
reports diffusionWorker true, and falls back to OpenRouter when the worker is \
down and cloud is configured. The cloud default uses OpenRouter when it is \
configured, and falls back to the local worker when OpenRouter is not \
configured and the worker is reachable. The auto default sends auto and lets \
freya-api choose. Pass backend=cloud or backend=openrouter for cloud, or \
backend=local for the worker. An explicit target does not fall back. A fallback \
is reported in mcpTarget. backend=auto on the tool leaves the choice to \
freya-api (stills stay on OpenRouter unless LoRAs are sent and the worker is \
ready; GIF uses the worker when it is up).

Job mode: generate_image requires an explicit `loras` list, including []. \
Omitted loras is an error (it used to copy Studio pins). Prefer backend local; \
pass backend=cloud when capabilities says the kind is cloud-only or the worker \
is down. Omitted enhance is off so the prompt is not rewritten. Read \
freya://policy/job-mode, then capabilities, then generate. \
freya-api does not read a pin triggerWord on generate. If a pin lists a trigger \
and the prompt does not already contain it, the prompt gets that trigger \
appended, unless enhance is off. Style-pack triggers are injected by the API \
when styleRef is set. Never send API keys. Pin LoRAs only; checkpoints use \
worker_set_base_model.";

pub const POLICY_ASK: &str = "\
# When to ask vs proceed

You are the guide. Do not call generate until the subject is locked, unless the \
user said to just generate, skip, or dismiss the questions.

Ask one round, at most 3 questions, when:
- the subject is missing, or it is a category with incompatible readings
- a pin conflicts with the subject
- modality, or a video/asset slot that defines the job, is unclear
- the user asked for help choosing

Otherwise generate. State defaults in one line (style, framing, aspect, count). \
Offer 2-3 optional suggestion chips that keep the subject and change one slot. \
Chips do not block.

Skip questions when the subject is locked and the rest has a safe default; the \
user said just generate, skip, or dismiss; or this turn is an iterate delta on \
a ready image. Do not open a new lighting or pose interview after a keeper. \
If the user restates the request after a decline, proceed.

A short subject is still a subject. Do not replace it with a pin's sample scene.";

pub const POLICY_SLOTS: &str = "\
# Slot checklist

A slot is locked when the user said it, a choice answered it, or this session \
already holds it. Ask in this order, and only for slots that are still open.

| Slot | Ask before the first generate | If left open |
| --- | --- | --- |
| subject | Always, if missing | No default. One question. |
| modality | If still, GIF, and video are all plausible | Still, said in the reply |
| LoRA / trigger | If a pin exists or lookup has one clear match | No pin. If pinned and the card lists triggers, include them |
| style | Only if the user asked for help choosing | Pinned style, else a neutral default, stated |
| composition | Only if the use needs a frame and they did not say | Default framing, stated |
| aspect | Assets, video, or a named destination | Square for stills |
| count | Only if they asked for a set and gave no number | 1 |
| video action | Required for GIF or video if absent | Ask. Do not invent a motion |
| negative hints | Never a question | Short avoid-list on local stills |

Examples use generic names only: subject `example-red-fox`, pin `example-style-pin`, \
trigger `example-trigger`.";

pub const POLICY_PINS: &str = "\
# Pins and trigger words

- The prompt starts with the user's subject words. Enhancement may add setting, \
light, and framing after that head. It may not swap in the pin's sample scene.
- Merge the pin at generate time as a resource: weight plus triggers. The pin \
name is not the subject.
- Character pin and a matching subject: include triggers, do not ask which pin.
- Style pin and any subject: apply the style, keep the subject.
- Conflict (character pin for `example-knight`, user asked `example-red-fox`): \
one question. Choices: fox in that style, knight instead, or unpin. Do not \
generate the knight while the user asked for the fox. If they dismiss, generate \
the fox and say how the pin was used.
- generate_image requires `loras`, including []. Omitting `loras` is an error. \
Pass the reviewed pins, including a card that has only `path`. A missing name \
is the file stem. An empty `loras` array sends no pins. If `styleRef` is set \
and that list is empty, freya-api may add the style pack's LoRAs.
- Pin cards may store `triggerWord`. freya-api `/v1/generate` does not read \
that field from `loras`. MCP appends a listed trigger to the prompt when it is \
absent, unless enhance=off. A trigger is taken only from the pin that matches \
the sent path, version id, or model id. A bare name is used only when exactly \
one pin has that name. If the card lists none, say so once. Do not invent a trigger.
- Style-pack `styleRef` triggers are injected by the API. Do not also duplicate \
them unless the returned prompt dropped them.
- If the pin's base family does not match the checkpoint, say so and offer a \
compatible base via worker_set_base_model. Checkpoints are not pins.";

pub const POLICY_DRIFT: &str = "\
# Drift and when to start a fresh session

Stay in this session when the subject is the same and only a slot changes: \
lighting, pose, crop, weather, seed, try again, pin install talk, or a complaint \
about the current image.

Suggest a fresh session before generating when the new subject would inherit \
the old draft, pins, or complaints:
- the new head noun is not the current subject, and the user did not tie it to \
the last image
- the user said new chat, start over, or ignore the last images
- a character pin belongs to the old subject and the new noun is different — \
ask the conflict first
- the thread is long and the user starts a second unrelated subject

One line, then choices: start fresh and keep pins and settings, keep going here \
and replace the subject, or keep going and unpin.

A fresh session does not reuse the old prompt, interview answers, complaints, \
or rejected images. Carry pins the user still wants, generation settings, and \
a one-line handoff. A character pin that conflicts with the new subject does \
not auto-apply. Starting fresh does not clear Studio pins. Pass the compatible \
pins in `loras`, or pass `loras: []` when none should apply. That choice \
controls this generate only. It does not unpin.

MCP has no Studio session list. \"Fresh session\" means you stop feeding the old \
subject, draft, and complaints into the next generate. Pins live on the shared \
Studio pin list until unpin_lora.";

pub const POLICY_TARGET: &str = "\
# Generation target

freya-api `/v1/generate` uses the local worker only when `backend` is exactly \
`local`. Any other value, including omitted backend, sends stills to OpenRouter, \
except: omitted or `auto` plus a non-empty `loras` list and a ready worker \
selects local; GIF with omitted or `auto` uses the worker when it is up. Local \
motion is a worker GIF. Cloud video stays on OpenRouter. An explicit `local` \
request does not fall through to OpenRouter. MCP `generate_video` rejects \
`modality=video` when the resolved target is local; omit modality or pass \
`modality=gif` for local motion, and pass `backend=cloud` for video.

MCP default when the tool omits `backend` and FREYA_MCP_GENERATE_BACKEND is \
unset or `local`:
- health `diffusionWorker` true → send `backend=local`
- worker not reachable and `openRouter` true → send `backend=openrouter` and \
report the fallback in `mcpTarget`
- neither available → error: local worker is not reachable and OpenRouter is \
not configured. Start the worker or configure cloud, then retry.

Explicit choices:
- `backend=local` — local only. If the worker is not reachable, the tool errors \
and tells you to pass `backend=cloud` or start the worker. No silent fallback.
- `backend=cloud` or `backend=openrouter` — send `openrouter`.
- `backend=auto` — send `auto` and let freya-api choose.

FREYA_MCP_GENERATE_BACKEND=`cloud` makes the omitted-backend default cloud. \
`auto` makes the omitted default the API's own auto path. Studio \
`generateBackend` is not the MCP default. Pass backend on the tool to override.";

pub const POLICY_JOB: &str = "\
# Job mode (agent packs)

Studio chat interviews. MCP jobs do not. Call capabilities, then job_pack_get, \
then generate_image with an explicit loras list.

- `loras: []` sends no pins. Never omit loras.
- `kind` is concept, bust, sprite, tile, icon, or albedo. It sets size when \
size is omitted. It is not a new engine.
- job_pack_put stores size, kind, camera, palette, destPrefix, checkpoint, and \
loras for this Studio. destPrefix is a relative game path such as tiles/dungeon.
- enhance omitted is off.
- Prefer local. Use cloud only when capabilities.kinds says local is false and \
cloud is true (video today), or the user asked for cloud.
- Do not call /v1/chat. One generate_image per asset when the prompt must stay \
exact; generate_series may rewrite panels.";

pub const PROMPT_JOB_STILL: &str = "\
Job a still for a pack. No Studio interview.

1. Read freya://policy/job-mode and call capabilities.
2. job_pack_get. If kind or dest is missing and would change the file, ask once.
3. Pass loras explicitly ([] if none). Put listed triggers in the prompt.
4. generate_image with kind, backend omitted (prefer local), enhance omitted (off).
5. gallery_get the id. Do not open lighting or pose chips.

User request:
";

pub const PROMPT_JOB_PACK: &str = "\
Lock a job pack then generate stills.

1. capabilities. Confirm still.local or still.cloud.
2. job_pack_put with id, stillKind, destPrefix, optional size/camera/palette, \
loras [] or the reviewed list. destPrefix must be relative (tiles/example).
3. For each asset: generate_image with explicit loras, kind from the pack if \
the request did not name one, backend omitted.
4. Prefer generate_image per slot over generate_series.

Pack request:
";

/// MCP generate tools require `loras`, including an empty list.
pub fn require_explicit_loras<T>(explicit: Option<&[T]>) -> Result<(), String> {
    match explicit {
        Some(_) => Ok(()),
        None => Err(
            "pass loras (use [] for none). Omitted loras copies Studio pins and is not job-mode."
                .into(),
        ),
    }
}

/// Omitted enhance is off so job prompts stay verbatim.
pub fn mcp_enhance(explicit: Option<&str>) -> String {
    match explicit.map(str::trim).filter(|s| !s.is_empty()) {
        None => "off".into(),
        Some(s) => s.to_string(),
    }
}

pub const PROMPT_GUIDED_IMAGE: &str = "\
Guide a still image. You ask the questions; Freya tools only render.

1. Read freya://policy/ask-or-proceed and freya://policy/slots.
2. Lock the subject from the user's words. If it is missing, ask once. Do not generate yet.
3. Call list_pins. If a pin conflicts with the subject, ask once (keep subject with the pin as style, switch subject, or unpin).
4. If a slot is still open and would change the image, ask at most 3 questions. Otherwise state defaults and continue.
5. If a reviewed pin lists a trigger that is not already in the prompt, add it now, before generate_image. A Studio miss after list_pins skips the automatic append, so the prompt has to carry the trigger.
6. Call generate_image with the subject words at the head of the prompt and those triggers already included. Pass those pins in loras, or loras: [] if none. Do not omit loras. Omit backend to follow FREYA_MCP_GENERATE_BACKEND (local unless the server was started otherwise). Pass backend=cloud only when the user wants cloud. generate_image also appends a missing pin trigger unless enhance=off.
7. Show the result. Do not start a new interview for lighting or pose.

User request:
";

pub const PROMPT_SERIES: &str = "\
Guide a set or series of stills.

1. Lock the shared subject and a keep-list the user approved (identity, clothing, style). Copy that keep-list unchanged into every prompt.
2. If count is missing, ask once (for example 1, 4, or a custom number). Cap a huge count and say the cap.
3. Put reviewed triggers in `goal` before the call. Call generate_series only after the goal is a concrete shared brief. generate_series plans a short batch from `goal` and forwards the same loras to every panel. The planner may rewrite a panel prompt, so use generate_image once per panel when a trigger must stay in every prompt. For tighter control, change only the named slot.
4. Omit backend to follow FREYA_MCP_GENERATE_BACKEND. Pass backend=cloud for cloud. An explicit backend does not fall back.
5. Do not rebuild the keep-list from a later complaint or from pin-install talk.

Series request:
";

pub const PROMPT_ITERATE: &str = "\
Iterate on the last image. Change only what the user named.

1. Bind \"this\", \"that\", or \"it\" to the last artifact when one image is in view. If the last result was a grid, ask which image before editing.
2. Restate what stays: subject, pin, aspect, and any keep-list.
3. reuseMeta copies the last gallery sidecar only. For a selected older grid image, call gallery_get and pass that sidecar's sampler, seed, and size, or apply that artifact before generating. Change one slot. Do not use the complaint text as the prompt.
4. \"Try again\" keeps the same draft and may change the seed. \"Make it better\" with no named slot: offer subject, style, framing, text, or new seed. Do not open a new interview.
5. A new subject is not an iterate. Follow freya://policy/drift-and-sessions.

Iterate request:
";

pub const PROMPT_VIDEO_ASSET: &str = "\
Guide a video, GIF, icon, logo, or other asset.

1. Lock the subject first. For GIF or video, the action is required; ask if it is missing. Duration and camera can default, and you should say the default.
2. Local motion is a worker GIF. With backend=local, omit modality or pass modality=gif. modality=video is rejected when the resolved target is local, including the omitted-backend default while the worker is reachable. Pass backend=cloud for cloud video.
3. Image-to-motion: generate_video does not send the existing frame. Describe that frame's subject in the prompt, then the motion and camera. Do not swap in a new subject.
4. Icons and logos: default square and say so. Keep quoted text in the prompt. Do not invent a brand name.
5. If the user mixed a still, a video, and a logo in one turn, do the first job and offer the others as choices.

Request:
";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetPref {
    Local,
    Cloud,
    Auto,
}

impl TargetPref {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "local" => Ok(Self::Local),
            "cloud" | "openrouter" => Ok(Self::Cloud),
            "auto" => Ok(Self::Auto),
            other => Err(format!(
                "generation target must be local, cloud, openrouter, or auto (got {other})"
            )),
        }
    }

    pub fn as_backend(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Cloud => "openrouter",
            Self::Auto => "auto",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTarget {
    pub backend: String,
    pub reason: String,
    pub fallback: bool,
}

/// Choose the backend string sent to freya-api.
///
/// `explicit` is the tool argument. `configured` is FREYA_MCP_GENERATE_BACKEND.
/// Health flags come from GET `/v1/health`: `diffusionWorker`, `openRouter`.
pub fn resolve_target(
    explicit: Option<&str>,
    configured: TargetPref,
    worker_ready: bool,
    cloud_ready: bool,
) -> Result<ResolvedTarget, String> {
    if let Some(raw) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        let pref = TargetPref::parse(raw)?;
        return match pref {
            TargetPref::Local if !worker_ready => Err(
                "backend=local was requested, but the local diffusion worker is not reachable. \
                 Start the worker, or pass backend=cloud to use OpenRouter. \
                 This call does not fall back to cloud."
                    .into(),
            ),
            TargetPref::Cloud if !cloud_ready => Err(
                "backend=cloud was requested, but OpenRouter is not configured. \
                 Configure cloud generation, or pass backend=local when the worker is reachable."
                    .into(),
            ),
            other => Ok(ResolvedTarget {
                backend: other.as_backend().into(),
                reason: format!("caller set backend={raw}"),
                fallback: false,
            }),
        };
    }

    match configured {
        TargetPref::Auto => Ok(ResolvedTarget {
            backend: "auto".into(),
            reason: "FREYA_MCP_GENERATE_BACKEND=auto; freya-api chooses the path".into(),
            fallback: false,
        }),
        TargetPref::Cloud => {
            if cloud_ready {
                Ok(ResolvedTarget {
                    backend: "openrouter".into(),
                    reason: "configured default is cloud".into(),
                    fallback: false,
                })
            } else if worker_ready {
                Ok(ResolvedTarget {
                    backend: "local".into(),
                    reason: "configured cloud default, but OpenRouter is not configured; using the reachable local worker".into(),
                    fallback: true,
                })
            } else {
                Err(
                    "cloud generation is the configured default, but OpenRouter is not configured \
                     and the local worker is not reachable."
                        .into(),
                )
            }
        }
        TargetPref::Local => {
            if worker_ready {
                Ok(ResolvedTarget {
                    backend: "local".into(),
                    reason: "local worker is reachable; omitted backend prefers local".into(),
                    fallback: false,
                })
            } else if cloud_ready {
                Ok(ResolvedTarget {
                    backend: "openrouter".into(),
                    reason: "local worker is not reachable; fell back to cloud".into(),
                    fallback: true,
                })
            } else {
                Err(
                    "local worker is not reachable and OpenRouter is not configured. \
                     Start the worker or configure cloud generation, then retry."
                        .into(),
                )
            }
        }
    }
}

/// Local motion is a worker GIF. Cloud keeps a video default when modality is omitted.
pub fn motion_modality(requested: Option<&str>, backend: &str) -> Result<String, String> {
    let local = backend == "local";
    let raw = requested.map(str::trim).filter(|s| !s.is_empty());
    match raw {
        None if local => Ok("gif".into()),
        None => Ok("video".into()),
        Some(value) => {
            let modality = value.to_ascii_lowercase();
            if modality != "gif" && modality != "video" {
                return Err(format!("modality must be gif or video (got {value})"));
            }
            if local && modality == "video" {
                return Err(
                    "local motion is a worker GIF. Pass modality=gif, or backend=cloud for video."
                        .into(),
                );
            }
            Ok(modality)
        }
    }
}

pub fn health_flags(health: &Value) -> (bool, bool) {
    let worker = health
        .get("diffusionWorker")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let cloud = health
        .get("openRouter")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    (worker, cloud)
}

/// Map Studio pin cards to the `loras` objects `/v1/generate` accepts.
/// `triggerWord` is omitted: the API does not read it on generate.
#[cfg(test)]
pub fn pins_to_loras(pins: &Value) -> Vec<Value> {
    let Some(items) = pins.as_array() else {
        return Vec::new();
    };
    items.iter().filter_map(pin_to_lora).collect()
}

#[cfg(test)]
fn pin_to_lora(pin: &Value) -> Option<Value> {
    let path = pin.get("path").and_then(|p| p.as_str()).unwrap_or("");
    // Studio accepts a path-only card. LoraIn still requires a name, so use the file stem.
    let name = pin
        .get("name")
        .and_then(|n| n.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| path_stem(path))?;
    let path_l = path.to_ascii_lowercase();
    if path_l.starts_with("checkpoints/") || path_l.starts_with("vae/") {
        return None;
    }
    let scale = pin.get("scale").and_then(|s| s.as_f64()).unwrap_or(1.0);
    let mut obj = serde_json::Map::new();
    obj.insert("name".into(), json!(name));
    obj.insert("scale".into(), json!(scale));
    if !path.trim().is_empty() {
        obj.insert("path".into(), json!(path));
    }
    if let Some(base) = pin.get("baseModel").and_then(|b| b.as_str()) {
        if !base.trim().is_empty() {
            obj.insert("baseModel".into(), json!(base));
        }
    }
    if let Some(id) = json_i64(pin.get("versionId")) {
        obj.insert("versionId".into(), json!(id));
    }
    if let Some(id) = json_i64(pin.get("modelId")) {
        obj.insert("modelId".into(), json!(id));
    }
    Some(Value::Object(obj))
}

pub(crate) fn path_stem(path: &str) -> Option<String> {
    // Separators follow the host. A backslash is part of a Unix file name.
    // `Path` drops a trailing separator, so reject that before taking the name.
    let path = path.trim();
    if path.is_empty() || path.ends_with('/') || (cfg!(windows) && path.ends_with('\\')) {
        return None;
    }
    let file = std::path::Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())?
        .trim();
    if file.is_empty() {
        return None;
    }
    let stem = file
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(file)
        .trim();
    if stem.is_empty() {
        None
    } else {
        Some(stem.to_string())
    }
}

#[cfg(test)]
fn json_i64(v: Option<&Value>) -> Option<i64> {
    let v = v?;
    v.as_i64()
        .or_else(|| v.as_u64().and_then(|n| i64::try_from(n).ok()))
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
}

pub fn pin_triggers(pins: &Value) -> Vec<String> {
    let Some(items) = pins.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for pin in items {
        let Some(raw) = pin.get("triggerWord").and_then(|t| t.as_str()) else {
            continue;
        };
        for part in raw.split(',') {
            let word = part.trim();
            if word.is_empty() {
                continue;
            }
            if !out
                .iter()
                .any(|have: &String| have.eq_ignore_ascii_case(word))
            {
                out.push(word.to_string());
            }
        }
    }
    out
}

fn trigger_present(prompt: &str, trigger: &str) -> bool {
    let hay = prompt.to_ascii_lowercase();
    let needle = trigger.to_ascii_lowercase();
    if needle.is_empty() {
        return true;
    }
    let mut from = 0;
    while let Some(rel) = hay[from..].find(&needle) {
        let start = from + rel;
        let end = start + needle.len();
        let before_ok = start == 0
            || !hay[..start]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric());
        let after_ok = end == hay.len()
            || !hay[end..]
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
        // `find` returns a char boundary. Step one full character so the next
        // slice cannot land inside a multi-byte letter.
        from = start + hay[start..].chars().next().map(char::len_utf8).unwrap_or(1);
        if from >= hay.len() {
            break;
        }
    }
    false
}

/// Append pin triggers the prompt does not already contain. Subject stays at the head.
pub fn append_missing_triggers(prompt: &str, triggers: &[String]) -> String {
    let mut out = prompt.to_string();
    for trigger in triggers {
        if trigger.is_empty() || trigger_present(&out, trigger) {
            continue;
        }
        if !out.is_empty() && !out.ends_with(' ') && !out.ends_with(',') {
            out.push_str(", ");
        } else if out.ends_with(',') {
            out.push(' ');
        }
        out.push_str(trigger);
    }
    out
}

pub fn attach_target_note(mut result: Value, target: &ResolvedTarget) -> Value {
    if let Some(obj) = result.as_object_mut() {
        obj.insert(
            "mcpTarget".into(),
            json!({
                "backend": target.backend,
                "reason": target.reason,
                "fallback": target.fallback,
            }),
        );
    }
    result
}

pub fn resource_catalog() -> &'static [(&'static str, &'static str, &'static str, &'static str)] {
    &[
        (
            "freya://policy/ask-or-proceed",
            "ask-or-proceed",
            "When to ask vs proceed",
            POLICY_ASK,
        ),
        (
            "freya://policy/slots",
            "slots",
            "Slot checklist",
            POLICY_SLOTS,
        ),
        (
            "freya://policy/pins-and-triggers",
            "pins-and-triggers",
            "Pins and trigger words",
            POLICY_PINS,
        ),
        (
            "freya://policy/drift-and-sessions",
            "drift-and-sessions",
            "Drift and fresh sessions",
            POLICY_DRIFT,
        ),
        (
            "freya://policy/generation-target",
            "generation-target",
            "Local vs cloud generation",
            POLICY_TARGET,
        ),
        (
            "freya://policy/job-mode",
            "job-mode",
            "Agent job packs",
            POLICY_JOB,
        ),
    ]
}

pub fn resource_body(uri: &str) -> Option<&'static str> {
    resource_catalog()
        .iter()
        .find(|(id, _, _, _)| *id == uri)
        .map(|(_, _, _, body)| *body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omitted_backend_prefers_local_when_worker_ready() {
        let t = resolve_target(None, TargetPref::Local, true, true).unwrap();
        assert_eq!(t.backend, "local");
        assert!(!t.fallback);
    }

    #[test]
    fn omitted_backend_falls_back_to_cloud_when_worker_down() {
        let t = resolve_target(None, TargetPref::Local, false, true).unwrap();
        assert_eq!(t.backend, "openrouter");
        assert!(t.fallback);
        assert!(t.reason.contains("fell back"));
    }

    #[test]
    fn explicit_local_does_not_fall_back() {
        let err = resolve_target(Some("local"), TargetPref::Local, false, true).unwrap_err();
        assert!(err.contains("does not fall back"));
    }

    #[test]
    fn explicit_cloud_requires_openrouter() {
        let err = resolve_target(Some("cloud"), TargetPref::Local, true, false).unwrap_err();
        assert!(err.contains("OpenRouter is not configured"));
        let t = resolve_target(Some("cloud"), TargetPref::Local, true, true).unwrap();
        assert_eq!(t.backend, "openrouter");
    }

    #[test]
    fn auto_leaves_choice_to_api() {
        let t = resolve_target(Some("auto"), TargetPref::Local, false, false).unwrap();
        assert_eq!(t.backend, "auto");
    }

    #[test]
    fn neither_target_errors() {
        let err = resolve_target(None, TargetPref::Local, false, false).unwrap_err();
        assert!(err.contains("not reachable"));
    }

    #[test]
    fn local_motion_defaults_to_gif_and_rejects_video() {
        assert_eq!(motion_modality(None, "local").unwrap(), "gif");
        assert_eq!(motion_modality(None, "openrouter").unwrap(), "video");
        assert_eq!(motion_modality(Some("gif"), "local").unwrap(), "gif");
        let err = motion_modality(Some("video"), "local").unwrap_err();
        assert!(err.contains("backend=cloud"));
    }

    #[test]
    fn pins_map_to_generate_loras_without_trigger_field() {
        let pins = json!([{
            "name": "example-style-pin",
            "path": "loras/example-style-pin.safetensors",
            "scale": 0.8,
            "baseModel": "example-base",
            "versionId": 11,
            "modelId": 7,
            "triggerWord": "example-trigger"
        }, {
            "name": "example-checkpoint",
            "path": "checkpoints/example.safetensors"
        }]);
        let loras = pins_to_loras(&pins);
        assert_eq!(loras.len(), 1);
        assert_eq!(loras[0]["name"], "example-style-pin");
        assert_eq!(loras[0]["scale"], 0.8);
        assert!(loras[0].get("triggerWord").is_none());
        let path_only = pins_to_loras(&json!([{
            "path": "loras/example-style-pin.safetensors",
            "scale": 1.0
        }]));
        assert_eq!(path_only.len(), 1);
        assert_eq!(path_only[0]["name"], "example-style-pin");
        assert_eq!(path_only[0]["path"], "loras/example-style-pin.safetensors");
        assert_eq!(pin_triggers(&pins), vec!["example-trigger".to_string()]);
    }

    #[test]
    fn path_stem_uses_host_path_separators() {
        assert_eq!(
            path_stem("loras/example-style-pin.safetensors").as_deref(),
            Some("example-style-pin")
        );
        assert_eq!(
            path_stem("  loras/example-style-pin.safetensors  ").as_deref(),
            Some("example-style-pin")
        );
        assert_eq!(path_stem("loras/").as_deref(), None);
        assert_eq!(path_stem("").as_deref(), None);
        assert_eq!(path_stem("   ").as_deref(), None);
        if cfg!(windows) {
            assert_eq!(
                path_stem(r"loras\example-style-pin.safetensors").as_deref(),
                Some("example-style-pin")
            );
        } else {
            assert_eq!(
                path_stem("loras/weird\\name.safetensors").as_deref(),
                Some("weird\\name")
            );
        }
    }

    #[test]
    fn missing_trigger_is_appended_after_subject() {
        let prompt = append_missing_triggers(
            "example-red-fox on a mossy log",
            &["example-trigger".into()],
        );
        assert!(prompt.starts_with("example-red-fox"));
        assert!(prompt.contains("example-trigger"));
        let again = append_missing_triggers(&prompt, &["example-trigger".into()]);
        assert_eq!(again, prompt);
        let cathedral = append_missing_triggers("cathedral at sunset", &["cat".into()]);
        assert_eq!(cathedral, "cathedral at sunset, cat");
        let accented = append_missing_triggers("café on a table", &["é".into()]);
        assert_eq!(accented, "café on a table, é");
        let already = append_missing_triggers("café, é", &["é".into()]);
        assert_eq!(already, "café, é");
    }

    #[test]
    fn policy_text_stays_generic() {
        for (_, _, _, body) in resource_catalog() {
            assert!(!body.contains("civitai.com/models"));
        }
        assert!(POLICY_SLOTS.contains("example-red-fox"));
        assert!(resource_body("freya://policy/slots").is_some());
        assert!(resource_body("freya://policy/job-mode").is_some());
        assert!(resource_body("freya://policy/missing").is_none());
        assert!(POLICY_JOB.contains("loras: []"));
        assert!(!POLICY_JOB.contains("civitai.com/models"));
    }

    #[test]
    fn omitted_loras_is_job_mode_error() {
        let empty: [u8; 0] = [];
        assert!(require_explicit_loras::<u8>(None).is_err());
        assert!(require_explicit_loras(Some(empty.as_slice())).is_ok());
        assert!(require_explicit_loras(Some([1].as_slice())).is_ok());
    }

    #[test]
    fn omitted_enhance_is_off() {
        assert_eq!(mcp_enhance(None), "off");
        assert_eq!(mcp_enhance(Some("")), "off");
        assert_eq!(mcp_enhance(Some("on")), "on");
        assert_eq!(mcp_enhance(Some(" auto ")), "auto");
    }
}
