//! User-initiated provider connectivity checks (`/models`) and secret-safe
//! previews of the merged config keys written for each harness.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::Path;
use std::time::Instant;

use anyhow::{Result, bail};
use serde::Serialize;
use serde_json::Value;

use crate::config::{Mode, Provider, ProviderApi};
use crate::merge::{self, MergeEdit, MergeFormat, MergeValue};
use crate::paths;
use crate::resolve::Resolved;
use crate::runner::Executor;
use crate::secrets::Secrets;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ProviderTestResult {
    pub ok: bool,
    pub url: String,
    #[ts(type = "number")]
    pub latency_ms: u64,
    #[ts(type = "number | null")]
    pub model_count: Option<usize>,
    pub sample_models: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct HarnessPreviewFile {
    pub target: String,
    pub format: MergeFormat,
    pub content: String,
}

/// Builds the `/models` endpoint URL from a provider's configured `base_url`.
pub fn models_url(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.ends_with("/models") {
        trimmed.to_string()
    } else {
        format!("{trimmed}/models")
    }
}

/// Pings `provider`'s `/models` endpoint using `curl` via `exec`. Secrets are
/// resolved in memory only and passed via a `0600` temp header file so keys
/// never appear in argv / `ps` output.
pub fn test_provider(
    provider: &Provider,
    secrets: &Secrets,
    exec: &dyn Executor,
) -> Result<ProviderTestResult> {
    let url = models_url(&provider.base_url);
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Ok(ProviderTestResult {
            ok: false,
            url,
            latency_ms: 0,
            model_count: None,
            sample_models: Vec::new(),
            error: Some("Base URL must start with http:// or https://.".into()),
        });
    }
    if !exec.available("curl") {
        bail!("providers: curl is required to test a provider endpoint");
    }

    let api_key = match provider
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(reference) => match secrets.resolve(reference) {
            Ok(val) => Some(val),
            Err(e) => {
                return Ok(ProviderTestResult {
                    ok: false,
                    url,
                    latency_ms: 0,
                    model_count: None,
                    sample_models: Vec::new(),
                    error: Some(format!("Could not resolve API key ref: {e:#}")),
                });
            }
        },
        None => None,
    };

    let mut header_file = None;
    let mut args = vec!["-fsSL", "--max-time", "15"];
    let header_arg;
    if let Some(key) = api_key {
        let mut tmp = tempfile::NamedTempFile::new()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o600))?;
        }
        match provider.api {
            ProviderApi::Anthropic => {
                writeln!(tmp, "x-api-key: {key}")?;
                writeln!(tmp, "anthropic-version: 2023-06-01")?;
            }
            ProviderApi::Google => {
                writeln!(tmp, "x-goog-api-key: {key}")?;
            }
            ProviderApi::OpenAi | ProviderApi::OpenAiResponses => {
                writeln!(tmp, "Authorization: Bearer {key}")?;
            }
        }
        tmp.flush()?;
        header_arg = format!("@{}", tmp.path().display());
        args.push("-H");
        args.push(&header_arg);
        header_file = Some(tmp);
    }
    args.push(&url);

    let start = Instant::now();
    let result = exec.output("curl", &args);
    let latency_ms = start.elapsed().as_millis() as u64;
    drop(header_file);

    match result {
        Ok(body) => {
            let (model_count, sample_models) = parse_models(&body);
            Ok(ProviderTestResult {
                ok: true,
                url,
                latency_ms,
                model_count,
                sample_models,
                error: None,
            })
        }
        Err(e) => Ok(ProviderTestResult {
            ok: false,
            url,
            latency_ms,
            model_count: None,
            sample_models: Vec::new(),
            error: Some(format!("{e:#}")),
        }),
    }
}

