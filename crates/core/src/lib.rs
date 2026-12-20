//! kitout core: shared by the CLI and the desktop app.

pub mod agents;
pub mod auth;
pub mod config;
pub mod events;
pub mod files;
pub mod jobs;
pub mod machine;
pub mod macos;
pub mod maintenance;
pub mod mcp;
pub mod mcp_registry;
pub mod merge;
pub mod models;
pub mod nix;
pub mod packages;
pub mod paths;
pub mod providers;
pub mod repo;
pub mod resolve;
pub mod runner;
pub mod secrets;
pub mod skills;
pub mod state;
pub mod template;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context as _, Result, anyhow};
use serde::Serialize;

pub use config::Config;
pub use events::ApplyEvent;
pub use files::{Action, ApplyReport, Outcome, Plan, PlanItem, Resolution};
pub use jobs::{
    JobEvent, JobKind, JobProgress, JobRequest, JobSnapshot, JobStatus, Jobs, OperationLock,
};
pub use machine::{DEFAULT_WEB_PORT, Machine, Web};
pub use macos::MacosItem;
pub use maintenance::{Maintenance, MaintenanceInfo, MaintenanceOutcome};
pub use nix::{ClosureChange, ClosureChangeKind, NixAction, NixFlavor, NixStatus, SwitchPlan};
pub use packages::{PackageBackend, PackageItem};
pub use resolve::Resolved;
pub use runner::{Command, Executor};
pub use secrets::{SecretRef, SecretScheme, SecretUse, SecretUseKind};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Everything a run needs to know about this machine.
#[derive(Debug, Clone)]
pub struct Context {
    pub repo: PathBuf,
    pub host: String,
    pub home: PathBuf,
    pub state_dir: PathBuf,
}

impl Context {
    /// Builds a context from explicit overrides, then `KITOUT_REPO` /
    /// `KITOUT_HOST`, then `machine.yaml`.
    pub fn discover(repo: Option<PathBuf>, host: Option<String>) -> Result<Context> {
        let machine = Machine::load()?;
        let repo = repo
            .or_else(|| std::env::var_os("KITOUT_REPO").map(PathBuf::from))
            .or(machine.repo)
            .ok_or_else(|| anyhow!("no repo configured; run `kitout use <repo> <host>`"))?;
        let host = host
            .or_else(|| std::env::var("KITOUT_HOST").ok())
            .or(machine.host)
            .ok_or_else(|| anyhow!("no host configured; run `kitout use <repo> <host>`"))?;
        Ok(Context {
            repo,
            host,
            home: paths::home()?,
            state_dir: paths::state_dir()?,
        })
    }
}

pub struct Engine {
    pub ctx: Context,
    pub config: Config,
    secrets: Arc<secrets::Secrets>,
    exec: Arc<dyn runner::Executor>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub repo: String,
    pub host: String,
    pub hosts: Vec<HostSummary>,
    pub profiles: Vec<String>,
    pub file_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostSummary {
    pub name: String,
    pub profiles: Vec<String>,
}

impl Engine {
    pub fn open(ctx: Context) -> Result<Engine> {
        Engine::with_executor(ctx, Arc::new(runner::Command))
    }

    /// For tests: everything runs through `exec`.
    pub fn with_executor(ctx: Context, exec: Arc<dyn runner::Executor>) -> Result<Engine> {
        let config = Config::load(&ctx.repo)?;
        let secrets = Arc::new(secrets::Secrets::with_executor(
            ctx.home.clone(),
            ctx.repo.clone(),
            exec.clone(),
        ));
        Ok(Engine {
            ctx,
            config,
            secrets,
            exec,
        })
    }

    pub fn resolve(&self) -> Result<Resolved> {
        let config_home = paths::config_home(&self.ctx.home);
        resolve::resolve(
            &self.config,
            &self.ctx.host,
            &self.ctx.repo,
            &self.ctx.home,
            &config_home,
        )
    }

    fn files_ctx(&self) -> files::FilesContext<'_> {
        files::FilesContext {
            home: &self.ctx.home,
            state_dir: &self.ctx.state_dir,
            secrets: self.secrets.clone(),
        }
    }

