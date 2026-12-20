use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use anyhow::Context as _;
use loadout_core::{
    ApplyEvent, ApplyReport, Config, Context, Engine, Machine, Maintenance, MaintenanceInfo,
    MaintenanceOutcome, NixAction, NixStatus, Overview, PackageBackend, Plan, Resolution,
    SwitchPlan,
};
use loadout_web::Server as WebServer;
use serde::Serialize;
use tauri::Manager as _;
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
            ..Machine::default()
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

/// Builds the flake's system and compares it with the running one.
/// Changes nothing on the machine.
#[tauri::command]
async fn nix_plan_switch(on_event: Channel<ApplyEvent>) -> CmdResult<SwitchPlan> {
    blocking(move || {
        engine()?.nix_plan_switch(&mut |event| {
            let _ = on_event.send(event);
        })
    })
    .await
}

/// Switches to the system a preview built, if the repo has not changed.
#[tauri::command]
async fn nix_switch(fingerprint: String, on_event: Channel<ApplyEvent>) -> CmdResult<()> {
    blocking(move || {
        engine()?.nix_switch(&fingerprint, &mut |event| {
            let _ = on_event.send(event);
        })
    })
    .await
}

/// Harnesses, skill sources and skills configured for this host.
#[tauri::command]
async fn agents_info() -> CmdResult<loadout_core::agents::AgentsInfo> {
    blocking(|| engine()?.agents_info()).await
}

/// Writes one profile's agents config back to loadout.yaml.
#[tauri::command]
async fn save_agents(profile: String, agents: loadout_core::config::Agents) -> CmdResult<()> {
    blocking(move || engine()?.save_agents(&profile, &agents)).await
}

/// Checks each skill pinned in loadout.lock against its upstream branch.
#[tauri::command]
async fn skills_check() -> CmdResult<Vec<loadout_core::skills::SkillUpdateStatus>> {
    blocking(|| engine()?.skills_check()).await
}

/// Copies selected pinned skills from upstream and moves their pins.
#[tauri::command]
async fn skills_update(
    names: Vec<String>,
    force: bool,
) -> CmdResult<loadout_core::skills::SkillUpdateReport> {
    blocking(move || engine()?.skills_update(&names, force)).await
}

/// Providers and models from models.dev (cached; `refresh` fetches again).
#[tauri::command]
async fn models(refresh: bool) -> CmdResult<loadout_core::models::Catalog> {
    blocking(move || engine()?.models(refresh)).await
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

/// The web UI the app serves while it runs. Sessions are kept on disk, so
/// restarting the server keeps everyone signed in; a new password ends them.
#[derive(Clone, Default)]
struct WebState(Arc<Mutex<Option<WebServer>>>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WebStatus {
    enabled: bool,
    port: u16,
    has_password: bool,
    running: bool,
    url: Option<String>,
}

fn status_of(state: &WebState, machine: &Machine) -> WebStatus {
    let server = lock(state);
    WebStatus {
        enabled: machine.web.enabled,
        port: machine.web.port,
        has_password: machine.web.password.is_some(),
        running: server.is_some(),
        url: server.as_ref().map(WebServer::url),
    }
}

fn lock(state: &WebState) -> std::sync::MutexGuard<'_, Option<WebServer>> {
    state.0.lock().unwrap_or_else(|e| e.into_inner())
}

/// Brings the server in line with `machine.web`, dropping the old one first so
/// the port is free.
fn restart_web(state: &WebState, machine: &Machine) -> anyhow::Result<()> {
    *lock(state) = None;
    if machine.web.enabled {
        let server = WebServer::start(loadout_web::Config {
            port: machine.web.port,
            password: machine.web.password.clone(),
            state_dir: loadout_core::paths::state_dir()?,
        })?;
        *lock(state) = Some(server);
    }
    Ok(())
}

#[tauri::command]
fn web_status(state: tauri::State<'_, WebState>) -> CmdResult<WebStatus> {
    let machine = Machine::load().map_err(err)?;
    Ok(status_of(&state, &machine))
}

/// Saves the web settings and starts or stops the server to match. With a
/// `password`, the old hash is replaced; without one it is left alone.
#[tauri::command]
async fn web_save(
    state: tauri::State<'_, WebState>,
    enabled: bool,
    port: u16,
    password: Option<String>,
) -> CmdResult<WebStatus> {
    let state = state.inner().clone();
    blocking(move || {
        let mut machine = Machine::load()?;
        if let Some(password) = password.filter(|p| !p.is_empty()) {
            machine.web.password = Some(loadout_core::auth::hash_password(&password)?);
        }
        machine.web.enabled = enabled;
        machine.web.port = port;
        machine.save()?;
        restart_web(&state, &machine)?;
        Ok(status_of(&state, &machine))
    })
    .await
}

#[tauri::command]
async fn web_clear_password(state: tauri::State<'_, WebState>) -> CmdResult<WebStatus> {
    let state = state.inner().clone();
    blocking(move || {
        let mut machine = Machine::load()?;
        machine.web.password = None;
        machine.save()?;
        restart_web(&state, &machine)?;
        Ok(status_of(&state, &machine))
    })
    .await
}

#[tauri::command]
async fn web_open(state: tauri::State<'_, WebState>) -> CmdResult<String> {
    let state = state.inner().clone();
    blocking(move || {
        let url = lock(&state)
            .as_ref()
            .map(WebServer::url)
            .ok_or_else(|| anyhow::anyhow!("web: the UI is not running; turn it on above"))?;
        open_url(&url)?;
        Ok(url)
    })
    .await
}

fn open_url(url: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    const OPENER: &str = "open";
    #[cfg(target_os = "windows")]
    const OPENER: &str = "explorer";
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    const OPENER: &str = "xdg-open";
    std::process::Command::new(OPENER)
        .arg(url)
        .spawn()
        .with_context(|| format!("web: open {url}"))?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(WebState::default())
        .setup(|app| {
            // The web UI comes back on launch when it was left on.
            let state = app.state::<WebState>().inner().clone();
            let result = Machine::load().and_then(|machine| restart_web(&state, &machine));
            if let Err(e) = result {
                eprintln!("web: {e:#}");
            }
            Ok(())
        })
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
            nix_plan_switch,
            nix_switch,
            agents_info,
            save_agents,
            skills_check,
            skills_update,
            models,
            maintenance,
            run_maintenance,
            web_status,
            web_save,
            web_clear_password,
            web_open
        ])
        .run(tauri::generate_context!())
        .expect("error while running loadout");
}
