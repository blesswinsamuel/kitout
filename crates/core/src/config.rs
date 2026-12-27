//! The `kitout.yaml` schema.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context as _, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

pub const CONFIG_FILE: &str = "kitout.yaml";
pub const SCHEMA_VERSION: u32 = 1;

pub type Vars = BTreeMap<String, serde_yaml_ng::Value>;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Config {
    pub version: u32,
    #[serde(default)]
    pub hosts: BTreeMap<String, Host>,
    #[serde(default)]
    pub profiles: BTreeMap<String, Profile>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Host {
    /// Profiles merged in order; later profiles win.
    #[serde(default)]
    pub profiles: Vec<String>,
    /// Template variables; win over profile variables.
    #[serde(default)]
    pub vars: Vars,
    /// How this host maps to the repo's flake.
    #[serde(default)]
    pub nix: Option<NixHost>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct NixHost {
    /// Output name under `darwinConfigurations` / `nixosConfigurations`.
    /// Defaults to the host name in `kitout.yaml`.
    #[serde(default)]
    pub host: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Profile {
    #[serde(default)]
    pub vars: Vars,
    /// Target path (may start with `~/`) → source in the repo.
    #[serde(default)]
    pub files: BTreeMap<String, FileEntry>,
    #[serde(default)]
    pub packages: Packages,
    #[serde(default)]
    pub macos: Macos,
    #[serde(default)]
    pub agents: Agents,
}

/// AI coding agent configuration: harnesses to configure and the skills they
/// receive.
#[derive(Debug, Clone, Default, Deserialize, Serialize, ts_rs::TS)]
#[ts(optional_fields)]
pub struct Agents {
    /// Harness id → settings. A known harness without `skillsDir` uses its
    /// built-in directory; any other name needs an explicit `skillsDir`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(as = "Option<BTreeMap<String, Harness>>")]
    pub harnesses: BTreeMap<String, Harness>,
    /// Provider id → endpoint. Harnesses configure them under `providers`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(as = "Option<BTreeMap<String, Provider>>")]
    pub providers: BTreeMap<String, Provider>,
    /// MCP server name → connection. Every enabled harness that supports MCP
    /// receives all of these servers.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(as = "Option<BTreeMap<String, McpServer>>")]
    pub mcp: BTreeMap<String, McpServer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<Skills>,
}

impl Agents {
    pub fn is_empty(&self) -> bool {
        self.harnesses.is_empty()
            && self.providers.is_empty()
            && self.mcp.is_empty()
            && self.skills.is_none()
    }
}

/// How a remote MCP server is reached. Defaults to the harness's
/// streamable HTTP transport when omitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, ts_rs::TS)]
#[serde(rename_all = "kebab-case")]
pub enum McpTransport {
    StreamableHttp,
    Sse,
}

/// One MCP server. Set either `command` (stdio) or `url` (remote), not both.
/// Values in `env` and `headers` may be secret references resolved at apply
/// time (`dotenv://`, `keychain://`, `op://`); other values are literals.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields)]
pub struct McpServer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>")]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(as = "Option<BTreeMap<String, String>>")]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport: Option<McpTransport>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(as = "Option<BTreeMap<String, String>>")]
    pub headers: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields)]
pub struct Harness {
    /// Where this harness reads skills from; overrides the adapter's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills_dir: Option<String>,
    /// Provider id → model selection. Each entry names a provider in
    /// `agents.providers` to configure for this harness.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(as = "Option<BTreeMap<String, HarnessProvider>>")]
    pub providers: BTreeMap<String, HarnessProvider>,
    /// Which entry in `providers` the harness uses by default. Optional when
    /// a single provider is configured; without it no default is written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

/// How a harness selects one of `agents.providers`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields)]
pub struct HarnessProvider {
    /// Model name written to the harness config; optional per provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Harness-defined model slots → model id. Claude Code has `opus`,
    /// `sonnet`, `haiku` and `subagent`; OpenCode has `small`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(as = "Option<BTreeMap<String, String>>")]
    pub slots: BTreeMap<String, String>,
    /// Per-agent model overrides → model id. OpenCode writes
    /// `agents.<id>.model`; OpenClaw writes `agents.entries.<id>.model`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(as = "Option<BTreeMap<String, String>>")]
    pub agents: BTreeMap<String, String>,
    /// Ordered fallback models after `model`. Only OpenClaw's default
    /// provider supports fallbacks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>")]
    pub fallbacks: Vec<String>,
}

/// Wire protocol a provider speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, ts_rs::TS)]
pub enum ProviderApi {
    #[serde(rename = "openai")]
    OpenAi,
    #[serde(rename = "openai-responses")]
    OpenAiResponses,
    #[serde(rename = "anthropic")]
    Anthropic,
    #[serde(rename = "google")]
    Google,
}

impl ProviderApi {
    pub const ALL: [ProviderApi; 4] = [
        ProviderApi::OpenAi,
        ProviderApi::OpenAiResponses,
        ProviderApi::Anthropic,
        ProviderApi::Google,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ProviderApi::OpenAi => "openai",
            ProviderApi::OpenAiResponses => "openai-responses",
            ProviderApi::Anthropic => "anthropic",
            ProviderApi::Google => "google",
        }
    }
}

/// An endpoint harnesses can be pointed at. `apiKey` is a secret reference;
/// literal keys are never stored in the repo.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    /// Display name; defaults to the map key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub name: Option<String>,
    pub api: ProviderApi,
    pub base_url: String,
    /// Secret ref (`dotenv://`, `keychain://`, `op://`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub api_key: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields)]
pub struct Skills {
    /// Directory in the repo holding `<name>/SKILL.md`; defaults to
    /// `agents/skills`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Skills to include; empty means every skill in `source`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>")]
    pub include: Vec<String>,
    /// Skills to leave out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>")]
    pub exclude: Vec<String>,
}

/// Homebrew and mise packages.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Packages {
    #[serde(default)]
    pub brew: Brew,
    /// When set, kitout also writes `~/.config/mise/config.toml`.
    #[serde(default)]
    pub mise: Option<Mise>,
    /// Remove packages and tools that are installed but no longer listed.
    #[serde(default)]
    pub prune: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Brew {
    #[serde(default)]
    pub taps: Vec<String>,
    #[serde(default)]
    pub formulae: Vec<String>,
    #[serde(default)]
    pub casks: Vec<String>,
    #[serde(default)]
    pub mas: Vec<MasId>,
}

/// An App Store id, written with or without quotes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct MasId(pub String);

impl<'de> Deserialize<'de> for MasId {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<MasId, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Number(u64),
            Text(String),
        }
        Ok(MasId(match Raw::deserialize(d)? {
            Raw::Number(n) => n.to_string(),
            Raw::Text(s) => s,
        }))
    }
}

