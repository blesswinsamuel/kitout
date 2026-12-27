//! Serves kitout's UI over HTTP, for a browser instead of the app window:
//! the same operations as the Tauri commands, plus the built frontend.
//!
//! The server binds to loopback only, and every API call must come from a
//! loopback `Host` (so DNS rebinding fails) with an `X-Kitout-UI: 1` header
//! (a custom header, so a page on another origin cannot send it without a
//! CORS preflight this server never grants). With a password set, calls also
//! need the token `POST /api/login` hands out. Sessions are kept in the state
//! dir, so they survive a server restart.

use std::io::{Cursor, Read as _};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow};
use kitout_core::auth::Sessions;
use kitout_core::{Context as KitoutContext, Engine, JobRequest, Jobs, PackageBackend};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tiny_http::{Header, Method, Request, Response, Server as Http, StatusCode};

mod assets {
    include!(concat!(env!("OUT_DIR"), "/assets.rs"));
}

/// The most request body the API reads; every call is small.
const MAX_BODY: u64 = 1 << 20;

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
    http: Arc<Http>,
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Server {
    pub fn start(config: Config) -> Result<Server> {
        let http = Http::http((Ipv4Addr::LOCALHOST, config.port))
            .map_err(|e| anyhow!("web: listen on 127.0.0.1:{}: {e}", config.port))?;
        let addr = http
            .server_addr()
            .to_ip()
            .ok_or_else(|| anyhow!("web: no TCP address"))?;
        let http = Arc::new(http);
        let stop = Arc::new(AtomicBool::new(false));
        let sessions = Sessions::load(&config.state_dir, config.password.as_deref());
        let state = Arc::new(State {
            password: config.password,
            sessions: Mutex::new(sessions),
            jobs: config.jobs,
        });
        let thread = {
            let http = http.clone();
            let stop = stop.clone();
            thread::spawn(move || serve(http, stop, state))
        };
        Ok(Server {
            http,
            addr,
            stop,
            thread: Some(thread),
        })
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
        self.stop.store(true, Ordering::Relaxed);
        self.http.unblock();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct State {
    password: Option<String>,
    /// Sessions handed out by `POST /api/login`.
    sessions: Mutex<Sessions>,
    jobs: Jobs,
}

impl State {
    fn authorizes(&self, token: Option<&str>) -> bool {
        self.sessions
            .lock()
            .map(|sessions| sessions.authorizes(token))
            .unwrap_or(false)
    }
}

fn serve(http: Arc<Http>, stop: Arc<AtomicBool>, state: Arc<State>) {
    while !stop.load(Ordering::Relaxed) {
        match http.recv_timeout(Duration::from_millis(250)) {
            Ok(Some(request)) => {
                let state = state.clone();
                // An apply or a package install takes minutes; each request
                // gets its own thread so the UI stays responsive meanwhile.
                thread::spawn(move || handle(request, state));
            }
            Ok(None) => {}
            // `unblock` on shutdown.
            Err(_) => break,
        }
    }
}

fn handle(request: Request, state: Arc<State>) {
    if !loopback_host(&request) {
        return respond_json(
            request,
            StatusCode(403),
            &json!({ "error": "web: the host must be loopback" }),
        );
    }

    let path = request.url().split('?').next().unwrap_or("/").to_string();
    if path == "/api" || path.starts_with("/api/") {
        if !has_ui_header(&request) {
            return respond_json(
                request,
                StatusCode(403),
                &json!({ "error": "web: missing the X-Kitout-UI header" }),
            );
        }
        return api(request, &path, &state);
    }

    if request.method() != &Method::Get {
        return respond_json(
            request,
            StatusCode(405),
            &json!({ "error": "method not allowed" }),
        );
    }
    serve_static(request, &path);
}

fn api(request: Request, path: &str, state: &State) {
    let name = path.strip_prefix("/api/").unwrap_or_default();
    let token = bearer(&request);

    if name == "session" {
        return respond_json(
            request,
            StatusCode(200),
            &json!({
                "password": state.password.is_some(),
                "authenticated": state.authorizes(token.as_deref()),
            }),
        );
    }
    if name == "login" {
        return login(request, state);
    }
    if !state.authorizes(token.as_deref()) {
        return respond_json(
            request,
            StatusCode(401),
            &json!({ "error": "sign in to the web UI first" }),
        );
    }

    match name {
        "machine" => reply(request, kitout_core::ops::machine_info()),
        "repo_state" => {
            with_body::<PathArgs, _>(request, |args| kitout_core::ops::repo_state(&args.path))
        }
        "clone_repo" => with_body::<CloneArgs, _>(request, |args| {
            kitout_core::ops::clone_repo(&args.url, &args.dest)
        }),
        "list_hosts" => {
            with_body::<RepoArgs, _>(request, |args| kitout_core::ops::list_hosts(&args.repo))
        }
        "set_machine" => with_body::<MachineArgs, _>(request, |args| {
            kitout_core::ops::set_machine(&args.repo, &args.host)
        }),
        "overview" => reply(request, engine().and_then(|engine| engine.overview())),
        "plan" => reply(request, engine().and_then(|engine| engine.plan())),
        "agents_info" => reply(request, engine().and_then(|engine| engine.agents_info())),
        "secrets" => reply(request, engine().and_then(|engine| engine.secrets())),
        "set_secret" => with_body::<SetSecretArgs, _>(request, |args| {
            engine()?.set_secret(&args.reference, &args.value)
        }),
        "skills_check" => reply(request, engine().and_then(|engine| engine.skills_check())),
        "skills_update" => with_body::<SkillsUpdateArgs, _>(request, |args| {
            engine()?.skills_update(&args.names, args.force)
        }),
        "models" => with_body::<ModelsArgs, _>(request, |args| engine()?.models(args.refresh)),
        "mcp_search" => {
            with_body::<McpSearchArgs, _>(request, |args| engine()?.mcp_search(&args.query))
        }
        "test_provider" => with_body::<TestProviderArgs, _>(request, |args| {
            engine()?.test_provider(&args.provider)
        }),
        "preview_harness" => with_body::<PreviewHarnessArgs, _>(request, |args| {
            engine()?.preview_harness(&args.harness)
        }),
        "diff_agents" => with_body::<SaveAgentsArgs, _>(request, |args| {
            engine()?.diff_agents(&args.profile, &args.agents)
        }),
        "save_agents" => with_body::<SaveAgentsArgs, _>(request, |args| {
            engine()?.save_agents(&args.profile, &args.agents)?;
            Ok(())
        }),
        "nix_status" => reply(request, engine().and_then(|engine| engine.nix_status())),
        "repo_status" => reply(request, engine().and_then(|engine| engine.repo_status())),
        "repo_log" => with_body::<RepoLogArgs, _>(request, |args| {
            engine()?.repo_log(args.limit.unwrap_or(15))
        }),
        "repo_fetch" => reply(request, engine().and_then(|engine| engine.repo_fetch())),
        "repo_pull" => reply(request, engine().and_then(|engine| engine.repo_pull())),
        "repo_push" => reply(request, engine().and_then(|engine| engine.repo_push())),
        "backups" => reply(request, engine().and_then(|engine| engine.backups())),
        "backup_diff" => {
            with_body::<BackupArgs, _>(request, |args| engine()?.backup_diff(&args.id, &args.path))
        }
        "restore_backup" => with_body::<BackupArgs, _>(request, |args| {
            engine()?.restore_backup(&args.id, &args.path)
        }),
        "doctor" => reply(request, engine().and_then(|engine| engine.doctor())),
        "maintenance" => with_body::<BackendArgs, _>(request, |args| {
            Ok(json!(engine()?.maintenance(args.backend)))
        }),
        "set_mise_pin" => with_body::<SetMisePinArgs, _>(request, |args| {
            engine()?.set_mise_pin(&args.tool, &args.version)
        }),
        "jobs_start" => with_body::<JobStartArgs, _>(request, |args| {
            let ctx = KitoutContext::discover(None, None)?;
            state.jobs.start(ctx, args.request)
        }),
        "jobs_current" => reply(request, Ok(state.jobs.current())),
        "jobs_latest" => reply(request, Ok(state.jobs.latest())),
        "jobs_get" => {
            with_body::<JobGetArgs, _>(request, |args| state.jobs.snapshot(&args.id, args.after))
        }
        _ => respond_json(
            request,
            StatusCode(404),
            &json!({ "error": format!("web: no API call named {name:?}") }),
        ),
    }
}

fn login(mut request: Request, state: &State) {
    let Some(hash) = state.password.as_deref() else {
        return respond_json(
            request,
            StatusCode(400),
            &json!({ "error": "the web UI has no password" }),
        );
    };
    let args = match body::<LoginArgs>(&mut request) {
        Ok(args) => args,
        Err(e) => {
            return respond_json(
                request,
                StatusCode(400),
                &json!({ "error": format!("{e:#}") }),
            );
        }
    };
    if !kitout_core::auth::verify_password(&args.password, hash) {
        // Slow a guess down without blocking anyone else.
        thread::sleep(Duration::from_millis(500));
        return respond_json(
            request,
            StatusCode(401),
            &json!({ "error": "Wrong password." }),
        );
    }
    let token = match kitout_core::auth::random_token() {
        Ok(token) => token,
        Err(e) => {
            return respond_json(
                request,
                StatusCode(500),
                &json!({ "error": format!("{e:#}") }),
            );
        }
    };
    let saved = state
        .sessions
        .lock()
        .map_err(|_| anyhow!("web: sessions lock is poisoned"))
        .and_then(|mut sessions| sessions.insert(&token));
    if let Err(e) = saved {
        return respond_json(
            request,
            StatusCode(500),
            &json!({ "error": format!("{e:#}") }),
        );
    }
    respond_json(request, StatusCode(200), &json!({ "token": token }));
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

fn body<T: DeserializeOwned>(request: &mut Request) -> Result<T> {
    let mut buf = Vec::new();
    request
        .as_reader()
        .take(MAX_BODY)
        .read_to_end(&mut buf)
        .context("web: read the request body")?;
    serde_json::from_slice(&buf).context("web: parse the request body")
}

fn reply<T: Serialize>(request: Request, result: Result<T>) {
    match result {
        Ok(value) => respond_json(request, StatusCode(200), &value),
        Err(e) => respond_json(
            request,
            StatusCode(500),
            &json!({ "error": format!("{e:#}") }),
        ),
    }
}

fn with_body<T: DeserializeOwned, R: Serialize>(
    mut request: Request,
    work: impl FnOnce(T) -> Result<R>,
) {
    match body::<T>(&mut request) {
        Ok(args) => reply(request, work(args)),
        Err(e) => respond_json(
            request,
            StatusCode(400),
            &json!({ "error": format!("{e:#}") }),
        ),
    }
}

fn respond_json<T: Serialize>(request: Request, status: StatusCode, value: &T) {
    let body = serde_json::to_vec(value).unwrap_or_else(|_| b"{\"error\":\"web\"}".to_vec());
    let len = body.len();
    let response = Response::new(
        status,
        vec![
            header("Content-Type", "application/json; charset=utf-8"),
            header("Cache-Control", "no-store"),
        ],
        Cursor::new(body),
        Some(len),
        None,
    );
    let _ = request.respond(response);
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("static header")
}

// --- serving the frontend ---------------------------------------------------

fn serve_static(request: Request, path: &str) {
    let path = path.trim_start_matches('/');
    // A path with no extension is a UI route, which the single page serves.
    let is_page = path.is_empty() || !path.contains('.');
    let Some((_, bytes, mime)) = find_asset(path, is_page) else {
        let (status, body) = if is_page {
            (
                StatusCode(503),
                "The kitout UI is not in this binary. Run `bun run build` in app/ and rebuild.\n",
            )
        } else {
            (StatusCode(404), "not found\n")
        };
        let _ = request.respond(
            Response::from_string(body)
                .with_status_code(status)
                .with_header(header("Content-Type", "text/plain; charset=utf-8")),
        );
        return;
    };

    let mut headers = vec![header("Content-Type", mime)];
    if mime.starts_with("text/html") {
        headers.push(header(
            "Content-Security-Policy",
            "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:",
        ));
    }
    let _ = request.respond(Response::new(
        StatusCode(200),
        headers,
        Cursor::new(bytes),
        Some(bytes.len()),
        None,
    ));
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
fn loopback_host(request: &Request) -> bool {
    let Some(host) = request
        .headers()
        .iter()
        .find(|h| h.field.equiv("Host"))
        .map(|h| h.value.as_str())
    else {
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
fn has_ui_header(request: &Request) -> bool {
    request
        .headers()
        .iter()
        .any(|h| h.field.equiv("X-Kitout-UI") && h.value.as_str().trim() == "1")
}

fn bearer(request: &Request) -> Option<String> {
    let value = request
        .headers()
        .iter()
        .find(|h| h.field.equiv("Authorization"))?
        .value
        .as_str()
        .trim();
    value
        .strip_prefix("Bearer ")
        .map(|token| token.trim().to_string())
}

// --- tests ------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use std::io::{BufReader, Write as _};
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
        let state = State {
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
        let state = State {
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
