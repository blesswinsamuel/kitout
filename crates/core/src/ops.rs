//! Operations shared identically by the HTTP web server and the Tauri shell,
//! so both fronts stay in lockstep and cannot drift (e.g. preserving `machine.web`).

use std::collections::BTreeMap;

use anyhow::{Context as _, Result, anyhow};
use serde::Serialize;

use crate::{
    ApplyLayer, ApplyReport, Config, HostSummary, Machine, Plan, RemoteInstallResult,
    RemoteMachine, RemoteStatus, Resolution, VERSION, config, machine, paths, repo, rpc, runner,
};

#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct MachineInfo {
    pub repo: Option<String>,
    pub host: Option<String>,
    pub hostname: Option<String>,
    pub config_path: String,
    #[ts(type = "string")]
    pub version: &'static str,
}

#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RepoState {
    pub exists: bool,
    pub has_config: bool,
}

pub fn machine_info() -> Result<MachineInfo> {
    let m = Machine::load()?;
    Ok(MachineInfo {
        repo: m.repo.map(|r| r.display().to_string()),
        host: m.host,
        hostname: machine::hostname(),
        config_path: Machine::path()?.display().to_string(),
        version: VERSION,
    })
}

pub fn repo_state(path: &str) -> Result<RepoState> {
    let expanded = paths::expand_home(path)?;
    Ok(RepoState {
        exists: expanded.is_dir(),
        has_config: expanded.join(config::CONFIG_FILE).is_file(),
    })
}

pub fn clone_repo(url: &str, dest: &str) -> Result<String> {
    let dest = paths::expand_home(dest)?;
    Ok(repo::clone(url, &dest)?.display().to_string())
}

pub fn list_hosts(repo_path: &str) -> Result<Vec<HostSummary>> {
    let repo_path = paths::expand_home(repo_path)?;
    let cfg = Config::load(&repo_path)?;
    Ok(cfg
        .hosts
        .into_iter()
        .map(|(name, host)| HostSummary {
            name,
            profiles: host.profiles,
        })
        .collect())
}

/// Updates `repo` and `host` in `machine.yaml` while preserving all other
/// settings (including `web`).
pub fn set_machine(repo_path: &str, host: &str) -> Result<()> {
    let repo_path = paths::expand_home(repo_path)?;
    if !repo_path.is_dir() {
        return Err(anyhow!("repo: {} does not exist", repo_path.display()));
    }
    let repo_path = std::fs::canonicalize(&repo_path)
        .with_context(|| format!("repo: canonicalize {}", repo_path.display()))?;
    let cfg = Config::load(&repo_path)?;
    if !cfg.hosts.contains_key(host) {
        return Err(anyhow!(
            "host {host:?} is not defined in {}",
            repo_path.display()
        ));
    }
    let mut m = Machine::load()?;
    m.repo = Some(repo_path);
    m.host = Some(host.to_string());
    m.save()
}

pub fn remotes_list() -> Result<Vec<RemoteMachine>> {
    rpc::list_remotes()
}

pub fn remotes_add(remote: RemoteMachine) -> Result<Vec<RemoteMachine>> {
    rpc::add_remote(remote)
}

pub fn remotes_remove(name: &str) -> Result<Vec<RemoteMachine>> {
    rpc::remove_remote(name)
}

pub fn remote_status(name: Option<&str>) -> Result<Vec<RemoteStatus>> {
    let exec = runner::Command;
    let remotes = match name {
        Some(n) => vec![rpc::find_remote(n)?],
        None => rpc::list_remotes()?,
    };
    Ok(remotes
        .into_iter()
        .map(|remote| rpc::probe_remote(&remote, &exec))
        .collect())
}

pub fn remote_plan(name: &str) -> Result<Plan> {
    let exec = runner::Command;
    let remote = rpc::find_remote(name)?;
    rpc::plan_remote(&remote, &exec)
}

pub fn remote_apply(
    name: &str,
    resolutions: &BTreeMap<String, Resolution>,
    layers: Option<&[ApplyLayer]>,
) -> Result<ApplyReport> {
    let exec = runner::Command;
    let remote = rpc::find_remote(name)?;
    rpc::apply_remote(&remote, resolutions, layers, &exec)
}

pub fn remote_install(name: &str, version: Option<&str>) -> Result<RemoteInstallResult> {
    let exec = runner::Command;
    let remote = rpc::find_remote(name)?;
    rpc::install_remote_binary(&remote, version, &exec)
}
