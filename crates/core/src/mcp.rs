//! MCP server adapters: translate `agents.mcp` entries into key-level merge
//! specs for each harness's config file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::agents::harness_spec;
use crate::config::{McpServer, McpTransport};
use crate::merge::{MergeFormat, MergeOp, MergeSpec, MergeValue};
use crate::providers::PlannedFile;

fn literal(path: &[&str], value: Value) -> MergeOp {
    MergeOp {
        path: path.iter().map(|s| (*s).to_string()).collect(),
        value: MergeValue::Literal(value),
    }
}

fn text(path: &[&str], value: impl Into<String>) -> MergeOp {
    literal(path, Value::String(value.into()))
}

/// A config value that is a secret reference when it names a supported
/// scheme, and a literal otherwise.
fn value(path: &[&str], raw: &str) -> MergeOp {
    if crate::secrets::is_valid_reference(raw) {
        MergeOp {
            path: path.iter().map(|s| (*s).to_string()).collect(),
            value: MergeValue::Secret(raw.to_string()),
        }
    } else {
        text(path, raw)
    }
}

/// Whether `harness` has a config file kitout manages MCP servers in.
pub fn supports(harness: &str) -> bool {
    harness_spec(harness).is_some_and(|spec| spec.mcp_config.is_some())
}

/// Plans the config edits that write every server in `servers` to `harness`.
/// Returns `Ok(None)` when there are no servers. Returns a human-readable
/// reason on failure.
pub fn plan(
    harness: &str,
    servers: &BTreeMap<String, McpServer>,
    home: &Path,
    config_home: &Path,
) -> Result<Option<PlannedFile>, String> {
    let spec = harness_spec(harness).ok_or_else(|| {
        format!(
            "agents: harness {harness} is not a known harness, so it cannot configure MCP servers"
        )
    })?;
    if spec.mcp_config.is_none() {
        return Err(format!(
            "agents: harness {harness} does not support MCP configuration in kitout"
        ));
    }
    if servers.is_empty() {
        return Ok(None);
    }
    let (path, format) = config_file(harness, home, config_home)?;
    let mut ops = Vec::new();
    for (name, server) in servers {
        server_ops(harness, name, server, &mut ops);
    }
    Ok(Some(PlannedFile {
        path,
        spec: MergeSpec { format, ops },
    }))
}

fn config_file(
    harness: &str,
    home: &Path,
    config_home: &Path,
) -> Result<(PathBuf, MergeFormat), String> {
    match harness {
        "claude-code" => Ok((home.join(".claude.json"), MergeFormat::Jsonc)),
        "codex" => Ok((home.join(".codex/config.toml"), MergeFormat::Toml)),
        "opencode" => {
            let dir = config_home.join("opencode");
            let jsonc = dir.join("opencode.jsonc");
            let json = dir.join("opencode.json");
            if jsonc.exists() && json.exists() {
                return Err(
                    "agents: opencode has both opencode.json and opencode.jsonc; keep only one"
                        .into(),
                );
            }
            let path = if jsonc.exists() { jsonc } else { json };
            Ok((path, MergeFormat::Jsonc))
        }
        "hermes" => Ok((home.join(".hermes/config.yaml"), MergeFormat::Yaml)),
        "openclaw" => Ok((home.join(".openclaw/openclaw.json"), MergeFormat::Jsonc)),
        _ => Err(format!(
            "agents: harness {harness} does not support MCP configuration in kitout"
        )),
    }
}

fn server_ops(harness: &str, name: &str, server: &McpServer, ops: &mut Vec<MergeOp>) {
    match harness {
        "claude-code" => claude_code(name, server, ops),
        "codex" => codex(name, server, ops),
        "opencode" => opencode(name, server, ops),
        "hermes" => hermes(name, server, ops),
        "openclaw" => openclaw(name, server, ops),
        _ => {}
    }
}

fn string_map(prefix: &[&str], map: &BTreeMap<String, String>, ops: &mut Vec<MergeOp>) {
    for (key, raw) in map {
        let mut path = prefix.to_vec();
        path.push(key.as_str());
        ops.push(value(&path, raw));
    }
}

fn claude_code(name: &str, server: &McpServer, ops: &mut Vec<MergeOp>) {
    let base = ["mcpServers", name];
    if let Some(command) = &server.command {
        ops.push(text(&[base[0], base[1], "type"], "stdio"));
        ops.push(text(&[base[0], base[1], "command"], command));
        if !server.args.is_empty() {
            ops.push(literal(&[base[0], base[1], "args"], json!(server.args)));
        }
        string_map(&[base[0], base[1], "env"], &server.env, ops);
    } else if let Some(url) = &server.url {
        let kind = match server.transport {
            Some(McpTransport::Sse) => "sse",
            _ => "http",
        };
        ops.push(text(&[base[0], base[1], "type"], kind));
        ops.push(text(&[base[0], base[1], "url"], url));
        string_map(&[base[0], base[1], "headers"], &server.headers, ops);
    }
}

