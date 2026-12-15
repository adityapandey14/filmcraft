//! The model providers: what each needs, the HTTP request each takes and how to read its answer.
//! Nothing here touches the network ([`crate::native`] sends the requests), so requests and
//! answers are tested without one.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{AiError, Result};

/// Where a plan comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProviderKind {
    /// The built-in planner: no model, no network.
    Builtin,
    /// Apple Intelligence: Apple's on-device foundation model and Vision, through the
    /// `filmcraft-apple-ai` helper (macOS 26 or later on Apple silicon).
    Apple,
    /// A model served by Ollama on this computer (or another the user names).
    Ollama,
    /// Google Gemini (API key).
    Gemini,
    /// Anthropic Claude (API key).
    Claude,
    /// OpenAI (API key).
    #[serde(rename = "openai")]
    OpenAi,
    /// Any server that speaks OpenAI's chat completions API: LM Studio, OpenRouter, Groq, Mistral,
    /// DeepSeek, Together, a vLLM server… (base URL, model, and a key if it needs one).
    #[serde(rename = "openaiCompatible")]
    OpenAiCompatible,
}

/// What the app shows about a provider.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInfo {
    pub id: &'static str,
    pub kind: ProviderKind,
    pub name: &'static str,
    pub default_model: &'static str,
    /// Suggested models, best first.
    pub models: &'static [&'static str],
    pub needs_key: bool,
    /// Environment variables read for the key (first set wins).
    pub key_env: &'static [&'static str],
    /// Runs on this computer: the footage summary and frames never leave it.
    pub on_device: bool,
    /// Can look at frames (sent as small stills).
    pub vision: bool,
    pub default_base_url: Option<&'static str>,
    pub note: &'static str,
}

/// All providers, in menu order.
pub fn providers() -> Vec<ProviderInfo> {
    vec![
        ProviderInfo {
            id: "builtin",
            kind: ProviderKind::Builtin,
            name: "Built-in (no AI model)",
            default_model: "",
            models: &[],
            needs_key: false,
            key_env: &[],
            on_device: true,
            vision: false,
            default_base_url: None,
            note: "Rule-based editor: always available, offline, the same result every time",
        },
        ProviderInfo {
            id: "apple",
            kind: ProviderKind::Apple,
            name: "Apple Intelligence (on device)",
            default_model: "system",
            models: &["system"],
            needs_key: false,
            key_env: &[],
            on_device: true,
            vision: true,
            default_base_url: None,
            note: "Apple's on-device model plans the edit and Apple Vision labels the frames. Needs macOS 26 or later, Apple silicon, Apple Intelligence turned on, and the filmcraft-apple-ai helper",
        },
        ProviderInfo {
            id: "ollama",
            kind: ProviderKind::Ollama,
            name: "Ollama (local model)",
            default_model: "gemma3",
            models: &["gemma3", "gemma3:27b", "qwen2.5vl", "llama3.2-vision", "llava"],
            needs_key: false,
            key_env: &["OLLAMA_API_KEY"],
            on_device: true,
            vision: true,
            default_base_url: Some("http://127.0.0.1:11434"),
            note: "Any model you pulled with `ollama pull`; a vision model also looks at the frames",
        },
        ProviderInfo {
            id: "gemini",
            kind: ProviderKind::Gemini,
            name: "Google Gemini",
            default_model: "gemini-4-hydrogen",
            models: &["gemini-4-hydrogen", "gemini-4-neon", "gemini-4-carbon", "gemini-3.5-flash-lite"],
            needs_key: true,
            key_env: &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
            on_device: false,
            vision: true,
            default_base_url: Some("https://generativelanguage.googleapis.com/v1beta"),
            note: "API key from Google AI Studio",
        },
        ProviderInfo {
            id: "claude",
            kind: ProviderKind::Claude,
            name: "Anthropic Claude",
            default_model: "claude-sonnet-5-5",
            models: &["claude-sonnet-5-5", "claude-opus-5-5", "claude-haiku-5-5"],
            needs_key: true,
            key_env: &["ANTHROPIC_API_KEY", "CLAUDE_API_KEY"],
            on_device: false,
            vision: true,
            default_base_url: Some("https://api.anthropic.com/v1"),
            note: "API key from the Claude Console",
        },
        ProviderInfo {
            id: "openai",
            kind: ProviderKind::OpenAi,
            name: "OpenAI (ChatGPT)",
            default_model: "gpt-6.2-sol",
            models: &["gpt-6.2-sol", "gpt-6.3-astra", "gpt-6.1-terra", "gpt-6-luna"],
            needs_key: true,
            key_env: &["OPENAI_API_KEY"],
            on_device: false,
            vision: true,
            default_base_url: Some("https://api.openai.com/v1"),
            note: "API key from the OpenAI platform",
        },
        ProviderInfo {
            id: "openai-compatible",
            kind: ProviderKind::OpenAiCompatible,
            name: "Other (OpenAI-compatible server)",
            default_model: "",
            models: &[],
            needs_key: false,
            key_env: &["OPENAI_COMPATIBLE_API_KEY"],
            on_device: false,
            vision: true,
            default_base_url: Some("http://127.0.0.1:1234/v1"),
            note: "LM Studio, OpenRouter, Groq, Mistral, DeepSeek, Together, vLLM…: give the base URL, the model and a key if it needs one",
        },
    ]
}

