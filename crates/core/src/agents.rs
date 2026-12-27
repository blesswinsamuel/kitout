//! The agents layer: harness skill directories and the skills in the repo.

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, anyhow};
use serde::{Deserialize, Serialize};

use crate::config::{
    Agents, CONFIG_FILE, Config, HarnessProvider, Provider, ProviderApi, Skills, validate_profile,
};
use crate::paths;
use crate::state::{Entry, State, sha256};

/// A named model slot a harness understands, e.g. Claude Code's `opus` alias
/// or OpenCode's `small_model`.
#[derive(Debug, Clone, Copy, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ModelSlotSpec {
    #[ts(type = "string")]
    pub key: &'static str,
    #[ts(type = "string")]
    pub label: &'static str,
    /// Where kitout writes the slot, such as `env.ANTHROPIC_DEFAULT_OPUS_MODEL`
    /// or `small_model`.
    #[ts(type = "string")]
    pub target: &'static str,
}

/// A harness kitout knows about: where it reads skills and whether its
/// provider config can be managed.
#[derive(Debug, Clone, Copy)]
pub struct HarnessSpec {
    pub id: &'static str,
    pub label: &'static str,
    /// Where the harness reads skills from when `skillsDir` is not set.
    pub default_skills_dir: &'static str,
    /// The config file kitout merges provider settings into, if supported.
    pub provider_config: Option<&'static str>,
    /// The config file kitout merges MCP servers into, if supported.
    pub mcp_config: Option<&'static str>,
    /// API dialects the harness accepts; empty when provider config is not
    /// supported.
    pub provider_apis: &'static [ProviderApi],
    /// Whether the harness config can hold more than one provider at once.
    pub multi_provider: bool,
    /// Named model slots the harness understands beyond its default model.
    pub model_slots: &'static [ModelSlotSpec],
    /// Config key template for per-agent model overrides, e.g.
    /// `agents.{name}.model`; `None` when the harness has no such overrides.
    pub agent_model_path: Option<&'static str>,
    /// Config key for ordered fallbacks after the default model; `None` when
    /// the harness does not support fallbacks.
    pub fallbacks_path: Option<&'static str>,
}

use ProviderApi::{Anthropic, Google, OpenAi, OpenAiResponses};

const OPENCODE_APIS: &[ProviderApi] = &[OpenAi, OpenAiResponses, Anthropic, Google];
const CLAUDE_APIS: &[ProviderApi] = &[Anthropic];
const CODEX_APIS: &[ProviderApi] = &[OpenAi, OpenAiResponses];
const HERMES_APIS: &[ProviderApi] = &[OpenAi, OpenAiResponses, Anthropic];

/// Claude Code model slots: alias key → env var in `~/.claude/settings.json`.
pub const CLAUDE_CODE_MODEL_SLOTS: &[ModelSlotSpec] = &[
    ModelSlotSpec {
        key: "opus",
        label: "Opus",
        target: "env.ANTHROPIC_DEFAULT_OPUS_MODEL",
    },
    ModelSlotSpec {
        key: "sonnet",
        label: "Sonnet",
        target: "env.ANTHROPIC_DEFAULT_SONNET_MODEL",
    },
    ModelSlotSpec {
        key: "haiku",
        label: "Haiku",
        target: "env.ANTHROPIC_DEFAULT_HAIKU_MODEL",
    },
    ModelSlotSpec {
        key: "subagent",
        label: "Subagent",
        target: "env.CLAUDE_CODE_SUBAGENT_MODEL",
    },
];

/// OpenCode model slots: `small` writes the lightweight-task model.
pub const OPENCODE_MODEL_SLOTS: &[ModelSlotSpec] = &[ModelSlotSpec {
    key: "small",
    label: "Small",
    target: "small_model",
}];

