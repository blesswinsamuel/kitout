//! Provider adapters: translate a provider + harness choice into key-level
//! merge specs for each harness's config file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

use crate::agents::{HarnessEntryState, harness_spec};
use crate::config::{Harness, Provider};
use crate::merge::{MergeFormat, MergeOp, MergeSpec, MergeValue};

/// A config file a provider is merged into.
#[derive(Debug, Clone)]
pub struct PlannedFile {
    pub path: PathBuf,
    pub spec: MergeSpec,
}

/// A provider and its models found in a harness's config file on disk.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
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

mod adapters;
mod existing;

pub use existing::existing;

pub(super) fn literal(path: &[&str], value: Value) -> MergeOp {
    MergeOp {
        path: path.iter().map(|s| (*s).to_string()).collect(),
        value: MergeValue::Literal(value),
    }
}

pub(super) fn text(path: &[&str], value: impl Into<String>) -> MergeOp {
    literal(path, Value::String(value.into()))
}

pub(super) fn secret(path: &[&str], reference: &str) -> MergeOp {
    MergeOp {
        path: path.iter().map(|s| (*s).to_string()).collect(),
        value: MergeValue::Secret(reference.to_string()),
    }
}

pub(super) struct Entry<'a> {
    pub(super) id: &'a str,
    pub(super) provider: &'a Provider,
    pub(super) display: String,
    pub(super) model: Option<&'a str>,
    pub(super) slots: &'a BTreeMap<String, String>,
    pub(super) agents: &'a BTreeMap<String, String>,
    pub(super) fallbacks: &'a [String],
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
            adapters::claude_code(&entries[0]),
        )],
        "codex" => vec![file(
            home.join(".codex/config.toml"),
            MergeFormat::Toml,
            adapters::codex(&entries, default),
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
            vec![file(
                path,
                MergeFormat::Jsonc,
                adapters::opencode(&entries, default),
            )]
        }
        "pi" => {
            let mut files = vec![file(
                home.join(".pi/agent/models.json"),
                MergeFormat::Jsonc,
                adapters::pi(&entries),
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
            adapters::hermes(&entries[0]),
        )],
        "openclaw" => vec![file(
            home.join(".openclaw/openclaw.json"),
            MergeFormat::Jsonc,
            adapters::openclaw(&entries, default),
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

#[cfg(test)]
mod tests;
