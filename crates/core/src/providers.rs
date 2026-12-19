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

/// Plans the config edits for `harness` using `provider_id` (which must be in
/// `providers`). Returns a human-readable reason on failure.
pub fn plan(
    harness: &str,
    settings: &Harness,
    provider_id: &str,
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
    let provider = providers.get(provider_id).ok_or_else(|| {
        format!("agents: harness {harness} uses unknown provider {provider_id:?}")
    })?;
    if !spec.provider_apis.contains(&provider.api) {
        let supported: Vec<&str> = spec.provider_apis.iter().map(|a| a.as_str()).collect();
        return Err(format!(
            "agents: harness {harness} does not support provider api {} (supported: {})",
            provider.api.as_str(),
            supported.join(", ")
        ));
    }
    let model = settings.model.as_deref();
    let display = provider
        .name
        .clone()
        .unwrap_or_else(|| provider_id.to_string());

    let files = match harness {
        "claude-code" => vec![file(
            home.join(".claude/settings.json"),
            MergeFormat::Jsonc,
            claude_code(provider, model),
        )],
        "codex" => vec![file(
            home.join(".codex/config.toml"),
            MergeFormat::Toml,
            codex(provider, provider_id, &display, model),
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
                opencode(provider, provider_id, &display, model),
            )]
        }
        "pi" => {
            let mut files = vec![file(
                home.join(".pi/agent/models.json"),
                MergeFormat::Jsonc,
                pi(provider, provider_id, &display, model),
            )];
            if let Some(model) = model {
                files.push(file(
                    home.join(".pi/agent/settings.json"),
                    MergeFormat::Jsonc,
                    vec![
                        text(&["defaultProvider"], provider_id),
                        text(&["defaultModel"], model),
                    ],
                ));
            }
            files
        }
        "hermes" => vec![file(
            home.join(".hermes/config.yaml"),
            MergeFormat::Yaml,
            hermes(provider, model),
        )],
        "openclaw" => vec![file(
            home.join(".openclaw/openclaw.json"),
            MergeFormat::Jsonc,
            openclaw(provider, provider_id, model),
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

fn claude_code(provider: &Provider, model: Option<&str>) -> Vec<MergeOp> {
    let mut ops = vec![text(
        &["env", "ANTHROPIC_BASE_URL"],
        provider.base_url.clone(),
    )];
    if let Some(key) = &provider.api_key {
        ops.push(secret(&["env", "ANTHROPIC_AUTH_TOKEN"], key));
    }
    if let Some(model) = model {
        ops.push(text(&["model"], model));
    }
    ops
}

fn codex(provider: &Provider, id: &str, display: &str, model: Option<&str>) -> Vec<MergeOp> {
    let mut ops = Vec::new();
    if let Some(model) = model {
        ops.push(text(&["model"], model));
    }
    ops.push(text(&["model_provider"], id));
    ops.push(text(&["model_providers", id, "name"], display));
    ops.push(text(
        &["model_providers", id, "base_url"],
        provider.base_url.clone(),
    ));
    let wire_api = match provider.api {
        ProviderApi::OpenAiResponses => "responses",
        _ => "chat",
    };
    ops.push(text(&["model_providers", id, "wire_api"], wire_api));
    if let Some(key) = &provider.api_key {
        ops.push(secret(
            &["model_providers", id, "experimental_bearer_token"],
            key,
        ));
    }
    ops
}

fn opencode(provider: &Provider, id: &str, display: &str, model: Option<&str>) -> Vec<MergeOp> {
    let npm = match provider.api {
        ProviderApi::OpenAi => "@ai-sdk/openai-compatible",
        ProviderApi::OpenAiResponses => "@ai-sdk/openai",
        ProviderApi::Anthropic => "@ai-sdk/anthropic",
        ProviderApi::Google => "@ai-sdk/google",
    };
    let mut ops = vec![
        text(&["provider", id, "npm"], npm),
        text(&["provider", id, "name"], display),
        text(
            &["provider", id, "options", "baseURL"],
            provider.base_url.clone(),
        ),
    ];
    if let Some(key) = &provider.api_key {
        ops.push(secret(&["provider", id, "options", "apiKey"], key));
    }
    if let Some(model) = model {
        ops.push(text(&["model"], format!("{id}/{model}")));
    }
    ops
}

fn pi(provider: &Provider, id: &str, display: &str, model: Option<&str>) -> Vec<MergeOp> {
    let api = match provider.api {
        ProviderApi::OpenAi => "openai-completions",
        ProviderApi::OpenAiResponses => "openai-responses",
        ProviderApi::Anthropic => "anthropic-messages",
        ProviderApi::Google => "google-generative-ai",
    };
    let mut ops = vec![
        text(&["providers", id, "name"], display),
        text(&["providers", id, "baseUrl"], provider.base_url.clone()),
        text(&["providers", id, "api"], api),
    ];
    if let Some(key) = &provider.api_key {
        ops.push(secret(&["providers", id, "apiKey"], key));
    }
    if let Some(model) = model {
        ops.push(literal(
            &["providers", id, "models"],
            json!([{ "id": model }]),
        ));
    }
    ops
}

fn hermes(provider: &Provider, model: Option<&str>) -> Vec<MergeOp> {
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
    if let Some(model) = model {
        ops.push(text(&["model", "default"], model));
    }
    if let Some(key) = &provider.api_key {
        ops.push(secret(&["model", "api_key"], key));
    }
    ops
}

fn openclaw(provider: &Provider, id: &str, model: Option<&str>) -> Vec<MergeOp> {
    let api = match provider.api {
        ProviderApi::OpenAi => "openai-completions",
        ProviderApi::OpenAiResponses => "openai-responses",
        ProviderApi::Anthropic => "anthropic-messages",
        ProviderApi::Google => "google-generative-ai",
    };
    let mut ops = vec![
        text(
            &["models", "providers", id, "baseUrl"],
            provider.base_url.clone(),
        ),
        text(&["models", "providers", id, "api"], api),
    ];
    if let Some(key) = &provider.api_key {
        ops.push(secret(&["models", "providers", id, "apiKey"], key));
    }
    if let Some(model) = model {
        ops.push(literal(
            &["models", "providers", id, "models"],
            json!([{ "id": model, "name": model }]),
        ));
        ops.push(text(
            &["agents", "defaults", "model", "primary"],
            format!("{id}/{model}"),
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
        [("acme".into(), provider(api, Some("env://ACME_KEY")))].into()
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

    #[test]
    fn claude_code_sets_env_and_model() {
        let home = Path::new("/home/u");
        let settings = Harness {
            provider: Some("acme".into()),
            model: Some("claude-sonnet".into()),
            ..Harness::default()
        };
        let files = plan(
            "claude-code",
            &settings,
            "acme",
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
                    MergeValue::Secret("env://ACME_KEY".into())
                ),
                (p(&["model"]), MergeValue::Literal(json!("claude-sonnet"))),
            ]
        );
    }

    #[test]
    fn codex_sets_provider_block() {
        let home = Path::new("/home/u");
        let settings = Harness {
            provider: Some("acme".into()),
            model: Some("gpt-5".into()),
            ..Harness::default()
        };
        let files = plan(
            "codex",
            &settings,
            "acme",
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
            MergeValue::Secret("env://ACME_KEY".into())
        )));
    }

    #[test]
    fn pi_sets_models_and_default_settings() {
        let home = Path::new("/home/u");
        let settings = Harness {
            provider: Some("acme".into()),
            model: Some("m".into()),
            ..Harness::default()
        };
        let files = plan(
            "pi",
            &settings,
            "acme",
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
        let settings = Harness {
            provider: Some("acme".into()),
            model: None,
            ..Harness::default()
        };
        let files = plan(
            "hermes",
            &settings,
            "acme",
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
            MergeValue::Secret("env://ACME_KEY".into())
        )));
    }

    #[test]
    fn opencode_picks_jsonc_or_json_and_rejects_both() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let config_home = home.join(".config");
        let dir = config_home.join("opencode");
        std::fs::create_dir_all(&dir).unwrap();
        let settings = Harness {
            provider: Some("acme".into()),
            model: Some("m".into()),
            ..Harness::default()
        };
        let providers = providers(ProviderApi::OpenAi);
        let files = plan(
            "opencode",
            &settings,
            "acme",
            &providers,
            home,
            &config_home,
        )
        .unwrap();
        assert_eq!(files[0].path, dir.join("opencode.json"));
        assert!(ops(&files[0]).contains(&(
            p(&["provider", "acme", "options", "apiKey"]),
            MergeValue::Secret("env://ACME_KEY".into())
        )));
        assert!(ops(&files[0]).contains(&(p(&["model"]), MergeValue::Literal(json!("acme/m")))));

        std::fs::write(dir.join("opencode.jsonc"), "{}").unwrap();
        let files = plan(
            "opencode",
            &settings,
            "acme",
            &providers,
            home,
            &config_home,
        )
        .unwrap();
        assert_eq!(files[0].path, dir.join("opencode.jsonc"));
        std::fs::write(dir.join("opencode.json"), "{}").unwrap();
        let err = plan(
            "opencode",
            &settings,
            "acme",
            &providers,
            home,
            &config_home,
        )
        .unwrap_err();
        assert!(
            err.contains("both opencode.json and opencode.jsonc"),
            "{err}"
        );
    }

    #[test]
    fn errors_are_clear() {
        let home = Path::new("/home/u");
        let config_home = home.join(".config");
        let mut settings = Harness {
            provider: Some("acme".into()),
            ..Harness::default()
        };
        let err = plan(
            "cursor",
            &settings,
            "acme",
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
            "acme",
            &providers(ProviderApi::OpenAi),
            home,
            &config_home,
        )
        .unwrap_err();
        assert!(err.contains("not a known harness"), "{err}");
        let err = plan(
            "claude-code",
            &settings,
            "missing",
            &providers(ProviderApi::OpenAi),
            home,
            &config_home,
        )
        .unwrap_err();
        assert!(err.contains("unknown provider"), "{err}");
        let err = plan(
            "claude-code",
            &settings,
            "acme",
            &providers(ProviderApi::Google),
            home,
            &config_home,
        )
        .unwrap_err();
        assert!(
            err.contains("does not support provider api google"),
            "{err}"
        );
        settings.model = Some("m".into());
        let err = plan(
            "cursor",
            &settings,
            "acme",
            &providers(ProviderApi::OpenAi),
            home,
            &config_home,
        )
        .unwrap_err();
        assert!(
            err.contains("does not support provider configuration"),
            "{err}"
        );
    }
}