/// The provider with this id (`builtin`, `apple`, `ollama`, `gemini`, `claude`, `openai`,
/// `openai-compatible`; also `google`, `anthropic`, `chatgpt`, `local`, `other`).
pub fn find(id: &str) -> Option<ProviderInfo> {
    let n = id.trim().to_ascii_lowercase().replace(['_', ' '], "-");
    let n = match n.as_str() {
        "google" | "google-gemini" => "gemini",
        "anthropic" | "anthropic-claude" => "claude",
        "chatgpt" | "gpt" | "open-ai" => "openai",
        "apple-intelligence" | "on-device" | "ondevice" | "foundation-models" => "apple",
        "local" | "none" | "rules" | "heuristic" | "offline" => "builtin",
        "other" | "compatible" | "openaicompatible" | "lmstudio" | "lm-studio" | "openrouter" | "groq" => "openai-compatible",
        x => x,
    };
    providers().into_iter().find(|p| p.id == n)
}

/// Everything needed to call one provider. Built by the caller from settings and environment.
#[derive(Clone, Debug, Default)]
pub struct ProviderConfig {
    pub model: String,
    pub api_key: Option<String>,
    pub base_url: Option<String>,
}

/// One image sent with the prompt.
#[derive(Clone, Debug)]
pub struct Image {
    pub mime: &'static str,
    pub base64: String,
    /// Which shot it shows (`c1s3`).
    pub label: String,
}

/// An HTTP request, ready to send.
#[derive(Clone, Debug)]
pub struct HttpRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Value,
}

impl HttpRequest {
    /// The headers with any secret masked, for logs and errors.
    pub fn redacted_headers(&self) -> Vec<(String, String)> {
        self.headers
            .iter()
            .map(|(k, v)| {
                let secret = ["authorization", "x-api-key", "x-goog-api-key", "api-key"].contains(&k.to_ascii_lowercase().as_str());
                (k.clone(), if secret { "•••".into() } else { v.clone() })
            })
            .collect()
    }
}

/// Most tokens a model may answer with.
pub const MAX_OUTPUT_TOKENS: u32 = 8192;

fn base(info: &ProviderInfo, cfg: &ProviderConfig) -> String {
    cfg.base_url.as_deref().filter(|b| !b.trim().is_empty()).or(info.default_base_url).unwrap_or_default().trim_end_matches('/').to_string()
}

fn model(info: &ProviderInfo, cfg: &ProviderConfig) -> Result<String> {
    let m = if cfg.model.trim().is_empty() { info.default_model } else { cfg.model.trim() };
    if m.is_empty() {
        return Err(AiError::NotConfigured(format!("{}: choose a model", info.name)));
    }
    Ok(m.to_string())
}

fn key(info: &ProviderInfo, cfg: &ProviderConfig) -> Result<Option<String>> {
    let k = cfg.api_key.as_deref().map(str::trim).filter(|k| !k.is_empty()).map(str::to_string);
    if info.needs_key && k.is_none() {
        return Err(AiError::NotConfigured(format!(
            "{}: no API key. Add it in Sequence ▸ AI Auto Edit ▸ AI Providers…, or set {} before starting FilmCraft",
            info.name,
            info.key_env.join(" or ")
        )));
    }
    Ok(k)
}