impl Serialize for MasId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

/// The mise version of the config, transcribed to `config.toml` as-is.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Mise {
    /// Tool name → requirement (`latest`, `1.2`, `{ version = ..., ... }`).
    #[serde(default)]
    pub tools: BTreeMap<String, serde_yaml_ng::Value>,
    #[serde(default)]
    pub settings: BTreeMap<String, serde_yaml_ng::Value>,
    #[serde(default)]
    pub env: BTreeMap<String, serde_yaml_ng::Value>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Macos {
    #[serde(default)]
    pub dock: Option<Dock>,
    /// `uti:public.html` or `scheme:https` → application path.
    #[serde(default, rename = "defaultApps")]
    pub default_apps: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Dock {
    /// `com.apple.dock` keys, e.g. `tilesize: 48`, `autohide: true`.
    #[serde(default)]
    pub settings: BTreeMap<String, serde_yaml_ng::Value>,
    #[serde(default)]
    pub entries: Vec<DockEntry>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct DockEntry {
    /// Item path; `~/…` allowed. Empty for spacers, which use `type`.
    #[serde(default)]
    pub path: Option<String>,
    /// `spacer`, `small-spacer` or `flex-spacer`.
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    /// `apps` (default) or `others`.
    #[serde(default)]
    pub section: Option<String>,
    /// Passed to `dockutil --<key> <value>`.
    #[serde(default)]
    pub options: BTreeMap<String, String>,
}

pub const DOCK_SPACERS: [&str; 3] = ["spacer", "small-spacer", "flex-spacer"];
pub const DOCK_OPTIONS: [&str; 7] = [
    "view", "display", "sort", "label", "position", "after", "before",
];

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum FileEntry {
    Source(String),
    Spec(FileSpec),
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FileSpec {
    pub source: String,
    #[serde(default)]
    pub mode: Mode,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, ts_rs::TS)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Symlink the target to the source. Edits are live.
    #[default]
    Link,
    /// Copy the source to the target.
    Copy,
    /// Render the source as a template and write the result.
    Template,
    /// Written from config, not from a source file. Implied by `packages.mise`.
    Generated,
    /// Merge keys into a shared config file. Implied by `agents.providers`.
    Merge,
}

impl Mise {
    /// The version requirement for `tool`: `latest`, a pin, or `{ version }`.
    pub fn requirement(&self, tool: &str) -> Result<String> {
        let value = self
            .tools
            .get(tool)
            .ok_or_else(|| anyhow!("mise: unknown tool {tool:?}"))?;
        match value {
            serde_yaml_ng::Value::String(s) if !s.is_empty() => Ok(s.clone()),
            serde_yaml_ng::Value::Number(n) => Ok(n.to_string()),
            serde_yaml_ng::Value::Mapping(map) => map
                .get("version")
                .and_then(serde_yaml_ng::Value::as_str)
                .map(str::to_string)
                .ok_or_else(|| {
                    anyhow!("mise: tool {tool:?} needs a string `version` (e.g. {{ version = \"latest\" }})")
                }),
            _ => bail!("mise: tool {tool:?} must be a version string or a mapping with `version`"),
        }
    }
}

impl FileEntry {
    pub fn spec(&self) -> FileSpec {
        match self {
            FileEntry::Source(source) => FileSpec {
                source: source.clone(),
                mode: Mode::Link,
            },
            FileEntry::Spec(spec) => spec.clone(),
        }
    }
}

impl Config {
    pub fn load(repo: &Path) -> Result<Config> {
        let path = repo.join(CONFIG_FILE);
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("config: read {}", path.display()))?;
        Config::parse(&text).with_context(|| format!("config: parse {}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Config> {
        let config: Config = serde_yaml_ng::from_str(text)?;
        if config.version != SCHEMA_VERSION {
            bail!(
                "unsupported version {} (this build supports {SCHEMA_VERSION})",
                config.version
            );
        }
        for (name, host) in &config.hosts {
            for profile in &host.profiles {
                if !config.profiles.contains_key(profile) {
                    bail!("host {name:?} uses unknown profile {profile:?}");
                }
            }
            if let Some(nix) = &host.nix
                && nix.host.as_deref().is_some_and(|h| h.trim().is_empty())
            {
                bail!("host {name:?}: nix.host must not be empty");
            }
        }
        for (name, profile) in &config.profiles {
            validate_profile(name, profile)?;
        }
        Ok(config)
    }
}

pub(crate) fn validate_profile(name: &str, profile: &Profile) -> Result<()> {
    for (target, entry) in &profile.files {
        match entry.spec().mode {
            Mode::Generated => {
                bail!("profile {name:?}: {target}: mode generated is implied by packages.mise")
            }
            Mode::Merge => {
                bail!("profile {name:?}: {target}: mode merge is written by agents.providers")
            }
            _ => {}
        }
    }

    let brew = &profile.packages.brew;
    for (label, list) in [
        ("taps", &brew.taps),
        ("formulae", &brew.formulae),
        ("casks", &brew.casks),
    ] {
        if let Some(empty) = list.iter().find(|s| s.trim().is_empty()) {
            bail!("profile {name:?}: brew.{label} contains an empty name {empty:?}");
        }
    }
    for id in &brew.mas {
        if !id.0.chars().all(|c| c.is_ascii_digit()) || id.0.is_empty() {
            bail!("profile {name:?}: brew.mas id {:?} is not a number", id.0);
        }
    }

    validate_agents(name, &profile.agents)?;

    if let Some(dock) = &profile.macos.dock {
        validate_dock(name, dock)?;
    }
    for (key, app) in &profile.macos.default_apps {
        let (kind, rest) = key.split_once(':').ok_or_else(|| {
            anyhow!(
                "profile {name:?}: macos.defaultApps key {key:?} needs a `uti:` or `scheme:` prefix"
            )
        })?;
        if !matches!(kind, "uti" | "scheme") || rest.is_empty() {
            bail!(
                "profile {name:?}: macos.defaultApps key {key:?} needs a `uti:` or `scheme:` prefix"
            );
        }
        check_app_path(name, &format!("macos.defaultApps.{key}"), app)?;
    }
    Ok(())
}

fn validate_agents(profile: &str, agents: &Agents) -> Result<()> {
    for (id, provider) in &agents.providers {
        if id.trim().is_empty() || id.chars().any(char::is_whitespace) || id.contains('/') {
            bail!("profile {profile:?}: agents.providers has an invalid id {id:?}");
        }
        if let Some(name) = &provider.name
            && name.trim().is_empty()
        {
            bail!("profile {profile:?}: agents.providers.{id}: name must not be empty");
        }
        let url = &provider.base_url;
        if !(url.starts_with("http://") || url.starts_with("https://"))
            || url.chars().any(char::is_whitespace)
        {
            bail!(
                "profile {profile:?}: agents.providers.{id}: baseUrl {url:?} must be an http(s) URL"
            );
        }
        if let Some(key) = &provider.api_key
            && !crate::secrets::is_valid_reference(key)
        {
            bail!(
                "profile {profile:?}: agents.providers.{id}: apiKey {key:?} must be a secret reference (dotenv://, keychain://, op://); literal keys are not stored in the repo"
            );
        }
    }
    for (harness, settings) in &agents.harnesses {
        if harness.trim().is_empty() {
            bail!("profile {profile:?}: agents.harnesses has an empty harness name");
        }
        match &settings.skills_dir {
            Some(dir) => {
                if dir.trim().is_empty() {
                    bail!(
                        "profile {profile:?}: agents.harnesses.{harness}: skillsDir must not be empty"
                    );
                }
                if !(dir.starts_with('/') || dir.starts_with("~/")) {
                    bail!(
                        "profile {profile:?}: agents.harnesses.{harness}: skillsDir {dir:?} must be absolute or start with ~/"
                    );
                }
            }
            None if crate::agents::default_skills_dir(harness).is_none() => {
                let known: Vec<_> = crate::agents::KNOWN_HARNESSES
                    .iter()
                    .map(|spec| spec.id)
                    .collect();
                bail!(
                    "profile {profile:?}: agents.harnesses.{harness}: unknown harness (known: {}); set skillsDir",
                    known.join(", ")
                );
            }
            None => {}
        }
        if let Some(default) = &settings.default
            && !settings.providers.contains_key(default)
        {
            bail!(
                "profile {profile:?}: agents.harnesses.{harness}: default {default:?} must be one of its providers"
            );
        }
        let spec = crate::agents::harness_spec(harness);
        let default_provider = match &settings.default {
            Some(default) => Some(default.as_str()),
            None if settings.providers.len() == 1 => {
                settings.providers.keys().next().map(String::as_str)
            }
            None => None,
        };
        let mut slot_owner: BTreeMap<&str, &str> = BTreeMap::new();
        let mut agent_owner: BTreeMap<&str, &str> = BTreeMap::new();
        for (provider, configured) in &settings.providers {
            if provider.trim().is_empty()
                || provider.chars().any(char::is_whitespace)
                || provider.contains('/')
            {
                bail!(
                    "profile {profile:?}: agents.harnesses.{harness}: invalid provider id {provider:?}"
                );
            }
            if let Some(model) = &configured.model
                && model.trim().is_empty()
            {
                bail!(
                    "profile {profile:?}: agents.harnesses.{harness}.providers.{provider}: model must not be empty"
                );
            }
            if !configured.slots.is_empty() {
                let Some(spec) = spec.filter(|spec| !spec.model_slots.is_empty()) else {
                    bail!(
                        "profile {profile:?}: agents.harnesses.{harness}.providers.{provider}: model slots are not supported for {harness}"
                    );
                };
                for (slot, model) in &configured.slots {
                    if !spec
                        .model_slots
                        .iter()
                        .any(|candidate| candidate.key == slot)
                    {
                        let known: Vec<_> = spec.model_slots.iter().map(|s| s.key).collect();
                        bail!(
                            "profile {profile:?}: agents.harnesses.{harness}.providers.{provider}: unknown model slot {slot:?} (known: {})",
                            known.join(", ")
                        );
                    }
                    if model.trim().is_empty() {
                        bail!(
                            "profile {profile:?}: agents.harnesses.{harness}.providers.{provider}.slots.{slot}: model must not be empty"
                        );
                    }
                    if let Some(other) = slot_owner.insert(slot.as_str(), provider.as_str()) {
                        bail!(
                            "profile {profile:?}: agents.harnesses.{harness}: model slot {slot:?} is set for both {other:?} and {provider:?}"
                        );
                    }
                }
            }
            if !configured.agents.is_empty() {
                if spec.and_then(|spec| spec.agent_model_path).is_none() {
                    bail!(
                        "profile {profile:?}: agents.harnesses.{harness}.providers.{provider}: per-agent models are not supported for {harness}"
                    );
                }
                for (agent, model) in &configured.agents {
                    if agent.trim().is_empty() || agent.chars().any(char::is_whitespace) {
                        bail!(
                            "profile {profile:?}: agents.harnesses.{harness}.providers.{provider}.agents: invalid agent id {agent:?}"
                        );
                    }
                    if model.trim().is_empty() {
                        bail!(
                            "profile {profile:?}: agents.harnesses.{harness}.providers.{provider}.agents.{agent}: model must not be empty"
                        );
                    }
                    if let Some(other) = agent_owner.insert(agent.as_str(), provider.as_str()) {
                        bail!(
                            "profile {profile:?}: agents.harnesses.{harness}: agent {agent:?} has a model on both {other:?} and {provider:?}"
                        );
                    }
                }
            }
            if !configured.fallbacks.is_empty() {
                if spec.and_then(|spec| spec.fallbacks_path).is_none() {
                    bail!(
                        "profile {profile:?}: agents.harnesses.{harness}.providers.{provider}: model fallbacks are not supported for {harness}"
                    );
                }
                if configured.model.is_none() {
                    bail!(
                        "profile {profile:?}: agents.harnesses.{harness}.providers.{provider}: model must be set before fallbacks"
                    );
                }
                if default_provider != Some(provider.as_str()) {
                    bail!(
                        "profile {profile:?}: agents.harnesses.{harness}.providers.{provider}: only the default provider can set fallbacks"
                    );
                }
                for (index, model) in configured.fallbacks.iter().enumerate() {
                    if model.trim().is_empty() {
                        bail!(
                            "profile {profile:?}: agents.harnesses.{harness}.providers.{provider}.fallbacks[{index}]: model must not be empty"
                        );
                    }
                }
            }
        }
        if let Some(spec) = spec
            && !spec.multi_provider
            && settings.providers.len() > 1
        {
            bail!(
                "profile {profile:?}: agents.harnesses.{harness}: {} supports only one provider",
                spec.label
            );
        }
    }
    for (name, server) in &agents.mcp {
        if name.is_empty()
            || !name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            bail!(
                "profile {profile:?}: agents.mcp has an invalid server name {name:?} (use letters, digits, '-' or '_')"
            );
        }
        let at = format!("agents.mcp.{name}");
        match (&server.command, &server.url) {
            (Some(_), Some(_)) => {
                bail!("profile {profile:?}: {at}: set either command or url, not both")
            }
            (None, None) => bail!("profile {profile:?}: {at}: needs a command or a url"),
            (Some(command), None) => {
                if command.trim().is_empty() {
                    bail!("profile {profile:?}: {at}: command must not be empty");
                }
                if server.transport.is_some() {
                    bail!("profile {profile:?}: {at}: transport requires a url");
                }
                if !server.headers.is_empty() {
                    bail!("profile {profile:?}: {at}: headers require a url");
                }
            }
            (None, Some(url)) => {
                if !(url.starts_with("http://") || url.starts_with("https://"))
                    || url.chars().any(|c| c.is_whitespace() || c.is_control())
                {
                    bail!("profile {profile:?}: {at}: url {url:?} must be an http(s) URL");
                }
                if !server.args.is_empty() {
                    bail!("profile {profile:?}: {at}: args require a command");
                }
                if !server.env.is_empty() {
                    bail!(
                        "profile {profile:?}: {at}: env requires a command; use headers for remote servers"
                    );
                }
            }
        }
        for (label, map, invalid) in [
            (
                "env",
                &server.env,
                (|c: char| c.is_whitespace() || c == '=') as fn(char) -> bool,
            ),
            (
                "headers",
                &server.headers,
                (|c: char| c.is_whitespace() || c == ':' || c.is_control()) as fn(char) -> bool,
            ),
        ] {
            for (key, value) in map {
                if key.trim().is_empty() || key.chars().any(invalid) {
                    bail!("profile {profile:?}: {at}.{label}: invalid name {key:?}");
                }
                if value.trim().is_empty() {
                    bail!("profile {profile:?}: {at}.{label}.{key}: value must not be empty");
                }
                let scheme = value.split_once("://").map(|(scheme, _)| scheme);
                if matches!(scheme, Some("dotenv" | "keychain" | "op"))
                    && !crate::secrets::is_valid_reference(value)
                {
                    bail!(
                        "profile {profile:?}: {at}.{label}.{key}: {value:?} must be a valid secret reference (dotenv://path#NAME, keychain://service/account, op://vault/item/field)"
                    );
                }
            }
        }
    }
    if let Some(skills) = &agents.skills {
        if let Some(source) = &skills.source {
            let p = Path::new(source);
            if source.trim().is_empty() {
                bail!("profile {profile:?}: agents.skills.source must not be empty");
            }
            if p.is_absolute()
                || p.components()
                    .any(|c| matches!(c, std::path::Component::ParentDir))
            {
                bail!(
                    "profile {profile:?}: agents.skills.source {source:?} must be relative to the repo"
                );
            }
        }
        for (label, list) in [("include", &skills.include), ("exclude", &skills.exclude)] {
            for skill in list {
                if skill.is_empty()
                    || skill == "."
                    || skill == ".."
                    || skill.contains('/')
                    || skill.contains('\\')
                {
                    bail!(
                        "profile {profile:?}: agents.skills.{label} contains an invalid skill name {skill:?}"
                    );
                }
            }
        }
    }
    Ok(())
}

fn validate_dock(name: &str, dock: &Dock) -> Result<()> {
    for (i, entry) in dock.entries.iter().enumerate() {
        let at = format!("profile {name:?}: macos.dock.entries[{i}]");
        match (&entry.path, &entry.kind) {
            (Some(_), Some(_)) => bail!("{at}: set either path or type, not both"),
            (None, None) => bail!("{at}: needs a path or a type (spacer)"),
            (Some(path), None) => check_app_path(name, &at, path)?,
            (None, Some(kind)) if DOCK_SPACERS.contains(&kind.as_str()) => {}
            (None, Some(kind)) => bail!("{at}: unknown spacer type {kind:?}"),
        }
        if let Some(section) = &entry.section
            && !matches!(section.as_str(), "apps" | "others")
        {
            bail!("{at}: section {section:?} must be apps or others");
        }
        for key in entry.options.keys() {
            if !DOCK_OPTIONS.contains(&key.as_str()) {
                bail!(
                    "{at}: unknown option {key:?} (known: {})",
                    DOCK_OPTIONS.join(", ")
                );
            }
        }
    }
    Ok(())
}

fn check_app_path(profile: &str, at: &str, path: &str) -> Result<()> {
    let url = path.contains("://");
    if !(url || path.starts_with('/') || path.starts_with("~/")) {
        bail!("profile {profile:?}: {at}: {path:?} must be absolute, start with ~/, or be a URL");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_profile(body: &str) -> Result<Config> {
        Config::parse(&format!(
            "version: 1\nhosts: {{ h: {{ profiles: [p] }} }}\nprofiles: {{ p: {{ {body} }} }}"
        ))
    }

    fn error(body: &str) -> String {
        format!("{:#}", with_profile(body).unwrap_err())
    }

    #[test]
    fn dock_entries_need_exactly_one_of_path_or_type() {
        let both = error("macos: { dock: { entries: [{path: /a, type: spacer}] } }");
        assert!(both.contains("not both"), "{both}");
        let neither = error("macos: { dock: { entries: [{}] } }");
        assert!(neither.contains("needs a path or a type"), "{neither}");
    }

    #[test]
    fn dock_spacers_options_and_sections_are_checked() {
        let spacer = error("macos: { dock: { entries: [{type: big-spacer}] } }");
        assert!(spacer.contains("unknown spacer"), "{spacer}");
        let option = error("macos: { dock: { entries: [{path: /a, options: {colour: red}}] } }");
        assert!(option.contains("unknown option"), "{option}");
        let section = error("macos: { dock: { entries: [{path: /a, section: left}] } }");
        assert!(section.contains("must be apps or others"), "{section}");
    }

    #[test]
    fn mas_ids_must_be_numbers() {
        let err = error("packages: { brew: { mas: [\"jq\"] } }");
        assert!(err.contains("is not a number"), "{err}");
        assert!(with_profile("packages: { brew: { mas: [497799835, \"497799835\"] } }").is_ok());
    }

    #[test]
    fn default_apps_keys_and_paths_are_checked() {
        let key = error("macos: { defaultApps: { public.html: /Applications/Zen.app } }");
        assert!(key.contains("uti:"), "{key}");
        let path = error("macos: { defaultApps: { \"uti:public.html\": Zen.app } }");
        assert!(path.contains("must be absolute"), "{path}");
        assert!(
            with_profile("macos: { defaultApps: { \"uti:public.html\": ~/Applications/Zen.app } }")
                .is_ok()
        );
    }

    #[test]
    fn nix_host_names_may_not_be_empty() {
        let err = Config::parse(
            "version: 1\nhosts: { h: { profiles: [p], nix: { host: \"  \" } } }\nprofiles: { p: {} }",
        )
        .unwrap_err();
        assert!(
            err.to_string().contains("nix.host must not be empty"),
            "{err}"
        );
        assert!(
            Config::parse(
                "version: 1\nhosts: { h: { profiles: [p], nix: { host: mac } } }\nprofiles: { p: {} }"
            )
            .is_ok()
        );
    }

    #[test]
    fn harness_model_slots_agents_and_fallbacks_are_validated() {
        let body = |harness: &str, fields: &str| {
            format!(
                "agents: {{ providers: {{ p: {{ api: anthropic, baseUrl: https://api.example.com }} }}, harnesses: {{ {harness}: {{ providers: {{ p: {{ {fields} }} }} }} }} }}"
            )
        };
        let ok = with_profile(&body(
            "claude-code",
            "model: deepseek-chat, slots: { opus: deepseek-reasoner, haiku: deepseek-chat }",
        ))
        .unwrap();
        let slots = &ok.profiles["p"].agents.harnesses["claude-code"].providers["p"].slots;
        assert_eq!(slots["opus"], "deepseek-reasoner");
        assert_eq!(slots["haiku"], "deepseek-chat");

        let unknown = error(&body("claude-code", "slots: { fast: deepseek-chat }"));
        assert!(unknown.contains("unknown model slot"), "{unknown}");
        let empty = error(&body("claude-code", "slots: { opus: \"  \" }"));
        assert!(
            empty.contains("slots.opus: model must not be empty"),
            "{empty}"
        );
        let other = error(&body("codex", "slots: { opus: deepseek-chat }"));
        assert!(
            other.contains("model slots are not supported for codex"),
            "{other}"
        );

        let opencode = with_profile(&body(
            "opencode",
            "model: m, slots: { small: sm }, agents: { plan: pm, build: bm }",
        ))
        .unwrap();
        let configured = &opencode.profiles["p"].agents.harnesses["opencode"].providers["p"];
        assert_eq!(configured.slots["small"], "sm");
        assert_eq!(configured.agents["plan"], "pm");
        let unknown = error(&body("opencode", "slots: { big: m }"));
        assert!(unknown.contains("unknown model slot"), "{unknown}");
        let empty_agent = error(&body("opencode", "agents: { plan: \"  \" }"));
        assert!(
            empty_agent.contains("agents.plan: model must not be empty"),
            "{empty_agent}"
        );
        let bad_agent = error(&body("opencode", "agents: { \"bad id\": m }"));
        assert!(bad_agent.contains("invalid agent id"), "{bad_agent}");
        let agents_other = error(&body("codex", "agents: { plan: m }"));
        assert!(
            agents_other.contains("per-agent models are not supported for codex"),
            "{agents_other}"
        );
        let fallbacks_other = error(&body("opencode", "model: m, fallbacks: [m2]"));
        assert!(
            fallbacks_other.contains("model fallbacks are not supported for opencode"),
            "{fallbacks_other}"
        );

        let claw = with_profile(&body(
            "openclaw",
            "model: m, agents: { plan: pm }, fallbacks: [m2, m3]",
        ))
        .unwrap();
        let configured = &claw.profiles["p"].agents.harnesses["openclaw"].providers["p"];
        assert_eq!(configured.agents["plan"], "pm");
        assert_eq!(configured.fallbacks, ["m2", "m3"]);
        let no_model = error(&body("openclaw", "fallbacks: [m2]"));
        assert!(
            no_model.contains("model must be set before fallbacks"),
            "{no_model}"
        );
        let empty_fallback = error(&body("openclaw", "model: m, fallbacks: [\"  \"]"));
        assert!(
            empty_fallback.contains("fallbacks[0]: model must not be empty"),
            "{empty_fallback}"
        );

        let non_default = error(
            "agents: { providers: { p: { api: anthropic, baseUrl: https://a.test }, q: { api: anthropic, baseUrl: https://b.test } }, harnesses: { openclaw: { providers: { p: { model: m, fallbacks: [m2] }, q: { model: n } }, default: q } } }",
        );
        assert!(
            non_default.contains("only the default provider can set fallbacks"),
            "{non_default}"
        );
        let duplicate_slot = error(
            "agents: { providers: { p: { api: anthropic, baseUrl: https://a.test }, q: { api: anthropic, baseUrl: https://b.test } }, harnesses: { opencode: { providers: { p: { slots: { small: a } }, q: { slots: { small: b } } } } } }",
        );
        assert!(
            duplicate_slot.contains("model slot \"small\" is set for both"),
            "{duplicate_slot}"
        );
    }

    #[test]
    fn mcp_servers_are_validated() {
        let body = |server: &str| format!("agents: {{ mcp: {{ github: {server} }} }}");
        assert!(
            with_profile(&body(
                "{ command: npx, args: [\"-y\", \"@modelcontextprotocol/server-github\"], env: { TOKEN: \"dotenv://~/.env#TOKEN\" } }"
            ))
            .is_ok()
        );
        assert!(
            with_profile(&body(
                "{ url: https://mcp.example.com/mcp, headers: { Authorization: \"keychain://mcp/token\" } }"
            ))
            .is_ok()
        );
        assert!(
            with_profile(&body(
                "{ url: https://mcp.example.com/mcp, transport: sse }"
            ))
            .is_ok()
        );

        let both = error(&body("{ command: npx, url: https://x.test }"));
        assert!(both.contains("not both"), "{both}");
        let neither = error(&body("{}"));
        assert!(neither.contains("needs a command or a url"), "{neither}");
        let bad_url = error(&body("{ url: ftp://x.test }"));
        assert!(bad_url.contains("http(s) URL"), "{bad_url}");
        let bad_ref = error(&body(
            "{ command: npx, env: { TOKEN: \"dotenv://~/.env\" } }",
        ));
        assert!(bad_ref.contains("valid secret reference"), "{bad_ref}");
        let headers = error(&body("{ command: npx, headers: { Authorization: token } }"));
        assert!(headers.contains("headers require a url"), "{headers}");
        let env = error(&body("{ url: https://x.test, env: { TOKEN: token } }"));
        assert!(env.contains("env requires a command"), "{env}");
        let transport = error(&body("{ command: npx, transport: sse }"));
        assert!(
            transport.contains("transport requires a url"),
            "{transport}"
        );
        let args = error(&body("{ url: https://x.test, args: [\"-y\"] }"));
        assert!(args.contains("args require a command"), "{args}");
        let name = error("agents: { mcp: { \"bad name\": { command: npx } } }");
        assert!(name.contains("invalid server name"), "{name}");
        let empty = error(&body("{ command: npx, env: { TOKEN: \"  \" } }"));
        assert!(empty.contains("value must not be empty"), "{empty}");
    }

    #[test]
    fn generated_mode_cannot_be_written_by_hand() {
        let err = error("files: { ~/.config/x: { source: x, mode: generated } }");
        assert!(err.contains("implied by packages.mise"), "{err}");
    }
}