/// Built-in harnesses with their skills directory and provider config.
pub const KNOWN_HARNESSES: &[HarnessSpec] = &[
    HarnessSpec {
        id: "claude-code",
        label: "Claude Code",
        default_skills_dir: "~/.claude/skills",
        provider_config: Some("~/.claude/settings.json"),
        mcp_config: Some("~/.claude.json"),
        provider_apis: CLAUDE_APIS,
        multi_provider: false,
        model_slots: CLAUDE_CODE_MODEL_SLOTS,
        agent_model_path: None,
        fallbacks_path: None,
    },
    HarnessSpec {
        id: "codex",
        label: "Codex",
        default_skills_dir: "~/.codex/skills",
        provider_config: Some("~/.codex/config.toml"),
        mcp_config: Some("~/.codex/config.toml"),
        provider_apis: CODEX_APIS,
        multi_provider: true,
        model_slots: &[],
        agent_model_path: None,
        fallbacks_path: None,
    },
    HarnessSpec {
        id: "opencode",
        label: "OpenCode",
        default_skills_dir: "~/.config/opencode/skills",
        provider_config: Some("~/.config/opencode/opencode.json"),
        mcp_config: Some("~/.config/opencode/opencode.json"),
        provider_apis: OPENCODE_APIS,
        multi_provider: true,
        model_slots: OPENCODE_MODEL_SLOTS,
        agent_model_path: Some("agents.{name}.model"),
        fallbacks_path: None,
    },
    HarnessSpec {
        id: "pi",
        label: "Pi",
        default_skills_dir: "~/.pi/agent/skills",
        provider_config: Some("~/.pi/agent/models.json"),
        mcp_config: None,
        provider_apis: OPENCODE_APIS,
        multi_provider: true,
        model_slots: &[],
        agent_model_path: None,
        fallbacks_path: None,
    },
    HarnessSpec {
        id: "hermes",
        label: "Hermes",
        default_skills_dir: "~/.hermes/skills",
        provider_config: Some("~/.hermes/config.yaml"),
        mcp_config: Some("~/.hermes/config.yaml"),
        provider_apis: HERMES_APIS,
        multi_provider: false,
        model_slots: &[],
        agent_model_path: None,
        fallbacks_path: None,
    },
    HarnessSpec {
        id: "openclaw",
        label: "OpenClaw",
        default_skills_dir: "~/.openclaw/skills",
        provider_config: Some("~/.openclaw/openclaw.json"),
        mcp_config: Some("~/.openclaw/openclaw.json"),
        provider_apis: OPENCODE_APIS,
        multi_provider: true,
        model_slots: &[],
        agent_model_path: Some("agents.entries.{name}.model"),
        fallbacks_path: Some("agents.defaults.model.fallbacks"),
    },
    HarnessSpec {
        id: "antigravity",
        label: "Antigravity",
        default_skills_dir: "~/.gemini/config/skills",
        provider_config: None,
        mcp_config: None,
        provider_apis: &[],
        multi_provider: false,
        model_slots: &[],
        agent_model_path: None,
        fallbacks_path: None,
    },
    HarnessSpec {
        id: "gemini-cli",
        label: "Gemini CLI",
        default_skills_dir: "~/.gemini/skills",
        provider_config: None,
        mcp_config: None,
        provider_apis: &[],
        multi_provider: false,
        model_slots: &[],
        agent_model_path: None,
        fallbacks_path: None,
    },
    HarnessSpec {
        id: "cursor",
        label: "Cursor",
        default_skills_dir: "~/.cursor/skills",
        provider_config: None,
        mcp_config: None,
        provider_apis: &[],
        multi_provider: false,
        model_slots: &[],
        agent_model_path: None,
        fallbacks_path: None,
    },
    HarnessSpec {
        id: "vscode",
        label: "VS Code / Copilot",
        default_skills_dir: "~/.copilot/skills",
        provider_config: None,
        mcp_config: None,
        provider_apis: &[],
        multi_provider: false,
        model_slots: &[],
        agent_model_path: None,
        fallbacks_path: None,
    },
    HarnessSpec {
        id: "zed",
        label: "Zed",
        default_skills_dir: "~/.agents/skills",
        provider_config: None,
        mcp_config: None,
        provider_apis: &[],
        multi_provider: false,
        model_slots: &[],
        agent_model_path: None,
        fallbacks_path: None,
    },
    HarnessSpec {
        id: "cline",
        label: "Cline",
        default_skills_dir: "~/.cline/skills",
        provider_config: None,
        mcp_config: None,
        provider_apis: &[],
        multi_provider: false,
        model_slots: &[],
        agent_model_path: None,
        fallbacks_path: None,
    },
    HarnessSpec {
        id: "qwen",
        label: "Qwen Code",
        default_skills_dir: "~/.qwen/skills",
        provider_config: None,
        mcp_config: None,
        provider_apis: &[],
        multi_provider: false,
        model_slots: &[],
        agent_model_path: None,
        fallbacks_path: None,
    },
    HarnessSpec {
        id: "windsurf",
        label: "Windsurf",
        default_skills_dir: "~/.codeium/windsurf/skills",
        provider_config: None,
        mcp_config: None,
        provider_apis: &[],
        multi_provider: false,
        model_slots: &[],
        agent_model_path: None,
        fallbacks_path: None,
    },
];

