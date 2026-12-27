use std::sync::{Arc, Mutex};

use anyhow::Context as _;
use kitout_core::{
    Context, Engine, HostSummary, JobRequest, JobSnapshot, Jobs, Machine, MaintenanceInfo,
    NixStatus, Overview, PackageBackend, Plan,
    ops::{MachineInfo, RepoState},
};
use kitout_web::Server as WebServer;
use serde::Serialize;
use tauri::Manager as _;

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

#[tauri::command]
async fn machine() -> CmdResult<MachineInfo> {
    blocking(kitout_core::ops::machine_info).await
}

#[tauri::command]
async fn repo_state(path: String) -> CmdResult<RepoState> {
    blocking(move || kitout_core::ops::repo_state(&path)).await
}

#[tauri::command]
async fn clone_repo(url: String, dest: String) -> CmdResult<String> {
    blocking(move || kitout_core::ops::clone_repo(&url, &dest)).await
}

#[tauri::command]
async fn list_hosts(repo: String) -> CmdResult<Vec<HostSummary>> {
    blocking(move || kitout_core::ops::list_hosts(&repo)).await
}

#[tauri::command]
async fn set_machine(repo: String, host: String) -> CmdResult<()> {
    blocking(move || kitout_core::ops::set_machine(&repo, &host)).await
}

#[tauri::command]
async fn overview() -> CmdResult<Overview> {
    blocking(|| engine()?.overview()).await
}

#[tauri::command]
async fn plan() -> CmdResult<Plan> {
    blocking(|| engine()?.plan()).await
}

/// What nix has on this machine. Read-only.
#[tauri::command]
async fn nix_status() -> CmdResult<NixStatus> {
    blocking(|| engine()?.nix_status()).await
}

#[tauri::command]
async fn repo_status() -> CmdResult<kitout_core::RepoStatus> {
    blocking(|| engine()?.repo_status()).await
}

#[tauri::command]
async fn repo_log(limit: Option<usize>) -> CmdResult<Vec<kitout_core::RepoCommit>> {
    blocking(move || engine()?.repo_log(limit.unwrap_or(15))).await
}

#[tauri::command]
async fn repo_fetch() -> CmdResult<String> {
    blocking(|| engine()?.repo_fetch()).await
}

#[tauri::command]
async fn repo_pull() -> CmdResult<String> {
    blocking(|| engine()?.repo_pull()).await
}

#[tauri::command]
async fn repo_push() -> CmdResult<String> {
    blocking(|| engine()?.repo_push()).await
}

#[tauri::command]
async fn backups() -> CmdResult<Vec<kitout_core::BackupSnapshot>> {
    blocking(|| engine()?.backups()).await
}

#[tauri::command]
async fn backup_diff(id: String, path: String) -> CmdResult<kitout_core::BackupDiff> {
    blocking(move || engine()?.backup_diff(&id, &path)).await
}

#[tauri::command]
async fn restore_backup(id: String, path: String) -> CmdResult<String> {
    blocking(move || engine()?.restore_backup(&id, &path)).await
}

#[tauri::command]
async fn doctor() -> CmdResult<kitout_core::DoctorReport> {
    blocking(|| engine()?.doctor()).await
}

#[tauri::command]
async fn remotes_list() -> CmdResult<Vec<kitout_core::RemoteMachine>> {
    blocking(kitout_core::ops::remotes_list).await
}

#[tauri::command]
async fn remotes_add(
    remote: kitout_core::RemoteMachine,
) -> CmdResult<Vec<kitout_core::RemoteMachine>> {
    blocking(move || kitout_core::ops::remotes_add(remote)).await
}

#[tauri::command]
async fn remotes_remove(name: String) -> CmdResult<Vec<kitout_core::RemoteMachine>> {
    blocking(move || kitout_core::ops::remotes_remove(&name)).await
}

#[tauri::command]
async fn remote_status(name: Option<String>) -> CmdResult<Vec<kitout_core::RemoteStatus>> {
    blocking(move || kitout_core::ops::remote_status(name.as_deref())).await
}