/// The HTTP request that asks `info` for a plan. Images go along when the provider can see.
pub fn build_request(info: &ProviderInfo, cfg: &ProviderConfig, system: &str, user: &str, images: &[Image]) -> Result<HttpRequest> {
    let images: &[Image] = if info.vision { images } else { &[] };
    let model = model(info, cfg)?;
    let key = key(info, cfg)?;
    let base = base(info, cfg);
    let json_headers = || vec![("content-type".to_string(), "application/json".to_string())];
    match info.kind {
        ProviderKind::Builtin | ProviderKind::Apple => Err(AiError::NotConfigured(format!("{} is not called over HTTP", info.name))),
        ProviderKind::Gemini => {
            let mut parts = vec![json!({"text": user})];
            for im in images {
                parts.push(json!({"text": format!("Frame of shot {}:", im.label)}));
                parts.push(json!({"inline_data": {"mime_type": im.mime, "data": im.base64}}));
            }
            let mut headers = json_headers();
            headers.push(("x-goog-api-key".into(), key.unwrap_or_default()));
            Ok(HttpRequest {
                url: format!("{base}/models/{model}:generateContent"),
                headers,
                body: json!({
                    "systemInstruction": {"parts": [{"text": system}]},
                    "contents": [{"role": "user", "parts": parts}],
                    "generationConfig": {"responseMimeType": "application/json", "maxOutputTokens": MAX_OUTPUT_TOKENS},
                }),
            })
        }
        ProviderKind::Claude => {
            let mut content = Vec::new();
            for im in images {
                content.push(json!({"type": "text", "text": format!("Frame of shot {}:", im.label)}));
                content.push(json!({"type": "image", "source": {"type": "base64", "media_type": im.mime, "data": im.base64}}));
            }
            content.push(json!({"type": "text", "text": user}));
            let mut headers = json_headers();
            headers.push(("x-api-key".into(), key.unwrap_or_default()));
            headers.push(("anthropic-version".into(), "2023-06-01".into()));
            Ok(HttpRequest {
                url: format!("{base}/messages"),
                headers,
                body: json!({"model": model, "max_tokens": MAX_OUTPUT_TOKENS, "system": system, "messages": [{"role": "user", "content": content}]}),
            })
        }
        ProviderKind::OpenAi => {
            // the Responses API
            let mut content = vec![json!({"type": "input_text", "text": user})];
            for im in images {
                content.push(json!({"type": "input_text", "text": format!("Frame of shot {}:", im.label)}));
                content.push(json!({"type": "input_image", "image_url": format!("data:{};base64,{}", im.mime, im.base64)}));
            }
            let mut headers = json_headers();
            headers.push(("authorization".into(), format!("Bearer {}", key.unwrap_or_default())));
            Ok(HttpRequest {
                url: format!("{base}/responses"),
                headers,
                body: json!({
                    "model": model,
                    "instructions": system,
                    "input": [{"role": "user", "content": content}],
                    "max_output_tokens": MAX_OUTPUT_TOKENS,
                    "text": {"format": {"type": "json_object"}},
                }),
            })
        }
        ProviderKind::OpenAiCompatible => {
            if cfg.base_url.as_deref().is_none_or(|b| b.trim().is_empty()) && cfg.model.trim().is_empty() {
                return Err(AiError::NotConfigured("Other (OpenAI-compatible): give the server's base URL and a model".into()));
            }
            let mut content = vec![json!({"type": "text", "text": user})];
            for im in images {
                content.push(json!({"type": "image_url", "image_url": {"url": format!("data:{};base64,{}", im.mime, im.base64)}}));
            }
            let mut headers = json_headers();
            if let Some(k) = key {
                headers.push(("authorization".into(), format!("Bearer {k}")));
            }
            Ok(HttpRequest {
                url: format!("{base}/chat/completions"),
                headers,
                body: json!({
                    "model": model,
                    "messages": [{"role": "system", "content": system}, {"role": "user", "content": content}],
                    "max_tokens": MAX_OUTPUT_TOKENS,
                    "stream": false,
                }),
            })
        }
        ProviderKind::Ollama => {
            let mut headers = json_headers();
            if let Some(k) = key {
                headers.push(("authorization".into(), format!("Bearer {k}")));
            }
            let mut user_msg = json!({"role": "user", "content": user});
            if !images.is_empty() {
                user_msg["images"] = json!(images.iter().map(|i| i.base64.clone()).collect::<Vec<_>>());
            }
            Ok(HttpRequest {
                url: format!("{base}/api/chat"),
                headers,
                body: json!({
                    "model": model,
                    "messages": [{"role": "system", "content": system}, user_msg],
                    "stream": false,
                    "format": "json",
                    "options": {"num_ctx": 32768, "temperature": 0.4},
                }),
            })
        }
    }
}