/// Where skills live in the repo when `agents.skills.source` is not set.
pub const DEFAULT_SKILLS_SOURCE: &str = "agents/skills";

pub fn harness_spec(harness: &str) -> Option<&'static HarnessSpec> {
    KNOWN_HARNESSES.iter().find(|spec| spec.id == harness)
}

pub fn default_skills_dir(harness: &str) -> Option<&'static str> {
    harness_spec(harness).map(|spec| spec.default_skills_dir)
}

pub fn harness_skills_dir(harness: &str, settings: &crate::config::Harness) -> Option<String> {
    settings
        .skills_dir
        .clone()
        .or_else(|| default_skills_dir(harness).map(str::to_string))
}

pub fn skills_source(skills: &Skills) -> String {
    skills
        .source
        .clone()
        .unwrap_or_else(|| DEFAULT_SKILLS_SOURCE.to_string())
}

/// Merges one profile's agents config into the accumulated one. Later
/// profiles win for scalar fields; include/exclude lists accumulate.
pub fn merge(into: &mut Agents, from: &Agents) {
    for (id, provider) in &from.providers {
        into.providers.insert(id.clone(), provider.clone());
    }
    for (name, server) in &from.mcp {
        into.mcp.insert(name.clone(), server.clone());
    }
    for (id, settings) in &from.harnesses {
        let entry = into.harnesses.entry(id.clone()).or_default();
        if settings.skills_dir.is_some() {
            entry.skills_dir = settings.skills_dir.clone();
        }
        for (provider, configured) in &settings.providers {
            let target = entry.providers.entry(provider.clone()).or_default();
            if configured.model.is_some() {
                target.model = configured.model.clone();
            }
            for (slot, model) in &configured.slots {
                target.slots.insert(slot.clone(), model.clone());
            }
            for (agent, model) in &configured.agents {
                target.agents.insert(agent.clone(), model.clone());
            }
            if !configured.fallbacks.is_empty() {
                target.fallbacks = configured.fallbacks.clone();
            }
        }
        if settings.default.is_some() {
            entry.default = settings.default.clone();
        }
    }
    if let Some(skills) = &from.skills {
        let target = into.skills.get_or_insert_with(Skills::default);
        if skills.source.is_some() {
            target.source = skills.source.clone();
        }
        extend_unique(&mut target.include, &skills.include);
        extend_unique(&mut target.exclude, &skills.exclude);
    }
}

fn extend_unique(into: &mut Vec<String>, items: &[String]) {
    for item in items {
        if !into.contains(item) {
            into.push(item.clone());
        }
    }
}

/// A skill directory in the repo: `<source>/<name>/SKILL.md`.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SkillInfo {
    /// Directory name, which is also the link target's name.
    pub name: String,
    /// The `description` from `SKILL.md` frontmatter, when present.
    pub description: Option<String>,
}

/// Lists `<source_dir>/<name>/SKILL.md` skills sorted by name. Returns `None`
/// when `source_dir` does not exist.
pub fn scan_skills(source_dir: &Path) -> Result<Option<Vec<SkillInfo>>> {
    let read = match fs::read_dir(source_dir) {
        Ok(read) => read,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(e).with_context(|| format!("agents: read {}", source_dir.display()));
        }
    };
    let mut skills = Vec::new();
    for entry in read {
        let entry = entry.with_context(|| format!("agents: read {}", source_dir.display()))?;
        let path = entry.path();
        if !path.is_dir() || !path.join("SKILL.md").is_file() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        skills.push(SkillInfo {
            description: skill_description(&path.join("SKILL.md")),
            name,
        });
    }
    skills.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Some(skills))
}

/// Reads `name` and `description` from the YAML frontmatter of a `SKILL.md`.
fn skill_description(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let rest = text.strip_prefix("---")?;
    let end = rest.find("\n---")?;
    let frontmatter = rest[..end].trim_start_matches(['\r', '\n']);
    #[derive(Deserialize)]
    struct Frontmatter {
        description: Option<String>,
    }
    let parsed: Frontmatter = serde_yaml_ng::from_str(frontmatter).ok()?;
    parsed
        .description
        .map(|d| d.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|d| !d.is_empty())
}