#[tauri::command]
async fn remote_plan(name: String) -> CmdResult<Plan> {
    blocking(move || kitout_core::ops::remote_plan(&name)).await
}

#[tauri::command]
async fn remote_apply(
    name: String,
    resolutions: std::collections::BTreeMap<String, kitout_core::Resolution>,
    layers: Option<Vec<kitout_core::ApplyLayer>>,
) -> CmdResult<kitout_core::ApplyReport> {
    blocking(move || kitout_core::ops::remote_apply(&name, &resolutions, layers.as_deref())).await
}

#[tauri::command]
async fn remote_install(name: String) -> CmdResult<kitout_core::RemoteInstallResult> {
    blocking(move || kitout_core::ops::remote_install(&name)).await
}

#[tauri::command]
async fn remote_setup(
    name: String,
    host: String,
    dest: Option<String>,
    repo_url: Option<String>,
) -> CmdResult<kitout_core::RemoteSetupResult> {
    blocking(move || {
        kitout_core::ops::remote_setup(&name, &host, dest.as_deref(), repo_url.as_deref())
    })
    .await
}

/// Starts a job (apply, reconcile, nix or maintenance) and returns at once;
/// the UI follows its progress with `jobs_get`.
#[tauri::command]
async fn jobs_start(
    request: JobRequest,
    state: tauri::State<'_, WebState>,
) -> CmdResult<JobSnapshot> {
    let jobs = state.jobs.clone();
    blocking(move || {
        let ctx = Context::discover(None, None)?;
        jobs.start(ctx, request)
    })
    .await
}

/// The job running right now, if any; lets a reloaded UI pick up progress.
#[tauri::command]
async fn jobs_current(state: tauri::State<'_, WebState>) -> CmdResult<Option<JobSnapshot>> {
    let jobs = state.jobs.clone();
    blocking(move || Ok(jobs.current())).await
}

/// The running job, or else the last one; lets a reopened UI show it.
#[tauri::command]
async fn jobs_latest(state: tauri::State<'_, WebState>) -> CmdResult<Option<JobSnapshot>> {
    let jobs = state.jobs.clone();
    blocking(move || Ok(jobs.latest())).await
}

#[tauri::command]
async fn jobs_get(
    id: String,
    after: Option<u64>,
    state: tauri::State<'_, WebState>,
) -> CmdResult<JobSnapshot> {
    let jobs = state.jobs.clone();
    blocking(move || jobs.snapshot(&id, after)).await
}

/// Harnesses, skill sources and skills configured for this host.
#[tauri::command]
async fn agents_info() -> CmdResult<kitout_core::agents::AgentsInfo> {
    blocking(|| engine()?.agents_info()).await
}

/// Previews the unified diff that saving one profile's agents config would apply.
#[tauri::command]
async fn diff_agents(
    profile: String,
    agents: kitout_core::config::Agents,
) -> CmdResult<Option<String>> {
    blocking(move || engine()?.diff_agents(&profile, &agents)).await
}

/// Writes one profile's agents config back to kitout.yaml.
#[tauri::command]
async fn save_agents(profile: String, agents: kitout_core::config::Agents) -> CmdResult<()> {
    blocking(move || engine()?.save_agents(&profile, &agents)).await
}

/// Every secret reference for this host and whether it resolves.
#[tauri::command]
async fn secrets() -> CmdResult<Vec<kitout_core::secrets::SecretRef>> {
    blocking(|| engine()?.secrets()).await
}

/// Stores a keychain:// value in the OS keychain.
#[tauri::command]
async fn set_secret(reference: String, value: String) -> CmdResult<()> {
    blocking(move || engine()?.set_secret(&reference, &value)).await
}

/// Checks each skill pinned in kitout.lock against its upstream branch.
#[tauri::command]
async fn skills_check() -> CmdResult<Vec<kitout_core::skills::SkillUpdateStatus>> {
    blocking(|| engine()?.skills_check()).await
}

