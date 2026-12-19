use std::collections::BTreeMap;

use loadout_core::{
    ApplyEvent, ApplyReport, Config, Context, Engine, Machine, Maintenance, MaintenanceInfo,
    MaintenanceOutcome, NixAction, NixStatus, Overview, PackageBackend, Plan, Resolution,
};
use serde::Serialize;
use tauri::ipc::Channel;

type CmdResult<T> = Result<T, String>;

fn err(e: anyhow::Error) -> String {
    format!("{e:#}")
}

/// Runs blocking engine work (file IO, `op` prompts) off the main thread.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> CmdResult<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
        .map_err(err)
}

fn engine() -> anyhow::Result<Engine> {
    Engine::open(Context::discover(None, None)?)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MachineInfo {
    repo: Option<String>,
    host: Option<String>,
    hostname: Option<String>,
    config_path: String,
    version: &'static str,
}

#[tauri::command]
async fn machine() -> CmdResult<MachineInfo> {
    blocking(|| {
        let m = Machine::load()?;
        Ok(MachineInfo {
            repo: m.repo.map(|r| r.display().to_string()),
            host: m.host,
            hostname: loadout_core::machine::hostname(),
            config_path: Machine::path()?.display().to_string(),
            version: loadout_core::VERSION,
        })
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RepoState {
    exists: bool,
    has_config: bool,
}

#[tauri::command]
async fn repo_state(path: String) -> CmdResult<RepoState> {
    blocking(move || {
        let path = loadout_core::paths::expand_home(&path)?;
        Ok(RepoState {
            exists: path.is_dir(),
            has_config: path.join(loadout_core::config::CONFIG_FILE).is_file(),
        })
    })
    .await
}

#[tauri::command]
async fn clone_repo(url: String, dest: String) -> CmdResult<String> {
    blocking(move || {
        let dest = loadout_core::paths::expand_home(&dest)?;
        Ok(loadout_core::repo::clone(&url, &dest)?
            .display()
            .to_string())
    })
    .await
}

#[derive(Serialize)]
struct HostInfo {
    name: String,
    profiles: Vec<String>,
}

#[tauri::command]
async fn list_hosts(repo: String) -> CmdResult<Vec<HostInfo>> {
    blocking(move || {
        let repo = loadout_core::paths::expand_home(&repo)?;
        let cfg = Config::load(&repo)?;
        Ok(cfg
            .hosts
            .into_iter()
            .map(|(name, h)| HostInfo {
                name,
                profiles: h.profiles,
            })
            .collect())
    })
    .await
}

#[tauri::command]
async fn set_machine(repo: String, host: String) -> CmdResult<()> {
    blocking(move || {
        let repo = loadout_core::paths::expand_home(&repo)?;
        if !repo.is_dir() {
            anyhow::bail!("repo: {} does not exist", repo.display());
        }
        let repo = std::fs::canonicalize(&repo)?;
        let cfg = Config::load(&repo)?;
        if !cfg.hosts.contains_key(&host) {
            anyhow::bail!("host {host:?} is not defined in {}", repo.display());
        }
        Machine {
            repo: Some(repo),
            host: Some(host),
        }
        .save()
    })
    .await
}

#[tauri::command]
async fn overview() -> CmdResult<Overview> {
    blocking(|| engine()?.overview()).await
}

#[tauri::command]
async fn plan() -> CmdResult<Plan> {
    blocking(|| engine()?.plan()).await
}

/// Applies the plan, streaming progress as it runs.
#[tauri::command]
async fn apply(
    resolutions: BTreeMap<String, Resolution>,
    on_event: Channel<ApplyEvent>,
) -> CmdResult<ApplyReport> {
    blocking(move || {
        engine()?.apply_with(&resolutions, &mut |event| {
            let _ = on_event.send(event);
        })
    })
    .await
}

/// Applies only one backend's package changes, streaming progress as it runs.
#[tauri::command]
async fn apply_packages(
    backend: PackageBackend,
    on_event: Channel<ApplyEvent>,
) -> CmdResult<ApplyReport> {
    blocking(move || {
        engine()?.apply_packages_with(Some(backend), &mut |event| {
            let _ = on_event.send(event);
        })
    })
    .await
}

/// What nix has on this machine. Read-only.
#[tauri::command]
async fn nix_status() -> CmdResult<NixStatus> {
    blocking(|| engine()?.nix_status()).await
}

/// Runs one of nix's housekeeping commands, streaming progress as it runs.
#[tauri::command]
async fn run_nix(action: NixAction, on_event: Channel<ApplyEvent>) -> CmdResult<()> {
    blocking(move || {
        engine()?.run_nix(action, &mut |event| {
            let _ = on_event.send(event);
        })
    })
    .await
}

/// The housekeeping commands a package backend offers.
#[tauri::command]
async fn maintenance(backend: PackageBackend) -> CmdResult<Vec<MaintenanceInfo>> {
    blocking(move || engine().map(|engine| engine.maintenance(backend))).await
}

/// Runs one housekeeping command, streaming progress as it runs.
#[tauri::command]
async fn run_maintenance(
    action: Maintenance,
    on_event: Channel<ApplyEvent>,
) -> CmdResult<MaintenanceOutcome> {
    blocking(move || {
        engine()?.run_maintenance(action, &mut |event| {
            let _ = on_event.send(event);
        })
    })
    .await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            machine,
            repo_state,
            clone_repo,
            list_hosts,
            set_machine,
            overview,
            plan,
            apply,
            apply_packages,
            nix_status,
            run_nix,
            maintenance,
            run_maintenance
        ])
        .run(tauri::generate_context!())
        .expect("error while running loadout");
}
