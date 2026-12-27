//! The models.dev catalog: provider endpoints and their models, fetched from
//! `https://models.dev/api.json` and cached in the state dir.
//!
//! The repo stays the source of truth: provider ids, base URLs and models are
//! still written to `kitout.yaml`. This catalog only feeds the pickers and
//! listings, and refreshes when the user asks (or when no cache exists yet).

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use serde::{Deserialize, Serialize};

use crate::config::ProviderApi;
use crate::runner::Executor;

pub const URL: &str = "https://models.dev/api.json";
const CACHE_FILE: &str = "models-dev.json";

/// Providers and models from one models.dev snapshot.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    /// Sorted by provider id.
    pub providers: Vec<CatalogProvider>,
}

#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CatalogProvider {
    pub id: String,
    pub name: String,
    /// Wire API kitout uses to talk to this provider; `None` when its
    /// models.dev SDK is not one of the supported ones.
    pub api: Option<ProviderApi>,
    /// Endpoint from models.dev, or the SDK's default for the major providers.
    pub base_url: Option<String>,
    /// Environment variables models.dev says hold the key; the first is the
    /// suggested `dotenv://~/.env#NAME` reference.
    pub env: Vec<String>,
    pub doc: Option<String>,
    /// Sorted by model id.
    pub models: Vec<CatalogModel>,
}

#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CatalogModel {
    pub id: String,
    pub name: String,
}

#[derive(Deserialize)]
struct RawProvider {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    npm: Option<String>,
    #[serde(default)]
    api: Option<String>,
    #[serde(default)]
    env: Vec<String>,
    #[serde(default)]
    doc: Option<String>,
    #[serde(default)]
    models: BTreeMap<String, RawModel>,
}

#[derive(Deserialize)]
struct RawModel {
    #[serde(default)]
    name: Option<String>,
}

/// Reads the cached catalog, fetching models.dev first when `refresh` is set
/// or no cache exists.
pub fn load(state_dir: &Path, exec: &dyn Executor, refresh: bool) -> Result<Catalog> {
    let path = state_dir.join(CACHE_FILE);
    if !refresh {
        match std::fs::read(&path) {
            Ok(bytes) => {
                return parse(&bytes).with_context(|| format!("models: parse {}", path.display()));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e).with_context(|| format!("models: read {}", path.display())),
        }
    }
    let body = fetch(exec)?;
    let catalog = parse(body.as_bytes()).context("models: parse models.dev response")?;
    save(state_dir, &path, &body)?;
    Ok(catalog)
}

/// Fetches models.dev through `curl`, like git does for the repo.
fn fetch(exec: &dyn Executor) -> Result<String> {
    if !exec.available("curl") {
        bail!("models: curl is required to fetch {URL}");
    }
    exec.output("curl", &["-fsSL", "--max-time", "60", URL])
        .with_context(|| format!("models: fetch {URL}"))
}

