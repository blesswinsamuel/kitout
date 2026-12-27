//! mise config rendering, installed-tool queries, and requirement matching.

use std::collections::BTreeMap;

use anyhow::{Result, anyhow, bail};

use crate::config::Mise;
use crate::runner::SystemContext;

/// Renders `packages.mise` as a mise `config.toml`.
pub fn mise_toml(mise: &Mise) -> Result<String> {
    let mut sections = Vec::new();
    for (name, map) in [
        ("tools", &mise.tools),
        ("settings", &mise.settings),
        ("env", &mise.env),
    ] {
        if map.is_empty() {
            continue;
        }
        let mut section = format!("[{name}]\n");
        for (key, value) in map {
            if name == "tools" {
                // Validates the requirement, not just the transcription.
                mise.requirement(key)?;
            }
            // `[env]` keys like `_.path` are mise directives; quoting one
            // would turn it into a literal (invalid) variable name.
            let key = if name == "env" {
                toml_env_key(key)
            } else {
                toml_key(key)
            };
            section.push_str(&format!("{key} = {}\n", toml_value(value)?));
        }
        sections.push(section);
    }
    Ok(sections.join("\n"))
}

fn toml_key(key: &str) -> String {
    if is_bare_key(key) {
        key.to_string()
    } else {
        toml_string(key)
    }
}

/// A dotted key (`_.path`, `_.python.venv`) is a table path in TOML, so each
/// segment has to be bare to render without quotes.
fn toml_env_key(key: &str) -> String {
    let dotted = key.split('.').count() > 1 && key.split('.').all(is_bare_key);
    if dotted {
        key.to_string()
    } else {
        toml_key(key)
    }
}

fn is_bare_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn toml_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn toml_value(value: &serde_yaml_ng::Value) -> Result<String> {
    use serde_yaml_ng::Value;
    Ok(match value {
        Value::Null => bail!("packages: null is not a valid mise value"),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => toml_string(s),
        Value::Sequence(items) => {
            let items: Result<Vec<_>> = items.iter().map(toml_value).collect();
            format!("[{}]", items?.join(", "))
        }
        Value::Mapping(map) => {
            let mut parts = Vec::new();
            for (k, v) in map {
                let k = k
                    .as_str()
                    .ok_or_else(|| anyhow!("packages: mise table keys must be strings"))?;
                parts.push(format!("{} = {}", toml_key(k), toml_value(v)?));
            }
            format!("{{ {} }}", parts.join(", "))
        }
        Value::Tagged(tagged) => toml_value(&tagged.value)?,
    })
}

/// Tool → installed versions, from the global mise config only.
pub(super) fn mise_actual(ctx: &SystemContext) -> Result<BTreeMap<String, Vec<String>>> {
    let out = ctx
        .exec
        .output("mise", &["ls", "--json", "--installed", "--global"])?;
    let json: serde_json::Value =
        serde_json::from_str(&out).map_err(|e| anyhow!("packages: parse mise ls: {e}"))?;
    let mut out = BTreeMap::new();
    let Some(map) = json.as_object() else {
        return Ok(out);
    };
    for (tool, entries) in map {
        let mut versions = Vec::new();
        for entry in entries.as_array().into_iter().flatten() {
            let installed = entry.get("installed").and_then(|v| v.as_bool()) == Some(true);
            if let (true, Some(version)) =
                (installed, entry.get("version").and_then(|v| v.as_str()))
            {
                versions.push(version.to_string());
            }
        }
        if !versions.is_empty() {
            out.insert(tool.clone(), versions);
        }
    }
    Ok(out)
}

/// `mise outdated --json --bump`: tool → newest version available upstream.
pub(super) fn mise_outdated(ctx: &SystemContext) -> BTreeMap<String, String> {
    let Ok(out) = ctx.exec.output("mise", &["outdated", "--json", "--bump"]) else {
        return BTreeMap::new();
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&out) else {
        return BTreeMap::new();
    };
    let mut map = BTreeMap::new();
    for (tool, entry) in json.as_object().into_iter().flatten() {
        let current = entry.get("current").and_then(|v| v.as_str());
        let latest = entry.get("latest").and_then(|v| v.as_str());
        if let (Some(current), Some(latest)) = (current, latest)
            && current != latest
        {
            map.insert(tool.clone(), latest.to_string());
        }
    }
    map
}

/// The installed version that satisfies `requirement`, if any.
pub(super) fn satisfy(requirement: &str, versions: Option<&Vec<String>>) -> Option<String> {
    let versions = versions?;
    if requirement == "latest" {
        return versions.first().cloned();
    }
    versions
        .iter()
        .find(|v| v.as_str() == requirement || v.starts_with(&format!("{requirement}.")))
        .cloned()
}

/// Whether `requirement` admits `version` without being edited: aliases like
/// `latest` do, and so do pins that equal it or name a prefix (`20` admits
/// `20.11.1`). A version outside the pin's range needs a repo edit.
pub(super) fn allows(requirement: &str, version: &str) -> bool {
    if !requirement.starts_with(|c: char| c.is_ascii_digit()) {
        return true;
    }
    version == requirement || version.starts_with(&format!("{requirement}."))
}