/// Applies `include` / `exclude` to the skills found in `source`. Returns the
/// selected names, or a message when a listed skill is not there.
pub fn select_skills(
    available: &[SkillInfo],
    skills: &Skills,
    source: &str,
) -> std::result::Result<Vec<String>, String> {
    let names: BTreeSet<&str> = available.iter().map(|s| s.name.as_str()).collect();
    for (label, list) in [("include", &skills.include), ("exclude", &skills.exclude)] {
        if let Some(missing) = list.iter().find(|s| !names.contains(s.as_str())) {
            return Err(format!(
                "agents: skills.{label} lists {missing:?}, but {source}/{missing}/SKILL.md does not exist"
            ));
        }
    }
    let selected = available
        .iter()
        .filter(|s| {
            (skills.include.is_empty() || skills.include.contains(&s.name))
                && !skills.exclude.contains(&s.name)
        })
        .map(|s| s.name.clone())
        .collect();
    Ok(selected)
}

/// Computes the updated `kitout.yaml` contents for `profile`'s `agents`
/// without writing to disk.
fn render_agents_yaml(
    repo: &Path,
    profile: &str,
    agents: &Agents,
) -> Result<(PathBuf, String, String)> {
    let path = repo.join(CONFIG_FILE);
    let text =
        fs::read_to_string(&path).with_context(|| format!("config: read {}", path.display()))?;
    let mut config =
        Config::parse(&text).with_context(|| format!("config: parse {}", path.display()))?;
    let target = config
        .profiles
        .get_mut(profile)
        .ok_or_else(|| anyhow!("profile {profile:?} is not defined in {}", path.display()))?;
    target.agents = agents.clone();
    validate_profile(profile, target)?;

    let doc: yaml_edit::YamlFile = text
        .parse()
        .map_err(|e| anyhow!("config: parse {}: {e}", path.display()))?;
    let profiles = doc
        .document()
        .and_then(|d| d.as_mapping())
        .and_then(|root| root.get_mapping("profiles"))
        .ok_or_else(|| anyhow!("config: {} has no profiles mapping", path.display()))?;
    let profile_map = profiles
        .get_mapping(profile)
        .ok_or_else(|| anyhow!("config: profile {profile:?} is not a mapping"))?;
    if agents.is_empty() {
        profile_map.remove("agents");
    } else {
        let yaml = serde_yaml_ng::to_string(agents)?;
        let value = yaml_edit::YamlValue::parse_raw(&yaml)
            .map_err(|e| anyhow!("config: encode agents: {e}"))?;
        profile_map.set("agents", value);
    }
    let updated = doc.to_string();
    Config::parse(&updated).context("config: edited kitout.yaml does not parse")?;
    Ok((path, text, updated))
}

/// Returns the unified diff that saving `agents` for `profile` would apply
/// to `kitout.yaml`, or `None` when nothing changes.
pub fn diff_agents(repo: &Path, profile: &str, agents: &Agents) -> Result<Option<String>> {
    let (_path, before, after) = render_agents_yaml(repo, profile, agents)?;
    let unified = similar::TextDiff::from_lines(&before, &after)
        .unified_diff()
        .context_radius(3)
        .header("a/kitout.yaml", "b/kitout.yaml")
        .to_string();
    Ok(if unified.is_empty() {
        None
    } else {
        Some(unified)
    })
}

/// Writes one profile's `agents` config back to `kitout.yaml`, keeping
/// comments and formatting everywhere else.
pub fn save_agents(repo: &Path, profile: &str, agents: &Agents) -> Result<()> {
    let (path, _before, updated) = render_agents_yaml(repo, profile, agents)?;
    let tmp = path.with_extension("yaml.kitout-tmp");
    fs::write(&tmp, updated).with_context(|| format!("config: write {}", tmp.display()))?;
    fs::rename(&tmp, &path).with_context(|| format!("config: write {}", path.display()))?;
    Ok(())
}

