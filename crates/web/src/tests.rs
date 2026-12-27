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