fn save(state_dir: &Path, path: &Path, body: &str) -> Result<()> {
    std::fs::create_dir_all(state_dir)
        .with_context(|| format!("models: create {}", state_dir.display()))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, body).with_context(|| format!("models: write {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("models: write {}", path.display()))
}

/// Parses a models.dev `api.json` snapshot.
pub fn parse(bytes: &[u8]) -> Result<Catalog> {
    let raw: BTreeMap<String, RawProvider> =
        serde_json::from_slice(bytes).context("models: decode models.dev api.json")?;
    let providers = raw
        .into_iter()
        .map(|(id, provider)| {
            let name = provider.name.unwrap_or_else(|| id.clone());
            let api = provider.npm.as_deref().and_then(api_for);
            let base_url = provider.api.or_else(|| default_base_url(&id));
            let models = provider
                .models
                .into_iter()
                .map(|(mid, model)| CatalogModel {
                    name: model.name.unwrap_or_else(|| mid.clone()),
                    id: mid,
                })
                .collect();
            CatalogProvider {
                id,
                name,
                api,
                base_url,
                env: provider.env,
                doc: provider.doc,
                models,
            }
        })
        .collect();
    Ok(Catalog { providers })
}

/// Maps a models.dev SDK package to the wire API kitout writes.
fn api_for(npm: &str) -> Option<ProviderApi> {
    match npm {
        "@ai-sdk/openai-compatible" => Some(ProviderApi::OpenAi),
        "@ai-sdk/openai" => Some(ProviderApi::OpenAiResponses),
        "@ai-sdk/anthropic" => Some(ProviderApi::Anthropic),
        "@ai-sdk/google" => Some(ProviderApi::Google),
        _ => None,
    }
}

/// models.dev omits the endpoint when the SDK's own default applies.
fn default_base_url(id: &str) -> Option<String> {
    match id {
        "anthropic" => Some("https://api.anthropic.com".into()),
        "openai" => Some("https://api.openai.com/v1".into()),
        "google" => Some("https://generativelanguage.googleapis.com/v1beta".into()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::fake::Fake;

    const SNAPSHOT: &str = r#"{
        "anthropic": {
            "id": "anthropic",
            "name": "Anthropic",
            "npm": "@ai-sdk/anthropic",
            "env": ["ANTHROPIC_API_KEY"],
            "doc": "https://docs.anthropic.com",
            "models": {
                "claude-sonnet": {"id": "claude-sonnet", "name": "Claude Sonnet"}
            }
        },
        "openai": {
            "id": "openai",
            "name": "OpenAI",
            "npm": "@ai-sdk/openai",
            "env": ["OPENAI_API_KEY"],
            "models": {
                "gpt-5": {"id": "gpt-5", "name": "GPT-5"}
            }
        },
        "google": {
            "id": "google",
            "name": "Google",
            "npm": "@ai-sdk/google",
            "env": ["GEMINI_API_KEY"],
            "models": {"gemini": {"name": "Gemini"}}
        },
        "openrouter": {
            "id": "openrouter",
            "name": "OpenRouter",
            "npm": "@ai-sdk/openai-compatible",
            "api": "https://openrouter.ai/api/v1",
            "env": ["OPENROUTER_API_KEY"],
            "models": {
                "b/model": {"name": "B"},
                "a/model": {"name": "A"}
            }
        },
        "bedrock": {
            "id": "bedrock",
            "name": "Bedrock",
            "npm": "@ai-sdk/amazon-bedrock",
            "models": {}
        }
    }"#;

    fn provider<'a>(catalog: &'a Catalog, id: &str) -> &'a CatalogProvider {
        catalog
            .providers
            .iter()
            .find(|p| p.id == id)
            .unwrap_or_else(|| panic!("no provider {id}"))
    }

    #[test]
    fn maps_sdk_packages_to_wire_apis_and_fills_default_endpoints() {
        let catalog = parse(SNAPSHOT.as_bytes()).unwrap();
        assert_eq!(catalog.providers.len(), 5);

        let anthropic = provider(&catalog, "anthropic");
        assert_eq!(anthropic.api, Some(ProviderApi::Anthropic));
        assert_eq!(
            anthropic.base_url.as_deref(),
            Some("https://api.anthropic.com")
        );
        assert_eq!(anthropic.env, ["ANTHROPIC_API_KEY"]);
        assert_eq!(anthropic.models[0].id, "claude-sonnet");

        let openai = provider(&catalog, "openai");
        assert_eq!(openai.api, Some(ProviderApi::OpenAiResponses));
        assert_eq!(
            openai.base_url.as_deref(),
            Some("https://api.openai.com/v1")
        );

        let google = provider(&catalog, "google");
        assert_eq!(google.api, Some(ProviderApi::Google));
        assert_eq!(
            google.base_url.as_deref(),
            Some("https://generativelanguage.googleapis.com/v1beta")
        );
        assert_eq!(google.models[0].name, "Gemini");

        let openrouter = provider(&catalog, "openrouter");
        assert_eq!(openrouter.api, Some(ProviderApi::OpenAi));
        assert_eq!(
            openrouter.base_url.as_deref(),
            Some("https://openrouter.ai/api/v1")
        );
        let ids: Vec<&str> = openrouter.models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["a/model", "b/model"]);

        let bedrock = provider(&catalog, "bedrock");
        assert_eq!(bedrock.api, None);
        assert_eq!(bedrock.base_url, None);
    }

    #[test]
    fn load_uses_the_cache_without_running_curl() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join(CACHE_FILE), SNAPSHOT).unwrap();
        let exec = Fake::default();
        let catalog = load(tmp.path(), &exec, false).unwrap();
        assert_eq!(catalog.providers.len(), 5);
        assert!(exec.calls().is_empty());
    }

    #[test]
    fn refresh_fetches_with_curl_and_writes_the_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let key = format!("curl -fsSL --max-time 60 {URL}");
        let exec = Fake::new(&["curl"], &[(key.as_str(), SNAPSHOT)]);
        let catalog = load(tmp.path(), &exec, true).unwrap();
        assert_eq!(catalog.providers.len(), 5);
        assert_eq!(exec.calls(), [key]);
        let cached = std::fs::read_to_string(tmp.path().join(CACHE_FILE)).unwrap();
        assert_eq!(cached, SNAPSHOT);

        let idle = Fake::default();
        let again = load(tmp.path(), &idle, false).unwrap();
        assert_eq!(again.providers.len(), 5);
        assert!(idle.calls().is_empty());
    }

    #[test]
    fn fetch_without_curl_is_a_clear_error() {
        let tmp = tempfile::tempdir().unwrap();
        let err = load(tmp.path(), &Fake::default(), false).unwrap_err();
        assert!(format!("{err:#}").contains("curl is required"), "{err:#}");
    }
}
