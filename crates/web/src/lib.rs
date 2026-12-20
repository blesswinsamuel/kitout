//! Serves loadout's UI over HTTP, for a browser instead of the app window:
//! the same operations as the Tauri commands, plus the built frontend.
//!
//! The server binds to loopback only, and every API call must come from a
//! loopback `Host` (so DNS rebinding fails) with an `X-Loadout-UI: 1` header
//! (a custom header, so a page on another origin cannot send it without a
//! CORS preflight this server never grants). With a password set, calls also
//! need the token `POST /api/login` hands out. Sessions are kept in the state
//! dir, so they survive a server restart.

use std::collections::BTreeMap;
use std::io::{Cursor, Read as _};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow};
use loadout_core::auth::Sessions;
use loadout_core::{
    ApplyEvent, ApplyReport, Context as LoadoutContext, Engine, Machine, Maintenance,
    MaintenanceOutcome, NixAction, PackageBackend, Resolution,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tiny_http::{Header, Method, Request, Response, Server as Http, StatusCode};

mod assets {
    include!(concat!(env!("OUT_DIR"), "/assets.rs"));
}

/// The most request body the API reads; every call is small.
const MAX_BODY: u64 = 1 << 20;

/// What the server needs before it starts.
#[derive(Debug, Clone)]
pub struct Config {
    /// Port to listen on; 0 picks a free one.
    pub port: u16,
    /// A hash from [`loadout_core::auth::hash_password`]. Without one the UI
    /// is open to anything that can reach the port.
    pub password: Option<String>,
    /// Where the signed-in sessions are kept between runs.
    pub state_dir: PathBuf,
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
                &json!({ "error": "web: missing the X-Loadout-UI header" }),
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
        "machine" => reply(request, machine_info()),
        "repo_state" => with_body::<PathArgs, _>(request, |args| {
            let path = loadout_core::paths::expand_home(&args.path)?;
            Ok(json!({
                "exists": path.is_dir(),
                "hasConfig": path.join(loadout_core::config::CONFIG_FILE).is_file(),
            }))
        }),
        "clone_repo" => with_body::<CloneArgs, _>(request, |args| {
            let dest = loadout_core::paths::expand_home(&args.dest)?;
            let repo = loadout_core::repo::clone(&args.url, &dest)?;
            Ok(json!(repo.display().to_string()))
        }),
        "list_hosts" => with_body::<RepoArgs, _>(request, |args| {
            let repo = loadout_core::paths::expand_home(&args.repo)?;
            let config = loadout_core::Config::load(&repo)?;
            let hosts: Vec<Value> = config
                .hosts
                .into_iter()
                .map(|(name, host)| json!({ "name": name, "profiles": host.profiles }))
                .collect();
            Ok(json!(hosts))
        }),
        "set_machine" => {
            with_body::<MachineArgs, _>(request, |args| set_machine(&args.repo, &args.host))
        }
        "overview" => reply(request, engine().and_then(|engine| engine.overview())),
        "plan" => reply(request, engine().and_then(|engine| engine.plan())),
        "agents_info" => reply(request, engine().and_then(|engine| engine.agents_info())),
        "skills_check" => reply(request, engine().and_then(|engine| engine.skills_check())),
        "skills_update" => with_body::<SkillsUpdateArgs, _>(request, |args| {
            engine()?.skills_update(&args.names, args.force)
        }),
        "models" => with_body::<ModelsArgs, _>(request, |args| engine()?.models(args.refresh)),
        "save_agents" => with_body::<SaveAgentsArgs, _>(request, |args| {
            engine()?.save_agents(&args.profile, &args.agents)?;
            Ok(())
        }),
        "nix_status" => reply(request, engine().and_then(|engine| engine.nix_status())),
        "maintenance" => with_body::<BackendArgs, _>(request, |args| {
            Ok(json!(engine()?.maintenance(args.backend)))
        }),
        "apply" => with_body_stream::<ApplyArgs, ApplyReport, _>(request, |args, on_event| {
            engine()?.apply_with(&args.resolutions, on_event)
        }),
        "apply_packages" => {
            with_body_stream::<BackendArgs, ApplyReport, _>(request, |args, on_event| {
                engine()?.apply_packages_with(Some(args.backend), on_event)
            })
        }
        "run_nix" => with_body_stream::<NixArgs, (), _>(request, |args, on_event| {
            engine()?.run_nix(args.action, on_event)
        }),
        "nix_plan_switch" => {
            with_body_stream::<EmptyArgs, loadout_core::SwitchPlan, _>(request, |_, on_event| {
                engine()?.nix_plan_switch(on_event)
            })
        }
        "nix_switch" => with_body_stream::<SwitchArgs, (), _>(request, |args, on_event| {
            engine()?.nix_switch(&args.fingerprint, on_event)
        }),
        "run_maintenance" => {
            with_body_stream::<MaintainArgs, MaintenanceOutcome, _>(request, |args, on_event| {
                engine()?.run_maintenance(args.action, on_event)
            })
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
    if !loadout_core::auth::verify_password(&args.password, hash) {
        // Slow a guess down without blocking anyone else.
        thread::sleep(Duration::from_millis(500));
        return respond_json(
            request,
            StatusCode(401),
            &json!({ "error": "Wrong password." }),
        );
    }
    let token = match loadout_core::auth::random_token() {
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
    Engine::open(LoadoutContext::discover(None, None)?)
}

fn machine_info() -> Result<Value> {
    let machine = Machine::load()?;
    Ok(json!({
        "repo": machine.repo.map(|repo| repo.display().to_string()),
        "host": machine.host,
        "hostname": loadout_core::machine::hostname(),
        "configPath": Machine::path()?.display().to_string(),
        "version": loadout_core::VERSION,
    }))
}

fn set_machine(repo: &str, host: &str) -> Result<()> {
    let repo = loadout_core::paths::expand_home(repo)?;
    if !repo.is_dir() {
        return Err(anyhow!("repo: {} does not exist", repo.display()));
    }
    let repo = std::fs::canonicalize(&repo)
        .with_context(|| format!("repo: canonicalize {}", repo.display()))?;
    let config = loadout_core::Config::load(&repo)?;
    if !config.hosts.contains_key(host) {
        return Err(anyhow!(
            "host {host:?} is not defined in {}",
            repo.display()
        ));
    }
    let mut machine = Machine::load()?;
    machine.repo = Some(repo);
    machine.host = Some(host.to_string());
    machine.save()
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
struct ModelsArgs {
    #[serde(default)]
    refresh: bool,
}

#[derive(Deserialize)]
struct SaveAgentsArgs {
    profile: String,
    agents: loadout_core::config::Agents,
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
struct NixArgs {
    action: NixAction,
}

#[derive(Deserialize)]
struct EmptyArgs {}

#[derive(Deserialize)]
struct SwitchArgs {
    fingerprint: String,
}

#[derive(Deserialize)]
struct MaintainArgs {
    action: Maintenance,
}

#[derive(Deserialize)]
struct ApplyArgs {
    #[serde(default)]
    resolutions: BTreeMap<String, Resolution>,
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

/// Runs `work` on another thread and streams its progress and result as
/// server-sent events, which proxies pass through as they arrive.
fn with_body_stream<T, R, F>(mut request: Request, work: F)
where
    T: DeserializeOwned + Send + 'static,
    R: Serialize + Send + 'static,
    F: FnOnce(T, &mut dyn FnMut(ApplyEvent)) -> Result<R> + Send + 'static,
{
    let args = match body::<T>(&mut request) {
        Ok(args) => args,
        Err(e) => {
            return respond_json(
                request,
                StatusCode(400),
                &json!({ "error": format!("{e:#}") }),
            );
        }
    };
    stream(request, move |on_event| work(args, on_event));
}

fn stream<R, F>(request: Request, work: F)
where
    R: Serialize + Send + 'static,
    F: FnOnce(&mut dyn FnMut(ApplyEvent)) -> Result<R> + Send + 'static,
{
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    thread::spawn(move || {
        let emit = |value: Value| {
            let _ = tx.send(format!("data: {value}\n\n").into_bytes());
        };
        let result = work(&mut |event| emit(json!({ "event": event })));
        match result {
            Ok(value) => emit(json!({ "result": value })),
            Err(e) => emit(json!({ "error": format!("{e:#}") })),
        }
    });
    let response = Response::new(
        StatusCode(200),
        vec![
            header("Content-Type", "text/event-stream"),
            header("Cache-Control", "no-cache"),
            header("X-Accel-Buffering", "no"),
        ],
        EventReader {
            rx,
            chunk: Vec::new(),
            pos: 0,
        },
        None,
        None,
    );
    let _ = request.respond(response);
}

/// Blocks on each event until the producer sends it or drops the sender.
struct EventReader {
    rx: mpsc::Receiver<Vec<u8>>,
    chunk: Vec<u8>,
    pos: usize,
}

impl std::io::Read for EventReader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.chunk.len() {
            match self.rx.recv() {
                Ok(chunk) => {
                    self.chunk = chunk;
                    self.pos = 0;
                }
                // The work finished and dropped its sender.
                Err(_) => return Ok(0),
            }
        }
        let len = out.len().min(self.chunk.len() - self.pos);
        out[..len].copy_from_slice(&self.chunk[self.pos..self.pos + len]);
        self.pos += len;
        Ok(len)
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
                "The loadout UI is not in this binary. Run `bun run build` in app/ and rebuild.\n",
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
        .any(|h| h.field.equiv("X-Loadout-UI") && h.value.as_str().trim() == "1")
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
        })
        .unwrap()
    }

    fn start(password: Option<String>) -> Server {
        let dir = tempfile::tempdir().unwrap();
        Server::start(Config {
            port: 0,
            password,
            state_dir: dir.keep().join("state"),
        })
        .unwrap()
    }

    #[test]
    fn states_without_a_password_are_open() {
        let dir = tempfile::tempdir().unwrap();
        let state = State {
            password: None,
            sessions: Mutex::new(Sessions::load(dir.path(), None)),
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
        };
        assert!(!state.authorizes(None));
        assert!(!state.authorizes(Some("bad")));
        assert!(state.authorizes(Some("good")));
    }

    #[test]
    fn event_reader_ends_when_the_sender_drops() {
        let (tx, rx) = mpsc::channel();
        tx.send(b"data: 1\n\n".to_vec()).unwrap();
        drop(tx);
        let mut reader = EventReader {
            rx,
            chunk: Vec::new(),
            pos: 0,
        };
        let mut out = Vec::new();
        reader.read_to_end(&mut out).unwrap();
        assert_eq!(out, b"data: 1\n\n");
    }

    #[test]
    fn the_session_call_answers_over_http() {
        let server = start(None);
        let text = request(
            &server,
            "GET",
            "/api/session",
            "127.0.0.1",
            &[("X-Loadout-UI", "1")],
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
            &[("X-Loadout-UI", "1")],
            None,
        );
        assert!(text.starts_with("HTTP/1.1 403"), "{text}");
    }

    #[test]
    fn a_password_guards_the_api_until_login() {
        let hash = loadout_core::auth::hash_password("hunter2").unwrap();
        let server = start(Some(hash));
        let ui = ("X-Loadout-UI", "1");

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
        let hash = loadout_core::auth::hash_password("hunter2").unwrap();
        let ui = ("X-Loadout-UI", "1");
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
