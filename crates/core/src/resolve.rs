//! Merges a host's profiles into one flat description of what to manage.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use anyhow::{Result, anyhow, bail};
use serde::Serialize;

use crate::agents;
use crate::config::{Agents, Config, HarnessProvider, Macos, Mode, Vars};
use crate::mcp;
use crate::merge::MergeSpec;
use crate::packages;
use crate::paths;
use crate::providers;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resolved {
    pub host: String,
    pub profiles: Vec<String>,
    pub vars: Vars,
    pub files: Vec<ResolvedFile>,
    pub packages: packages::Desired,
    pub macos: Macos,
    pub agents: ResolvedAgents,
}

/// What the agents layer resolves to: skill targets are added to `files`.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedAgents {
    /// Skills directory in the repo, relative to the repo.
    pub source: String,
    /// Skills found and selected in `source`.
    pub skills: Vec<String>,
    /// Enabled harnesses and the directory each reads skills from.
    pub harnesses: Vec<ResolvedHarness>,
    /// Why skills cannot be planned, when something is wrong.
    pub blocked: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedHarness {
    pub id: String,
    pub label: String,
    /// Skills directory as shown to the user (with `~` for home).
    pub skills_dir: String,
    /// Providers configured for this harness, each with its optional model.
    pub providers: BTreeMap<String, HarnessProvider>,
    /// Provider id used by default, if one is selected.
    pub default: Option<String>,
    /// Absolute skills directory on this machine.
    #[serde(skip)]
    pub path: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedFile {
    /// Absolute target path.
    pub path: PathBuf,
    /// Source path relative to the repo, as written in the config.
    pub source: Option<String>,
    /// Absolute source path.
    pub source_path: Option<PathBuf>,
    pub mode: Mode,
    /// Content written for `Mode::Generated`.
    pub generated: Option<String>,
    /// Key-level edits for `Mode::Merge`.
    #[serde(skip)]
    pub merge: Option<MergeSpec>,
    /// The profile that defined this file (the last one, if several did).
    pub profile: String,
}

pub fn resolve(
    config: &Config,
    host: &str,
    repo: &Path,
    home: &Path,
    config_home: &Path,
) -> Result<Resolved> {
    let h = config.hosts.get(host).ok_or_else(|| {
        let known: Vec<_> = config.hosts.keys().map(String::as_str).collect();
        anyhow!("unknown host {host:?} (known: {})", known.join(", "))
    })?;

    let mut vars = Vars::new();
    let mut files: BTreeMap<PathBuf, ResolvedFile> = BTreeMap::new();
    let mut packages = packages::Desired::default();
    let mut macos = Macos::default();
    let mut agents = Agents::default();
    let mut agents_profile: Option<String> = None;
    for name in &h.profiles {
        let profile = &config.profiles[name];
        vars.extend(profile.vars.clone());
        packages::merge(&mut packages, &profile.packages, name);
        if let Some(dock) = &profile.macos.dock {
            macos.dock = Some(dock.clone());
        }
        macos
            .default_apps
            .extend(profile.macos.default_apps.clone());
        if !profile.agents.is_empty() {
            agents::merge(&mut agents, &profile.agents);
            agents_profile = Some(name.clone());
        }
        for (target, entry) in &profile.files {
            let spec = entry.spec();
            let path = paths::expand(target, home);
            if !path.is_absolute() {
                bail!("profile {name:?}: target {target:?} must be absolute or start with ~/");
            }
            check_source(&spec.source).map_err(|e| anyhow!("profile {name:?}: {target}: {e}"))?;
            files.insert(
                path.clone(),
                ResolvedFile {
                    path,
                    source_path: Some(repo.join(&spec.source)),
                    source: Some(spec.source),
                    mode: spec.mode,
                    generated: None,
                    merge: None,
                    profile: name.clone(),
                },
            );
        }
    }
    vars.extend(h.vars.clone());

    if let Some(mise) = &packages.mise {
        let path = config_home.join("mise").join("config.toml");
        if files.contains_key(&path) {
            bail!(
                "profile {:?}: packages.mise writes {}, so it cannot also be a file entry",
                mise.profile,
                path.display()
            );
        }
        let generated = packages::mise_toml(&mise.config)?;
        files.insert(
            path.clone(),
            ResolvedFile {
                path,
                source: None,
                source_path: None,
                mode: Mode::Generated,
                generated: Some(generated),
                merge: None,
                profile: mise.profile.clone(),
            },
        );
    }

    let resolved_agents = resolve_agents(
        &agents,
        agents_profile.as_deref(),
        repo,
        home,
        config_home,
        &mut files,
    )?;

    Ok(Resolved {
        host: host.to_string(),
        profiles: h.profiles.clone(),
        vars,
        files: files.into_values().collect(),
        packages,
        macos,
        agents: resolved_agents,
    })
}

fn resolve_agents(
    agents: &Agents,
    profile: Option<&str>,
    repo: &Path,
    home: &Path,
    config_home: &Path,
    files: &mut BTreeMap<PathBuf, ResolvedFile>,
) -> Result<ResolvedAgents> {
    let attrs = profile.unwrap_or_default().to_string();
    let skills = agents.skills.as_ref();
    let source = agents::skills_source(skills.unwrap_or(&crate::config::Skills::default()));
    let source = source.trim_end_matches('/').to_string();
    let mut out = ResolvedAgents {
        source: source.clone(),
        skills: Vec::new(),
        harnesses: Vec::new(),
        blocked: None,
    };
    let mut blocked: Vec<String> = Vec::new();

    let mut dirs: Vec<(String, PathBuf)> = Vec::new();
    for (id, settings) in &agents.harnesses {
        if let Some(dir) = agents::expand_skills_dir(id, settings, home) {
            out.harnesses.push(ResolvedHarness {
                id: id.clone(),
                label: agents::harness_spec(id)
                    .map(|spec| spec.label)
                    .unwrap_or(id.as_str())
                    .to_string(),
                skills_dir: paths::display(&dir, home),
                providers: settings.providers.clone(),
                default: settings.default.clone(),
                path: dir.clone(),
            });
            dirs.push((id.clone(), dir));
        }
    }

    // Provider and MCP configs are independent of skills: a harness can
    // configure either without skills being enabled. Both may target the same
    // file, so their merge ops are combined per harness.
    let mut planned: BTreeMap<PathBuf, String> = BTreeMap::new();
    for (id, settings) in &agents.harnesses {
        let has_providers = !settings.providers.is_empty();
        let has_mcp = !agents.mcp.is_empty() && mcp::supports(id);
        if !has_providers && !has_mcp {
            continue;
        }
        let mut planned_files: Vec<providers::PlannedFile> = Vec::new();
        let mut ok = true;
        if has_providers {
            match providers::plan(id, settings, &agents.providers, home, config_home) {
                Ok(files) => planned_files.extend(files),
                Err(reason) => {
                    blocked.push(reason);
                    ok = false;
                }
            }
        }
        if ok && has_mcp {
            match mcp::plan(id, &agents.mcp, home, config_home) {
                Ok(Some(file)) => {
                    if let Some(existing) = planned_files
                        .iter_mut()
                        .find(|planned| planned.path == file.path)
                    {
                        existing.spec.ops.extend(file.spec.ops);
                    } else {
                        planned_files.push(file);
                    }
                }
                Ok(None) => {}
                Err(reason) => blocked.push(reason),
            }
        }
        for planned_file in planned_files {
            let target = planned_file.path;
            if files.contains_key(&target) {
                bail!(
                    "profile {attrs:?}: agents writes {}, which is also in files",
                    paths::display(&target, home)
                );
            }
            if let Some(other) = planned.get(&target) {
                bail!(
                    "agents: harnesses {other} and {id} both write {}",
                    paths::display(&target, home)
                );
            }
            planned.insert(target.clone(), id.clone());
            files.insert(
                target.clone(),
                ResolvedFile {
                    path: target,
                    source: None,
                    source_path: None,
                    mode: Mode::Merge,
                    generated: None,
                    merge: Some(planned_file.spec),
                    profile: attrs.clone(),
                },
            );
        }
    }

    if let Some(skills) = skills
        && !dirs.is_empty()
    {
        let source_dir = repo.join(&source);
        match agents::scan_skills(&source_dir).map_err(|e| anyhow!("profile {profile:?}: {e:#}"))? {
            None => blocked.push(format!("agents: skills source {source} does not exist")),
            Some(available) => match agents::select_skills(&available, skills, &source) {
                Err(reason) => blocked.push(reason),
                Ok(selected) => {
                    out.skills = selected.clone();
                    let mut written: BTreeMap<PathBuf, String> = BTreeMap::new();
                    for (harness, dir) in &dirs {
                        for name in &selected {
                            let target = dir.join(name);
                            if files.contains_key(&target) {
                                bail!(
                                    "profile {attrs:?}: agents writes {}, which is also in files",
                                    paths::display(&target, home)
                                );
                            }
                            if let Some(other) = written.get(&target) {
                                bail!(
                                    "agents: harnesses {other} and {harness} both write {}",
                                    paths::display(&target, home)
                                );
                            }
                            written.insert(target.clone(), harness.clone());
                            let rel = format!("{source}/{name}");
                            files.insert(
                                target.clone(),
                                ResolvedFile {
                                    path: target,
                                    source_path: Some(repo.join(&rel)),
                                    source: Some(rel),
                                    mode: Mode::Link,
                                    generated: None,
                                    merge: None,
                                    profile: attrs.clone(),
                                },
                            );
                        }
                    }
                }
            },
        }
    }
    if !blocked.is_empty() {
        out.blocked = Some(blocked.join("; "));
    }
    Ok(out)
}

fn check_source(source: &str) -> Result<()> {
    let p = Path::new(source);
    if p.is_absolute() {
        bail!("source {source:?} must be relative to the repo");
    }
    if p.components().any(|c| matches!(c, Component::ParentDir)) {
        bail!("source {source:?} must stay inside the repo");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CFG: &str = r#"
version: 1
hosts:
  laptop: { profiles: [base, work], vars: { name: host } }
profiles:
  base:
    vars: { name: base, editor: vim }
    files:
      ~/.zshrc: files/zshrc
      ~/.gitconfig: { source: files/gitconfig, mode: template }
  work:
    vars: { name: work }
    files:
      ~/.zshrc: files/zshrc-work
"#;

    #[test]
    fn later_profiles_and_host_vars_win() {
        let cfg = Config::parse(CFG).unwrap();
        let r = resolve(
            &cfg,
            "laptop",
            Path::new("/repo"),
            Path::new("/home/u"),
            Path::new("/home/u/.config"),
        )
        .unwrap();
        assert_eq!(r.vars["name"], "host");
        assert_eq!(r.vars["editor"], "vim");
        let zshrc = r
            .files
            .iter()
            .find(|f| f.path == Path::new("/home/u/.zshrc"))
            .unwrap();
        assert_eq!(zshrc.source.as_deref(), Some("files/zshrc-work"));
        assert_eq!(zshrc.profile, "work");
        assert_eq!(r.files.len(), 2);
    }

    #[test]
    fn unknown_host_and_escaping_source_fail() {
        let cfg = Config::parse(CFG).unwrap();
        assert!(
            resolve(
                &cfg,
                "nope",
                Path::new("/r"),
                Path::new("/h"),
                Path::new("/h/.config")
            )
            .is_err()
        );
        let bad = Config::parse(
            "version: 1\nhosts: { h: { profiles: [p] } }\nprofiles: { p: { files: { ~/.x: ../x } } }",
        )
        .unwrap();
        assert!(
            resolve(
                &bad,
                "h",
                Path::new("/r"),
                Path::new("/h"),
                Path::new("/h/.config")
            )
            .is_err()
        );
    }

    #[test]
    fn unknown_profile_is_rejected_at_parse() {
        assert!(Config::parse("version: 1\nhosts: { h: { profiles: [missing] } }").is_err());
    }

    const PKG_CFG: &str = r#"
version: 1
hosts:
  studio: { profiles: [base, darwin] }
profiles:
  base:
    packages:
      brew:
        formulae: [jq, rg]
        casks: [zen]
        mas: [497799835, "497799835"]
      prune: false
      mise:
        tools: { bun: latest, node: "22" }
        settings: { use_versions_host: true }
  darwin:
    packages:
      brew: { formulae: [rg, fd] }
      prune: true
      mise:
        tools: { bun: "1.2.0" }
    macos:
      dock:
        settings: { tilesize: 122 }
        entries: [{ path: /Applications/Safari.app }]
      defaultApps:
        "uti:public.html": /Applications/Zen.app
"#;

    fn resolved(cfg: &str) -> Resolved {
        let cfg = Config::parse(cfg).unwrap();
        resolve(
            &cfg,
            "studio",
            Path::new("/repo"),
            Path::new("/home/u"),
            Path::new("/home/u/.config"),
        )
        .unwrap()
    }

    #[test]
    fn packages_union_dedupe_and_mise_layers_per_key() {
        let r = resolved(PKG_CFG);
        let formulae: Vec<_> = r
            .packages
            .brew
            .formulae
            .iter()
            .map(|n| n.name.as_str())
            .collect();
        assert_eq!(formulae, ["jq", "rg", "fd"]);
        assert_eq!(r.packages.brew.formulae[2].profile, "darwin");
        assert_eq!(r.packages.brew.mas.len(), 1);
        assert!(r.packages.prune);

        let mise = r.packages.mise.as_ref().unwrap();
        assert_eq!(mise.profile, "darwin");
        assert_eq!(mise.config.requirement("bun").unwrap(), "1.2.0");
        assert_eq!(mise.config.requirement("node").unwrap(), "22");
        assert!(mise.config.settings.contains_key("use_versions_host"));

        assert_eq!(r.macos.dock.as_ref().unwrap().settings["tilesize"], 122);
        assert_eq!(
            r.macos.default_apps["uti:public.html"],
            "/Applications/Zen.app"
        );
    }

    #[test]
    fn a_later_dock_replaces_the_whole_block() {
        let r = resolved(
            r#"
version: 1
hosts: { studio: { profiles: [a, b] } }
profiles:
  a:
    macos:
      dock:
        settings: { autohide: true, tilesize: 60 }
        entries: [{ path: /Applications/Safari.app }]
  b:
    macos:
      dock:
        entries: [{ path: /Applications/ForkLift.app }]
"#,
        );
        let dock = r.macos.dock.unwrap();
        assert_eq!(dock.entries.len(), 1);
        assert_eq!(
            dock.entries[0].path.as_deref(),
            Some("/Applications/ForkLift.app")
        );
        assert!(dock.settings.is_empty());
    }

    #[test]
    fn mise_generates_its_config_file() {
        let r = resolved(PKG_CFG);
        let mise = r.files.iter().find(|f| f.mode == Mode::Generated).unwrap();
        assert_eq!(mise.path, Path::new("/home/u/.config/mise/config.toml"));
        assert_eq!(mise.profile, "darwin");
        assert!(mise.source.is_none());
        let text = mise.generated.as_deref().unwrap();
        assert!(text.contains("bun = \"1.2.0\""), "{text}");
        assert!(text.contains("node = \"22\""), "{text}");
        assert!(text.contains("use_versions_host = true"), "{text}");
    }

    #[test]
    fn mcp_servers_are_planned_for_supported_harnesses_and_combined_with_providers() {
        let cfg = Config::parse(
            r#"
version: 1
hosts: { laptop: { profiles: [p] } }
profiles:
  p:
    agents:
      providers:
        acme: { api: openai, baseUrl: https://api.example.com, apiKey: "dotenv://~/.env#ACME" }
      mcp:
        fs: { command: npx, args: ["-y", "fs-mcp"] }
        hosted: { url: https://mcp.example.com/mcp }
      harnesses:
        claude-code: {}
        codex: { providers: { acme: {} } }
        opencode: { providers: { acme: {} } }
        pi: {}
"#,
        )
        .unwrap();
        let r = resolve(
            &cfg,
            "laptop",
            Path::new("/repo"),
            Path::new("/home/u"),
            Path::new("/home/u/.config"),
        )
        .unwrap();
        assert_eq!(r.agents.blocked, None);
        let merge = |path: &str| {
            r.files
                .iter()
                .find(|file| file.path == Path::new(path))
                .and_then(|file| file.merge.as_ref())
                .unwrap_or_else(|| panic!("no merge file at {path}"))
        };
        let claude = merge("/home/u/.claude.json");
        assert!(
            claude
                .ops
                .iter()
                .any(|op| op.path == ["mcpServers", "fs", "command"])
        );
        let codex = merge("/home/u/.codex/config.toml");
        assert!(
            codex
                .ops
                .iter()
                .any(|op| op.path == ["mcp_servers", "fs", "command"])
        );
        assert!(codex.ops.iter().any(|op| op.path[0] == "model_providers"));
        let opencode = merge("/home/u/.config/opencode/opencode.json");
        assert!(
            opencode
                .ops
                .iter()
                .any(|op| op.path == ["mcp", "hosted", "type"])
        );
        assert!(opencode.ops.iter().any(|op| op.path[0] == "provider"));
        assert!(
            !r.files
                .iter()
                .any(|file| file.path.starts_with("/home/u/.pi/agent") && file.merge.is_some())
        );
    }

    #[test]
    fn mise_and_a_file_entry_for_the_same_path_conflict() {
        let err = Config::parse(
            r#"
version: 1
hosts: { h: { profiles: [p] } }
profiles:
  p:
    packages:
      mise: { tools: { bun: latest } }
    files:
      ~/.config/mise/config.toml: mise/config.toml
"#,
        )
        .unwrap();
        let err = resolve(
            &err,
            "h",
            Path::new("/r"),
            Path::new("/h"),
            Path::new("/h/.config"),
        )
        .unwrap_err();
        assert!(format!("{err:#}").contains("cannot also be a file entry"));
    }
}