    fn system_ctx(&self) -> runner::SystemContext<'_> {
        runner::SystemContext {
            home: &self.ctx.home,
            exec: self.exec.as_ref(),
        }
    }

    pub fn plan(&self) -> Result<Plan> {
        let resolved = self.resolve()?;
        let files = files::plan(&resolved, &self.files_ctx())?;
        Ok(Plan {
            items: files.items,
            packages: packages::plan(&resolved.packages, &self.system_ctx())?,
            macos: macos::plan(&resolved.macos, &self.system_ctx())?,
        })
    }

    /// Applies files, then packages, then macOS — so a generated config exists
    /// before the tool that reads it runs, and the Dock restarts last.
    pub fn apply(&self, resolutions: &BTreeMap<String, Resolution>) -> Result<ApplyReport> {
        self.apply_with(resolutions, &mut |_| {})
    }

    /// Same as [`Engine::apply`], streaming progress as it runs.
    pub fn apply_with(
        &self,
        resolutions: &BTreeMap<String, Resolution>,
        on_event: &mut dyn FnMut(ApplyEvent),
    ) -> Result<ApplyReport> {
        let resolved = self.resolve()?;
        let mut report = files::apply(&resolved, &self.files_ctx(), resolutions, on_event)?;
        let ctx = self.system_ctx();
        report
            .results
            .extend(packages::apply(&resolved.packages, &ctx, None, on_event)?);
        report
            .results
            .extend(macos::apply(&resolved.macos, &ctx, on_event)?);
        Ok(report)
    }

    /// Applies only package changes, limited to `backend` when given. Files
    /// and macOS settings are left alone.
    pub fn apply_packages(&self, backend: Option<PackageBackend>) -> Result<ApplyReport> {
        self.apply_packages_with(backend, &mut |_| {})
    }

    /// Same as [`Engine::apply_packages`], streaming events as commands run.
    pub fn apply_packages_with(
        &self,
        backend: Option<PackageBackend>,
        on_event: &mut dyn FnMut(ApplyEvent),
    ) -> Result<ApplyReport> {
        let resolved = self.resolve()?;
        Ok(ApplyReport {
            results: packages::apply(&resolved.packages, &self.system_ctx(), backend, on_event)?,
            ..ApplyReport::default()
        })
    }

    /// Runs one package's own upgrade command, streaming its output.
    pub fn upgrade(
        &self,
        kind: packages::PackageKind,
        name: &str,
        on_event: &mut dyn FnMut(ApplyEvent),
    ) -> Result<()> {
        packages::upgrade(kind, name, &self.system_ctx(), on_event)
    }

    /// Sets a mise tool's pin in the profile that declares it in
    /// `kitout.yaml`, returning what changed.
    pub fn set_mise_pin(&self, tool: &str, version: &str) -> Result<packages::PinBump> {
        let resolved = self.resolve()?;
        let profile = resolved
            .packages
            .mise
            .as_ref()
            .and_then(|mise| mise.tool_profiles.get(tool))
            .ok_or_else(|| anyhow!("packages: {tool:?} is not a mise tool of this host"))?;
        packages::set_mise_requirement(&self.ctx.repo, profile, tool, version)
    }

    /// What nix has on this machine: version, system generation, the user
    /// profile's packages and generations, and the repo's locked flake inputs.
    /// Read-only.
    pub fn nix_status(&self) -> Result<nix::NixStatus> {
        nix::status(&self.system_ctx(), &self.ctx.repo)
    }

    /// Runs one of nix's housekeeping commands, streaming its output.
    pub fn run_nix(
        &self,
        action: nix::NixAction,
        on_event: &mut dyn FnMut(ApplyEvent),
    ) -> Result<()> {
        nix::run(action, &self.system_ctx(), &self.ctx.repo, on_event)
    }

    /// The flake output name this host switches, from `nix.host` in the
    /// config or the host name.
    fn nix_host(&self) -> Option<String> {
        self.config
            .hosts
            .get(&self.ctx.host)
            .and_then(|host| host.nix.as_ref())
            .and_then(|nix| nix.host.clone())
    }

    /// Builds the system the repo's flake describes and compares it with the
    /// running one, streaming the build. Changes nothing.
    pub fn nix_plan_switch(&self, on_event: &mut dyn FnMut(ApplyEvent)) -> Result<nix::SwitchPlan> {
        nix::plan_switch(
            &self.system_ctx(),
            &self.ctx.repo,
            &self.ctx.host,
            self.nix_host().as_deref(),
            on_event,
        )
    }

    /// Switches to the flake's system. `fingerprint` is the one from the
    /// preview; the switch refuses when the repo changed since then.
    pub fn nix_switch(
        &self,
        fingerprint: &str,
        on_event: &mut dyn FnMut(ApplyEvent),
    ) -> Result<()> {
        nix::switch_system(
            &self.system_ctx(),
            &self.ctx.repo,
            &self.ctx.host,
            self.nix_host().as_deref(),
            fingerprint,
            on_event,
        )
    }

    /// The housekeeping actions a package backend offers.
    pub fn maintenance(&self, backend: PackageBackend) -> Vec<maintenance::MaintenanceInfo> {
        maintenance::for_backend(backend)
    }

    /// Runs one package backend's housekeeping command, streaming its output.
    pub fn run_maintenance(
        &self,
        action: maintenance::Maintenance,
        on_event: &mut dyn FnMut(ApplyEvent),
    ) -> Result<maintenance::MaintenanceOutcome> {
        maintenance::run(action, &self.system_ctx(), on_event)
    }

    /// Harnesses, skill sources and skills configured for this host.
    pub fn agents_info(&self) -> Result<agents::AgentsInfo> {
        let resolved = self.resolve()?;
        let host = self
            .config
            .hosts
            .get(&self.ctx.host)
            .ok_or_else(|| anyhow!("unknown host {:?}", self.ctx.host))?;
        let profiles: Vec<_> = host
            .profiles
            .iter()
            .filter_map(|name| {
                self.config
                    .profiles
                    .get(name)
                    .map(|profile| agents::ProfileAgents {
                        profile: name.clone(),
                        agents: profile.agents.clone(),
                    })
            })
            .collect();
        let mut merged = config::Agents::default();
        for profile in &profiles {
            agents::merge(&mut merged, &profile.agents);
        }
        let source_dir = self.ctx.repo.join(&resolved.agents.source);
        let skills = agents::scan_skills(&source_dir)?.unwrap_or_default();
        let skill_sources =
            skills::locked_skills(&self.ctx.repo, &resolved.agents.source, self.exec.as_ref())?;
        let state = state::State::load(&self.ctx.state_dir)?;
        let config_home = paths::config_home(&self.ctx.home);
        let mut active_harnesses = Vec::new();
        for harness in &resolved.agents.harnesses {
            let entries = agents::scan_harness_entries(
                &harness.path,
                &self.ctx.home,
                &source_dir,
                &resolved.agents.skills,
                &state,
            )?;
            let existing_providers =
                providers::existing(&harness.id, &self.ctx.home, &config_home, &state);
            active_harnesses.push(agents::ActiveHarness {
                id: harness.id.clone(),
                label: harness.label.clone(),
                skills_dir: harness.skills_dir.clone(),
                providers: harness.providers.clone(),
                default: harness.default.clone(),
                existing_providers,
                entries,
            });
        }
        Ok(agents::AgentsInfo {
            host: self.ctx.host.clone(),
            profiles,
            known_harnesses: agents::KNOWN_HARNESSES
                .iter()
                .map(|spec| agents::KnownHarness {
                    id: spec.id.to_string(),
                    label: spec.label.to_string(),
                    default_skills_dir: spec.default_skills_dir.to_string(),
                    provider_config: spec.provider_config.map(str::to_string),
                    mcp_config: spec.mcp_config.map(str::to_string),
                    provider_apis: spec
                        .provider_apis
                        .iter()
                        .map(|api| api.as_str().to_string())
                        .collect(),
                    multi_provider: spec.multi_provider,
                    model_slots: spec.model_slots.to_vec(),
                    agent_model_path: spec.agent_model_path.map(str::to_string),
                    fallbacks_path: spec.fallbacks_path.map(str::to_string),
                })
                .collect(),
            source: resolved.agents.source.clone(),
            skills,
            providers: merged.providers,
            mcp: merged.mcp,
            active_harnesses,
            blocked: resolved.agents.blocked.clone(),
            skill_sources,
        })
    }

    /// Every secret reference in this host's merged agents config and
    /// templates, with whether it resolves. Values are never returned.
    pub fn secrets(&self) -> Result<Vec<secrets::SecretRef>> {
        fn record(
            uses: &mut BTreeMap<String, BTreeSet<secrets::SecretUse>>,
            reference: &str,
            kind: secrets::SecretUseKind,
            name: &str,
            field: Option<String>,
        ) {
            uses.entry(reference.to_string())
                .or_default()
                .insert(secrets::SecretUse {
                    kind,
                    name: name.to_string(),
                    field,
                });
        }

        let resolved = self.resolve()?;
        let host = self
            .config
            .hosts
            .get(&self.ctx.host)
            .ok_or_else(|| anyhow!("unknown host {:?}", self.ctx.host))?;
        let mut merged = config::Agents::default();
        for name in &host.profiles {
            if let Some(profile) = self.config.profiles.get(name) {
                agents::merge(&mut merged, &profile.agents);
            }
        }
        let mut uses: BTreeMap<String, BTreeSet<secrets::SecretUse>> = BTreeMap::new();
        for (id, provider) in &merged.providers {
            if let Some(reference) = &provider.api_key {
                record(
                    &mut uses,
                    reference,
                    secrets::SecretUseKind::Provider,
                    id,
                    Some("apiKey".into()),
                );
            }
        }
        for (name, server) in &merged.mcp {
            for (key, value) in &server.env {
                if secrets::is_valid_reference(value) {
                    record(
                        &mut uses,
                        value,
                        secrets::SecretUseKind::Mcp,
                        name,
                        Some(format!("env.{key}")),
                    );
                }
            }
            for (key, value) in &server.headers {
                if secrets::is_valid_reference(value) {
                    record(
                        &mut uses,
                        value,
                        secrets::SecretUseKind::Mcp,
                        name,
                        Some(format!("headers.{key}")),
                    );
                }
            }
        }
        for file in &resolved.files {
            if file.mode != config::Mode::Template {
                continue;
            }
            let Some(source_path) = &file.source_path else {
                continue;
            };
            let text = std::fs::read_to_string(source_path)
                .with_context(|| format!("secrets: read {}", source_path.display()))?;
            let name = file
                .source
                .clone()
                .unwrap_or_else(|| source_path.display().to_string());
            for reference in template::secret_refs(&text) {
                record(
                    &mut uses,
                    &reference,
                    secrets::SecretUseKind::Template,
                    &name,
                    None,
                );
            }
        }

        Ok(uses
            .into_iter()
            .map(|(reference, entries)| {
                let backend = secrets::SecretScheme::parse(&reference);
                let uses = entries.into_iter().collect();
                match self.secrets.resolve(&reference) {
                    Ok(_) => secrets::SecretRef {
                        reference,
                        backend,
                        resolved: true,
                        error: None,
                        uses,
                    },
                    Err(e) => secrets::SecretRef {
                        reference,
                        backend,
                        resolved: false,
                        error: Some(format!("{e:#}")),
                        uses,
                    },
                }
            })
            .collect())
    }

    /// Stores a `keychain://service/account` value in the OS keychain.
    pub fn set_secret(&self, reference: &str, value: &str) -> Result<()> {
        self.secrets.set_keychain(reference, value)
    }

    /// Checks each skill pinned in `kitout.lock` against its upstream branch.
    pub fn skills_check(&self) -> Result<Vec<skills::SkillUpdateStatus>> {
        skills::check(&self.ctx.repo, self.exec.as_ref())
    }

    /// Copies selected pinned skills from upstream into this host's skills
    /// source and moves their pins in `kitout.lock`.
    pub fn skills_update(
        &self,
        names: &[String],
        force: bool,
    ) -> Result<skills::SkillUpdateReport> {
        let resolved = self.resolve()?;
        skills::update(
            &self.ctx.repo,
            &resolved.agents.source,
            self.exec.as_ref(),
            names,
            force,
        )
    }

    /// Writes one profile's agents config back to `kitout.yaml`.
    pub fn save_agents(&self, profile: &str, agents: &config::Agents) -> Result<()> {
        agents::save_agents(&self.ctx.repo, profile, agents)
    }

    /// Providers and models from models.dev, served from the local cache
    /// unless `refresh` fetches a fresh snapshot.
    pub fn models(&self, refresh: bool) -> Result<models::Catalog> {
        models::load(&self.ctx.state_dir, self.exec.as_ref(), refresh)
    }

    /// Searches the official MCP registry. Runs only when the user asks.
    pub fn mcp_search(&self, query: &str) -> Result<mcp_registry::SearchResults> {
        mcp_registry::search(query, self.exec.as_ref())
    }

    pub fn overview(&self) -> Result<Overview> {
        let resolved = self.resolve()?;
        Ok(Overview {
            repo: self.ctx.repo.display().to_string(),
            host: self.ctx.host.clone(),
            hosts: self
                .config
                .hosts
                .iter()
                .map(|(name, h)| HostSummary {
                    name: name.clone(),
                    profiles: h.profiles.clone(),
                })
                .collect(),
            profiles: resolved.profiles.clone(),
            file_count: resolved.files.len(),
        })
    }
}
