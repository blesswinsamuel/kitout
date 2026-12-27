//! The official MCP registry: search servers and suggest how to write them
//! into `agents.mcp`.
//!
//! Searches run only when the user asks; nothing is fetched on page load or
//! during plan/apply.

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use anyhow::{Context as _, Result, bail};
use serde::{Deserialize, Serialize};

use crate::config::{McpServer, McpTransport};
use crate::runner::Executor;

pub const URL: &str = "https://registry.modelcontextprotocol.io/v0/servers";
const LIMIT: usize = 30;

/// Results of one registry search.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SearchResults {
    pub query: String,
    pub servers: Vec<RegistryServer>,
}

#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RegistryServer {
    pub name: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub version: String,
    pub website_url: Option<String>,
    pub repository_url: Option<String>,
    pub packages: Vec<RegistryPackage>,
    pub remotes: Vec<RegistryRemote>,
    /// What kitout would add to `agents.mcp` for this server, if it has a
    /// runnable package or remote.
    pub suggestion: Option<SuggestedMcp>,
}

#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RegistryPackage {
    pub registry_type: String,
    pub identifier: String,
    pub version: Option<String>,
    pub runtime_hint: Option<String>,
    pub environment_variables: Vec<RegistryVariable>,
}

#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RegistryRemote {
    #[serde(rename = "type")]
    pub kind: String,
    pub url: String,
    pub headers: Vec<RegistryVariable>,
}

#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RegistryVariable {
    pub name: String,
    pub description: Option<String>,
    pub is_required: bool,
    pub is_secret: bool,
    pub default: Option<String>,
}

/// A registry server converted to kitout's config shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SuggestedMcp {
    pub name: String,
    pub server: McpServer,
}

#[derive(Deserialize, Default)]
struct RawResponse {
    #[serde(default)]
    servers: Vec<RawEntry>,
}

#[derive(Deserialize)]
struct RawEntry {
    server: RawServer,
    #[serde(default, rename = "_meta")]
    meta: Option<RawMeta>,
}

