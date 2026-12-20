//! Provider adapters: translate a provider + harness choice into key-level
//! merge specs for each harness's config file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Value, json};

use crate::agents::{HarnessEntryState, harness_spec};
use crate::config::{Harness, Provider, ProviderApi};
use crate::merge::{self, MergeFormat, MergeOp, MergeSpec, MergeValue};
use crate::state::{Entry as StateEntry, State};

/// A config file a provider is merged into.
#[derive(Debug, Clone)]
pub struct PlannedFile {
    pub path: PathBuf,
    pub spec: MergeSpec,
}

/// A provider and its models found in a harness's config file on disk.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExistingProvider {
    pub id: String,
    pub base_url: Option<String>,
    pub models: Vec<String>,
    pub is_default: bool,
    /// Whether kitout manages this provider's keys, they drifted, or they are
    /// someone else's config.
    pub state: HarnessEntryState,
}

fn literal(path: &[&str], value: Value) -> MergeOp {
    MergeOp {
        path: path.iter().map(|s| (*s).to_string()).collect(),
        value: MergeValue::Literal(value),
    }
}

fn text(path: &[&str], value: impl Into<String>) -> MergeOp {
    literal(path, Value::String(value.into()))
}

fn secret(path: &[&str], reference: &str) -> MergeOp {
    MergeOp {
        path: path.iter().map(|s| (*s).to_string()).collect(),
        value: MergeValue::Secret(reference.to_string()),
    }
}

struct Entry<'a> {
    id: &'a str,
    provider: &'a Provider,
    display: String,
    model: Option<&'a str>,
    slots: &'a BTreeMap<String, String>,
    agents: &'a BTreeMap<String, String>,
    fallbacks: &'a [String],
}

/// Plans the config edits for `harness` using every provider configured in
/// `settings.providers`. Returns a human-readable reason on failure.
pub fn plan(
    harness: &str,
    settings: &Harness,
    providers: &BTreeMap<String, Provider>,
    home: &Path,
    config_home: &Path,
) -> Result<Vec<PlannedFile>, String> {
    let spec = harness_spec(harness).ok_or_else(|| {
        format!(
            "agents: harness {harness} is not a known harness, so it cannot configure a provider"
        )
    })?;
    if spec.provider_config.is_none() {
        return Err(format!(
            "agents: harness {harness} does not support provider configuration in kitout"
        ));
    }
    if settings.providers.is_empty() {
        return Ok(Vec::new());
    }
    if !spec.multi_provider && settings.providers.len() > 1 {
        return Err(format!(
            "agents: harness {harness} supports only one provider"
        ));
    }
    let mut entries = Vec::with_capacity(settings.providers.len());
    for (id, configured) in &settings.providers {
        let provider = providers
            .get(id)
            .ok_or_else(|| format!("agents: harness {harness} uses unknown provider {id:?}"))?;
        if !spec.provider_apis.contains(&provider.api) {
            let supported: Vec<&str> = spec.provider_apis.iter().map(|a| a.as_str()).collect();
            return Err(format!(
                "agents: harness {harness} does not support provider api {} (supported: {})",
                provider.api.as_str(),
                supported.join(", ")
            ));
        }
        entries.push(Entry {
            id,
            provider,
            display: provider.name.clone().unwrap_or_else(|| id.clone()),
            model: configured.model.as_deref(),
            slots: &configured.slots,
            agents: &configured.agents,
            fallbacks: &configured.fallbacks,
        });
    }
    let default = match settings.default.as_deref() {
        Some(id) => Some(entries.iter().find(|entry| entry.id == id).ok_or_else(|| {
            format!("agents: harness {harness} default provider {id:?} is not configured for it")
        })?),
        None if entries.len() == 1 => entries.first(),
        None => None,
    };

    let files = match harness {
        "claude-code" => vec![file(
            home.join(".claude/settings.json"),
            MergeFormat::Jsonc,
            claude_code(&entries[0]),
        )],
        "codex" => vec![file(
            home.join(".codex/config.toml"),
            MergeFormat::Toml,
            codex(&entries, default),
        )],
        "opencode" => {
            let dir = config_home.join("opencode");
            let jsonc = dir.join("opencode.jsonc");
            let json = dir.join("opencode.json");
            if jsonc.exists() && json.exists() {
                return Err(
                    "agents: opencode has both opencode.json and opencode.jsonc; keep only one"
                        .into(),
                );
            }
            let path = if jsonc.exists() { jsonc } else { json };
            vec![file(path, MergeFormat::Jsonc, opencode(&entries, default))]
        }
        "pi" => {
            let mut files = vec![file(
                home.join(".pi/agent/models.json"),
                MergeFormat::Jsonc,
                pi(&entries),
            )];
            if let Some(entry) = default {
                let mut ops = vec![text(&["defaultProvider"], entry.id)];
                if let Some(model) = entry.model {
                    ops.push(text(&["defaultModel"], model));
                }
                files.push(file(
                    home.join(".pi/agent/settings.json"),
                    MergeFormat::Jsonc,
                    ops,
                ));
            }
            files
        }
        "hermes" => vec![file(
            home.join(".hermes/config.yaml"),
            MergeFormat::Yaml,
            hermes(&entries[0]),
        )],
        "openclaw" => vec![file(
            home.join(".openclaw/openclaw.json"),
            MergeFormat::Jsonc,
            openclaw(&entries, default),
        )],
        _ => {
            return Err(format!(
                "agents: harness {harness} does not support provider configuration in kitout"
            ));
        }
    };
    Ok(files)
}

fn file(path: PathBuf, format: MergeFormat, ops: Vec<MergeOp>) -> PlannedFile {
    PlannedFile {
        path,
        spec: MergeSpec { format, ops },
    }
}

