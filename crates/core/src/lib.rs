//! loadout core: shared by the CLI and the desktop app.

pub mod config;
pub mod files;
pub mod machine;
pub mod paths;
pub mod repo;
pub mod resolve;
pub mod secrets;
pub mod state;
pub mod template;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Result, anyhow};
use serde::Serialize;

pub use config::Config;
pub use files::{Action, ApplyReport, Outcome, Plan, PlanItem, Resolution};
pub use machine::Machine;
pub use resolve::Resolved;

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
    /// Builds a context from explicit overrides, then `LOADOUT_REPO` /
    /// `LOADOUT_HOST`, then `machine.yaml`.
    pub fn discover(repo: Option<PathBuf>, host: Option<String>) -> Result<Context> {
        let machine = Machine::load()?;
        let repo = repo
            .or_else(|| std::env::var_os("LOADOUT_REPO").map(PathBuf::from))
            .or(machine.repo)
            .ok_or_else(|| anyhow!("no repo configured; run `loadout use <repo> <host>`"))?;
        let host = host
            .or_else(|| std::env::var("LOADOUT_HOST").ok())
            .or(machine.host)
            .ok_or_else(|| anyhow!("no host configured; run `loadout use <repo> <host>`"))?;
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
        let config = Config::load(&ctx.repo)?;
        let secrets = Arc::new(secrets::Secrets::new(ctx.home.clone(), ctx.repo.clone()));
        Ok(Engine {
            ctx,
            config,
            secrets,
        })
    }

    pub fn resolve(&self) -> Result<Resolved> {
        resolve::resolve(&self.config, &self.ctx.host, &self.ctx.repo, &self.ctx.home)
    }

    fn files_ctx(&self) -> files::FilesContext<'_> {
        files::FilesContext {
            home: &self.ctx.home,
            state_dir: &self.ctx.state_dir,
            secrets: self.secrets.clone(),
        }
    }

    pub fn plan(&self) -> Result<Plan> {
        files::plan(&self.resolve()?, &self.files_ctx())
    }

    pub fn apply(&self, resolutions: &BTreeMap<String, Resolution>) -> Result<ApplyReport> {
        files::apply(&self.resolve()?, &self.files_ctx(), resolutions)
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