/// Renders the exact merged config keys kitout writes for `harness_id` on top
/// of an empty document, replacing secret refs with `<secret: ref>` markers so
/// no secret value is ever resolved or returned.
pub fn preview_harness(
    resolved: &Resolved,
    harness_id: &str,
    home: &Path,
) -> Vec<HarnessPreviewFile> {
    let Some(harness) = resolved
        .agents
        .harnesses
        .iter()
        .find(|h| h.id == harness_id)
    else {
        return Vec::new();
    };
    let spec = crate::agents::harness_spec(harness_id);
    let mut targets = BTreeMap::new();
    if let Some(cfg) = spec.and_then(|s| s.provider_config) {
        targets.insert(cfg.to_string(), true);
    }
    if let Some(cfg) = spec.and_then(|s| s.mcp_config) {
        targets.insert(cfg.to_string(), true);
    }
    // Also include Pi's companion settings.json if present in resolved files.
    let mut files = Vec::new();
    for file in &resolved.files {
        if file.mode != Mode::Merge {
            continue;
        }
        let Some(merge_spec) = &file.merge else {
            continue;
        };
        let display = paths::display(&file.path, home);
        let belongs = targets.contains_key(&display)
            || (harness_id == "pi" && display.starts_with("~/.pi/agent/"))
            || (harness_id == "claude-code" && display.starts_with("~/.claude"));
        if !belongs {
            continue;
        }
        let edits: Vec<MergeEdit> = merge_spec
            .ops
            .iter()
            .map(|op| {
                let value = match &op.value {
                    MergeValue::Literal(v) => v.clone(),
                    MergeValue::Secret(r) => Value::String(format!("<secret: {r}>")),
                };
                MergeEdit::Set {
                    path: op.path.clone(),
                    value,
                }
            })
            .collect();
        if let Ok(content) = merge::apply_edits("", merge_spec.format, &edits) {
            files.push(HarnessPreviewFile {
                target: display,
                format: merge_spec.format,
                content,
            });
        }
    }
    let _ = harness;
    files
}

fn parse_models(body: &str) -> (Option<usize>, Vec<String>) {
    let Ok(json) = serde_json::from_str::<Value>(body) else {
        return (None, Vec::new());
    };
    let list = json
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| json.get("models").and_then(Value::as_array))
        .or_else(|| json.as_array());
    let Some(items) = list else {
        return (None, Vec::new());
    };
    let sample = items
        .iter()
        .filter_map(|item| {
            item.get("id")
                .or_else(|| item.get("name"))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .take(5)
        .collect();
    (Some(items.len()), sample)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::Line;

    struct FakeCurl {
        response: Result<String, String>,
    }

    impl Executor for FakeCurl {
        fn available(&self, program: &str) -> bool {
            program == "curl"
        }
        fn output(&self, program: &str, args: &[&str]) -> Result<String> {
            assert_eq!(program, "curl");
            assert!(args.iter().any(|a| a.ends_with("/models")));
            match &self.response {
                Ok(text) => Ok(text.clone()),
                Err(msg) => bail!("{msg}"),
            }
        }
        fn output_env(
            &self,
            program: &str,
            args: &[&str],
            _env: &[(&str, &str)],
        ) -> Result<String> {
            self.output(program, args)
        }
        fn run(
            &self,
            _program: &str,
            _args: &[&str],
            _on_line: &mut dyn FnMut(Line<'_>),
        ) -> Result<()> {
            Ok(())
        }
    }

    #[test]
    fn builds_models_url_without_duplicating_suffix() {
        assert_eq!(
            models_url("https://api.openai.com/v1/"),
            "https://api.openai.com/v1/models"
        );
        assert_eq!(
            models_url("https://api.openai.com/v1/models"),
            "https://api.openai.com/v1/models"
        );
    }

    #[test]
    fn test_provider_parses_openai_style_models_response() {
        let tmp = tempfile::tempdir().unwrap();
        let exec = std::sync::Arc::new(FakeCurl {
            response: Ok(r#"{"data":[{"id":"gpt-4.1"},{"id":"o3-mini"}]}"#.into()),
        });
        let secrets = Secrets::with_executor(
            tmp.path().to_path_buf(),
            tmp.path().to_path_buf(),
            exec.clone(),
        );
        let provider = Provider {
            name: None,
            api: ProviderApi::OpenAi,
            base_url: "https://api.openai.com/v1".into(),
            api_key: None,
        };
        let res = test_provider(&provider, &secrets, exec.as_ref()).unwrap();
        assert!(res.ok);
        assert_eq!(res.model_count, Some(2));
        assert_eq!(res.sample_models, vec!["gpt-4.1", "o3-mini"]);
    }
}
