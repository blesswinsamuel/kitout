//! Serves kitout's UI over HTTP, for a browser instead of the app window:
//! the same operations as the Tauri commands, plus the built frontend and an
//! SSE stream for live job output.
//!
//! The server binds to loopback only, and every API call must come from a
//! loopback `Host` (so DNS rebinding fails) with an `X-Kitout-UI: 1` header
//! (a custom header, so a page on another origin cannot send it without a
//! CORS preflight this server never grants). With a password set, calls also
//! need the token `POST /api/login` hands out. Sessions are kept in the state
//! dir, so they survive a server restart.

use std::convert::Infallible;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use anyhow::{Result, anyhow};
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State as AxumState};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use kitout_core::auth::Sessions;
use kitout_core::{Context as KitoutContext, Engine, JobRequest, Jobs, PackageBackend};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::{mpsc, oneshot};
use tokio_stream::StreamExt as _;
use tokio_stream::wrappers::ReceiverStream;

mod assets {
    include!(concat!(env!("OUT_DIR"), "/assets.rs"));
}

/// The most request body the API reads; every call is small.
const MAX_BODY: usize = 1 << 20;

/// How often the SSE stream checks the job store for new events.
const SSE_POLL: Duration = Duration::from_millis(100);

/// What the server needs before it starts.
#[derive(Clone)]
pub struct Config {
    /// Port to listen on; 0 picks a free one.
    pub port: u16,
    /// A hash from [`kitout_core::auth::hash_password`]. Without one the UI
    /// is open to anything that can reach the port.
    pub password: Option<String>,
    /// Where the signed-in sessions are kept between runs.
    pub state_dir: PathBuf,
    /// The job store. Shared with the desktop shell so jobs outlive a server
    /// restart.
    pub jobs: Jobs,
}

/// A running server. Dropping it stops accepting requests.
pub struct Server {
    addr: SocketAddr,
    shutdown: Option<oneshot::Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Server {
    pub fn start(config: Config) -> Result<Server> {
        let std_listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, config.port))
            .map_err(|e| anyhow!("web: listen on 127.0.0.1:{}: {e}", config.port))?;
        std_listener
            .set_nonblocking(true)
            .map_err(|e| anyhow!("web: configure listener: {e}"))?;
        let addr = std_listener
            .local_addr()
            .map_err(|e| anyhow!("web: no TCP address: {e}"))?;

        let sessions = Sessions::load(&config.state_dir, config.password.as_deref());
        let state = Arc::new(AppState {
            password: config.password,
            sessions: Mutex::new(sessions),
            jobs: config.jobs,
        });

        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<()>>();

        let thread = thread::spawn(move || {
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = ready_tx.send(Err(anyhow!("web: build runtime: {e}")));
                    return;
                }
            };
            rt.block_on(async move {
                let listener = match tokio::net::TcpListener::from_std(std_listener) {
                    Ok(l) => l,
                    Err(e) => {
                        let _ = ready_tx.send(Err(anyhow!("web: adopt listener: {e}")));
                        return;
                    }
                };
                let app = router(state);
                let _ = ready_tx.send(Ok(()));
                let _ = axum::serve(listener, app)
                    .with_graceful_shutdown(async {
                        let _ = shutdown_rx.await;
                    })
                    .await;
            });
        });

        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Server {
                addr,
                shutdown: Some(shutdown_tx),
                thread: Some(thread),
            }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => {
                let _ = thread.join();
                Err(anyhow!("web: server thread exited before starting"))
            }
        }
    }

    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    /// The URL to open in a browser on this machine.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct AppState {
    password: Option<String>,
    /// Sessions handed out by `POST /api/login`.
    sessions: Mutex<Sessions>,
    jobs: Jobs,
}

impl AppState {
    fn authorizes(&self, token: Option<&str>) -> bool {
        self.sessions
            .lock()
            .map(|sessions| sessions.authorizes(token))
            .unwrap_or(false)
    }
}

fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/api/jobs/{id}/events", get(job_events))
        .route("/api/{name}", get(api_handler).post(api_handler))
        .route("/api", get(api_missing).post(api_missing))
        .fallback(static_handler)
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(state)
}

async fn api_missing(headers: HeaderMap) -> Response {
    if !loopback_host(&headers) {
        return json_error(StatusCode::FORBIDDEN, "web: the host must be loopback");
    }
    if !has_ui_header(&headers) {
        return json_error(StatusCode::FORBIDDEN, "web: missing the X-Kitout-UI header");
    }
    json_error(StatusCode::NOT_FOUND, "web: no API call named \"\"")
}

#[derive(Deserialize)]
struct EventsQuery {
    #[serde(default)]
    after: Option<u64>,
}

async fn job_events(
    AxumState(state): AxumState<Arc<AppState>>,
    Path(id): Path<String>,
    Query(query): Query<EventsQuery>,
    headers: HeaderMap,
) -> Response {
    if !loopback_host(&headers) {
        return json_error(StatusCode::FORBIDDEN, "web: the host must be loopback");
    }
    if !has_ui_header(&headers) {
        return json_error(StatusCode::FORBIDDEN, "web: missing the X-Kitout-UI header");
    }
    let token = bearer(&headers);
    if !state.authorizes(token.as_deref()) {
        return json_error(StatusCode::UNAUTHORIZED, "sign in to the web UI first");
    }

    let initial = match state.jobs.snapshot(&id, query.after) {
        Ok(snapshot) => snapshot,
        Err(e) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    };

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(32);
    let jobs = state.jobs.clone();
    let mut cursor = initial
        .events
        .last()
        .map(|event| event.seq)
        .or(query.after)
        .unwrap_or(0);
    let done_initially = initial.status != kitout_core::JobStatus::Running;

    tokio::spawn(async move {
        if let Ok(data) = serde_json::to_string(&initial)
            && tx.send(Ok(Event::default().data(data))).await.is_err()
        {
            return;
        }
        if done_initially {
            return;
        }
        let mut interval = tokio::time::interval(SSE_POLL);
        interval.tick().await;
        loop {
            interval.tick().await;
            let snap = match jobs.snapshot(&id, Some(cursor)) {
                Ok(snap) => snap,
                Err(_) => break,
            };
            let finished = snap.status != kitout_core::JobStatus::Running;
            let has_events = !snap.events.is_empty();
            if has_events || finished {
                if let Some(last) = snap.events.last() {
                    cursor = last.seq;
                }
                match serde_json::to_string(&snap) {
                    Ok(data) => {
                        if tx.send(Ok(Event::default().data(data))).await.is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
                if finished {
                    break;
                }
            } else if tx.is_closed() {
                break;
            }
        }
    });

    let stream = ReceiverStream::new(rx).map(|item| item);
    Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response()
}

async fn api_handler(
    AxumState(state): AxumState<Arc<AppState>>,
    Path(name): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !loopback_host(&headers) {
        return json_error(StatusCode::FORBIDDEN, "web: the host must be loopback");
    }
    if !has_ui_header(&headers) {
        return json_error(StatusCode::FORBIDDEN, "web: missing the X-Kitout-UI header");
    }

    let token = bearer(&headers);
    if name == "session" {
        return json_response(
            StatusCode::OK,
            &json!({
                "password": state.password.is_some(),
                "authenticated": state.authorizes(token.as_deref()),
            }),
        );
    }
    if name == "login" {
        return login(body, state).await;
    }
    if !state.authorizes(token.as_deref()) {
        return json_error(StatusCode::UNAUTHORIZED, "sign in to the web UI first");
    }

    // Core calls run on blocking threads (git, brew, curl, filesystem).
    let result = tokio::task::spawn_blocking(move || dispatch(&name, &body, &state)).await;
    match result {
        Ok(resp) => resp,
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, format!("web: {e}")),
    }
}

fn dispatch(name: &str, body: &[u8], state: &AppState) -> Response {
    match name {
        "machine" => reply(kitout_core::ops::machine_info()),
        "repo_state" => {
            with_body::<PathArgs, _>(body, |args| kitout_core::ops::repo_state(&args.path))
        }
        "clone_repo" => with_body::<CloneArgs, _>(body, |args| {
            kitout_core::ops::clone_repo(&args.url, &args.dest)
        }),
        "list_hosts" => {
            with_body::<RepoArgs, _>(body, |args| kitout_core::ops::list_hosts(&args.repo))
        }
        "set_machine" => with_body::<MachineArgs, _>(body, |args| {
            kitout_core::ops::set_machine(&args.repo, &args.host)
        }),
        "overview" => reply(engine().and_then(|engine| engine.overview())),
        "plan" => reply(engine().and_then(|engine| engine.plan())),
        "agents_info" => reply(engine().and_then(|engine| engine.agents_info())),
        "secrets" => reply(engine().and_then(|engine| engine.secrets())),
        "set_secret" => with_body::<SetSecretArgs, _>(body, |args| {
            engine()?.set_secret(&args.reference, &args.value)
        }),
        "skills_check" => reply(engine().and_then(|engine| engine.skills_check())),
        "skills_update" => with_body::<SkillsUpdateArgs, _>(body, |args| {
            engine()?.skills_update(&args.names, args.force)
        }),
        "models" => with_body::<ModelsArgs, _>(body, |args| engine()?.models(args.refresh)),
        "mcp_search" => {
            with_body::<McpSearchArgs, _>(body, |args| engine()?.mcp_search(&args.query))
        }
        "test_provider" => {
            with_body::<TestProviderArgs, _>(body, |args| engine()?.test_provider(&args.provider))
        }
        "preview_harness" => with_body::<PreviewHarnessArgs, _>(body, |args| {
            engine()?.preview_harness(&args.harness)
        }),
        "diff_agents" => with_body::<SaveAgentsArgs, _>(body, |args| {
            engine()?.diff_agents(&args.profile, &args.agents)
        }),
        "save_agents" => with_body::<SaveAgentsArgs, _>(body, |args| {
            engine()?.save_agents(&args.profile, &args.agents)?;
            Ok(())
        }),
        "nix_status" => reply(engine().and_then(|engine| engine.nix_status())),
        "repo_status" => reply(engine().and_then(|engine| engine.repo_status())),
        "repo_log" => {
            with_body::<RepoLogArgs, _>(body, |args| engine()?.repo_log(args.limit.unwrap_or(15)))
        }
        "repo_fetch" => reply(engine().and_then(|engine| engine.repo_fetch())),
        "repo_pull" => reply(engine().and_then(|engine| engine.repo_pull())),
        "repo_push" => reply(engine().and_then(|engine| engine.repo_push())),
        "backups" => reply(engine().and_then(|engine| engine.backups())),
        "backup_diff" => {
            with_body::<BackupArgs, _>(body, |args| engine()?.backup_diff(&args.id, &args.path))
        }
        "restore_backup" => {
            with_body::<BackupArgs, _>(body, |args| engine()?.restore_backup(&args.id, &args.path))
        }
        "doctor" => reply(engine().and_then(|engine| engine.doctor())),
        "remotes_list" => reply(kitout_core::ops::remotes_list()),
        "remotes_add" => {
            with_body::<RemoteAddArgs, _>(body, |args| kitout_core::ops::remotes_add(args.remote))
        }
        "remotes_remove" => with_body::<RemoteNameArgs, _>(body, |args| {
            kitout_core::ops::remotes_remove(&args.name)
        }),
        "remote_status" => with_body::<RemoteStatusArgs, _>(body, |args| {
            kitout_core::ops::remote_status(args.name.as_deref())
        }),
        "remote_plan" => {
            with_body::<RemoteNameArgs, _>(body, |args| kitout_core::ops::remote_plan(&args.name))
        }
        "remote_apply" => with_body::<RemoteApplyArgs, _>(body, |args| {
            kitout_core::ops::remote_apply(&args.name, &args.resolutions, args.layers.as_deref())
        }),
        "maintenance" => {
            with_body::<BackendArgs, _>(body, |args| Ok(json!(engine()?.maintenance(args.backend))))
        }
        "set_mise_pin" => with_body::<SetMisePinArgs, _>(body, |args| {
            engine()?.set_mise_pin(&args.tool, &args.version)
        }),
        "jobs_start" => with_body::<JobStartArgs, _>(body, |args| {
            let ctx = KitoutContext::discover(None, None)?;
            state.jobs.start(ctx, args.request)
        }),
        "jobs_current" => reply(Ok(state.jobs.current())),
        "jobs_latest" => reply(Ok(state.jobs.latest())),
        "jobs_get" => {
            with_body::<JobGetArgs, _>(body, |args| state.jobs.snapshot(&args.id, args.after))
        }
        _ => json_error(
            StatusCode::NOT_FOUND,
            format!("web: no API call named {name:?}"),
        ),
    }
}

async fn login(body: Bytes, state: Arc<AppState>) -> Response {
    let Some(hash) = state.password.clone() else {
        return json_error(StatusCode::BAD_REQUEST, "the web UI has no password");
    };
    let args: LoginArgs = match serde_json::from_slice(&body) {
        Ok(args) => args,
        Err(e) => return json_error(StatusCode::BAD_REQUEST, format!("web: parse body: {e}")),
    };
    let ok = tokio::task::spawn_blocking(move || {
        kitout_core::auth::verify_password(&args.password, &hash)
    })
    .await
    .unwrap_or(false);
    if !ok {
        // Slow a guess down without blocking anyone else.
        tokio::time::sleep(Duration::from_millis(500)).await;
        return json_error(StatusCode::UNAUTHORIZED, "Wrong password.");
    }
    let token = match kitout_core::auth::random_token() {
        Ok(token) => token,
        Err(e) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    };
    let saved = state
        .sessions
        .lock()
        .map_err(|_| anyhow!("web: sessions lock is poisoned"))
        .and_then(|mut sessions| sessions.insert(&token));
    if let Err(e) = saved {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}"));
    }
    json_response(StatusCode::OK, &json!({ "token": token }))
}