fn codex(name: &str, server: &McpServer, ops: &mut Vec<MergeOp>) {
    let base = ["mcp_servers", name];
    if let Some(command) = &server.command {
        ops.push(text(&[base[0], base[1], "command"], command));
        if !server.args.is_empty() {
            ops.push(literal(&[base[0], base[1], "args"], json!(server.args)));
        }
        string_map(&[base[0], base[1], "env"], &server.env, ops);
    } else if let Some(url) = &server.url {
        ops.push(text(&[base[0], base[1], "url"], url));
        string_map(&[base[0], base[1], "http_headers"], &server.headers, ops);
    }
}

fn opencode(name: &str, server: &McpServer, ops: &mut Vec<MergeOp>) {
    let base = ["mcp", name];
    if let Some(command) = &server.command {
        ops.push(text(&[base[0], base[1], "type"], "local"));
        let mut argv = vec![command.clone()];
        argv.extend(server.args.iter().cloned());
        ops.push(literal(&[base[0], base[1], "command"], json!(argv)));
        string_map(&[base[0], base[1], "environment"], &server.env, ops);
        ops.push(literal(&[base[0], base[1], "enabled"], json!(true)));
    } else if let Some(url) = &server.url {
        ops.push(text(&[base[0], base[1], "type"], "remote"));
        ops.push(text(&[base[0], base[1], "url"], url));
        string_map(&[base[0], base[1], "headers"], &server.headers, ops);
        ops.push(literal(&[base[0], base[1], "enabled"], json!(true)));
    }
}

fn hermes(name: &str, server: &McpServer, ops: &mut Vec<MergeOp>) {
    let base = ["mcp_servers", name];
    if let Some(command) = &server.command {
        ops.push(text(&[base[0], base[1], "command"], command));
        if !server.args.is_empty() {
            ops.push(literal(&[base[0], base[1], "args"], json!(server.args)));
        }
        string_map(&[base[0], base[1], "env"], &server.env, ops);
        ops.push(literal(&[base[0], base[1], "enabled"], json!(true)));
    } else if let Some(url) = &server.url {
        ops.push(text(&[base[0], base[1], "url"], url));
        string_map(&[base[0], base[1], "headers"], &server.headers, ops);
        ops.push(literal(&[base[0], base[1], "enabled"], json!(true)));
    }
}