/// Everything the UI needs to show and edit the agents layer for this host.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentsInfo {
    pub host: String,
    /// The host's profiles in order, each with its own `agents` config.
    pub profiles: Vec<ProfileAgents>,
    /// Harnesses kitout knows the skills directory of.
    pub known_harnesses: Vec<KnownHarness>,
    /// Effective skills source in the repo, relative to the repo.
    pub source: String,
    /// Every skill directory found in `source`.
    pub skills: Vec<SkillInfo>,
    /// Providers merged across the host's profiles.
    pub providers: BTreeMap<String, Provider>,
    /// MCP servers merged across the host's profiles.
    pub mcp: BTreeMap<String, crate::config::McpServer>,
    /// Harnesses enabled across the host's profiles and where they read skills.
    pub active_harnesses: Vec<ActiveHarness>,
    /// Why skills or provider config cannot be planned, when something is wrong.
    pub blocked: Option<String>,
    /// Skills pinned to upstream repositories in `kitout.lock`.
    pub skill_sources: Vec<crate::skills::LockedSkill>,
}

#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ProfileAgents {
    pub profile: String,
    pub agents: Agents,
}

#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct KnownHarness {
    pub id: String,
    pub label: String,
    pub default_skills_dir: String,
    /// Config file provider settings are merged into; `None` when kitout
    /// cannot configure this harness's provider.
    pub provider_config: Option<String>,
    /// Config file MCP servers are merged into; `None` when kitout cannot
    /// configure this harness's MCP servers.
    pub mcp_config: Option<String>,
    pub provider_apis: Vec<String>,
    pub multi_provider: bool,
    pub model_slots: Vec<ModelSlotSpec>,
    /// Config key template for per-agent model overrides.
    pub agent_model_path: Option<String>,
    /// Config key for ordered fallbacks after the default model.
    pub fallbacks_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ActiveHarness {
    pub id: String,
    pub label: String,
    pub skills_dir: String,
    /// Providers configured for this harness, each with its optional model.
    pub providers: BTreeMap<String, HarnessProvider>,
    /// Provider id the harness uses by default, if one is selected.
    pub default: Option<String>,
    /// Providers and models already configured in the harness's files on disk.
    pub existing_providers: Vec<crate::providers::ExistingProvider>,
    /// What is in the skills directory, marked managed or not.
    pub entries: Vec<HarnessEntry>,
}

/// Whether kitout owns an entry inside a harness's skills directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "lowercase")]
pub enum HarnessEntryState {
    /// Kitout already left the desired link here (or recorded managing it).
    Managed,
    /// Something else is here and the repo wants a skill with this name.
    Conflict,
    /// Something kitout does not manage is here, and the repo does not want it.
    Unmanaged,
}

/// One entry inside a harness's skills directory.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct HarnessEntry {
    pub name: String,
    /// What sits on disk, e.g. "directory" or "symlink to ~/.skills-manager/…".
    pub kind: String,
    pub state: HarnessEntryState,
}

/// Lists a harness's skills directory and marks entries kitout does not own.
pub fn scan_harness_entries(
    dir: &Path,
    home: &Path,
    source_dir: &Path,
    selected: &[String],
    state: &State,
) -> Result<Vec<HarnessEntry>> {
    let read = match fs::read_dir(dir) {
        Ok(read) => read,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(|| format!("agents: read {}", dir.display())),
    };
    let mut entries = Vec::new();
    for entry in read {
        let entry = entry.with_context(|| format!("agents: read {}", dir.display()))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)
            .with_context(|| format!("agents: stat {}", path.display()))?;
        let ft = meta.file_type();
        let (kind, link_target) = if ft.is_symlink() {
            let to = fs::read_link(&path)
                .with_context(|| format!("agents: read link {}", path.display()))?;
            let shown = paths::display(&to, home);
            (format!("symlink to {shown}"), Some(to))
        } else if ft.is_dir() {
            ("directory".to_string(), None)
        } else if ft.is_file() {
            ("file".to_string(), None)
        } else {
            ("special file".to_string(), None)
        };
        let wanted = selected.iter().any(|skill| skill == &name);
        let desired = source_dir.join(&name);
        let is_desired_link = wanted && link_target.as_deref() == Some(desired.as_path());
        let managed_match = match state.files.get(&path) {
            Some(Entry::Link { to }) => link_target.as_deref() == Some(to.as_path()),
            Some(Entry::Content { sha256: hash }) if ft.is_file() => {
                let bytes =
                    fs::read(&path).with_context(|| format!("agents: read {}", path.display()))?;
                sha256(&bytes) == *hash
            }
            Some(Entry::Content { .. }) | Some(Entry::Merged { .. }) | None => false,
        };
        let state = if is_desired_link || managed_match {
            HarnessEntryState::Managed
        } else if wanted {
            HarnessEntryState::Conflict
        } else {
            HarnessEntryState::Unmanaged
        };
        entries.push(HarnessEntry { name, kind, state });
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(entries)
}