/// Copies selected pinned skills from upstream and moves their pins.
#[tauri::command]
async fn skills_update(
    names: Vec<String>,
    force: bool,
) -> CmdResult<kitout_core::skills::SkillUpdateReport> {
    blocking(move || engine()?.skills_update(&names, force)).await
}

/// Providers and models from models.dev (cached; `refresh` fetches again).
#[tauri::command]
async fn models(refresh: bool) -> CmdResult<kitout_core::models::Catalog> {
    blocking(move || engine()?.models(refresh)).await
}

/// Searches the official MCP registry (runs only when the user asks).
#[tauri::command]
async fn mcp_search(query: String) -> CmdResult<kitout_core::mcp_registry::SearchResults> {
    blocking(move || engine()?.mcp_search(&query)).await
}

#[tauri::command]
async fn test_provider(
    provider: kitout_core::config::Provider,
) -> CmdResult<kitout_core::ProviderTestResult> {
    blocking(move || engine()?.test_provider(&provider)).await
}

#[tauri::command]
async fn preview_harness(harness: String) -> CmdResult<Vec<kitout_core::HarnessPreviewFile>> {
    blocking(move || engine()?.preview_harness(&harness)).await
}

/// The housekeeping commands a package backend offers.
#[tauri::command]
async fn maintenance(backend: PackageBackend) -> CmdResult<Vec<MaintenanceInfo>> {
    blocking(move || engine().map(|engine| engine.maintenance(backend))).await
}

/// Moves a mise tool's pin in kitout.yaml to a new version.
#[tauri::command]
async fn set_mise_pin(tool: String, version: String) -> CmdResult<kitout_core::packages::PinBump> {
    blocking(move || engine()?.set_mise_pin(&tool, &version)).await
}

/// The web UI the app serves while it runs, and the job store both shells
/// share. Sessions are kept on disk, so restarting the server keeps everyone
/// signed in; a new password ends them.
#[derive(Clone)]
struct WebState {
    jobs: Jobs,
    server: Arc<Mutex<Option<WebServer>>>,
}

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
    state.server.lock().unwrap_or_else(|e| e.into_inner())
}

/// Brings the server in line with `machine.web`, dropping the old one first so
/// the port is free.
fn restart_web(state: &WebState, machine: &Machine) -> anyhow::Result<()> {
    *lock(state) = None;
    if machine.web.enabled {
        let server = WebServer::start(kitout_web::Config {
            port: machine.web.port,
            password: machine.web.password.clone(),
            state_dir: kitout_core::paths::state_dir()?,
            jobs: state.jobs.clone(),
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
            machine.web.password = Some(kitout_core::auth::hash_password(&password)?);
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
        .setup(|app| {
            let jobs = match kitout_core::paths::state_dir().and_then(Jobs::new) {
                Ok(jobs) => jobs,
                Err(e) => return Err(format!("jobs: {e:#}").into()),
            };
            let state = WebState {
                jobs,
                server: Arc::new(Mutex::new(None)),
            };
            app.manage(state.clone());
            // The web UI comes back on launch when it was left on.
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
            jobs_start,
            jobs_current,
            jobs_latest,
            jobs_get,
            nix_status,
            repo_status,
            repo_log,
            repo_fetch,
            repo_pull,
            repo_push,
            backups,
            backup_diff,
            restore_backup,
            doctor,
            remotes_list,
            remotes_add,
            remotes_remove,
            remote_status,
            remote_plan,
            remote_apply,
            remote_install,
            remote_setup,
            agents_info,
            diff_agents,
            save_agents,
            secrets,
            set_secret,
            skills_check,
            skills_update,
            models,
            mcp_search,
            test_provider,
            preview_harness,
            maintenance,
            set_mise_pin,
            web_status,
            web_save,
            web_clear_password,
            web_open
        ])
        .run(tauri::generate_context!())
        .expect("error while running kitout");
}