fn engine() -> Result<Engine> {
    Engine::open(KitoutContext::discover(None, None)?)
}

// --- requests and responses -------------------------------------------------

#[derive(Deserialize)]
struct PathArgs {
    path: String,
}

#[derive(Deserialize)]
struct CloneArgs {
    url: String,
    dest: String,
}

#[derive(Deserialize)]
struct RepoArgs {
    repo: String,
}

#[derive(Deserialize)]
struct RepoLogArgs {
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Deserialize)]
struct BackupArgs {
    id: String,
    path: String,
}

#[derive(Deserialize)]
struct RemoteAddArgs {
    remote: kitout_core::RemoteMachine,
}

#[derive(Deserialize)]
struct RemoteNameArgs {
    name: String,
}

#[derive(Deserialize)]
struct RemoteStatusArgs {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
struct RemoteApplyArgs {
    name: String,
    #[serde(default)]
    resolutions: std::collections::BTreeMap<String, kitout_core::Resolution>,
    #[serde(default)]
    layers: Option<Vec<kitout_core::ApplyLayer>>,
}

#[derive(Deserialize)]
struct ModelsArgs {
    #[serde(default)]
    refresh: bool,
}

#[derive(Deserialize)]
struct McpSearchArgs {
    #[serde(default)]
    query: String,
}

#[derive(Deserialize)]
struct TestProviderArgs {
    provider: kitout_core::config::Provider,
}

#[derive(Deserialize)]
struct PreviewHarnessArgs {
    harness: String,
}

#[derive(Deserialize)]
struct SaveAgentsArgs {
    profile: String,
    agents: kitout_core::config::Agents,
}

#[derive(Deserialize)]
struct SetSecretArgs {
    reference: String,
    value: String,
}

#[derive(Deserialize)]
struct SkillsUpdateArgs {
    #[serde(default)]
    names: Vec<String>,
    #[serde(default)]
    force: bool,
}

#[derive(Deserialize)]
struct MachineArgs {
    repo: String,
    host: String,
}

#[derive(Deserialize)]
struct BackendArgs {
    backend: PackageBackend,
}

#[derive(Deserialize)]
struct SetMisePinArgs {
    tool: String,
    version: String,
}

#[derive(Deserialize)]
struct JobStartArgs {
    request: JobRequest,
}

#[derive(Deserialize)]
struct JobGetArgs {
    id: String,
    #[serde(default)]
    after: Option<u64>,
}

#[derive(Deserialize)]
struct LoginArgs {
    password: String,
}

fn reply<T: Serialize>(result: Result<T>) -> Response {
    match result {
        Ok(value) => json_response(StatusCode::OK, &value),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    }
}

fn with_body<T: DeserializeOwned, R: Serialize>(
    body: &[u8],
    work: impl FnOnce(T) -> Result<R>,
) -> Response {
    match serde_json::from_slice::<T>(body) {
        Ok(args) => reply(work(args)),
        Err(e) => json_error(
            StatusCode::BAD_REQUEST,
            format!("web: parse the request body: {e}"),
        ),
    }
}

fn json_error(status: StatusCode, error: impl Into<String>) -> Response {
    json_response(status, &json!({ "error": error.into() }))
}

fn json_response<T: Serialize>(status: StatusCode, value: &T) -> Response {
    let mut resp = (status, Json(value)).into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

// --- serving the frontend ---------------------------------------------------

async fn static_handler(method: Method, uri: Uri, headers: HeaderMap) -> Response {
    if !loopback_host(&headers) {
        return json_error(StatusCode::FORBIDDEN, "web: the host must be loopback");
    }
    if method != Method::GET {
        return json_error(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }
    let path = uri.path().trim_start_matches('/');
    // A path with no extension is a UI route, which the single page serves.
    let is_page = path.is_empty() || !path.contains('.');
    let Some((_, bytes, mime)) = find_asset(path, is_page) else {
        let (status, body) = if is_page {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "The kitout UI is not in this binary. Run `bun run build` in app/ and rebuild.\n",
            )
        } else {
            (StatusCode::NOT_FOUND, "not found\n")
        };
        return (
            status,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            body,
        )
            .into_response();
    };

    let mut resp = (StatusCode::OK, bytes).into_response();
    let headers = resp.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    if mime.starts_with("text/html") {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(
                "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:",
            ),
        );
    }
    resp
}

fn find_asset(path: &str, is_page: bool) -> Option<(&'static str, &'static [u8], &'static str)> {
    let mut names = vec![path];
    if is_page {
        names.push("index.html");
    }
    for name in names {
        if let Some(found) = assets::ASSETS.iter().find(|(file, ..)| *file == name) {
            return Some((found.0, found.1, found.2));
        }
    }
    None
}

// --- request checks ---------------------------------------------------------

/// Only loopback names reach this server, so a host another site resolves to
/// 127.0.0.1 (DNS rebinding) is turned away.
fn loopback_host(headers: &HeaderMap) -> bool {
    let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let name = match host.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or_default(),
        None => host.split(':').next().unwrap_or_default(),
    };
    matches!(name, "localhost" | "127.0.0.1" | "::1")
}

