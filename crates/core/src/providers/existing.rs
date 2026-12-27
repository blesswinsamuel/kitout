//! Reads providers already configured in each harness's files on disk and
//! classifies them as managed, conflict, or unmanaged.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;

use crate::agents::HarnessEntryState;
use crate::merge::{self, MergeFormat};
use crate::state::{Entry as StateEntry, State};

use super::ExistingProvider;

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