fn openclaw(name: &str, server: &McpServer, ops: &mut Vec<MergeOp>) {
    let base = ["mcp", "servers", name];
    if let Some(command) = &server.command {
        ops.push(text(&[base[0], base[1], base[2], "command"], command));
        if !server.args.is_empty() {
            ops.push(literal(
                &[base[0], base[1], base[2], "args"],
                json!(server.args),
            ));
        }
        string_map(&[base[0], base[1], base[2], "env"], &server.env, ops);
    } else if let Some(url) = &server.url {
        ops.push(text(&[base[0], base[1], base[2], "url"], url));
        let transport = match server.transport {
            Some(McpTransport::Sse) => "sse",
            _ => "streamable-http",
        };
        ops.push(text(&[base[0], base[1], base[2], "transport"], transport));
        string_map(
            &[base[0], base[1], base[2], "headers"],
            &server.headers,
            ops,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::merge::{MergeEdit, apply_edits, get_path, parse_doc};

    fn servers() -> BTreeMap<String, McpServer> {
        let mut servers = BTreeMap::new();
        servers.insert(
            "local".into(),
            McpServer {
                command: Some("npx".into()),
                args: vec!["-y".into(), "@example/server".into()],
                env: BTreeMap::from([
                    ("TOKEN".into(), "dotenv://~/.env#TOKEN".into()),
                    ("MODE".into(), "readonly".into()),
                ]),
                ..Default::default()
            },
        );
        servers.insert(
            "remote".into(),
            McpServer {
                url: Some("https://mcp.example.com/mcp".into()),
                transport: Some(McpTransport::Sse),
                headers: BTreeMap::from([(
                    "Authorization".into(),
                    "keychain://mcp/example".into(),
                )]),
                ..Default::default()
            },
        );
        servers
    }

    fn planned(harness: &str) -> (PathBuf, MergeSpec) {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        let config = tmp.path().join("config");
        let file = plan(harness, &servers(), &home, &config).unwrap().unwrap();
        (file.path, file.spec)
    }

    fn render(format: MergeFormat, spec: &MergeSpec) -> String {
        let edits: Vec<MergeEdit> = spec
            .ops
            .iter()
            .map(|op| match &op.value {
                MergeValue::Literal(value) => MergeEdit::Set {
                    path: op.path.clone(),
                    value: value.clone(),
                },
                MergeValue::Secret(reference) => MergeEdit::Set {
                    path: op.path.clone(),
                    value: Value::String(format!("<{reference}>")),
                },
            })
            .collect();
        apply_edits("", format, &edits).unwrap()
    }

    fn path(keys: &[&str]) -> Vec<String> {
        keys.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn each_harness_writes_its_own_mcp_shape() {
        let (file, spec) = planned("claude-code");
        assert!(file.ends_with(".claude.json"));
        let doc = parse_doc(&render(spec.format, &spec), spec.format).unwrap();
        assert_eq!(
            get_path(&doc, &path(&["mcpServers", "local", "type"])),
            Some(json!("stdio"))
        );
        assert_eq!(
            get_path(&doc, &path(&["mcpServers", "local", "args"])),
            Some(json!(["-y", "@example/server"]))
        );
        assert_eq!(
            get_path(&doc, &path(&["mcpServers", "local", "env", "TOKEN"])),
            Some(json!("<dotenv://~/.env#TOKEN>"))
        );
        assert_eq!(
            get_path(&doc, &path(&["mcpServers", "remote", "type"])),
            Some(json!("sse"))
        );
        assert_eq!(
            get_path(
                &doc,
                &path(&["mcpServers", "remote", "headers", "Authorization"])
            ),
            Some(json!("<keychain://mcp/example>"))
        );

        let (file, spec) = planned("codex");
        assert!(file.ends_with("config.toml"));
        let doc = parse_doc(&render(spec.format, &spec), spec.format).unwrap();
        assert_eq!(
            get_path(&doc, &path(&["mcp_servers", "local", "command"])),
            Some(json!("npx"))
        );
        assert_eq!(
            get_path(&doc, &path(&["mcp_servers", "local", "env", "MODE"])),
            Some(json!("readonly"))
        );
        assert_eq!(
            get_path(&doc, &path(&["mcp_servers", "remote", "url"])),
            Some(json!("https://mcp.example.com/mcp"))
        );
        assert_eq!(
            get_path(
                &doc,
                &path(&["mcp_servers", "remote", "http_headers", "Authorization"])
            ),
            Some(json!("<keychain://mcp/example>"))
        );

        let (file, spec) = planned("opencode");
        assert!(file.ends_with("opencode/opencode.json"));
        let doc = parse_doc(&render(spec.format, &spec), spec.format).unwrap();
        assert_eq!(
            get_path(&doc, &path(&["mcp", "local", "type"])),
            Some(json!("local"))
        );
        assert_eq!(
            get_path(&doc, &path(&["mcp", "local", "command"])),
            Some(json!(["npx", "-y", "@example/server"]))
        );
        assert_eq!(
            get_path(&doc, &path(&["mcp", "local", "environment", "TOKEN"])),
            Some(json!("<dotenv://~/.env#TOKEN>"))
        );
        assert_eq!(
            get_path(&doc, &path(&["mcp", "remote", "type"])),
            Some(json!("remote"))
        );

        let (file, spec) = planned("hermes");
        assert!(file.ends_with("config.yaml"));
        let doc = parse_doc(&render(spec.format, &spec), spec.format).unwrap();
        assert_eq!(
            get_path(&doc, &path(&["mcp_servers", "local", "command"])),
            Some(json!("npx"))
        );
        assert_eq!(
            get_path(&doc, &path(&["mcp_servers", "remote", "enabled"])),
            Some(json!(true))
        );

        let (file, spec) = planned("openclaw");
        assert!(file.ends_with("openclaw.json"));
        let doc = parse_doc(&render(spec.format, &spec), spec.format).unwrap();
        assert_eq!(
            get_path(&doc, &path(&["mcp", "servers", "local", "command"])),
            Some(json!("npx"))
        );
        assert_eq!(
            get_path(&doc, &path(&["mcp", "servers", "remote", "transport"])),
            Some(json!("sse"))
        );
        assert_eq!(
            get_path(
                &doc,
                &path(&["mcp", "servers", "remote", "headers", "Authorization"])
            ),
            Some(json!("<keychain://mcp/example>"))
        );
    }

    #[test]
    fn unsupported_harnesses_and_empty_server_lists() {
        let empty = BTreeMap::new();
        let tmp = tempfile::tempdir().unwrap();
        assert!(
            plan("codex", &empty, tmp.path(), tmp.path())
                .unwrap()
                .is_none()
        );
        let err = plan("pi", &servers(), tmp.path(), tmp.path()).unwrap_err();
        assert!(err.contains("does not support MCP"), "{err}");
        let err = plan("unknown", &servers(), tmp.path(), tmp.path()).unwrap_err();
        assert!(err.contains("not a known harness"), "{err}");
    }
}
