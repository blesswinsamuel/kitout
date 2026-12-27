//! Harness-specific config merge builders (one function per harness).

use serde_json::{Value, json};

use crate::config::ProviderApi;
use crate::merge::MergeOp;

use super::{Entry, literal, secret, text};

pub(super) fn claude_code(entry: &Entry) -> Vec<MergeOp> {
    let provider = entry.provider;
    let mut ops = vec![text(
        &["env", "ANTHROPIC_BASE_URL"],
        provider.base_url.clone(),
    )];
    if let Some(key) = &provider.api_key {
        ops.push(secret(&["env", "ANTHROPIC_AUTH_TOKEN"], key));
    }
    if let Some(model) = entry.model {
        ops.push(text(&["model"], model));
    }
    for slot in crate::agents::CLAUDE_CODE_MODEL_SLOTS {
        if let Some(model) = entry.slots.get(slot.key) {
            let env = slot.target.strip_prefix("env.").unwrap_or(slot.target);
            ops.push(text(&["env", env], model.clone()));
        }
    }
    ops
}

pub(super) fn codex(entries: &[Entry], default: Option<&Entry>) -> Vec<MergeOp> {
    let mut ops = Vec::new();
    for entry in entries {
        let provider = entry.provider;
        ops.push(text(
            &["model_providers", entry.id, "name"],
            entry.display.clone(),
        ));
        ops.push(text(
            &["model_providers", entry.id, "base_url"],
            provider.base_url.clone(),
        ));
        let wire_api = match provider.api {
            ProviderApi::OpenAiResponses => "responses",
            _ => "chat",
        };
        ops.push(text(&["model_providers", entry.id, "wire_api"], wire_api));
        if let Some(key) = &provider.api_key {
            ops.push(secret(
                &["model_providers", entry.id, "experimental_bearer_token"],
                key,
            ));
        }
        // A profile per provider with a model lets `codex --profile <id>` switch.
        if let Some(model) = entry.model {
            ops.push(text(&["profiles", entry.id, "model_provider"], entry.id));
            ops.push(text(&["profiles", entry.id, "model"], model));
        }
    }
    if let Some(entry) = default {
        ops.push(text(&["model_provider"], entry.id));
        if let Some(model) = entry.model {
            ops.push(text(&["model"], model));
        }
    }
    ops
}

pub(super) fn opencode(entries: &[Entry], default: Option<&Entry>) -> Vec<MergeOp> {
    let mut ops = Vec::new();
    for entry in entries {
        let provider = entry.provider;
        let npm = match provider.api {
            ProviderApi::OpenAi => "@ai-sdk/openai-compatible",
            ProviderApi::OpenAiResponses => "@ai-sdk/openai",
            ProviderApi::Anthropic => "@ai-sdk/anthropic",
            ProviderApi::Google => "@ai-sdk/google",
        };
        ops.push(text(&["provider", entry.id, "npm"], npm));
        ops.push(text(&["provider", entry.id, "name"], entry.display.clone()));
        ops.push(text(
            &["provider", entry.id, "options", "baseURL"],
            provider.base_url.clone(),
        ));
        if let Some(key) = &provider.api_key {
            ops.push(secret(&["provider", entry.id, "options", "apiKey"], key));
        }
    }
    for entry in entries {
        for slot in crate::agents::OPENCODE_MODEL_SLOTS {
            if let Some(model) = entry.slots.get(slot.key) {
                ops.push(text(&[slot.target], format!("{}/{}", entry.id, model)));
            }
        }
        for (agent, model) in entry.agents {
            ops.push(text(
                &["agents", agent, "model"],
                format!("{}/{}", entry.id, model),
            ));
        }
    }
    if let Some(entry) = default
        && let Some(model) = entry.model
    {
        ops.push(text(&["model"], format!("{}/{}", entry.id, model)));
    }
    ops
}