/// Resolves a harness's skills directory against `home`.
pub fn expand_skills_dir(
    harness: &str,
    settings: &crate::config::Harness,
    home: &Path,
) -> Option<PathBuf> {
    harness_skills_dir(harness, settings).map(|dir| crate::paths::expand(&dir, home))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Harness;

    #[test]
    fn frontmatter_description_is_flattened() {
        let tmp = tempfile::tempdir().unwrap();
        let md = tmp.path().join("SKILL.md");
        fs::write(
            &md,
            "---\nname: demo\ndescription: |\n  Does a thing\n  on two lines.\n---\n# Demo\n",
        )
        .unwrap();
        assert_eq!(
            skill_description(&md).as_deref(),
            Some("Does a thing on two lines.")
        );
    }

    #[test]
    fn scan_and_select_skills() {
        let tmp = tempfile::tempdir().unwrap();
        for name in ["a", "b", "c"] {
            let dir = tmp.path().join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join("SKILL.md"),
                format!("---\ndescription: {name}\n---\n"),
            )
            .unwrap();
        }
        fs::create_dir_all(tmp.path().join("no-skill")).unwrap();

        let found = scan_skills(tmp.path()).unwrap().unwrap();
        let names: Vec<_> = found.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["a", "b", "c"]);

        let skills = Skills {
            source: None,
            include: vec!["a".into(), "c".into()],
            exclude: vec!["c".into()],
        };
        assert_eq!(
            select_skills(&found, &skills, "s").unwrap(),
            vec!["a".to_string()]
        );
        let missing = select_skills(
            &found,
            &Skills {
                include: vec!["nope".into()],
                ..Skills::default()
            },
            "s",
        )
        .unwrap_err();
        assert!(missing.contains("nope"), "{missing}");
    }

    #[test]
    fn merge_lets_later_profiles_override_and_extends_lists() {
        let mut into = Agents::default();
        merge(
            &mut into,
            &Agents {
                harnesses: [(
                    "claude-code".to_string(),
                    Harness {
                        skills_dir: Some("~/one".into()),
                        providers: [(
                            "acme".to_string(),
                            HarnessProvider {
                                slots: [
                                    ("opus".to_string(), "old-opus".to_string()),
                                    ("sonnet".to_string(), "old-sonnet".to_string()),
                                ]
                                .into(),
                                agents: [("plan".to_string(), "old-plan".to_string())].into(),
                                fallbacks: vec!["old-fallback".into()],
                                ..Default::default()
                            },
                        )]
                        .into(),
                        ..Harness::default()
                    },
                )]
                .into(),
                providers: [(
                    "acme".to_string(),
                    Provider {
                        name: None,
                        api: ProviderApi::OpenAi,
                        base_url: "https://a.test".into(),
                        api_key: Some("dotenv://~/.env#A".into()),
                    },
                )]
                .into(),
                mcp: BTreeMap::new(),
                skills: Some(Skills {
                    source: Some("a".into()),
                    include: vec!["x".into()],
                    exclude: vec![],
                }),
            },
        );
        merge(
            &mut into,
            &Agents {
                harnesses: [
                    (
                        "claude-code".to_string(),
                        Harness {
                            providers: [(
                                "acme".to_string(),
                                HarnessProvider {
                                    model: Some("m".into()),
                                    slots: [("opus".to_string(), "new-opus".to_string())].into(),
                                    agents: [("plan".to_string(), "new-plan".to_string())].into(),
                                    fallbacks: vec!["new-fallback".into()],
                                },
                            )]
                            .into(),
                            default: Some("acme".into()),
                            ..Harness::default()
                        },
                    ),
                    ("codex".to_string(), Harness::default()),
                ]
                .into(),
                providers: [(
                    "acme".to_string(),
                    Provider {
                        name: Some("Acme".into()),
                        api: ProviderApi::Anthropic,
                        base_url: "https://b.test".into(),
                        api_key: None,
                    },
                )]
                .into(),
                mcp: BTreeMap::new(),
                skills: Some(Skills {
                    source: Some("b".into()),
                    include: vec!["y".into()],
                    exclude: vec!["z".into()],
                }),
            },
        );
        assert_eq!(
            into.harnesses["claude-code"].skills_dir.as_deref(),
            Some("~/one")
        );
        assert_eq!(
            into.harnesses["claude-code"].default.as_deref(),
            Some("acme")
        );
        assert_eq!(
            into.harnesses["claude-code"].providers["acme"]
                .model
                .as_deref(),
            Some("m")
        );
        let slots = &into.harnesses["claude-code"].providers["acme"].slots;
        assert_eq!(slots["opus"], "new-opus");
        assert_eq!(slots["sonnet"], "old-sonnet");
        let agents = &into.harnesses["claude-code"].providers["acme"].agents;
        assert_eq!(agents["plan"], "new-plan");
        assert_eq!(
            into.harnesses["claude-code"].providers["acme"].fallbacks,
            ["new-fallback"]
        );
        assert!(into.harnesses.contains_key("codex"));
        assert_eq!(into.providers["acme"].base_url, "https://b.test");
        assert_eq!(into.providers["acme"].api, ProviderApi::Anthropic);
        let skills = into.skills.unwrap();
        assert_eq!(skills.source.as_deref(), Some("b"));
        assert_eq!(skills.include, ["x", "y"]);
        assert_eq!(skills.exclude, ["z"]);
    }

    #[test]
    fn diff_agents_returns_unified_diff_without_writing() {
        let dir = tempfile::tempdir().unwrap();
        let original =
            "version: 1\nhosts:\n  mac:\n    profiles: [base]\nprofiles:\n  base:\n    vars: {}\n";
        let path = dir.path().join(CONFIG_FILE);
        fs::write(&path, original).unwrap();

        let agents = Agents {
            harnesses: BTreeMap::from([("claude-code".into(), Harness::default())]),
            ..Default::default()
        };
        let diff = diff_agents(dir.path(), "base", &agents).unwrap().unwrap();
        assert!(diff.contains("a/kitout.yaml"));
        assert!(diff.contains("+    agents:"));
        assert!(diff.contains("claude-code"));
        // File on disk must remain untouched.
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }

    #[test]
    fn save_agents_keeps_comments_and_round_trips() {
        let tmp = tempfile::tempdir().unwrap();
        let text = "# top comment\nversion: 1\nhosts: { h: { profiles: [p] } }\nprofiles:\n  p:\n    # keep me\n    files: {}\n";
        fs::write(tmp.path().join(CONFIG_FILE), text).unwrap();
        let agents = Agents {
            harnesses: [
                ("claude-code".to_string(), Harness::default()),
                (
                    "opencode".to_string(),
                    Harness {
                        skills_dir: Some("~/custom/skills".into()),
                        providers: [(
                            "acme".to_string(),
                            HarnessProvider {
                                model: Some("m".into()),
                                ..Default::default()
                            },
                        )]
                        .into(),
                        default: Some("acme".into()),
                    },
                ),
            ]
            .into(),
            providers: [(
                "acme".to_string(),
                Provider {
                    name: Some("Acme".into()),
                    api: ProviderApi::OpenAi,
                    base_url: "https://a.test/v1".into(),
                    api_key: Some("dotenv://~/.env#ACME_KEY".into()),
                },
            )]
            .into(),
            mcp: [(
                "github".to_string(),
                crate::config::McpServer {
                    command: Some("npx".into()),
                    args: vec!["-y".into(), "@modelcontextprotocol/server-github".into()],
                    env: [(
                        "TOKEN".to_string(),
                        "dotenv://~/.env#GITHUB_TOKEN".to_string(),
                    )]
                    .into(),
                    ..Default::default()
                },
            )]
            .into(),
            skills: Some(Skills {
                source: Some("home/agents/skills".into()),
                include: vec!["grilling".into()],
                exclude: vec![],
            }),
        };
        save_agents(tmp.path(), "p", &agents).unwrap();
        let saved = fs::read_to_string(tmp.path().join(CONFIG_FILE)).unwrap();
        assert!(saved.contains("# top comment"), "{saved}");
        assert!(saved.contains("# keep me"), "{saved}");
        let parsed = Config::load(tmp.path()).unwrap();
        let p = &parsed.profiles["p"].agents;
        assert!(p.harnesses.contains_key("claude-code"));
        assert_eq!(
            p.harnesses["opencode"].skills_dir.as_deref(),
            Some("~/custom/skills")
        );
        assert_eq!(
            p.skills.as_ref().unwrap().source.as_deref(),
            Some("home/agents/skills")
        );
        assert_eq!(p.skills.as_ref().unwrap().include, ["grilling"]);
        assert_eq!(p.harnesses["opencode"].default.as_deref(), Some("acme"));
        assert_eq!(
            p.harnesses["opencode"].providers["acme"].model.as_deref(),
            Some("m")
        );
        assert_eq!(p.providers["acme"].base_url, "https://a.test/v1");
        assert_eq!(
            p.providers["acme"].api_key.as_deref(),
            Some("dotenv://~/.env#ACME_KEY")
        );
        assert_eq!(p.mcp["github"].command.as_deref(), Some("npx"));
        assert_eq!(
            p.mcp["github"].args,
            ["-y", "@modelcontextprotocol/server-github"]
        );
        assert_eq!(p.mcp["github"].env["TOKEN"], "dotenv://~/.env#GITHUB_TOKEN");

        save_agents(tmp.path(), "p", &Agents::default()).unwrap();
        let saved = fs::read_to_string(tmp.path().join(CONFIG_FILE)).unwrap();
        assert!(!saved.contains("agents:"), "{saved}");
        assert!(saved.contains("# keep me"), "{saved}");
    }

    #[test]
    fn merge_replaces_mcp_servers_by_name() {
        let mut into = Agents::default();
        merge(
            &mut into,
            &Agents {
                mcp: [(
                    "github".to_string(),
                    crate::config::McpServer {
                        command: Some("npx".into()),
                        ..Default::default()
                    },
                )]
                .into(),
                ..Default::default()
            },
        );
        merge(
            &mut into,
            &Agents {
                mcp: [
                    (
                        "github".to_string(),
                        crate::config::McpServer {
                            url: Some("https://mcp.example.com/mcp".into()),
                            ..Default::default()
                        },
                    ),
                    (
                        "docs".to_string(),
                        crate::config::McpServer {
                            url: Some("https://docs.example.com/mcp".into()),
                            ..Default::default()
                        },
                    ),
                ]
                .into(),
                ..Default::default()
            },
        );
        assert_eq!(into.mcp.len(), 2);
        assert_eq!(
            into.mcp["github"].url.as_deref(),
            Some("https://mcp.example.com/mcp")
        );
        assert_eq!(into.mcp["github"].command, None);
        assert_eq!(
            into.mcp["docs"].url.as_deref(),
            Some("https://docs.example.com/mcp")
        );
    }

    #[test]
    fn harness_entries_show_managed_conflicts_and_unmanaged() {
        use std::os::unix::fs::symlink;

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let home = root.join("home");
        let source = root.join("repo/agents/skills");
        for name in ["alpha", "old"] {
            fs::create_dir_all(source.join(name)).unwrap();
            fs::write(source.join(name).join("SKILL.md"), name).unwrap();
        }
        let dir = home.join(".claude/skills");
        fs::create_dir_all(&dir).unwrap();
        symlink(source.join("alpha"), dir.join("alpha")).unwrap();
        symlink(root.join("elsewhere/skills/beta"), dir.join("beta")).unwrap();
        fs::create_dir_all(dir.join("gamma")).unwrap();

        let selected = vec!["alpha".to_string(), "beta".to_string()];
        let entries =
            scan_harness_entries(&dir, &home, &source, &selected, &State::default()).unwrap();
        let states: Vec<_> = entries.iter().map(|e| (e.name.as_str(), e.state)).collect();
        assert_eq!(
            states,
            [
                ("alpha", HarnessEntryState::Managed),
                ("beta", HarnessEntryState::Conflict),
                ("gamma", HarnessEntryState::Unmanaged),
            ]
        );
        assert_eq!(entries[2].kind, "directory");
        assert!(
            entries[1].kind.starts_with("symlink to "),
            "{:?}",
            entries[1].kind
        );

        // An entry kitout recorded in state stays managed even when the repo
        // no longer selects it; applying will remove it.
        let codex = home.join(".codex/skills");
        fs::create_dir_all(&codex).unwrap();
        symlink(source.join("old"), codex.join("old")).unwrap();
        let mut state = State::default();
        state.files.insert(
            codex.join("old"),
            Entry::Link {
                to: source.join("old"),
            },
        );
        let entries = scan_harness_entries(&codex, &home, &source, &selected, &state).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].state, HarnessEntryState::Managed);

        let missing = home.join(".missing/skills");
        assert!(
            scan_harness_entries(&missing, &home, &source, &selected, &state)
                .unwrap()
                .is_empty()
        );
    }
}
