use serde_json::json;

use super::*;
use crate::config::ProviderApi;
use crate::merge;
use crate::state::{Entry as StateEntry, State};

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