pub(super) fn pi(entries: &[Entry]) -> Vec<MergeOp> {
    let mut ops = Vec::new();
    for entry in entries {
        let provider = entry.provider;
        let api = match provider.api {
            ProviderApi::OpenAi => "openai-completions",
            ProviderApi::OpenAiResponses => "openai-responses",
            ProviderApi::Anthropic => "anthropic-messages",
            ProviderApi::Google => "google-generative-ai",
        };
        ops.push(text(
            &["providers", entry.id, "name"],
            entry.display.clone(),
        ));
        ops.push(text(
            &["providers", entry.id, "baseUrl"],
            provider.base_url.clone(),
        ));
        ops.push(text(&["providers", entry.id, "api"], api));
        if let Some(key) = &provider.api_key {
            ops.push(secret(&["providers", entry.id, "apiKey"], key));
        }
        if let Some(model) = entry.model {
            ops.push(literal(
                &["providers", entry.id, "models"],
                json!([{ "id": model }]),
            ));
        }
    }
    ops
}

pub(super) fn hermes(entry: &Entry) -> Vec<MergeOp> {
    let provider = entry.provider;
    let api_mode = match provider.api {
        ProviderApi::OpenAi => "chat_completions",
        ProviderApi::OpenAiResponses => "codex_responses",
        ProviderApi::Anthropic => "anthropic_messages",
        ProviderApi::Google => "google_generative_ai",
    };
    let mut ops = vec![
        text(&["model", "provider"], "custom"),
        text(&["model", "base_url"], provider.base_url.clone()),
        text(&["model", "api_mode"], api_mode),
    ];
    if let Some(model) = entry.model {
        ops.push(text(&["model", "default"], model));
    }
    if let Some(key) = &provider.api_key {
        ops.push(secret(&["model", "api_key"], key));
    }
    ops
}

pub(super) fn openclaw(entries: &[Entry], default: Option<&Entry>) -> Vec<MergeOp> {
    let mut ops = Vec::new();
    for entry in entries {
        let provider = entry.provider;
        let api = match provider.api {
            ProviderApi::OpenAi => "openai-completions",
            ProviderApi::OpenAiResponses => "openai-responses",
            ProviderApi::Anthropic => "anthropic-messages",
            ProviderApi::Google => "google-generative-ai",
        };
        ops.push(text(
            &["models", "providers", entry.id, "baseUrl"],
            provider.base_url.clone(),
        ));
        ops.push(text(&["models", "providers", entry.id, "api"], api));
        if let Some(key) = &provider.api_key {
            ops.push(secret(&["models", "providers", entry.id, "apiKey"], key));
        }
        let mut models = Vec::new();
        for model in entry
            .model
            .into_iter()
            .chain(entry.fallbacks.iter().map(String::as_str))
            .chain(entry.agents.values().map(String::as_str))
        {
            if !models.contains(&model) {
                models.push(model);
            }
        }
        if !models.is_empty() {
            let items: Vec<Value> = models
                .into_iter()
                .map(|model| json!({ "id": model, "name": model }))
                .collect();
            ops.push(literal(
                &["models", "providers", entry.id, "models"],
                Value::Array(items),
            ));
        }
        for (agent, model) in entry.agents {
            ops.push(text(
                &["agents", "entries", agent, "model"],
                format!("{}/{}", entry.id, model),
            ));
        }
    }
    if let Some(entry) = default {
        if let Some(model) = entry.model {
            ops.push(text(
                &["agents", "defaults", "model", "primary"],
                format!("{}/{}", entry.id, model),
            ));
        }
        if !entry.fallbacks.is_empty() {
            let fallbacks: Vec<String> = entry
                .fallbacks
                .iter()
                .map(|model| format!("{}/{}", entry.id, model))
                .collect();
            ops.push(literal(
                &["agents", "defaults", "model", "fallbacks"],
                json!(fallbacks),
            ));
        }
    }
    ops
}