#[derive(Deserialize, Default)]
struct RawMeta {
    #[serde(default, rename = "io.modelcontextprotocol.registry/official")]
    official: Option<RawOfficial>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RawOfficial {
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    is_latest: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawServer {
    #[serde(default)]
    name: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    website_url: Option<String>,
    #[serde(default)]
    repository: Option<RawRepository>,
    #[serde(default)]
    packages: Vec<RawPackage>,
    #[serde(default)]
    remotes: Vec<RawRemote>,
}

#[derive(Deserialize)]
struct RawRepository {
    #[serde(default)]
    url: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RawPackage {
    #[serde(default)]
    registry_type: String,
    #[serde(default)]
    identifier: String,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    runtime_hint: Option<String>,
    #[serde(default)]
    transport: Option<RawTransport>,
    #[serde(default)]
    runtime_arguments: Vec<RawArgument>,
    #[serde(default)]
    package_arguments: Vec<RawArgument>,
    #[serde(default)]
    environment_variables: Vec<RawVariable>,
}

#[derive(Deserialize)]
struct RawTransport {
    #[serde(default, rename = "type")]
    kind: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RawArgument {
    #[serde(default, rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    value: Option<String>,
    #[serde(default)]
    default: Option<String>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
struct RawVariable {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default, rename = "isRequired")]
    is_required: bool,
    #[serde(default, rename = "isSecret")]
    is_secret: bool,
    #[serde(default)]
    default: Option<String>,
    #[serde(default)]
    value: Option<String>,
}

#[derive(Deserialize)]
struct RawRemote {
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    headers: Vec<RawVariable>,
}

/// Searches the official MCP registry through `curl`. An empty query lists
/// the registry's first page.
pub fn search(query: &str, exec: &dyn Executor) -> Result<SearchResults> {
    let query = query.trim();
    if !exec.available("curl") {
        bail!("mcp: curl is required to search the MCP registry ({URL})");
    }
    let url = search_url(query);
    let body = exec
        .output("curl", &["-fsSL", "--max-time", "30", &url])
        .with_context(|| format!("mcp: fetch {url}"))?;
    parse(body.as_bytes(), query).with_context(|| format!("mcp: parse response from {URL}"))
}

fn search_url(query: &str) -> String {
    if query.is_empty() {
        format!("{URL}?limit={LIMIT}")
    } else {
        format!("{URL}?search={}&limit={LIMIT}", encode_query(query))
    }
}

fn encode_query(query: &str) -> String {
    let mut out = String::new();
    for byte in query.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Parses a registry `/v0/servers` response. Only the latest active version of
/// each server is kept, in the order the registry returned them.
pub fn parse(bytes: &[u8], query: &str) -> Result<SearchResults> {
    let raw: RawResponse =
        serde_json::from_slice(bytes).context("mcp: decode registry response")?;
    let mut seen = BTreeSet::new();
    let mut servers = Vec::new();
    for entry in raw.servers {
        let is_latest = entry
            .meta
            .as_ref()
            .and_then(|meta| meta.official.as_ref())
            .and_then(|official| official.is_latest)
            .unwrap_or(true);
        let active = entry
            .meta
            .as_ref()
            .and_then(|meta| meta.official.as_ref())
            .and_then(|official| official.status.as_deref())
            .is_none_or(|status| status == "active");
        if !is_latest || !active || entry.server.name.is_empty() {
            continue;
        }
        if !seen.insert(entry.server.name.clone()) {
            continue;
        }
        let suggestion = suggest(&entry.server);
        let packages = entry
            .server
            .packages
            .iter()
            .map(|package| RegistryPackage {
                registry_type: package.registry_type.clone(),
                identifier: package.identifier.clone(),
                version: package.version.clone(),
                runtime_hint: package.runtime_hint.clone(),
                environment_variables: package.environment_variables.iter().map(variable).collect(),
            })
            .collect();
        let remotes = entry
            .server
            .remotes
            .iter()
            .map(|remote| RegistryRemote {
                kind: remote.kind.clone(),
                url: remote.url.clone(),
                headers: remote.headers.iter().map(variable).collect(),
            })
            .collect();
        servers.push(RegistryServer {
            name: entry.server.name,
            title: entry.server.title,
            description: entry.server.description,
            version: entry.server.version.unwrap_or_default(),
            website_url: entry.server.website_url,
            repository_url: entry
                .server
                .repository
                .and_then(|repository| repository.url),
            packages,
            remotes,
            suggestion,
        });
    }
    Ok(SearchResults {
        query: query.to_string(),
        servers,
    })
}

fn variable(raw: &RawVariable) -> RegistryVariable {
    RegistryVariable {
        name: raw.name.clone(),
        description: raw.description.clone(),
        is_required: raw.is_required,
        is_secret: raw.is_secret,
        default: raw.default.clone(),
    }
}

fn suggest(server: &RawServer) -> Option<SuggestedMcp> {
    let name = server_name(&server.name);
    server
        .remotes
        .iter()
        .find_map(remote_server)
        .or_else(|| server.packages.iter().find_map(package_server))
        .map(|server| SuggestedMcp { name, server })
}

fn server_name(registry_name: &str) -> String {
    let tail = registry_name.rsplit('/').next().unwrap_or(registry_name);
    let mut name = String::new();
    for ch in tail.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            name.push(ch.to_ascii_lowercase());
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
    }
    let name = name.trim_matches('-');
    if name.is_empty() {
        "server".to_string()
    } else {
        name.to_string()
    }
}

fn remote_server(remote: &RawRemote) -> Option<McpServer> {
    let url = remote.url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://"))
        || url.chars().any(char::is_whitespace)
    {
        return None;
    }
    let transport = match remote.kind.as_str() {
        "sse" => Some(McpTransport::Sse),
        _ => None,
    };
    let mut headers = BTreeMap::new();
    for header in &remote.headers {
        if !(header.is_required || header.is_secret) || header.name.trim().is_empty() {
            continue;
        }
        let key = header_env_name(&header.name);
        let value = if !header.is_secret {
            header.default.clone()
        } else {
            None
        }
        .unwrap_or_else(|| format!("dotenv://~/.env#{key}"));
        headers.insert(header.name.trim().to_string(), value);
    }
    Some(McpServer {
        url: Some(url.to_string()),
        transport,
        headers,
        ..Default::default()
    })
}

fn package_server(package: &RawPackage) -> Option<McpServer> {
    if package.identifier.trim().is_empty() {
        return None;
    }
    if let Some(transport) = &package.transport
        && transport
            .kind
            .as_deref()
            .is_some_and(|kind| kind != "stdio")
    {
        return None;
    }
    let runtime = match &package.runtime_hint {
        Some(hint) if !hint.trim().is_empty() => hint.trim().to_string(),
        _ => match package.registry_type.as_str() {
            "npm" => "npx".to_string(),
            "pypi" => "uvx".to_string(),
            "oci" => "docker".to_string(),
            _ => return None,
        },
    };
    let mut args = Vec::new();
    if package.registry_type == "oci" && runtime == "docker" {
        args.extend(["run".to_string(), "-i".to_string(), "--rm".to_string()]);
    }
    for arg in &package.runtime_arguments {
        push_argument(&mut args, arg);
    }
    args.push(package_ref(package));
    for arg in &package.package_arguments {
        push_argument(&mut args, arg);
    }
    let mut env = BTreeMap::new();
    for var in &package.environment_variables {
        if !(var.is_required || var.is_secret) || var.name.trim().is_empty() {
            continue;
        }
        let key = var.name.trim().to_string();
        let value = if !var.is_secret {
            var.default.clone().or_else(|| var.value.clone())
        } else {
            None
        }
        .unwrap_or_else(|| format!("dotenv://~/.env#{key}"));
        env.insert(key, value);
    }
    Some(McpServer {
        command: Some(runtime),
        args,
        env,
        ..Default::default()
    })
}

fn package_ref(package: &RawPackage) -> String {
    let identifier = package.identifier.trim();
    match (&package.version, package.registry_type.as_str()) {
        (Some(version), "npm") if !version.trim().is_empty() => {
            format!("{identifier}@{}", version.trim())
        }
        (Some(version), "pypi") if !version.trim().is_empty() => {
            format!("{identifier}=={}", version.trim())
        }
        (Some(version), "oci") if !version.trim().is_empty() => {
            format!("{identifier}:{}", version.trim())
        }
        _ => identifier.to_string(),
    }
}

fn push_argument(args: &mut Vec<String>, arg: &RawArgument) {
    let value = arg.value.clone().or_else(|| arg.default.clone());
    match arg.kind.as_deref() {
        Some("named") => {
            let Some(name) = &arg.name else {
                if let Some(value) = value {
                    args.push(value);
                }
                return;
            };
            if let Some(value) = value {
                args.push(format!("--{name}"));
                args.push(value);
            } else {
                args.push(format!("--{name}"));
            }
        }
        _ => {
            if let Some(value) = value {
                args.push(value);
            }
        }
    }
}

fn header_env_name(header: &str) -> String {
    let mut key = String::new();
    for ch in header.chars() {
        if ch.is_ascii_alphanumeric() {
            key.push(ch.to_ascii_uppercase());
        } else if !key.is_empty() && !key.ends_with('_') {
            key.push('_');
        }
    }
    let key = key.trim_matches('_');
    if key.is_empty() {
        "TOKEN".to_string()
    } else {
        key.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::fake::Fake;

    const RESPONSE: &str = r#"{
        "servers": [
            {
                "server": {
                    "name": "io.github.example/files",
                    "title": "Files",
                    "description": "Read files.",
                    "version": "1.0.0",
                    "repository": {"url": "https://github.com/example/files"},
                    "packages": [
                        {
                            "registryType": "npm",
                            "identifier": "@example/files-mcp",
                            "version": "2.1.0",
                            "runtimeHint": "npx",
                            "transport": {"type": "stdio"},
                            "runtimeArguments": [{"type": "positional", "value": "-y"}],
                            "packageArguments": [{"type": "named", "name": "root", "value": "/tmp"}],
                            "environmentVariables": [
                                {"name": "API_TOKEN", "isRequired": true, "isSecret": true},
                                {"name": "MODE", "isRequired": true, "default": "read"},
                                {"name": "OPTIONAL", "isSecret": false}
                            ]
                        }
                    ],
                    "remotes": []
                },
                "_meta": {"io.modelcontextprotocol.registry/official": {"status": "active", "isLatest": true}}
            },
            {
                "server": {"name": "io.github.example/files", "version": "0.9.0"},
                "_meta": {"io.modelcontextprotocol.registry/official": {"status": "active", "isLatest": false}}
            },
            {
                "server": {
                    "name": "com.example/hosted",
                    "description": "Hosted server.",
                    "version": "3.0.0",
                    "packages": [],
                    "remotes": [
                        {
                            "type": "streamable-http",
                            "url": "https://mcp.example.com/mcp",
                            "headers": [
                                {"name": "Authorization", "isRequired": true, "isSecret": true},
                                {"name": "X-Trace", "default": "on"}
                            ]
                        }
                    ]
                },
                "_meta": {"io.modelcontextprotocol.registry/official": {"status": "active", "isLatest": true}}
            },
            {
                "server": {"name": "com.example/deleted", "version": "1.0.0"},
                "_meta": {"io.modelcontextprotocol.registry/official": {"status": "deleted", "isLatest": true}}
            }
        ],
        "metadata": {"count": 4}
    }"#;

    #[test]
    fn parses_latest_servers_and_suggests_configs() {
        let results = parse(RESPONSE.as_bytes(), "files").unwrap();
        assert_eq!(results.query, "files");
        let names: Vec<&str> = results
            .servers
            .iter()
            .map(|server| server.name.as_str())
            .collect();
        assert_eq!(names, ["io.github.example/files", "com.example/hosted"]);

        let files = &results.servers[0];
        assert_eq!(files.version, "1.0.0");
        assert_eq!(
            files.repository_url.as_deref(),
            Some("https://github.com/example/files")
        );
        assert_eq!(files.packages.len(), 1);
        assert_eq!(files.packages[0].environment_variables.len(), 3);
        let suggestion = files.suggestion.as_ref().unwrap();
        assert_eq!(suggestion.name, "files");
        assert_eq!(suggestion.server.command.as_deref(), Some("npx"));
        assert_eq!(
            suggestion.server.args,
            ["-y", "@example/files-mcp@2.1.0", "--root", "/tmp"]
        );
        assert_eq!(
            suggestion.server.env["API_TOKEN"],
            "dotenv://~/.env#API_TOKEN"
        );
        assert_eq!(suggestion.server.env["MODE"], "read");
        assert!(!suggestion.server.env.contains_key("OPTIONAL"));

        let hosted = &results.servers[1];
        let suggestion = hosted.suggestion.as_ref().unwrap();
        assert_eq!(suggestion.name, "hosted");
        assert_eq!(
            suggestion.server.url.as_deref(),
            Some("https://mcp.example.com/mcp")
        );
        assert_eq!(suggestion.server.transport, None);
        assert_eq!(
            suggestion.server.headers["Authorization"],
            "dotenv://~/.env#AUTHORIZATION"
        );
        assert!(!suggestion.server.headers.contains_key("X-Trace"));
    }

    #[test]
    fn search_encodes_queries_and_runs_curl_only_when_called() {
        let url = format!("{URL}?search=github%20mcp&limit=30");
        let key = format!("curl -fsSL --max-time 30 {url}");
        let exec = Fake::new(&["curl"], &[(key.as_str(), RESPONSE)]);
        let results = search("  github mcp  ", &exec).unwrap();
        assert_eq!(results.query, "github mcp");
        assert_eq!(exec.calls(), [key]);

        let browse_url = format!("{URL}?limit=30");
        let browse_key = format!("curl -fsSL --max-time 30 {browse_url}");
        let exec = Fake::new(&["curl"], &[(browse_key.as_str(), RESPONSE)]);
        assert_eq!(search("", &exec).unwrap().servers.len(), 2);
    }

    #[test]
    fn search_without_curl_is_a_clear_error() {
        let err = search("files", &Fake::default()).unwrap_err();
        assert!(format!("{err:#}").contains("curl is required"), "{err:#}");
    }

    #[test]
    fn server_names_are_sanitized() {
        assert_eq!(server_name("io.github.example/My_Server"), "my_server");
        assert_eq!(server_name("io.github.example/a.b/c"), "c");
        assert_eq!(server_name("just-a-name"), "just-a-name");
        assert_eq!(server_name("---"), "server");
    }
}
