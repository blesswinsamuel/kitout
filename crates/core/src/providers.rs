//! Provider adapters: translate a provider + harness choice into key-level
//! merge specs for each harness's config file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::agents::harness_spec;
use crate::config::{Harness, Provider, ProviderApi};
use crate::merge::{MergeFormat, MergeOp, MergeSpec, MergeValue};

/// A config file a provider is merged into.
#[derive(Debug, Clone)]
pub struct PlannedFile {
    pub path: PathBuf,
    pub spec: MergeSpec,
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
            "agents: harness {harness} does not support provider configuration in loadout"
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
                "agents: harness {harness} does not support provider configuration in loadout"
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
        if let Some(model) = entry.model {
            ops.push(literal(
                &["models", "providers", entry.id, "models"],
                json!([{ "id": model, "name": model }]),
            ));
        }
    }
    if let Some(entry) = default
        && let Some(model) = entry.model
    {
        ops.push(text(
            &["agents", "defaults", "model", "primary"],
            format!("{}/{}", entry.id, model),
        ));
    }
    ops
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
        let settings = harness(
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
            p(&["agents", "defaults", "model", "primary"]),
            MergeValue::Literal(json!("zeta/z-model"))
        )));
    }
}