/// A header a page on another origin cannot add without a CORS preflight,
/// which this server never answers.
fn has_ui_header(headers: &HeaderMap) -> bool {
    headers
        .get("x-kitout-ui")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim() == "1")
}

fn bearer(headers: &HeaderMap) -> Option<String> {
    let value = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())?
        .trim();
    value
        .strip_prefix("Bearer ")
        .map(|token| token.trim().to_string())
}

// --- tests ------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use std::io::{BufReader, Read as _, Write as _};
    use std::net::TcpStream;

    use super::*;
    use serde_json::Value;

    /// Sends one request over a real socket, so the checks the server runs on
    /// the wire are the ones under test.
    fn request(
        server: &Server,
        method: &str,
        path: &str,
        host: &str,
        headers: &[(&str, &str)],
        body: Option<&str>,
    ) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", server.port())).unwrap();
        let mut text = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
        for (name, value) in headers {
            text.push_str(&format!("{name}: {value}\r\n"));
        }
        if let Some(body) = body {
            text.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        text.push_str("\r\n");
        if let Some(body) = body {
            text.push_str(body);
        }
        stream.write_all(text.as_bytes()).unwrap();
        let mut out = String::new();
        BufReader::new(stream).read_to_string(&mut out).unwrap();
        out
    }

    fn start_in(state_dir: &std::path::Path, password: Option<String>) -> Server {
        Server::start(Config {
            port: 0,
            password,
            state_dir: state_dir.to_path_buf(),
            jobs: Jobs::new(state_dir).unwrap(),
        })
        .unwrap()
    }

    fn start(password: Option<String>) -> Server {
        let dir = tempfile::tempdir().unwrap();
        let state_dir = dir.keep().join("state");
        Server::start(Config {
            port: 0,
            password,
            jobs: Jobs::new(&state_dir).unwrap(),
            state_dir,
        })
        .unwrap()
    }

    #[test]
    fn states_without_a_password_are_open() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState {
            password: None,
            sessions: Mutex::new(Sessions::load(dir.path(), None)),
            jobs: Jobs::new(dir.path()).unwrap(),
        };
        assert!(state.authorizes(None));
        assert!(state.authorizes(Some("anything")));
    }

    #[test]
    fn a_password_needs_a_known_token() {
        let dir = tempfile::tempdir().unwrap();
        let hash = "pbkdf2-sha256$1000$00$0f";
        let mut sessions = Sessions::load(dir.path(), Some(hash));
        sessions.insert("good").unwrap();
        let state = AppState {
            password: Some(hash.into()),
            sessions: Mutex::new(sessions),
            jobs: Jobs::new(dir.path()).unwrap(),
        };
        assert!(!state.authorizes(None));
        assert!(!state.authorizes(Some("bad")));
        assert!(state.authorizes(Some("good")));
    }

    #[test]
    fn jobs_current_is_null_when_nothing_runs() {
        let server = start(None);
        let text = request(
            &server,
            "POST",
            "/api/jobs_current",
            "127.0.0.1",
            &[("X-Kitout-UI", "1")],
            None,
        );
        assert!(text.starts_with("HTTP/1.1 200"), "{text}");
        let body = text.split("\r\n\r\n").nth(1).unwrap_or_default();
        assert_eq!(body.trim(), "null");
    }

    #[test]
    fn an_unknown_job_is_an_error() {
        let server = start(None);
        let text = request(
            &server,
            "POST",
            "/api/jobs_get",
            "127.0.0.1",
            &[("X-Kitout-UI", "1"), ("Content-Type", "application/json")],
            Some(r#"{"id":"nope","after":null}"#),
        );
        assert!(text.starts_with("HTTP/1.1 500"), "{text}");
        assert!(text.contains("no job"), "{text}");
    }

    #[test]
    fn sse_requires_ui_header_and_rejects_unknown_job() {
        let server = start(None);
        let no_hdr = request(
            &server,
            "GET",
            "/api/jobs/nope/events",
            "127.0.0.1",
            &[],
            None,
        );
        assert!(no_hdr.starts_with("HTTP/1.1 403"), "{no_hdr}");

        let missing = request(
            &server,
            "GET",
            "/api/jobs/nope/events",
            "127.0.0.1",
            &[("X-Kitout-UI", "1")],
            None,
        );
        assert!(missing.starts_with("HTTP/1.1 500"), "{missing}");
        assert!(missing.contains("no job"), "{missing}");
    }

    #[test]
    fn the_session_call_answers_over_http() {
        let server = start(None);
        let text = request(
            &server,
            "GET",
            "/api/session",
            "127.0.0.1",
            &[("X-Kitout-UI", "1")],
            None,
        );
        assert!(text.starts_with("HTTP/1.1 200"), "{text}");
        assert!(text.contains("\"password\":false"), "{text}");
        assert!(text.contains("\"authenticated\":true"), "{text}");
    }

    #[test]
    fn api_calls_need_the_ui_header() {
        let server = start(None);
        let text = request(&server, "GET", "/api/session", "127.0.0.1", &[], None);
        assert!(text.starts_with("HTTP/1.1 403"), "{text}");
    }

    #[test]
    fn another_host_name_is_refused() {
        let server = start(None);
        let text = request(
            &server,
            "GET",
            "/api/session",
            "rebind.example",
            &[("X-Kitout-UI", "1")],
            None,
        );
        assert!(text.starts_with("HTTP/1.1 403"), "{text}");
    }

    #[test]
    fn a_password_guards_the_api_until_login() {
        let hash = kitout_core::auth::hash_password("hunter2").unwrap();
        let server = start(Some(hash));
        let ui = ("X-Kitout-UI", "1");

        let before = request(&server, "GET", "/api/session", "127.0.0.1", &[ui], None);
        assert!(before.contains("\"authenticated\":false"), "{before}");

        let refused = request(&server, "GET", "/api/repo_state", "127.0.0.1", &[ui], None);
        assert!(refused.starts_with("HTTP/1.1 401"), "{refused}");

        let login = request(
            &server,
            "POST",
            "/api/login",
            "127.0.0.1",
            &[ui, ("Content-Type", "application/json")],
            Some(r#"{"password":"hunter2"}"#),
        );
        assert!(login.starts_with("HTTP/1.1 200"), "{login}");
        let body = login.split("\r\n\r\n").nth(1).unwrap_or_default();
        let token = serde_json::from_str::<Value>(body)
            .expect("the login body is JSON")
            .get("token")
            .and_then(Value::as_str)
            .expect("a token")
            .to_string();

        let authorization = format!("Bearer {token}");
        let after = request(
            &server,
            "GET",
            "/api/session",
            "127.0.0.1",
            &[ui, ("Authorization", &authorization)],
            None,
        );
        assert!(after.contains("\"authenticated\":true"), "{after}");
    }

    #[test]
    fn a_session_survives_a_server_restart() {
        let dir = tempfile::tempdir().unwrap();
        let hash = kitout_core::auth::hash_password("hunter2").unwrap();
        let ui = ("X-Kitout-UI", "1");
        let token = {
            let server = start_in(dir.path(), Some(hash.clone()));
            let login = request(
                &server,
                "POST",
                "/api/login",
                "127.0.0.1",
                &[ui, ("Content-Type", "application/json")],
                Some(r#"{"password":"hunter2"}"#),
            );
            let body = login.split("\r\n\r\n").nth(1).unwrap_or_default();
            serde_json::from_str::<Value>(body)
                .expect("the login body is JSON")
                .get("token")
                .and_then(Value::as_str)
                .expect("a token")
                .to_string()
        };

        let server = start_in(dir.path(), Some(hash));
        let authorization = format!("Bearer {token}");
        let after = request(
            &server,
            "GET",
            "/api/session",
            "127.0.0.1",
            &[ui, ("Authorization", &authorization)],
            None,
        );
        assert!(after.contains("\"authenticated\":true"), "{after}");
    }

    #[test]
    fn the_built_ui_is_served() {
        // The bundle is embedded when `app/dist` exists at build time.
        let server = start(None);
        let text = request(&server, "GET", "/", "127.0.0.1", &[], None);
        if assets::ASSETS.is_empty() {
            assert!(text.starts_with("HTTP/1.1 503"), "{text}");
        } else {
            assert!(text.starts_with("HTTP/1.1 200"), "{text}");
            assert!(text.contains("text/html"), "{text}");
        }
    }

    #[test]
    fn an_unknown_asset_is_not_found() {
        let server = start(None);
        let text = request(&server, "GET", "/missing.png", "127.0.0.1", &[], None);
        assert!(text.starts_with("HTTP/1.1 404"), "{text}");
    }
}