/// The text of a provider's answer, or its own error message.
pub fn parse_response(kind: ProviderKind, status: u16, body: &Value) -> Result<String> {
    if !(200..300).contains(&status) || body.get("error").is_some_and(|e| !e.is_null()) {
        let msg = body
            .pointer("/error/message")
            .and_then(Value::as_str)
            .or_else(|| body.get("error").and_then(Value::as_str))
            .or_else(|| body.get("message").and_then(Value::as_str))
            .unwrap_or("no details");
        let hint = match status {
            401 | 403 => " (check the API key)",
            404 => " (check the model name and the server address)",
            429 => " (rate limit or quota reached; try again later or another model)",
            _ => "",
        };
        return Err(AiError::Request(format!("HTTP {status}: {msg}{hint}")));
    }
    let text = match kind {
        ProviderKind::Gemini => body
            .pointer("/candidates/0/content/parts")
            .and_then(Value::as_array)
            .map(|parts| parts.iter().filter_map(|p| p.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("")),
        ProviderKind::Claude => body.get("content").and_then(Value::as_array).map(|parts| {
            parts
                .iter()
                .filter(|p| p.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|p| p.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("")
        }),
        ProviderKind::OpenAi => body.get("output_text").and_then(Value::as_str).map(str::to_string).or_else(|| {
            body.get("output").and_then(Value::as_array).map(|items| {
                items
                    .iter()
                    .filter_map(|it| it.get("content").and_then(Value::as_array))
                    .flatten()
                    .filter(|c| c.get("type").and_then(Value::as_str) == Some("output_text"))
                    .filter_map(|c| c.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("")
            })
        }),
        ProviderKind::OpenAiCompatible => body.pointer("/choices/0/message/content").and_then(Value::as_str).map(str::to_string),
        ProviderKind::Ollama => body.pointer("/message/content").and_then(Value::as_str).map(str::to_string),
        ProviderKind::Builtin | ProviderKind::Apple => None,
    };
    match text {
        Some(t) if !t.trim().is_empty() => Ok(t),
        _ => {
            let why = body
                .pointer("/candidates/0/finishReason")
                .or_else(|| body.get("stop_reason"))
                .or_else(|| body.pointer("/incomplete_details/reason"))
                .and_then(Value::as_str)
                .map(|r| format!(" (finish reason: {r})"))
                .unwrap_or_default();
            Err(AiError::BadAnswer(format!("the model answered with no text{why}")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(key: Option<&str>) -> ProviderConfig {
        ProviderConfig { model: String::new(), api_key: key.map(str::to_string), base_url: None }
    }

    #[test]
    fn cloud_providers_need_a_key_and_never_put_it_in_the_url() {
        for id in ["gemini", "claude", "openai"] {
            let info = find(id).unwrap_or_else(|| panic!("{id}"));
            assert!(matches!(build_request(&info, &cfg(None), "s", "u", &[]), Err(AiError::NotConfigured(_))), "{id}");
            let r = build_request(&info, &cfg(Some("sk-secret")), "s", "u", &[]).unwrap_or_else(|e| panic!("{id}: {e}"));
            assert!(!r.url.contains("sk-secret"), "{id}");
            assert!(r.headers.iter().any(|(_, v)| v.contains("sk-secret")), "{id}");
            assert!(r.redacted_headers().iter().all(|(_, v)| !v.contains("sk-secret")), "{id}");
            assert!(r.url.starts_with("https://"), "{id}");
        }
    }

    #[test]
    fn images_go_only_to_providers_that_can_see() {
        let im = Image { mime: "image/png", base64: "AAAA".into(), label: "c1s1".into() };
        let info = find("claude").unwrap_or_else(|| panic!("claude"));
        let r = build_request(&info, &cfg(Some("k")), "s", "u", std::slice::from_ref(&im)).unwrap_or_else(|e| panic!("{e}"));
        assert!(r.body.to_string().contains("AAAA"));
        let mut blind = find("ollama").unwrap_or_else(|| panic!("ollama"));
        blind.vision = false;
        let r = build_request(&blind, &cfg(None), "s", "u", &[im]).unwrap_or_else(|e| panic!("{e}"));
        assert!(!r.body.to_string().contains("AAAA"));
    }

    #[test]
    fn answers_are_read_from_each_api_shape() {
        let cases = [
            (ProviderKind::Gemini, json!({"candidates":[{"content":{"parts":[{"text":"{\"a\":"},{"text":"1}"}]}}]})),
            (ProviderKind::Claude, json!({"content":[{"type":"text","text":"{\"a\":1}"}]})),
            (ProviderKind::OpenAi, json!({"output":[{"type":"message","content":[{"type":"output_text","text":"{\"a\":1}"}]}]})),
            (ProviderKind::OpenAiCompatible, json!({"choices":[{"message":{"content":"{\"a\":1}"}}]})),
            (ProviderKind::Ollama, json!({"message":{"content":"{\"a\":1}"}})),
        ];
        for (kind, body) in cases {
            assert_eq!(parse_response(kind, 200, &body).ok().as_deref(), Some("{\"a\":1}"), "{kind:?}");
        }
        let e = parse_response(ProviderKind::Claude, 401, &json!({"error":{"message":"invalid x-api-key"}}));
        assert!(matches!(e, Err(AiError::Request(m)) if m.contains("invalid x-api-key") && m.contains("API key")));
    }

    #[test]
    fn provider_names_have_friendly_aliases() {
        assert_eq!(find("Google").map(|p| p.id), Some("gemini"));
        assert_eq!(find("ChatGPT").map(|p| p.id), Some("openai"));
        assert_eq!(find("anthropic").map(|p| p.id), Some("claude"));
        assert_eq!(find("on-device").map(|p| p.id), Some("apple"));
        assert_eq!(find("lm studio").map(|p| p.id), Some("openai-compatible"));
    }
}
