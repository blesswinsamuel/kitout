//! The HTTP API end to end, against the example repo and a temporary home.
//!
//! Its own process, so the environment it sets cannot reach another test.

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use kitout_core::Jobs;
use kitout_web::{Config, Server};

fn send(server: &Server, path: &str, body: Option<&str>) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", server.port())).unwrap();
    let mut text = format!("POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Kitout-UI: 1\r\n");
    text.push_str("Connection: close\r\nContent-Type: application/json\r\n");
    if let Some(body) = body {
        text.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    text.push_str("\r\n");
    if let Some(body) = body {
        text.push_str(body);
    }
    stream.write_all(text.as_bytes()).unwrap();
    let mut out = String::new();
    stream.read_to_string(&mut out).unwrap();
    out
}

fn body(text: &str) -> &str {
    text.split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .unwrap_or("")
}

fn status(text: &str) -> &str {
    text.split_whitespace().nth(1).unwrap_or("")
}

/// Polls a job until it stops running and returns the final snapshot body.
fn wait_job(server: &Server, id: &str) -> String {
    let mut after = 0u64;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let text = send(
            server,
            "/api/jobs_get",
            Some(&format!(r#"{{"id":"{id}","after":{after}}}"#)),
        );
        assert_eq!(status(&text), "200", "{text}");
        let snapshot: serde_json::Value = serde_json::from_str(body(&text)).unwrap();
        after = snapshot["lastSeq"].as_u64().unwrap_or(after);
        if snapshot["status"] != "running" {
            return body(&text).to_string();
        }
        assert!(
            std::time::Instant::now() < deadline,
            "job {id} did not finish"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn example_repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/basic")
        .canonicalize()
        .unwrap()
}

/// Tests here change process-wide env vars, so they take turns.
static ENV_LOCK: Mutex<()> = Mutex::new(());

struct Home {
    dir: tempfile::TempDir,
    _env: MutexGuard<'static, ()>,
}

impl Home {
    /// Points every kitout path at a temporary directory.
    fn new() -> Home {
        let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        unsafe {
            std::env::set_var("HOME", dir.path());
            std::env::set_var("XDG_CONFIG_HOME", dir.path().join("config"));
            std::env::set_var("XDG_STATE_HOME", dir.path().join("state"));
            std::env::set_var("KITOUT_REPO", example_repo());
            std::env::set_var("KITOUT_HOST", "laptop");
        }
        Home { dir, _env: guard }
    }
}

#[test]
fn the_api_plans_and_applies_the_example_repo() {
    let home = Home::new();
    let state_dir = home.dir.path().join("state/kitout");
    let server = Server::start(Config {
        port: 0,
        password: None,
        jobs: Jobs::new(&state_dir).unwrap(),
        state_dir,
    })
    .unwrap();

    let machine = send(&server, "/api/machine", None);
    assert_eq!(status(&machine), "200", "{machine}");
    assert!(body(&machine).contains("\"repo\":null"), "{machine}");

    let saved = send(
        &server,
        "/api/set_machine",
        Some(&format!(
            r#"{{"repo":"{}","host":"laptop"}}"#,
            example_repo().display()
        )),
    );
    assert_eq!(status(&saved), "200", "{saved}");

    let overview = send(&server, "/api/overview", Some("{}"));
    assert_eq!(status(&overview), "200", "{overview}");
    assert!(
        body(&overview).contains("\"host\":\"laptop\""),
        "{overview}"
    );

    let plan = send(&server, "/api/plan", Some("{}"));
    assert_eq!(status(&plan), "200", "{plan}");
    assert!(body(&plan).contains("\"items\""), "{plan}");
    assert!(body(&plan).contains(".zshrc"), "{plan}");

    let idle = send(&server, "/api/jobs_current", None);
    assert_eq!(status(&idle), "200", "{idle}");
    assert_eq!(body(&idle), "null");

    let started = send(
        &server,
        "/api/jobs_start",
        Some(r#"{"request":{"type":"apply","resolutions":{}}}"#),
    );
    assert_eq!(status(&started), "200", "{started}");
    let job: serde_json::Value = serde_json::from_str(body(&started)).unwrap();
    assert_eq!(job["kind"], "apply");
    assert_eq!(job["label"], "Apply changes");
    let id = job["id"].as_str().unwrap().to_string();

    let done: serde_json::Value = serde_json::from_str(&wait_job(&server, &id)).unwrap();
    assert_eq!(done["status"], "succeeded", "{done}");
    assert!(done["result"]["results"].is_array(), "{done}");
    assert!(home.dir.path().join(".zshrc").exists());

    // A finished job stays readable with its event log.
    let replay = send(
        &server,
        "/api/jobs_get",
        Some(&format!(r#"{{"id":"{id}","after":0}}"#)),
    );
    assert_eq!(status(&replay), "200", "{replay}");
    assert!(body(&replay).contains("\"events\""), "{replay}");
    assert!(body(&replay).contains("\"seq\""), "{replay}");

    // A second plan finds nothing left to do.
    let after = send(&server, "/api/plan", Some("{}"));
    assert_eq!(status(&after), "200", "{after}");
    assert!(!body(&after).contains("\"create\""), "{after}");
}

#[test]
fn the_models_call_serves_the_cached_catalog() {
    let home = Home::new();
    let state_dir = home.dir.path().join("state/kitout");
    std::fs::create_dir_all(&state_dir).unwrap();
    std::fs::write(
        state_dir.join("models-dev.json"),
        r#"{"anthropic":{"name":"Anthropic","npm":"@ai-sdk/anthropic","env":["ANTHROPIC_API_KEY"],"models":{"claude-sonnet":{"name":"Claude Sonnet"}}}}"#,
    )
    .unwrap();
    let server = Server::start(Config {
        port: 0,
        password: None,
        jobs: Jobs::new(&state_dir).unwrap(),
        state_dir,
    })
    .unwrap();

    let models = send(&server, "/api/models", Some(r#"{"refresh":false}"#));
    assert_eq!(status(&models), "200", "{models}");
    let body = body(&models);
    assert!(
        body.contains("\"baseUrl\":\"https://api.anthropic.com\""),
        "{body}"
    );
    assert!(body.contains("\"api\":\"anthropic\""), "{body}");
    assert!(body.contains("\"name\":\"Claude Sonnet\""), "{body}");
}

#[test]
fn secrets_lists_references_without_returning_values() {
    let home = Home::new();
    let repo = home.dir.path().join("repo");
    std::fs::create_dir_all(repo.join("files")).unwrap();
    std::fs::write(
        repo.join("kitout.yaml"),
        r#"version: 1

hosts:
  laptop:
    profiles: [base]

profiles:
  base:
    files:
      ~/.gitconfig:
        source: files/config.tmpl
        mode: template
    agents:
      providers:
        acme:
          api: openai
          baseUrl: https://example.test/v1
          apiKey: dotenv://~/.env#ACME_KEY
      mcp:
        files:
          command: npx
          env:
            API_KEY: dotenv://~/.env#ACME_KEY
            MISSING: dotenv://~/.env#MISSING
        remote:
          url: https://mcp.example.test
          headers:
            Authorization: dotenv://~/.env#ACME_KEY
"#,
    )
    .unwrap();
    std::fs::write(
        repo.join("files/config.tmpl"),
        "key = {{ secret('dotenv://~/.env#ACME_KEY') }}\n",
    )
    .unwrap();
    std::fs::write(
        home.dir.path().join(".env"),
        "ACME_KEY=super-secret-value\n",
    )
    .unwrap();
    unsafe {
        std::env::set_var("KITOUT_REPO", &repo);
        std::env::set_var("KITOUT_HOST", "laptop");
    }
    let state_dir = home.dir.path().join("state/kitout");
    let server = Server::start(Config {
        port: 0,
        password: None,
        jobs: Jobs::new(&state_dir).unwrap(),
        state_dir,
    })
    .unwrap();

    let response = send(&server, "/api/secrets", Some("{}"));
    assert_eq!(status(&response), "200", "{response}");
    let text = body(&response);
    assert!(!text.contains("super-secret-value"), "{text}");
    let refs: serde_json::Value = serde_json::from_str(text).unwrap();
    let refs = refs.as_array().unwrap();
    assert_eq!(refs.len(), 2, "{text}");

    let present = &refs[0];
    assert_eq!(present["reference"], "dotenv://~/.env#ACME_KEY");
    assert_eq!(present["backend"], "dotenv");
    assert_eq!(present["resolved"], true);
    assert!(present["error"].is_null());
    let uses = present["uses"].as_array().unwrap();
    assert!(uses.contains(&serde_json::json!({
        "kind": "provider",
        "name": "acme",
        "field": "apiKey"
    })));
    assert!(uses.contains(&serde_json::json!({
        "kind": "mcp",
        "name": "files",
        "field": "env.API_KEY"
    })));
    assert!(uses.contains(&serde_json::json!({
        "kind": "mcp",
        "name": "remote",
        "field": "headers.Authorization"
    })));
    assert!(uses.contains(&serde_json::json!({
        "kind": "template",
        "name": "files/config.tmpl",
        "field": null
    })));

    let missing = &refs[1];
    assert_eq!(missing["reference"], "dotenv://~/.env#MISSING");
    assert_eq!(missing["resolved"], false);
    assert!(missing["error"].as_str().unwrap().contains("MISSING"));

    let refused = send(
        &server,
        "/api/set_secret",
        Some(r#"{"reference":"dotenv://~/.env#ACME_KEY","value":"x"}"#),
    );
    assert_eq!(status(&refused), "500", "{refused}");
    assert!(body(&refused).contains("keychain://"), "{refused}");
}
