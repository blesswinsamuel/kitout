use std::collections::BTreeMap;
use std::path::PathBuf;

use loadout_core::{ApplyReport, Config, Context, Engine, Machine, Overview, Plan, Resolution};
use serde::Serialize;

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
            config_path: Machine::path()?.display().to_string(),
            version: loadout_core::VERSION,
        })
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
        let cfg = Config::load(&PathBuf::from(repo))?;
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

#[tauri::command]
async fn apply(resolutions: BTreeMap<String, Resolution>) -> CmdResult<ApplyReport> {
    blocking(move || engine()?.apply(&resolutions)).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            machine,
            list_hosts,
            set_machine,
            overview,
            plan,
            apply
        ])
        .run(tauri::generate_context!())
        .expect("error while running loadout");
}