fn claude_code(entry: &Entry) -> Vec<MergeOp> {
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

fn codex(entries: &[Entry], default: Option<&Entry>) -> Vec<MergeOp> {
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

fn opencode(entries: &[Entry], default: Option<&Entry>) -> Vec<MergeOp> {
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

fn pi(entries: &[Entry]) -> Vec<MergeOp> {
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

fn hermes(entry: &Entry) -> Vec<MergeOp> {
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

fn openclaw(entries: &[Entry], default: Option<&Entry>) -> Vec<MergeOp> {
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

/// Lists the providers and models already configured in `harness`'s config
/// file(s) on disk, marking whether kitout manages them.
pub fn existing(
    harness: &str,
    home: &Path,
    config_home: &Path,
    state: &State,
) -> Vec<ExistingProvider> {
    match harness {
        "claude-code" => existing_claude_code(home, state),
        "codex" => existing_codex(home, state),
        "opencode" => existing_opencode(config_home, state),
        "pi" => existing_pi(home, state),
        "hermes" => existing_hermes(home, state),
        "openclaw" => existing_openclaw(home, state),
        _ => Vec::new(),
    }
}

struct DiskConfig {
    doc: Value,
    keys: BTreeMap<String, String>,
}

impl DiskConfig {
    fn load(path: &Path, format: MergeFormat, state: &State) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        let doc = merge::parse_doc(&text, format).ok()?;
        let keys = match state.files.get(path) {
            Some(StateEntry::Merged { keys, .. }) => keys.clone(),
            _ => BTreeMap::new(),
        };
        Some(Self { doc, keys })
    }

    /// Managed keys under `prefixes` decide the state of one provider.
    fn state_for(&self, prefixes: &[Vec<String>]) -> Option<HarnessEntryState> {
        let mut found = false;
        let mut drifted = false;
        for (key, old_hash) in &self.keys {
            let path = merge::decode_path(key);
            if !prefixes.iter().any(|prefix| path.starts_with(prefix)) {
                continue;
            }
            found = true;
            match merge::get_path(&self.doc, &path) {
                Some(current) if merge::value_hash(&current) == *old_hash => {}
                _ => drifted = true,
            }
        }
        if !found {
            None
        } else if drifted {
            Some(HarnessEntryState::Conflict)
        } else {
            Some(HarnessEntryState::Managed)
        }
    }
}

#[derive(Default)]
struct ExistingBuilder {
    base_url: Option<String>,
    models: std::collections::BTreeSet<String>,
    is_default: bool,
    state: Option<HarnessEntryState>,
}

impl ExistingBuilder {
    fn record_state(&mut self, state: Option<HarnessEntryState>) {
        self.state = match (self.state, state) {
            (Some(HarnessEntryState::Conflict), _) | (_, Some(HarnessEntryState::Conflict)) => {
                Some(HarnessEntryState::Conflict)
            }
            (Some(HarnessEntryState::Managed), _) | (_, Some(HarnessEntryState::Managed)) => {
                Some(HarnessEntryState::Managed)
            }
            _ => None,
        };
    }

    fn finish(self, id: String) -> ExistingProvider {
        ExistingProvider {
            id,
            base_url: self.base_url,
            models: self.models.into_iter().collect(),
            is_default: self.is_default,
            state: self.state.unwrap_or(HarnessEntryState::Unmanaged),
        }
    }
}

fn p(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_string()).collect()
}

fn at<'a>(doc: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut current = doc;
    for key in path {
        current = current.as_object()?.get(*key)?;
    }
    Some(current)
}

fn string_at(doc: &Value, path: &[&str]) -> Option<String> {
    at(doc, path)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn split_model_ref(value: &str) -> Option<(&str, &str)> {
    let value = value.trim();
    let (id, model) = value.split_once('/')?;
    (!id.is_empty() && !model.is_empty()).then_some((id, model))
}

fn add_model(models: &mut std::collections::BTreeSet<String>, model: Option<String>) {
    if let Some(model) = model {
        models.insert(model);
    }
}

fn models_from_items(items: &[Value]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| match item {
            Value::String(model) => Some(model.clone()),
            Value::Object(map) => map.get("id").and_then(Value::as_str).map(str::to_string),
            _ => None,
        })
        .filter(|model| !model.is_empty())
        .collect()
}

fn existing_claude_code(home: &Path, state: &State) -> Vec<ExistingProvider> {
    let Some(cfg) = DiskConfig::load(
        &home.join(".claude/settings.json"),
        MergeFormat::Jsonc,
        state,
    ) else {
        return Vec::new();
    };
    let base_url = string_at(&cfg.doc, &["env", "ANTHROPIC_BASE_URL"]);
    let model = string_at(&cfg.doc, &["model"]);
    let slot_models: Vec<String> = crate::agents::CLAUDE_CODE_MODEL_SLOTS
        .iter()
        .filter_map(|slot| {
            let env = slot.target.strip_prefix("env.").unwrap_or(slot.target);
            string_at(&cfg.doc, &["env", env])
        })
        .collect();
    if base_url.is_none() && model.is_none() && slot_models.is_empty() {
        return Vec::new();
    }
    let mut builder = ExistingBuilder {
        base_url,
        is_default: true,
        ..ExistingBuilder::default()
    };
    add_model(&mut builder.models, model);
    for slot_model in slot_models {
        add_model(&mut builder.models, Some(slot_model));
    }
    let mut prefixes = vec![
        p(&["env", "ANTHROPIC_BASE_URL"]),
        p(&["env", "ANTHROPIC_AUTH_TOKEN"]),
        p(&["model"]),
    ];
    for slot in crate::agents::CLAUDE_CODE_MODEL_SLOTS {
        let env = slot.target.strip_prefix("env.").unwrap_or(slot.target);
        prefixes.push(p(&["env", env]));
    }
    builder.record_state(cfg.state_for(&prefixes));
    vec![builder.finish("custom".into())]
}

fn existing_codex(home: &Path, state: &State) -> Vec<ExistingProvider> {
    let Some(cfg) = DiskConfig::load(&home.join(".codex/config.toml"), MergeFormat::Toml, state)
    else {
        return Vec::new();
    };
    let top_provider = string_at(&cfg.doc, &["model_provider"]);
    let top_model = string_at(&cfg.doc, &["model"]);
    let mut providers: BTreeMap<String, ExistingBuilder> = BTreeMap::new();
    if let Some(map) = at(&cfg.doc, &["model_providers"]).and_then(Value::as_object) {
        for id in map.keys() {
            let mut builder = ExistingBuilder {
                base_url: string_at(&cfg.doc, &["model_providers", id, "base_url"]),
                ..ExistingBuilder::default()
            };
            add_model(
                &mut builder.models,
                string_at(&cfg.doc, &["profiles", id, "model"]),
            );
            let is_default = top_provider.as_deref() == Some(id.as_str());
            builder.is_default = is_default;
            if is_default {
                add_model(&mut builder.models, top_model.clone());
            }
            let mut prefixes = vec![p(&["model_providers", id]), p(&["profiles", id])];
            if is_default {
                prefixes.push(p(&["model_provider"]));
                prefixes.push(p(&["model"]));
            }
            builder.record_state(cfg.state_for(&prefixes));
            providers.insert(id.clone(), builder);
        }
    }
    if let Some(id) = top_provider.as_deref() {
        if !providers.contains_key(id) {
            let mut builder = ExistingBuilder {
                is_default: true,
                ..ExistingBuilder::default()
            };
            add_model(&mut builder.models, top_model.clone());
            builder.record_state(cfg.state_for(&[p(&["model_provider"]), p(&["model"])]));
            providers.insert(id.to_string(), builder);
        }
    } else if top_model.is_some() && providers.is_empty() {
        let mut builder = ExistingBuilder {
            is_default: true,
            ..ExistingBuilder::default()
        };
        add_model(&mut builder.models, top_model.clone());
        builder.record_state(cfg.state_for(&[p(&["model"])]));
        providers.insert("default".into(), builder);
    }
    providers
        .into_iter()
        .map(|(id, builder)| builder.finish(id))
        .collect()
}

fn existing_opencode(config_home: &Path, state: &State) -> Vec<ExistingProvider> {
    let dir = config_home.join("opencode");
    let jsonc = dir.join("opencode.jsonc");
    let path = if jsonc.exists() {
        jsonc
    } else {
        dir.join("opencode.json")
    };
    let Some(cfg) = DiskConfig::load(&path, MergeFormat::Jsonc, state) else {
        return Vec::new();
    };
    let mut providers: BTreeMap<String, ExistingBuilder> = BTreeMap::new();
    if let Some(map) = at(&cfg.doc, &["provider"]).and_then(Value::as_object) {
        for id in map.keys() {
            let mut builder = ExistingBuilder {
                base_url: string_at(&cfg.doc, &["provider", id, "options", "baseURL"]),
                ..ExistingBuilder::default()
            };
            if let Some(models) =
                at(&cfg.doc, &["provider", id, "models"]).and_then(Value::as_object)
            {
                for model in models.keys() {
                    add_model(&mut builder.models, Some(model.clone()));
                }
            }
            providers.insert(id.clone(), builder);
        }
    }
    let mut default_id = None;
    let mut global_prefixes: BTreeMap<String, Vec<Vec<String>>> = BTreeMap::new();
    if let Some(model) = string_at(&cfg.doc, &["model"])
        && let Some((id, model)) = split_model_ref(&model)
    {
        default_id = Some(id.to_string());
        let builder = providers.entry(id.to_string()).or_default();
        add_model(&mut builder.models, Some(model.to_string()));
        global_prefixes
            .entry(id.to_string())
            .or_default()
            .push(p(&["model"]));
    }
    for slot in crate::agents::OPENCODE_MODEL_SLOTS {
        if let Some(model) = string_at(&cfg.doc, &[slot.target])
            && let Some((id, model)) = split_model_ref(&model)
        {
            let builder = providers.entry(id.to_string()).or_default();
            add_model(&mut builder.models, Some(model.to_string()));
            global_prefixes
                .entry(id.to_string())
                .or_default()
                .push(p(&[slot.target]));
        }
    }
    if let Some(agents) = at(&cfg.doc, &["agents"]).and_then(Value::as_object) {
        for (agent, entry) in agents {
            let Some(reference) = entry.get("model").and_then(opencode_model_ref) else {
                continue;
            };
            let Some((id, model)) = split_model_ref(&reference) else {
                continue;
            };
            let builder = providers.entry(id.to_string()).or_default();
            add_model(&mut builder.models, Some(model.to_string()));
            global_prefixes
                .entry(id.to_string())
                .or_default()
                .push(p(&["agents", agent, "model"]));
        }
    }
    for (id, builder) in providers.iter_mut() {
        builder.is_default = default_id.as_deref() == Some(id.as_str());
        let mut prefixes = vec![p(&["provider", id])];
        if let Some(extra) = global_prefixes.get(id) {
            prefixes.extend(extra.iter().cloned());
        }
        builder.record_state(cfg.state_for(&prefixes));
    }
    providers
        .into_iter()
        .map(|(id, builder)| builder.finish(id))
        .collect()
}

fn opencode_model_ref(value: &Value) -> Option<String> {
    match value {
        Value::String(model) => Some(model.trim().to_string()),
        Value::Object(map) => {
            let provider = map.get("providerID").and_then(Value::as_str)?;
            let model = map.get("model").and_then(Value::as_str)?;
            Some(format!("{provider}/{model}"))
        }
        _ => None,
    }
    .filter(|model| !model.is_empty())
}

fn existing_pi(home: &Path, state: &State) -> Vec<ExistingProvider> {
    let models_cfg = DiskConfig::load(
        &home.join(".pi/agent/models.json"),
        MergeFormat::Jsonc,
        state,
    );
    let settings_cfg = DiskConfig::load(
        &home.join(".pi/agent/settings.json"),
        MergeFormat::Jsonc,
        state,
    );
    let mut providers: BTreeMap<String, ExistingBuilder> = BTreeMap::new();
    if let Some(cfg) = &models_cfg
        && let Some(map) = at(&cfg.doc, &["providers"]).and_then(Value::as_object)
    {
        for id in map.keys() {
            let mut builder = ExistingBuilder {
                base_url: string_at(&cfg.doc, &["providers", id, "baseUrl"]),
                ..ExistingBuilder::default()
            };
            if let Some(items) =
                at(&cfg.doc, &["providers", id, "models"]).and_then(Value::as_array)
            {
                for model in models_from_items(items) {
                    add_model(&mut builder.models, Some(model));
                }
            }
            builder.record_state(cfg.state_for(&[p(&["providers", id])]));
            providers.insert(id.clone(), builder);
        }
    }
    let default_provider = settings_cfg
        .as_ref()
        .and_then(|cfg| string_at(&cfg.doc, &["defaultProvider"]));
    let default_model = settings_cfg
        .as_ref()
        .and_then(|cfg| string_at(&cfg.doc, &["defaultModel"]));
    if let Some(id) = default_provider.as_deref() {
        let builder = providers.entry(id.to_string()).or_default();
        builder.is_default = true;
        add_model(&mut builder.models, default_model);
        if let Some(cfg) = &settings_cfg {
            builder.record_state(cfg.state_for(&[p(&["defaultProvider"]), p(&["defaultModel"])]));
        }
    }
    providers
        .into_iter()
        .map(|(id, builder)| builder.finish(id))
        .collect()
}

fn existing_hermes(home: &Path, state: &State) -> Vec<ExistingProvider> {
    let Some(cfg) = DiskConfig::load(&home.join(".hermes/config.yaml"), MergeFormat::Yaml, state)
    else {
        return Vec::new();
    };
    let base_url = string_at(&cfg.doc, &["model", "base_url"]);
    let model = string_at(&cfg.doc, &["model", "default"]);
    if base_url.is_none() && model.is_none() {
        return Vec::new();
    }
    let id = string_at(&cfg.doc, &["model", "provider"]).unwrap_or_else(|| "custom".into());
    let mut builder = ExistingBuilder {
        base_url,
        is_default: true,
        ..ExistingBuilder::default()
    };
    add_model(&mut builder.models, model);
    builder.record_state(cfg.state_for(&[p(&["model"])]));
    vec![builder.finish(id)]
}

fn existing_openclaw(home: &Path, state: &State) -> Vec<ExistingProvider> {
    let Some(cfg) = DiskConfig::load(
        &home.join(".openclaw/openclaw.json"),
        MergeFormat::Jsonc,
        state,
    ) else {
        return Vec::new();
    };
    let mut providers: BTreeMap<String, ExistingBuilder> = BTreeMap::new();
    if let Some(map) = at(&cfg.doc, &["models", "providers"]).and_then(Value::as_object) {
        for id in map.keys() {
            let mut builder = ExistingBuilder {
                base_url: string_at(&cfg.doc, &["models", "providers", id, "baseUrl"]),
                ..ExistingBuilder::default()
            };
            if let Some(items) =
                at(&cfg.doc, &["models", "providers", id, "models"]).and_then(Value::as_array)
            {
                for model in models_from_items(items) {
                    add_model(&mut builder.models, Some(model));
                }
            }
            providers.insert(id.clone(), builder);
        }
    }
    let mut default_id = None;
    let mut global_prefixes: BTreeMap<String, Vec<Vec<String>>> = BTreeMap::new();
    let defaults_model = at(&cfg.doc, &["agents", "defaults", "model"]);
    let primary = defaults_model.and_then(openclaw_model_ref);
    if let Some(primary) = primary
        && let Some((id, model)) = split_model_ref(&primary)
    {
        default_id = Some(id.to_string());
        let builder = providers.entry(id.to_string()).or_default();
        builder.is_default = true;
        add_model(&mut builder.models, Some(model.to_string()));
        global_prefixes
            .entry(id.to_string())
            .or_default()
            .push(p(&["agents", "defaults", "model", "primary"]));
    }
    if let Some(items) = defaults_model
        .and_then(|value| value.get("fallbacks"))
        .and_then(Value::as_array)
    {
        for fallback in items.iter().filter_map(Value::as_str) {
            let Some((id, model)) = split_model_ref(fallback) else {
                continue;
            };
            let builder = providers.entry(id.to_string()).or_default();
            add_model(&mut builder.models, Some(model.to_string()));
            let owner = default_id.clone().unwrap_or_else(|| id.to_string());
            let prefix = p(&["agents", "defaults", "model", "fallbacks"]);
            let extras = global_prefixes.entry(owner).or_default();
            if !extras.contains(&prefix) {
                extras.push(prefix);
            }
        }
    }
    if let Some(entries) = at(&cfg.doc, &["agents", "entries"]).and_then(Value::as_object) {
        for (agent, entry) in entries {
            let Some(reference) = entry.get("model").and_then(openclaw_model_ref) else {
                continue;
            };
            let Some((id, model)) = split_model_ref(&reference) else {
                continue;
            };
            let builder = providers.entry(id.to_string()).or_default();
            add_model(&mut builder.models, Some(model.to_string()));
            global_prefixes
                .entry(id.to_string())
                .or_default()
                .push(p(&["agents", "entries", agent, "model"]));
        }
    }
    for (id, builder) in providers.iter_mut() {
        if default_id.as_deref() == Some(id.as_str()) {
            builder.is_default = true;
        }
        let mut prefixes = vec![p(&["models", "providers", id])];
        if let Some(extra) = global_prefixes.get(id) {
            prefixes.extend(extra.iter().cloned());
        }
        builder.record_state(cfg.state_for(&prefixes));
    }
    providers
        .into_iter()
        .map(|(id, builder)| builder.finish(id))
        .collect()
}

fn openclaw_model_ref(value: &Value) -> Option<String> {
    match value {
        Value::String(model) => Some(model.trim().to_string()),
        Value::Object(map) => map
            .get("primary")
            .and_then(Value::as_str)
            .map(|model| model.trim().to_string()),
        _ => None,
    }
    .filter(|model| !model.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ProviderApi;

    fn provider(api: ProviderApi, key: Option<&str>) -> Provider {
        Provider {
            name: Some("Acme".into()),
            api,
            base_url: "https://api.acme.test/v1".into(),
            api_key: key.map(str::to_string),
        }
    }

    fn providers(api: ProviderApi) -> BTreeMap<String, Provider> {
        [(
            "acme".into(),
            provider(api, Some("dotenv://~/.env#ACME_KEY")),
        )]
        .into()
    }

    fn ops(file: &PlannedFile) -> Vec<(Vec<String>, MergeValue)> {
        file.spec
            .ops
            .iter()
            .map(|op| (op.path.clone(), op.value.clone()))
            .collect()
    }

    fn p(keys: &[&str]) -> Vec<String> {
        keys.iter().map(|s| s.to_string()).collect()
    }

    fn harness(models: &[(&str, Option<&str>)], default: Option<&str>) -> Harness {
        Harness {
            providers: models
                .iter()
                .map(|(id, model)| {
                    (
                        (*id).to_string(),
                        crate::config::HarnessProvider {
                            model: model.map(str::to_string),
                            ..Default::default()
                        },
                    )
                })
                .collect(),
            default: default.map(str::to_string),
            ..Harness::default()
        }
    }

    #[test]
    fn claude_code_sets_env_and_model() {
        let home = Path::new("/home/u");
        let settings = harness(&[("acme", Some("claude-sonnet"))], None);
        let files = plan(
            "claude-code",
            &settings,
            &providers(ProviderApi::Anthropic),
            home,
            &home.join(".config"),
        )
        .unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, home.join(".claude/settings.json"));
        assert_eq!(
            ops(&files[0]),
            [
                (
                    p(&["env", "ANTHROPIC_BASE_URL"]),
                    MergeValue::Literal(json!("https://api.acme.test/v1"))
                ),
                (
                    p(&["env", "ANTHROPIC_AUTH_TOKEN"]),
                    MergeValue::Secret("dotenv://~/.env#ACME_KEY".into())
                ),
                (p(&["model"]), MergeValue::Literal(json!("claude-sonnet"))),
            ]
        );
    }

    #[test]
    fn claude_code_sets_slot_env_vars() {
        let home = Path::new("/home/u");
        let mut settings = harness(&[("acme", Some("deepseek-chat"))], None);
        let configured = settings.providers.get_mut("acme").unwrap();
        configured
            .slots
            .insert("opus".into(), "deepseek-reasoner".into());
        configured
            .slots
            .insert("haiku".into(), "deepseek-chat".into());
        let files = plan(
            "claude-code",
            &settings,
            &providers(ProviderApi::Anthropic),
            home,
            &home.join(".config"),
        )
        .unwrap();
        let ops = ops(&files[0]);
        assert!(ops.contains(&(
            p(&["env", "ANTHROPIC_DEFAULT_OPUS_MODEL"]),
            MergeValue::Literal(json!("deepseek-reasoner"))
        )));
        assert!(ops.contains(&(
            p(&["env", "ANTHROPIC_DEFAULT_HAIKU_MODEL"]),
            MergeValue::Literal(json!("deepseek-chat"))
        )));
        assert!(!ops.iter().any(|(path, _)| {
            path == &p(&["env", "ANTHROPIC_DEFAULT_SONNET_MODEL"])
                || path == &p(&["env", "CLAUDE_CODE_SUBAGENT_MODEL"])
        }));
        assert!(ops.contains(&(p(&["model"]), MergeValue::Literal(json!("deepseek-chat")))));
    }

    #[test]
    fn codex_sets_provider_block() {
        let home = Path::new("/home/u");
        let settings = harness(&[("acme", Some("gpt-5"))], None);
        let files = plan(
            "codex",
            &settings,
            &providers(ProviderApi::OpenAiResponses),
            home,
            &home.join(".config"),
        )
        .unwrap();
        assert_eq!(files[0].path, home.join(".codex/config.toml"));
        assert_eq!(files[0].spec.format, MergeFormat::Toml);
        let ops = ops(&files[0]);
        assert!(ops.contains(&(p(&["model"]), MergeValue::Literal(json!("gpt-5")))));
        assert!(ops.contains(&(p(&["model_provider"]), MergeValue::Literal(json!("acme")))));
        assert!(ops.contains(&(
            p(&["model_providers", "acme", "wire_api"]),
            MergeValue::Literal(json!("responses"))
        )));
        assert!(ops.contains(&(
            p(&["model_providers", "acme", "experimental_bearer_token"]),
            MergeValue::Secret("dotenv://~/.env#ACME_KEY".into())
        )));
    }

    #[test]
    fn pi_sets_models_and_default_settings() {
        let home = Path::new("/home/u");
        let settings = harness(&[("acme", Some("m"))], None);
        let files = plan(
            "pi",
            &settings,
            &providers(ProviderApi::OpenAi),
            home,
            &home.join(".config"),
        )
        .unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].path, home.join(".pi/agent/models.json"));
        assert_eq!(files[1].path, home.join(".pi/agent/settings.json"));
        assert!(ops(&files[0]).contains(&(
            p(&["providers", "acme", "api"]),
            MergeValue::Literal(json!("openai-completions"))
        )));
        assert_eq!(
            ops(&files[1]),
            [
                (p(&["defaultProvider"]), MergeValue::Literal(json!("acme"))),
                (p(&["defaultModel"]), MergeValue::Literal(json!("m"))),
            ]
        );
    }

    #[test]
    fn hermes_sets_model_block() {
        let home = Path::new("/home/u");
        let settings = harness(&[("acme", None)], None);
        let files = plan(
            "hermes",
            &settings,
            &providers(ProviderApi::OpenAi),
            home,
            &home.join(".config"),
        )
        .unwrap();
        assert_eq!(files[0].path, home.join(".hermes/config.yaml"));
        assert_eq!(files[0].spec.format, MergeFormat::Yaml);
        let ops = ops(&files[0]);
        assert!(ops.contains(&(
            p(&["model", "provider"]),
            MergeValue::Literal(json!("custom"))
        )));
        assert!(ops.contains(&(
            p(&["model", "api_mode"]),
            MergeValue::Literal(json!("chat_completions"))
        )));
        assert!(ops.contains(&(
            p(&["model", "api_key"]),
            MergeValue::Secret("dotenv://~/.env#ACME_KEY".into())
        )));
    }

    #[test]
    fn opencode_picks_jsonc_or_json_and_rejects_both() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let config_home = home.join(".config");
        let dir = config_home.join("opencode");
        std::fs::create_dir_all(&dir).unwrap();
        let settings = harness(&[("acme", Some("m"))], None);
        let providers = providers(ProviderApi::OpenAi);
        let files = plan("opencode", &settings, &providers, home, &config_home).unwrap();
        assert_eq!(files[0].path, dir.join("opencode.json"));
        assert!(ops(&files[0]).contains(&(
            p(&["provider", "acme", "options", "apiKey"]),
            MergeValue::Secret("dotenv://~/.env#ACME_KEY".into())
        )));
        assert!(ops(&files[0]).contains(&(p(&["model"]), MergeValue::Literal(json!("acme/m")))));

        std::fs::write(dir.join("opencode.jsonc"), "{}").unwrap();
        let files = plan("opencode", &settings, &providers, home, &config_home).unwrap();
        assert_eq!(files[0].path, dir.join("opencode.jsonc"));
        std::fs::write(dir.join("opencode.json"), "{}").unwrap();
        let err = plan("opencode", &settings, &providers, home, &config_home).unwrap_err();
        assert!(
            err.contains("both opencode.json and opencode.jsonc"),
            "{err}"
        );
    }

    #[test]
    fn errors_are_clear() {
        let home = Path::new("/home/u");
        let config_home = home.join(".config");
        let settings = harness(&[("acme", None)], None);
        let err = plan(
            "cursor",
            &settings,
            &providers(ProviderApi::OpenAi),
            home,
            &config_home,
        )
        .unwrap_err();
        assert!(
            err.contains("does not support provider configuration"),
            "{err}"
        );
        let err = plan(
            "nope",
            &settings,
            &providers(ProviderApi::OpenAi),
            home,
            &config_home,
        )
        .unwrap_err();
        assert!(err.contains("not a known harness"), "{err}");
        let missing = harness(&[("missing", None)], None);
        let err = plan(
            "claude-code",
            &missing,
            &providers(ProviderApi::OpenAi),
            home,
            &config_home,
        )
        .unwrap_err();
        assert!(err.contains("unknown provider"), "{err}");
        let err = plan(
            "claude-code",
            &settings,
            &providers(ProviderApi::Google),
            home,
            &config_home,
        )
        .unwrap_err();
        assert!(
            err.contains("does not support provider api google"),
            "{err}"
        );
        let two = harness(&[("acme", None), ("other", None)], Some("acme"));
        let mut both = providers(ProviderApi::Anthropic);
        both.insert("other".into(), provider(ProviderApi::Anthropic, None));
        let err = plan("claude-code", &two, &both, home, &config_home).unwrap_err();
        assert!(err.contains("supports only one provider"), "{err}");
        let err = plan("hermes", &two, &both, home, &config_home).unwrap_err();
        assert!(err.contains("supports only one provider"), "{err}");
        let bad_default = harness(&[("acme", None)], Some("other"));
        let err = plan(
            "codex",
            &bad_default,
            &providers(ProviderApi::OpenAi),
            home,
            &config_home,
        )
        .unwrap_err();
        assert!(err.contains("default provider"), "{err}");
    }

    #[test]
    fn opencode_configures_every_provider_and_uses_the_default_model() {
        let home = Path::new("/home/u");
        let settings = harness(
            &[("acme", Some("a-model")), ("zeta", Some("z-model"))],
            Some("zeta"),
        );
        let mut providers = providers(ProviderApi::OpenAi);
        providers.insert(
            "zeta".into(),
            Provider {
                name: None,
                api: ProviderApi::Anthropic,
                base_url: "https://zeta.test".into(),
                api_key: None,
            },
        );
        let files = plan(
            "opencode",
            &settings,
            &providers,
            home,
            &home.join(".config"),
        )
        .unwrap();
        let ops = ops(&files[0]);
        assert!(ops.contains(&(
            p(&["provider", "acme", "npm"]),
            MergeValue::Literal(json!("@ai-sdk/openai-compatible"))
        )));
        assert!(ops.contains(&(
            p(&["provider", "zeta", "npm"]),
            MergeValue::Literal(json!("@ai-sdk/anthropic"))
        )));
        assert!(ops.contains(&(
            p(&["provider", "acme", "options", "baseURL"]),
            MergeValue::Literal(json!("https://api.acme.test/v1"))
        )));
        assert!(ops.contains(&(
            p(&["provider", "zeta", "options", "baseURL"]),
            MergeValue::Literal(json!("https://zeta.test"))
        )));
        assert!(ops.contains(&(p(&["model"]), MergeValue::Literal(json!("zeta/z-model")))));
        assert!(!ops.contains(&(p(&["model"]), MergeValue::Literal(json!("acme/a-model")))));
    }

    #[test]
    fn opencode_sets_small_and_agent_models() {
        let home = Path::new("/home/u");
        let mut settings = harness(
            &[("acme", Some("a-model")), ("zeta", Some("z-model"))],
            Some("zeta"),
        );
        settings
            .providers
            .get_mut("zeta")
            .unwrap()
            .slots
            .insert("small".into(), "small-model".into());
        settings
            .providers
            .get_mut("zeta")
            .unwrap()
            .agents
            .insert("plan".into(), "plan-model".into());
        settings
            .providers
            .get_mut("acme")
            .unwrap()
            .agents
            .insert("build".into(), "build-model".into());
        let mut providers = providers(ProviderApi::OpenAi);
        providers.insert(
            "zeta".into(),
            Provider {
                name: None,
                api: ProviderApi::Anthropic,
                base_url: "https://zeta.test".into(),
                api_key: None,
            },
        );
        let files = plan(
            "opencode",
            &settings,
            &providers,
            home,
            &home.join(".config"),
        )
        .unwrap();
        let ops = ops(&files[0]);
        assert!(ops.contains(&(
            p(&["small_model"]),
            MergeValue::Literal(json!("zeta/small-model"))
        )));
        assert!(ops.contains(&(
            p(&["agents", "plan", "model"]),
            MergeValue::Literal(json!("zeta/plan-model"))
        )));
        assert!(ops.contains(&(
            p(&["agents", "build", "model"]),
            MergeValue::Literal(json!("acme/build-model"))
        )));
    }

    #[test]
    fn codex_configures_every_provider_with_profiles() {
        let home = Path::new("/home/u");
        let settings = harness(
            &[("acme", Some("gpt-5")), ("zeta", Some("o3"))],
            Some("acme"),
        );
        let mut providers = providers(ProviderApi::OpenAiResponses);
        providers.insert(
            "zeta".into(),
            Provider {
                name: Some("Zeta".into()),
                api: ProviderApi::OpenAi,
                base_url: "https://zeta.test".into(),
                api_key: None,
            },
        );
        let files = plan("codex", &settings, &providers, home, &home.join(".config")).unwrap();
        let ops = ops(&files[0]);
        assert!(ops.contains(&(
            p(&["model_providers", "acme", "wire_api"]),
            MergeValue::Literal(json!("responses"))
        )));
        assert!(ops.contains(&(
            p(&["model_providers", "zeta", "wire_api"]),
            MergeValue::Literal(json!("chat"))
        )));
        assert!(ops.contains(&(
            p(&["model_providers", "zeta", "base_url"]),
            MergeValue::Literal(json!("https://zeta.test"))
        )));
        assert!(ops.contains(&(
            p(&["profiles", "acme", "model_provider"]),
            MergeValue::Literal(json!("acme"))
        )));
        assert!(ops.contains(&(
            p(&["profiles", "acme", "model"]),
            MergeValue::Literal(json!("gpt-5"))
        )));
        assert!(ops.contains(&(
            p(&["profiles", "zeta", "model"]),
            MergeValue::Literal(json!("o3"))
        )));
        assert!(ops.contains(&(p(&["model_provider"]), MergeValue::Literal(json!("acme")))));
        assert!(ops.contains(&(p(&["model"]), MergeValue::Literal(json!("gpt-5")))));
    }

    #[test]
    fn pi_and_openclaw_configure_every_provider_and_default() {
        let home = Path::new("/home/u");
        let mut settings = harness(
            &[("acme", Some("a-model")), ("zeta", Some("z-model"))],
            Some("zeta"),
        );
        let mut providers = providers(ProviderApi::OpenAi);
        providers.insert(
            "zeta".into(),
            Provider {
                name: Some("Zeta".into()),
                api: ProviderApi::Anthropic,
                base_url: "https://zeta.test".into(),
                api_key: Some("dotenv://~/.env#ZETA_KEY".into()),
            },
        );
        let pi_files = plan("pi", &settings, &providers, home, &home.join(".config")).unwrap();
        assert_eq!(pi_files.len(), 2);
        let models = ops(&pi_files[0]);
        assert!(models.contains(&(
            p(&["providers", "acme", "models"]),
            MergeValue::Literal(json!([{ "id": "a-model" }]))
        )));
        assert!(models.contains(&(
            p(&["providers", "zeta", "models"]),
            MergeValue::Literal(json!([{ "id": "z-model" }]))
        )));
        assert_eq!(
            ops(&pi_files[1]),
            [
                (p(&["defaultProvider"]), MergeValue::Literal(json!("zeta"))),
                (p(&["defaultModel"]), MergeValue::Literal(json!("z-model"))),
            ]
        );

        settings
            .providers
            .get_mut("acme")
            .unwrap()
            .agents
            .insert("build".into(), "a-build".into());
        let zeta = settings.providers.get_mut("zeta").unwrap();
        zeta.agents.insert("plan".into(), "z-plan".into());
        zeta.fallbacks = vec!["z-fallback".into(), "z-alt".into()];
        let claw_files = plan(
            "openclaw",
            &settings,
            &providers,
            home,
            &home.join(".config"),
        )
        .unwrap();
        let claw = ops(&claw_files[0]);
        assert!(claw.contains(&(
            p(&["models", "providers", "acme", "baseUrl"]),
            MergeValue::Literal(json!("https://api.acme.test/v1"))
        )));
        assert!(claw.contains(&(
            p(&["models", "providers", "zeta", "apiKey"]),
            MergeValue::Secret("dotenv://~/.env#ZETA_KEY".into())
        )));
        assert!(claw.contains(&(
            p(&["models", "providers", "acme", "models"]),
            MergeValue::Literal(json!([
                {"id": "a-model", "name": "a-model"},
                {"id": "a-build", "name": "a-build"}
            ]))
        )));
        assert!(claw.contains(&(
            p(&["models", "providers", "zeta", "models"]),
            MergeValue::Literal(json!([
                {"id": "z-model", "name": "z-model"},
                {"id": "z-fallback", "name": "z-fallback"},
                {"id": "z-alt", "name": "z-alt"},
                {"id": "z-plan", "name": "z-plan"}
            ]))
        )));
        assert!(claw.contains(&(
            p(&["agents", "defaults", "model", "primary"]),
            MergeValue::Literal(json!("zeta/z-model"))
        )));
        assert!(claw.contains(&(
            p(&["agents", "defaults", "model", "fallbacks"]),
            MergeValue::Literal(json!(["zeta/z-fallback", "zeta/z-alt"]))
        )));
        assert!(claw.contains(&(
            p(&["agents", "entries", "plan", "model"]),
            MergeValue::Literal(json!("zeta/z-plan"))
        )));
        assert!(claw.contains(&(
            p(&["agents", "entries", "build", "model"]),
            MergeValue::Literal(json!("acme/a-build"))
        )));
    }

    #[test]
    fn existing_providers_are_read_from_disk_as_unmanaged() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let config_home = home.join(".config");
        let state = State::default();

        std::fs::create_dir_all(home.join(".codex")).unwrap();
        std::fs::write(
            home.join(".codex/config.toml"),
            r#"model_provider = "acme"
model = "gpt-top"

[model_providers.acme]
base_url = "https://acme.test/v1"

[model_providers.other]
base_url = "https://other.test/v1"

[profiles.other]
model_provider = "other"
model = "other-model"
"#,
        )
        .unwrap();
        let codex = existing("codex", home, &config_home, &state);
        assert_eq!(codex.len(), 2);
        assert_eq!(codex[0].id, "acme");
        assert_eq!(codex[0].base_url.as_deref(), Some("https://acme.test/v1"));
        assert_eq!(codex[0].models, ["gpt-top"]);
        assert!(codex[0].is_default);
        assert_eq!(codex[0].state, HarnessEntryState::Unmanaged);
        assert_eq!(codex[1].id, "other");
        assert_eq!(codex[1].models, ["other-model"]);
        assert!(!codex[1].is_default);

        std::fs::create_dir_all(config_home.join("opencode")).unwrap();
        std::fs::write(
            config_home.join("opencode/opencode.json"),
            r#"{
  "provider": {
    "acme": {
      "options": { "baseURL": "https://acme.test/v1" },
      "models": { "m1": {}, "m2": {} }
    }
  },
  "model": "acme/m2",
  "small_model": "acme/sm",
  "agents": {
    "plan": { "model": "acme/pm" },
    "build": { "model": { "providerID": "acme", "model": "ob-model" } }
  }
}"#,
        )
        .unwrap();
        let opencode = existing("opencode", home, &config_home, &state);
        assert_eq!(opencode.len(), 1);
        assert_eq!(opencode[0].id, "acme");
        assert_eq!(opencode[0].models, ["m1", "m2", "ob-model", "pm", "sm"]);
        assert!(opencode[0].is_default);
        assert_eq!(opencode[0].state, HarnessEntryState::Unmanaged);

        std::fs::create_dir_all(home.join(".pi/agent")).unwrap();
        std::fs::write(
            home.join(".pi/agent/models.json"),
            r#"{"providers": {"acme": {"baseUrl": "https://acme.test/v1", "models": [{"id": "pm"}]}}}"#,
        )
        .unwrap();
        std::fs::write(
            home.join(".pi/agent/settings.json"),
            r#"{"defaultProvider": "acme", "defaultModel": "dm"}"#,
        )
        .unwrap();
        let pi = existing("pi", home, &config_home, &state);
        assert_eq!(pi.len(), 1);
        assert_eq!(pi[0].models, ["dm", "pm"]);
        assert!(pi[0].is_default);

        std::fs::create_dir_all(home.join(".openclaw")).unwrap();
        std::fs::write(
            home.join(".openclaw/openclaw.json"),
            r#"{
  "models": {"providers": {"claw": {"baseUrl": "https://claw.test", "models": [{"id": "cm", "name": "CM"}]}}},
  "agents": {
    "defaults": {"model": {"primary": "claw/cm", "fallbacks": ["claw/fb"]}},
    "entries": {
      "plan": {"model": "claw/pm"},
      "build": {"model": {"primary": "claw/object-model"}}
    }
  }
}"#,
        )
        .unwrap();
        let openclaw = existing("openclaw", home, &config_home, &state);
        assert_eq!(openclaw.len(), 1);
        assert_eq!(openclaw[0].id, "claw");
        assert_eq!(openclaw[0].models, ["cm", "fb", "object-model", "pm"]);
        assert!(openclaw[0].is_default);

        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::write(
            home.join(".claude/settings.json"),
            r#"{"env": {"ANTHROPIC_BASE_URL": "https://claude.test"}, "model": "claude-x"}"#,
        )
        .unwrap();
        let claude = existing("claude-code", home, &config_home, &state);
        assert_eq!(claude.len(), 1);
        assert_eq!(claude[0].id, "custom");
        assert_eq!(claude[0].models, ["claude-x"]);

        std::fs::create_dir_all(home.join(".hermes")).unwrap();
        std::fs::write(
            home.join(".hermes/config.yaml"),
            "model:\n  provider: custom\n  base_url: https://hermes.test\n  default: hm\n",
        )
        .unwrap();
        let hermes = existing("hermes", home, &config_home, &state);
        assert_eq!(hermes.len(), 1);
        assert_eq!(hermes[0].base_url.as_deref(), Some("https://hermes.test"));
        assert_eq!(hermes[0].models, ["hm"]);
    }

    #[test]
    fn existing_claude_code_reads_slot_models_and_tracks_drift() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let config_home = home.join(".config");
        let path = home.join(".claude/settings.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text = r#"{
  "env": {
    "ANTHROPIC_BASE_URL": "https://claude.test",
    "ANTHROPIC_DEFAULT_OPUS_MODEL": "opus-model"
  },
  "model": "claude-x"
}"#;
        std::fs::write(&path, text).unwrap();

        let unmanaged = existing("claude-code", home, &config_home, &State::default());
        assert_eq!(unmanaged.len(), 1);
        assert_eq!(unmanaged[0].models, ["claude-x", "opus-model"]);
        assert_eq!(unmanaged[0].state, HarnessEntryState::Unmanaged);

        let doc = merge::parse_doc(text, MergeFormat::Jsonc).unwrap();
        let mut keys = BTreeMap::new();
        for path in [
            p(&["env", "ANTHROPIC_BASE_URL"]),
            p(&["env", "ANTHROPIC_DEFAULT_OPUS_MODEL"]),
            p(&["model"]),
        ] {
            let value = merge::get_path(&doc, &path).unwrap();
            keys.insert(merge::path_key(&path), merge::value_hash(&value));
        }
        let state = State {
            files: BTreeMap::from([(
                home.join(".claude/settings.json"),
                StateEntry::Merged {
                    format: MergeFormat::Jsonc,
                    keys,
                    created: false,
                },
            )]),
        };
        let managed = existing("claude-code", home, &config_home, &state);
        assert_eq!(managed[0].state, HarnessEntryState::Managed);

        std::fs::write(&path, text.replace("opus-model", "changed-model")).unwrap();
        let drifted = existing("claude-code", home, &config_home, &state);
        assert_eq!(drifted[0].state, HarnessEntryState::Conflict);
    }

    #[test]
    fn existing_providers_are_managed_when_tracked_and_conflict_on_drift() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let config_home = home.join(".config");
        let path = config_home.join("opencode/opencode.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text = r#"{
  "provider": { "acme": { "options": { "baseURL": "https://acme.test/v1" } } },
  "model": "acme/m",
  "small_model": "acme/small",
  "agents": { "plan": { "model": "acme/plan-model" } }
}"#;
        std::fs::write(&path, text).unwrap();

        let doc = merge::parse_doc(text, MergeFormat::Jsonc).unwrap();
        let mut keys = BTreeMap::new();
        for path in [
            p(&["provider", "acme", "options", "baseURL"]),
            p(&["model"]),
            p(&["small_model"]),
            p(&["agents", "plan", "model"]),
        ] {
            let value = merge::get_path(&doc, &path).unwrap();
            keys.insert(merge::path_key(&path), merge::value_hash(&value));
        }
        let state = State {
            files: BTreeMap::from([(
                path.clone(),
                StateEntry::Merged {
                    format: MergeFormat::Jsonc,
                    keys,
                    created: false,
                },
            )]),
        };
        let managed = existing("opencode", home, &config_home, &state);
        assert_eq!(managed.len(), 1);
        assert_eq!(managed[0].state, HarnessEntryState::Managed);
        assert_eq!(managed[0].models, ["m", "plan-model", "small"]);

        std::fs::write(&path, text.replace("acme/small", "acme/other-small")).unwrap();
        let drifted_slot = existing("opencode", home, &config_home, &state);
        assert_eq!(drifted_slot[0].state, HarnessEntryState::Conflict);

        std::fs::write(&path, text.replace("acme.test", "changed.test")).unwrap();
        let drifted = existing("opencode", home, &config_home, &state);
        assert_eq!(drifted[0].state, HarnessEntryState::Conflict);
    }

    #[test]
    fn existing_openclaw_tracks_fallback_and_agent_models() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let config_home = home.join(".config");
        let path = home.join(".openclaw/openclaw.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text = r#"{
  "models": { "providers": { "claw": { "baseUrl": "https://claw.test" } } },
  "agents": {
    "defaults": { "model": { "primary": "claw/cm", "fallbacks": ["claw/fb"] } },
    "entries": { "plan": { "model": "claw/pm" } }
  }
}"#;
        std::fs::write(&path, text).unwrap();

        let doc = merge::parse_doc(text, MergeFormat::Jsonc).unwrap();
        let mut keys = BTreeMap::new();
        for path in [
            p(&["models", "providers", "claw", "baseUrl"]),
            p(&["agents", "defaults", "model", "primary"]),
            p(&["agents", "defaults", "model", "fallbacks"]),
            p(&["agents", "entries", "plan", "model"]),
        ] {
            let value = merge::get_path(&doc, &path).unwrap();
            keys.insert(merge::path_key(&path), merge::value_hash(&value));
        }
        let state = State {
            files: BTreeMap::from([(
                path.clone(),
                StateEntry::Merged {
                    format: MergeFormat::Jsonc,
                    keys,
                    created: false,
                },
            )]),
        };
        let managed = existing("openclaw", home, &config_home, &state);
        assert_eq!(managed.len(), 1);
        assert_eq!(managed[0].state, HarnessEntryState::Managed);
        assert_eq!(managed[0].models, ["cm", "fb", "pm"]);

        std::fs::write(&path, text.replace("claw/fb", "claw/other-fb")).unwrap();
        let drifted = existing("openclaw", home, &config_home, &state);
        assert_eq!(drifted[0].state, HarnessEntryState::Conflict);
    }
}
